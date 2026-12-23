//! Editor UI — egui panels, toolbar, and menu bar.
//!
//! The UI module renders the editor interface using egui/eframe. It reads from
//! and writes to [`EditorApp`] state, and delegates to submodules for each panel.

pub mod animation_panel;
pub mod asset_browser;
pub mod console_panel;
mod hierarchy_panel;
mod inspector_panel;
mod menu;
pub mod personality_panel;
pub mod profiler_panel;
pub mod terrain_panel;
mod toolbar;
mod viewport_panel;

use crate::editor::EditorApp;
use crate::scene_edit;
use asset_browser::AssetBrowser;
use console_panel::Console;
use profiler_panel::Profiler;

/// Longest time the simulation advances in one frame, in seconds.
///
/// Keeps a stalled frame (a file dialog, say) from being simulated as one step.
const MAX_FRAME_DT: f64 = 0.1;

/// Something the user asked for through the menu bar or a keyboard shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppCommand {
    OpenScene,
    SaveScene,
    SaveSceneAs,
    Quit,
    Undo,
    Redo,
    AddEntity,
    DeleteSelection,
    CreatePrefab,
    OpenAssetFolder,
}

/// The eframe application wrapper that drives the editor UI.
pub struct SalaiApp {
    pub editor: EditorApp,
    pub viewport: crate::viewport::ViewportState,
    pub history: muharrir::History,
    pub console: Console,
    pub profiler: Profiler,
    pub asset_browser: AssetBrowser,
    /// Whether the console panel is visible.
    pub show_console: bool,
    /// Whether the profiler panel is visible.
    pub show_profiler: bool,
    /// Whether the asset browser panel is visible.
    pub show_assets: bool,
    /// The last applied action when the scene was opened or saved.
    saved_at: Option<String>,
    /// Command waiting for a decision about unsaved changes.
    pending: Option<AppCommand>,
    /// Set once the user agreed to close the window.
    closing: bool,
    /// Whether a native dialog, which blocks until it is closed, was shown this frame.
    dialog_shown: bool,
}

impl SalaiApp {
    /// Create a new editor application with optional scene path.
    #[must_use]
    pub fn new(scene_path: Option<&str>) -> Self {
        let mut app = Self {
            editor: EditorApp::new(),
            viewport: crate::viewport::ViewportState::default(),
            history: muharrir::History::new(),
            console: Console::default(),
            profiler: Profiler::default(),
            asset_browser: AssetBrowser::default(),
            show_console: false,
            show_profiler: false,
            show_assets: false,
            saved_at: None,
            pending: None,
            closing: false,
            dialog_shown: false,
        };
        if let Some(path) = scene_path {
            app.open_scene(path);
        }
        app
    }

    /// Get the tracked entity list.
    #[must_use]
    pub fn entities(&self) -> &[kiran::Entity] {
        self.editor.entities()
    }

    /// Whether the scene has changes that are not in its file.
    #[must_use]
    pub fn has_unsaved_changes(&self) -> bool {
        self.saved_at != self.history_state()
    }

    /// Identifies the scene content by its last applied action, which can only
    /// follow one particular sequence of earlier ones.
    fn history_state(&self) -> Option<String> {
        let applied = self.history.applied_entries();
        applied.last().map(|entry| entry.hash().to_string())
    }

    /// Replace the scene with the one in `path` and start a new history.
    ///
    /// Returns whether that worked; the current scene is kept if it did not.
    pub fn open_scene(&mut self, path: &str) -> bool {
        if let Err(e) = self.editor.load_scene(path) {
            // The reason gets its own line, as a long path would push it out of view.
            self.report_error("file", format!("Cannot open {path}:\n{e:#}"));
            return false;
        }
        self.history = muharrir::History::new();
        self.saved_at = self.history_state();
        self.console.info("file", format!("Opened: {path}"));
        true
    }

    /// Save the scene to `path`. Returns whether that worked.
    pub fn save_scene(&mut self, path: &str) -> bool {
        if let Err(e) = self.editor.save_scene(path) {
            let reasons: Vec<String> = e.chain().map(ToString::to_string).collect();
            self.report_error("file", format!("Save failed: {}", reasons.join(":\n")));
            return false;
        }
        self.saved_at = self.history_state();
        self.console.info("file", format!("Saved: {path}"));
        true
    }

    /// Report a failure in the log and in the console, opening the console.
    fn report_error(&mut self, source: &str, message: String) {
        tracing::error!(source, "{message}");
        self.console.error(source, shorten_lines(&message));
        self.show_bottom_panel(BottomPanel::Console);
    }

    /// The visible bottom panel. They share one area, so only one can be shown.
    fn bottom_panel(&self) -> BottomPanel {
        if self.show_console {
            BottomPanel::Console
        } else if self.show_profiler {
            BottomPanel::Profiler
        } else if self.show_assets {
            BottomPanel::Assets
        } else {
            BottomPanel::None
        }
    }

    fn show_bottom_panel(&mut self, panel: BottomPanel) {
        self.show_console = panel == BottomPanel::Console;
        self.show_profiler = panel == BottomPanel::Profiler;
        self.show_assets = panel == BottomPanel::Assets;
    }

    fn run_command(&mut self, ctx: &egui::Context, command: AppCommand) {
        match command {
            AppCommand::OpenScene | AppCommand::Quit if self.has_unsaved_changes() => {
                self.pending = Some(command);
            }
            AppCommand::OpenScene | AppCommand::Quit => self.leave_scene(ctx, command),
            AppCommand::SaveScene => {
                self.save_current();
            }
            AppCommand::SaveSceneAs => {
                self.save_as();
            }
            AppCommand::Undo => {
                let result = scene_edit::undo(&mut self.editor, &mut self.history);
                self.report_replay("Undo", result);
            }
            AppCommand::Redo => {
                let result = scene_edit::redo(&mut self.editor, &mut self.history);
                self.report_replay("Redo", result);
            }
            AppCommand::AddEntity => self.add_entity(),
            AppCommand::DeleteSelection => self.delete_selection(),
            AppCommand::CreatePrefab => self.create_prefab(),
            AppCommand::OpenAssetFolder => {
                self.dialog_shown = true;
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    self.asset_browser.scan(&dir);
                }
            }
        }
    }

    /// Carry out a command that gives up the current scene.
    fn leave_scene(&mut self, ctx: &egui::Context, command: AppCommand) {
        match command {
            AppCommand::OpenScene => {
                self.dialog_shown = true;
                let file = rfd::FileDialog::new()
                    .add_filter("Scene files", &["toml"])
                    .pick_file();
                if let Some(path) = file.and_then(|f| self.utf8_path(f)) {
                    self.open_scene(&path);
                }
            }
            AppCommand::Quit => {
                self.closing = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            _ => {}
        }
    }

    /// Save to the scene's file, or ask for one if it has none yet.
    fn save_current(&mut self) -> bool {
        match self.editor.state.scene_path.clone() {
            Some(path) => self.save_scene(&path),
            None => self.save_as(),
        }
    }

    /// Save to a file chosen in a native dialog.
    fn save_as(&mut self) -> bool {
        self.dialog_shown = true;
        let file = rfd::FileDialog::new()
            .add_filter("Scene files", &["toml"])
            .set_file_name("scene.toml")
            .save_file();
        let Some(mut file) = file else {
            return false;
        };
        // Some dialogs return the name as typed, and the open dialog only lists
        // files with this extension.
        if file.extension().is_none() {
            file.set_extension("toml");
            if file.exists() {
                // The dialog only asked about the name without extension.
                self.report_error("file", format!("{} already exists", file.display()));
                return false;
            }
        }
        match self.utf8_path(file) {
            Some(path) => self.save_scene(&path),
            None => false,
        }
    }

    /// Scene paths are stored as text, and a lossy conversion would silently
    /// point at a different file.
    fn utf8_path(&mut self, path: std::path::PathBuf) -> Option<String> {
        match path.into_os_string().into_string() {
            Ok(path) => Some(path),
            Err(path) => {
                self.report_error(
                    "file",
                    format!("Path is not valid UTF-8: {}", path.display()),
                );
                None
            }
        }
    }

    fn report_replay(&mut self, label: &str, result: anyhow::Result<Option<String>>) {
        match result {
            Ok(Some(action)) => self.console.info("edit", format!("{label}: {action}")),
            Ok(None) => {}
            Err(e) => self.report_error("edit", format!("{label} failed: {e:#}")),
        }
    }

    fn add_entity(&mut self) {
        let names = self.editor.world.query::<kiran::scene::Name>();
        let taken: std::collections::HashSet<&str> =
            names.iter().map(|(_, name)| name.0.as_str()).collect();
        let mut number = self.editor.entity_count() + 1;
        let mut name = format!("Entity {number}");
        while taken.contains(name.as_str()) {
            number += 1;
            name = format!("Entity {number}");
        }
        if let Err(e) = scene_edit::add_entity(
            &mut self.editor.world,
            &mut self.editor.tracked_entities,
            &mut self.history,
            &name,
        ) {
            self.report_error("edit", format!("Cannot add an entity: {e:#}"));
        }
    }

    fn delete_selection(&mut self) {
        let selected = self.editor.state.selected_all();
        match scene_edit::delete_entities(&mut self.editor, &selected, &mut self.history) {
            Ok(0) => {}
            Ok(count) => self
                .console
                .info("edit", format!("Deleted {count} entities")),
            Err(e) => self.report_error("edit", format!("Delete failed: {e:#}")),
        }
    }

    fn create_prefab(&mut self) {
        let world = &mut self.editor.world;
        let Some(entity) = self.editor.state.selected().filter(|&e| world.is_alive(e)) else {
            return;
        };
        let name = world
            .get_component::<kiran::scene::Name>(entity)
            .map(|n| n.0.clone())
            .unwrap_or_else(|| format!("Prefab_{}", entity.index()));
        let prefab = scene_edit::extract_prefab(world, entity, &name);
        scene_edit::add_prefab(world, prefab, &mut self.history);
        self.console
            .info("edit", format!("Prefab added to scene: {name}"));
    }

    /// Keep the window open while there are unsaved changes to decide about.
    fn intercept_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested())
            && !self.closing
            && self.has_unsaved_changes()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(AppCommand::Quit);
            // The dialog must not wait in a window that nobody can see.
            if ctx.input(|i| i.viewport().minimized) == Some(true) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            // On Wayland a window can neither restore nor focus itself.
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Informational,
            ));
        }
    }

    /// Ask what to do with unsaved changes before running the pending command.
    fn unsaved_changes_dialog(&mut self, ctx: &egui::Context) {
        let Some(command) = self.pending else {
            return;
        };
        let dialog = egui::Modal::new(egui::Id::unique("unsaved_changes")).show(ctx, |ui| {
            ui.heading("Unsaved changes");
            ui.label("The scene has changes that are not saved.");
            ui.separator();
            ui.horizontal(|ui| {
                let save = ui.button("Save").clicked();
                let discard = ui.button("Discard").clicked();
                let cancel = ui.button("Cancel").clicked();
                (save, discard, cancel)
            })
            .inner
        });
        let (save, discard, cancel) = dialog.inner;
        if save || discard || cancel || dialog.should_close() {
            self.pending = None;
        }
        if discard || (save && self.save_current()) {
            self.leave_scene(ctx, command);
        }
    }

    /// Record the time spent on the previous frame, in seconds.
    fn record_frame_cost(&mut self, cost: Option<f32>) {
        // Waiting for the user to pick a file says nothing about performance.
        let waited = std::mem::take(&mut self.dialog_shown);
        if let Some(cost) = cost
            && !waited
        {
            self.profiler.record_frame(f64::from(cost));
        }
    }

    /// Advance the console's frame counter and the running simulation.
    fn advance_frame(&mut self, ctx: &egui::Context) {
        self.console.tick();

        if self.editor.state.is_playing() {
            let dt = f64::from(ctx.input(|i| i.stable_dt));
            if let Some(clock) = self
                .editor
                .world
                .get_resource_mut::<kiran::world::GameClock>()
            {
                clock.tick(dt.min(MAX_FRAME_DT));
            }
            ctx.request_repaint();
        }
    }
}

/// Longest line of an error message in the console, in characters.
const MAX_LINE_LENGTH: usize = 300;

/// Cut off long lines. A syntax error quotes the line it is in, which can be a
/// whole scene, and laying out megabytes of text would freeze the window.
fn shorten_lines(message: &str) -> String {
    let mut short = String::with_capacity(message.len().min(4096));
    for (i, line) in message.lines().enumerate() {
        if i > 0 {
            short.push('\n');
        }
        match line.char_indices().nth(MAX_LINE_LENGTH) {
            Some((end, _)) => {
                short.push_str(&line[..end]);
                short.push('…');
            }
            None => short.push_str(line),
        }
    }
    short
}

/// The panels that share the tabbed area at the bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BottomPanel {
    None,
    Console,
    Profiler,
    Assets,
}

impl eframe::App for SalaiApp {
    /// Runs before `ui`, and also while the window is hidden and `ui` does not.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.intercept_close(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // egui lays out some frames twice, which must not count as two frames.
        let first_pass = ctx.current_pass_index() == 0;
        if first_pass {
            self.record_frame_cost(frame.info().cpu_usage);
        }

        // Collected first and run after the panels: file dialogs block, and must
        // not do so while egui's input is locked.
        let mut commands = if self.pending.is_none() {
            shortcuts(&ctx)
        } else {
            Vec::new()
        };

        let shown = self.bottom_panel();
        let mut bottom = shown;

        // Menu bar
        egui::Panel::top("menu_bar").show(ui, |ui| {
            menu::menu_bar(
                ui,
                &mut self.editor.state,
                &self.history,
                &mut self.viewport.show_grid,
                &mut bottom,
                &mut commands,
            );
        });

        // Toolbar below menu
        egui::Panel::top("toolbar").show(ui, |ui| {
            toolbar::toolbar(ui, &mut self.editor, &mut self.viewport, &mut commands);
        });

        // Hierarchy panel (left)
        if self.editor.state.show_hierarchy {
            egui::Panel::left("hierarchy")
                .default_size(200.0)
                .show(ui, |ui| {
                    hierarchy_panel::hierarchy_panel(ui, &mut self.editor);
                });
        }

        // Inspector panel (right)
        if self.editor.state.show_inspector {
            egui::Panel::right("inspector")
                .default_size(280.0)
                .show(ui, |ui| {
                    inspector_panel::inspector_panel(
                        ui,
                        &mut self.editor.world,
                        &self.editor.state,
                        &mut self.history,
                    );
                });
        }

        // Bottom panels
        if shown != BottomPanel::None {
            egui::Panel::bottom("bottom_panels")
                .resizable(true)
                .default_size(200.0)
                .min_size(120.0)
                .show(ui, |ui| {
                    // Otherwise the panel would shrink to its content.
                    ui.set_min_height(ui.available_height());
                    ui.horizontal(|ui| {
                        for (panel, label) in [
                            (BottomPanel::Console, "Console"),
                            (BottomPanel::Profiler, "Profiler"),
                            (BottomPanel::Assets, "Assets"),
                        ] {
                            if ui.selectable_label(shown == panel, label).clicked() {
                                bottom = if shown == panel {
                                    BottomPanel::None
                                } else {
                                    panel
                                };
                            }
                        }
                    });
                    ui.separator();

                    match shown {
                        BottomPanel::None => {}
                        BottomPanel::Console => {
                            console_panel::console_panel(ui, &mut self.console);
                        }
                        BottomPanel::Profiler => {
                            egui::ScrollArea::vertical()
                                .id_salt("profiler")
                                .auto_shrink(false)
                                .show(ui, |ui| {
                                    profiler_panel::profiler_panel(
                                        ui,
                                        &self.profiler,
                                        self.editor.entity_count(),
                                        self.history.len(),
                                    );
                                });
                        }
                        BottomPanel::Assets => {
                            if asset_browser::asset_browser_panel(ui, &mut self.asset_browser) {
                                commands.push(AppCommand::OpenAssetFolder);
                            }
                        }
                    }
                });
        }

        // Central viewport area
        egui::CentralPanel::default().show(ui, |ui| {
            if self.editor.state.show_viewport {
                viewport_panel::viewport_panel_with_picking(
                    ui,
                    &mut self.viewport,
                    &self.editor.world,
                    &mut self.editor.state,
                );
            } else {
                ui.centered_and_justified(|ui| {
                    ui.label("Viewport hidden");
                });
            }
        });

        if bottom != shown {
            self.show_bottom_panel(bottom);
        }
        for command in commands {
            self.run_command(&ctx, command);
        }
        self.unsaved_changes_dialog(&ctx);
        if first_pass {
            self.advance_frame(&ctx);
        }
    }
}

/// Keyboard shortcuts pressed this frame.
///
/// Uses [`egui::Modifiers::command`], which is Cmd on macOS and Ctrl elsewhere.
fn shortcuts(ctx: &egui::Context) -> Vec<AppCommand> {
    use egui::Key;

    // Undo and deletion keys belong to the text field while one is being edited.
    let editing_text = ctx.text_edit_focused();
    ctx.input(|input| {
        let mut commands = Vec::new();
        let shift = input.modifiers.shift;
        if input.modifiers.command {
            if input.key_pressed(Key::O) {
                commands.push(AppCommand::OpenScene);
            }
            if input.key_pressed(Key::S) {
                commands.push(if shift {
                    AppCommand::SaveSceneAs
                } else {
                    AppCommand::SaveScene
                });
            }
            if !editing_text && input.key_pressed(Key::Z) {
                commands.push(if shift {
                    AppCommand::Redo
                } else {
                    AppCommand::Undo
                });
            }
            if !editing_text && input.key_pressed(Key::Y) {
                commands.push(AppCommand::Redo);
            }
        }
        if !editing_text && (input.key_pressed(Key::Delete) || input.key_pressed(Key::Backspace)) {
            commands.push(AppCommand::DeleteSelection);
        }
        commands
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::PlayState;

    #[test]
    fn salai_app_new_empty() {
        let app = SalaiApp::new(None);
        assert_eq!(app.editor.entity_count(), 0);
        assert_eq!(app.editor.state.play_state, PlayState::Editing);
        assert!(app.history.is_empty());
    }

    #[test]
    fn salai_app_new_invalid_scene() {
        let app = SalaiApp::new(Some("/nonexistent.toml"));
        assert_eq!(app.editor.entity_count(), 0);
    }

    #[test]
    fn all_entities_empty_world() {
        let app = SalaiApp::new(None);
        assert!(app.entities().is_empty());
    }

    #[test]
    fn salai_app_with_entities() {
        let mut app = SalaiApp::new(None);
        let e1 = app.editor.spawn_entity();
        let _e2 = app.editor.spawn_entity();
        assert_eq!(app.entities().len(), 2);

        // Select and verify
        app.editor.state.select(e1);
        assert_eq!(app.editor.state.selected(), Some(e1));

        // Despawn clears selection
        app.editor.despawn_entity(e1).unwrap();
        assert_eq!(app.entities().len(), 1);
        assert!(app.editor.state.selected().is_none());
    }

    #[test]
    fn salai_app_viewport_state() {
        let app = SalaiApp::new(None);
        assert!(app.viewport.show_grid);
        assert_eq!(
            app.viewport.gizmo_mode,
            crate::viewport::GizmoMode::Translate
        );
    }

    // -- whole frames with synthetic input ---------------------------------

    struct Harness {
        ctx: egui::Context,
        frame: eframe::Frame,
        app: SalaiApp,
        time: f64,
        /// Texts on screen after the last frame.
        texts: Vec<(String, egui::Rect)>,
        circles: Vec<egui::Pos2>,
        /// Number of line segments on screen.
        lines: usize,
        /// Commands sent to the window so far.
        commands: Vec<egui::ViewportCommand>,
    }

    /// Saved state of egui, as eframe keeps it in a file.
    #[derive(Default)]
    struct Storage(std::collections::HashMap<String, String>);

    impl eframe::Storage for Storage {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }
        fn set_string(&mut self, key: &str, value: String) {
            self.0.insert(key.to_string(), value);
        }
        fn remove_string(&mut self, key: &str) {
            self.0.remove(key);
        }
        fn flush(&mut self) {}
    }

    impl Harness {
        fn new() -> Self {
            let mut harness = Self {
                ctx: egui::Context::default(),
                frame: eframe::Frame::_new_kittest(),
                app: SalaiApp::new(None),
                time: 0.0,
                texts: Vec::new(),
                circles: Vec::new(),
                lines: 0,
                commands: Vec::new(),
            };
            // Panels need a few frames to settle their sizes.
            for _ in 0..3 {
                harness.run(vec![]);
            }
            harness
        }

        fn run(&mut self, events: Vec<egui::Event>) {
            self.run_with(egui::Modifiers::NONE, events);
        }

        fn run_with(&mut self, modifiers: egui::Modifiers, mut events: Vec<egui::Event>) {
            events.insert(0, egui::Event::ModifiersChanged(modifiers));
            self.time += 1.0 / 30.0;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 720.0),
                )),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let mut output = self.ctx.run_ui(input, |ui| {
                // As eframe does for a visible window.
                eframe::App::logic(&mut self.app, ui.ctx(), &mut self.frame);
                eframe::App::ui(&mut self.app, ui, &mut self.frame);
            });
            output.textures_delta.clear(); // nothing is rendered
            let window = &output.viewport_output[&egui::ViewportId::ROOT];
            self.commands.extend(window.commands.iter().cloned());
            self.texts.clear();
            self.circles.clear();
            self.lines = 0;
            for clipped in &output.shapes {
                self.collect(&clipped.shape);
            }
        }

        fn collect(&mut self, shape: &egui::Shape) {
            match shape {
                egui::Shape::Text(text) => {
                    let label = text.galley.text().to_string();
                    self.texts.push((label, text.visual_bounding_rect()));
                }
                egui::Shape::Circle(circle) => self.circles.push(circle.center),
                egui::Shape::LineSegment { .. } => self.lines += 1,
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| self.collect(s)),
                _ => {}
            }
        }

        fn viewport(&self) -> egui::Rect {
            let response = self.ctx.read_response(viewport_panel::viewport_id());
            response.unwrap().rect
        }

        /// Where the camera of the viewport shows a point.
        fn project(&self, point: hisab::Vec3) -> egui::Pos2 {
            let rect = self.viewport();
            let view_proj = self.app.viewport.camera.view_projection();
            let (x, y, _) = crate::viewport_renderer::world_to_screen(
                point,
                view_proj,
                rect.width(),
                rect.height(),
            )
            .unwrap();
            rect.min + egui::vec2(x, y)
        }

        fn shows(&self, label: &str) -> bool {
            self.texts.iter().any(|(text, _)| text == label)
        }

        /// Click the widget with this label.
        fn click_on(&mut self, label: &str) {
            let found: Vec<_> = self.texts.iter().filter(|(t, _)| t == label).collect();
            assert_eq!(found.len(), 1, "{label:?} in {:?}", self.texts);
            let pos = found[0].1.center();
            self.click(pos);
            self.run(vec![]);
        }

        fn press(&mut self, modifiers: egui::Modifiers, key: egui::Key) {
            for pressed in [true, false] {
                self.run_with(
                    modifiers,
                    vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers,
                    }],
                );
            }
        }

        fn click(&mut self, pos: egui::Pos2) {
            self.run(vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                self.run(vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }]);
            }
        }

        fn scroll_at(&mut self, pos: egui::Pos2) {
            self.run(vec![egui::Event::PointerMoved(pos)]);
            self.run(vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, 40.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            }]);
            for _ in 0..10 {
                self.run(vec![]);
            }
        }

        fn add_entity(&mut self, name: &str, position: hisab::Vec3) -> kiran::Entity {
            let app = &mut self.app;
            let e = scene_edit::add_entity(
                &mut app.editor.world,
                &mut app.editor.tracked_entities,
                &mut app.history,
                name,
            )
            .unwrap();
            scene_edit::set_position(&mut app.editor.world, e, position, &mut app.history).unwrap();
            e
        }
    }

    const VIEWPORT: egui::Pos2 = egui::pos2(600.0, 400.0);
    const HIERARCHY: egui::Pos2 = egui::pos2(60.0, 400.0);

    #[test]
    fn delete_key_removes_the_selection_and_undo_brings_it_back() {
        let mut h = Harness::new();
        let e = h.add_entity("A", hisab::Vec3::ONE);
        h.app.editor.state.select(e);

        h.press(egui::Modifiers::NONE, egui::Key::Delete);
        assert_eq!(h.app.editor.entity_count(), 0);

        h.press(egui::Modifiers::COMMAND, egui::Key::Z);
        assert_eq!(h.app.editor.entity_count(), 1);
        let restored = h.app.entities()[0];
        let position = h
            .app
            .editor
            .world
            .get_component::<kiran::scene::Position>(restored);
        assert_eq!(position.unwrap().0, hisab::Vec3::ONE);

        h.press(egui::Modifiers::COMMAND, egui::Key::Y);
        assert_eq!(h.app.editor.entity_count(), 0);
    }

    #[test]
    fn editing_text_does_not_trigger_shortcuts() {
        let ctx = egui::Context::default();
        let mut text = String::from("name");
        let mut seen = Vec::new();
        let key = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        for events in [
            vec![],
            vec![],
            vec![
                key(egui::Key::Backspace, egui::Modifiers::NONE),
                key(egui::Key::Delete, egui::Modifiers::NONE),
            ],
        ] {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                seen = shortcuts(ui.ctx());
                ui.text_edit_singleline(&mut text).request_focus();
            });
            output.textures_delta.clear();
        }
        assert_eq!(seen, []);
        assert_eq!(text, "nam", "the text field should have received the key");
    }

    #[test]
    fn scrolling_zooms_only_over_the_viewport() {
        let mut h = Harness::new();
        let start = h.app.viewport.orbit.distance;
        h.scroll_at(HIERARCHY);
        assert_eq!(h.app.viewport.orbit.distance, start);
        h.scroll_at(VIEWPORT);
        assert!(h.app.viewport.orbit.distance < start);
    }

    #[test]
    fn clicking_where_an_entity_is_drawn_selects_it() {
        let mut h = Harness::new();
        let position = hisab::Vec3::new(3.0, 1.5, 0.0);
        let e = h.add_entity("A", position);
        h.add_entity("B", hisab::Vec3::new(-3.0, 0.0, 0.0));
        h.run(vec![]);
        let aspect = h.viewport().aspect_ratio();
        assert!((h.app.viewport.camera.aspect - aspect).abs() < 1e-4);

        h.click(h.project(position));
        assert_eq!(h.app.editor.state.selected(), Some(e));

        // Next to the marker, but still close to the entity.
        h.app.editor.state.deselect();
        h.click(h.project(position) + egui::vec2(12.0, 0.0));
        assert_eq!(h.app.editor.state.selected(), Some(e));

        // From far away, the whole marker is still a target.
        h.app.editor.state.deselect();
        h.app.viewport.zoom(-1000.0);
        h.run(vec![]);
        h.click(h.project(position) + egui::vec2(3.5, 0.0));
        assert_eq!(h.app.editor.state.selected(), Some(e));
    }

    #[test]
    fn clicking_a_marker_selects_its_entity_even_behind_another_one() {
        let mut h = Harness::new();
        let grid = (0..25).map(|i| hisab::Vec3::new((i % 5) as f32, 0.0, (i / 5) as f32));
        let entities: Vec<_> = grid.map(|at| (h.add_entity("E", at), at)).collect();
        h.run(vec![]);
        for (entity, at) in entities {
            h.click(h.project(at));
            assert_eq!(h.app.editor.state.selected(), Some(entity), "{at}");
        }

        // Markers that overlap: the closest one counts, not the one in front.
        let mut h = Harness::new();
        let camera = &h.app.viewport.camera;
        let forward = (camera.target - camera.position).normalize();
        let right = forward.cross(hisab::Vec3::Y).normalize();
        let behind = forward + right * 0.08;
        h.add_entity("In front", hisab::Vec3::ZERO);
        let e = h.add_entity("Behind", behind);
        h.run(vec![]);
        let distance = h.project(behind).distance(h.project(hisab::Vec3::ZERO));
        assert!((2.0..6.0).contains(&distance), "{distance}");
        h.click(h.project(behind));
        assert_eq!(h.app.editor.state.selected(), Some(e));
    }

    #[test]
    fn viewport_draws_entities_and_grid() {
        let mut h = Harness::new();
        h.app.viewport.show_grid = false;
        h.run(vec![]);
        let without_grid = h.lines;
        h.app.viewport.show_grid = true;
        let root = h.add_entity("Root", hisab::Vec3::ONE);
        let at = hisab::Vec3::new(-2.0, 0.0, 1.0);
        let child = h.app.editor.world.spawn();
        let world = &mut h.app.editor.world;
        world
            .insert_component(child, kiran::scene::Position(at))
            .unwrap();
        kiran::scene::set_parent(world, child, root).unwrap();
        h.run(vec![]);

        assert!(h.lines > without_grid + 20, "{} lines", h.lines);
        for point in [hisab::Vec3::ONE, at] {
            let expected = h.project(point);
            assert!(h.circles.iter().any(|c| c.distance(expected) < 0.1));
        }
        h.click(h.project(at));
        assert_eq!(h.app.editor.state.selected(), Some(child));
    }

    #[test]
    fn playing_advances_the_clock_in_real_time() {
        let mut h = Harness::new();
        h.app.editor.state.toggle_play();
        for _ in 0..31 {
            h.run(vec![]);
        }
        let clock = h.app.editor.world.get_resource::<kiran::world::GameClock>();
        // 30 frames per second in the harness; a fixed 1/60 step would give 0.5 s.
        let elapsed = clock.unwrap().elapsed;
        assert!((elapsed - 1.0).abs() < 0.05, "{elapsed}");
    }

    #[test]
    fn menus_and_toolbar_run_their_commands() {
        let mut h = Harness::new();
        h.click_on("+ Entity");
        h.click_on("+ Entity");
        assert_eq!(h.app.editor.entity_count(), 2);
        assert!(h.shows("Entity 1") && h.shows("Entity 2"));

        h.click_on("Entity 1"); // in the hierarchy
        assert_eq!(h.app.editor.state.selected(), Some(h.app.entities()[0]));
        h.click_on("Edit");
        h.click_on("Delete");
        assert_eq!(h.app.editor.entity_count(), 1);
        assert!(!h.shows("Entity 1"));
        assert!(!h.shows("Undo"), "the menu closes after a command");
        h.click_on("Edit");
        h.click_on("Undo");
        assert_eq!(h.app.editor.entity_count(), 2);

        h.click_on("Rotate");
        assert_eq!(
            h.app.viewport.gizmo_mode,
            crate::viewport::GizmoMode::Rotate
        );
        h.click_on("Play");
        assert!(h.app.editor.state.is_playing());

        h.click_on("File");
        h.click_on("Quit");
        assert!(h.shows("Unsaved changes"));
        h.click_on("Cancel");
        assert_eq!(h.app.pending, None);
    }

    #[test]
    fn view_menu_stays_open_while_toggling() {
        let mut h = Harness::new();
        h.click_on("View");
        h.click_on("Grid");
        assert!(!h.app.viewport.show_grid);
        h.click_on("Profiler");
        assert!(h.app.show_profiler);
    }

    #[test]
    fn components_are_added_and_removed_in_the_inspector() {
        let mut h = Harness::new();
        let e = h.add_entity("A", hisab::Vec3::ONE);
        h.app.editor.state.select(e);
        h.run(vec![]);
        h.click_on("+ Component");
        h.click_on("Light");
        assert!(scene_edit::has_component(&h.app.editor.world, e, "Light"));

        // This finds a single button: scene files need the name and the position.
        h.click_on("Remove");
        assert!(!scene_edit::has_component(&h.app.editor.world, e, "Light"));
    }

    #[test]
    fn names_and_nesting_do_not_widen_the_hierarchy() {
        let mut h = Harness::new();
        h.add_entity("Short", hisab::Vec3::ZERO);
        h.run(vec![]);
        let before = h.viewport();

        h.add_entity(&"long name ".repeat(25), hisab::Vec3::ZERO);
        let mut parent = h.add_entity("Root", hisab::Vec3::ZERO);
        for _ in 0..20 {
            let child = h.app.editor.world.spawn();
            kiran::scene::set_parent(&mut h.app.editor.world, child, parent).unwrap();
            parent = child;
        }
        for _ in 0..20 {
            h.run(vec![]);
        }
        assert_eq!(h.viewport(), before);
    }

    #[test]
    fn bottom_panels_share_the_height_the_user_chose() {
        let mut h = Harness::new();
        h.app.show_bottom_panel(BottomPanel::Console);
        for _ in 0..3 {
            h.run(vec![]);
        }
        let edge = h.viewport().center_bottom();
        let heights = |h: &mut Harness| {
            [
                BottomPanel::Profiler,
                BottomPanel::Assets,
                BottomPanel::Console,
            ]
            .map(|panel| {
                h.app.show_bottom_panel(panel);
                for i in 0..10 {
                    h.app.profiler.record_frame(0.001 * f64::from(i));
                    h.run(vec![]);
                }
                h.viewport().height()
            })
        };
        let initial = h.viewport().height();
        assert_eq!(heights(&mut h), [initial; 3]);

        // Drag the edge up by 150 points.
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let edge = edge + egui::vec2(0.0, 8.0); // the margin of the viewport's panel
        let target = edge - egui::vec2(0.0, 150.0);
        h.run(vec![egui::Event::PointerMoved(edge)]);
        h.run(vec![button(edge, true)]);
        h.run(vec![egui::Event::PointerMoved(target)]);
        h.run(vec![button(target, false)]);
        let dragged = h.viewport().height();
        assert!((initial - dragged - 150.0).abs() < 5.0, "{dragged}");
        assert_eq!(heights(&mut h), [dragged; 3]);
    }

    #[test]
    fn the_reason_of_an_error_is_in_view() {
        let mut h = Harness::new();
        let folder = format!("/nonexistent/{}", "folder/".repeat(20));
        assert!(!h.app.open_scene(&format!("{folder}a.toml")));
        assert!(!h.app.save_scene(&format!("{folder}a.toml")));
        for _ in 0..3 {
            h.run(vec![]);
        }
        let messages: Vec<_> = h
            .texts
            .iter()
            .filter(|(text, _)| text.starts_with("Cannot open") || text.starts_with("Save failed"))
            .collect();
        assert_eq!(messages.len(), 2);
        for (message, _) in messages {
            let reason = message.lines().last().unwrap();
            assert!(reason.starts_with("No such file"), "{message}");
        }
    }

    #[test]
    fn long_lines_of_an_error_are_cut() {
        let message = format!(
            "{}\nshort\n{}",
            "ä".repeat(1000),
            "b".repeat(MAX_LINE_LENGTH)
        );
        let short = shorten_lines(&message);
        let lines: Vec<_> = short.lines().collect();
        assert_eq!(lines[0], format!("{}…", "ä".repeat(MAX_LINE_LENGTH)));
        assert_eq!(lines[1], "short");
        assert_eq!(lines[2].len(), MAX_LINE_LENGTH);

        // The whole scene is on the line that the error quotes.
        let file = std::env::temp_dir().join(format!("salai-{}-line.toml", std::process::id()));
        let entities = "{ name = \"A\" }, ".repeat(5000);
        std::fs::write(&file, format!("name = \"S\"\nentities = [{entities} oops]")).unwrap();
        let mut h = Harness::new();
        assert!(!h.app.open_scene(file.to_str().unwrap()));
        h.run(vec![]);
        h.run(vec![]);
        let (longest, _) = h.texts.iter().max_by_key(|(text, _)| text.len()).unwrap();
        assert!(longest.starts_with("Cannot open"));
        assert!(longest.len() < 2000, "{} bytes", longest.len());
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn the_unsaved_changes_dialog_does_what_its_buttons_say() {
        let dir = std::env::temp_dir().join(format!("salai-{}-dialog", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.toml");
        for (button, path, saves, closes) in [
            ("Save", file.clone(), true, true),
            ("Save", dir.join("missing/a.toml"), false, false),
            ("Discard", file.clone(), false, true),
            ("Cancel", file.clone(), false, false),
        ] {
            let _ = std::fs::remove_file(&file);
            let mut h = Harness::new();
            h.add_entity("A", hisab::Vec3::ONE);
            h.app.editor.state.scene_path = Some(path.to_str().unwrap().to_string());
            let ctx = h.ctx.clone();
            h.app.run_command(&ctx, AppCommand::Quit);
            assert!(!h.app.closing);
            h.run(vec![]);
            h.run(vec![]);
            h.click_on(button);
            assert_eq!(h.app.pending, None, "{button}");
            assert_eq!(path.exists(), saves, "{button}");
            assert_eq!(h.app.has_unsaved_changes(), !saves, "{button}");
            assert_eq!(h.app.closing, closes, "{button}");
            let close = &egui::ViewportCommand::Close;
            assert_eq!(h.commands.contains(close), closes, "{button}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn save_and_redo_shortcuts() {
        let file = std::env::temp_dir().join(format!("salai-{}-keys.toml", std::process::id()));
        let mut h = Harness::new();
        h.add_entity("A", hisab::Vec3::ONE);
        h.app.editor.state.scene_path = Some(file.to_str().unwrap().to_string());
        h.press(egui::Modifiers::COMMAND, egui::Key::S);
        assert!(!h.app.has_unsaved_changes());
        std::fs::remove_file(&file).unwrap();

        let position = |h: &Harness| {
            let e = h.app.entities()[0];
            let position = h
                .app
                .editor
                .world
                .get_component::<kiran::scene::Position>(e);
            position.unwrap().0
        };
        h.press(egui::Modifiers::COMMAND, egui::Key::Z);
        assert_eq!(position(&h), hisab::Vec3::ZERO);
        let shift = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
        h.press(shift, egui::Key::Z);
        assert_eq!(position(&h), hisab::Vec3::ONE);

        // "Save as" opens a native dialog, so only look at the command.
        let ctx = egui::Context::default();
        let mut commands = Vec::new();
        let input = egui::RawInput {
            events: vec![
                egui::Event::ModifiersChanged(shift),
                egui::Event::Key {
                    key: egui::Key::S,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: shift,
                },
            ],
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| commands.extend(shortcuts(ui.ctx())));
        output.textures_delta.clear();
        assert_eq!(commands, [AppCommand::SaveSceneAs]);
    }

    #[test]
    fn console_keeps_its_height_when_empty() {
        let mut h = Harness::new();
        h.app.show_bottom_panel(BottomPanel::Console);
        for _ in 0..10 {
            h.run(vec![]);
        }
        let viewport = h.ctx.read_response(viewport_panel::viewport_id()).unwrap();
        assert!(viewport.rect.height() < 720.0 - 200.0);

        // Only what is in view is laid out, and that is the newest message.
        for i in 0..500 {
            h.app.console.info("test", format!("message {i}"));
        }
        h.app.console.error("test", "several\nlines");
        for _ in 0..5 {
            h.run(vec![]);
        }
        assert!(h.shows("several\nlines"));
        assert!(!h.shows("message 0"));
        let shown = h.texts.iter().filter(|(t, _)| t.starts_with("message"));
        assert!(shown.count() < 30);
    }

    #[test]
    fn collapsing_an_entity_hides_its_children() {
        let mut h = Harness::new();
        let parent = h.add_entity("Parent", hisab::Vec3::ZERO);
        let child = h.app.editor.world.spawn();
        let world = &mut h.app.editor.world;
        world
            .insert_component(child, kiran::scene::Name("Child".into()))
            .unwrap();
        kiran::scene::set_parent(world, child, parent).unwrap();
        h.run(vec![]);
        assert!(h.shows("Child"));

        let label = h.texts.iter().find(|(t, _)| t == "Parent").unwrap().1;
        h.click(label.left_center() - egui::vec2(20.0, 0.0));
        h.run(vec![]);
        assert!(!h.shows("Child"));
        assert_eq!(h.app.editor.state.selected(), None);

        // Saving gives the scene a path, but it is still the same scene.
        let path = std::env::temp_dir().join(format!("salai-{}-tree.toml", std::process::id()));
        assert!(h.app.save_scene(path.to_str().unwrap()));
        h.run(vec![]);
        assert!(!h.shows("Child"));
        std::fs::remove_file(path).unwrap();

        // After a restart, the entity with the same id is a different one.
        let mut storage = Storage::default();
        h.ctx
            .memory(|memory| eframe::set_value(&mut storage, "egui", memory));
        let restarted: egui::Memory = eframe::get_value(&storage, "egui").unwrap();
        let mut h = Harness::new();
        h.ctx.memory_mut(|memory| *memory = restarted);
        let other = h.add_entity("Other", hisab::Vec3::ZERO);
        assert_eq!(other, parent);
        let child = h.add_entity("Its child", hisab::Vec3::ZERO);
        kiran::scene::set_parent(&mut h.app.editor.world, child, other).unwrap();
        h.run(vec![]);
        h.run(vec![]);
        assert!(h.shows("Its child"));
    }

    #[test]
    fn profiler_shows_what_frames_cost() {
        let mut app = SalaiApp::new(None);
        app.record_frame_cost(None); // the first frame has no predecessor
        assert!(app.profiler.frame_times().is_empty());
        app.record_frame_cost(Some(0.25));
        app.dialog_shown = true;
        app.record_frame_cost(Some(15.0));
        app.record_frame_cost(Some(0.125));
        assert_eq!(app.profiler.frame_times().len(), 2);
        assert_eq!(app.profiler.max_frame_time(), 0.25);
    }

    #[test]
    fn closing_a_hidden_window_asks_about_unsaved_changes() {
        let mut h = Harness::new();
        let close = || {
            let mut input = egui::RawInput::default();
            let viewport = input.viewports.entry(egui::ViewportId::ROOT).or_default();
            viewport.minimized = Some(true);
            viewport.events.push(egui::ViewportEvent::Close);
            input
        };
        // eframe only runs `logic` for a window that is minimized or covered.
        let commands_after_close = |h: &mut Harness| {
            let output = h.ctx.run_logic(&close(), |ctx| {
                eframe::App::logic(&mut h.app, ctx, &mut h.frame);
            });
            output
                .viewport_commands
                .into_values()
                .flatten()
                .collect::<Vec<_>>()
        };
        assert_eq!(
            commands_after_close(&mut h),
            [],
            "nothing to save, so close"
        );

        h.add_entity("A", hisab::Vec3::ZERO);
        let commands = commands_after_close(&mut h);
        assert!(commands.contains(&egui::ViewportCommand::CancelClose));
        assert!(commands.contains(&egui::ViewportCommand::Minimized(false)));
        assert_eq!(h.app.pending, Some(AppCommand::Quit));
        h.run(vec![]);
        h.run(vec![]);
        assert!(h.shows("Unsaved changes"));
    }

    #[test]
    fn long_component_values_do_not_widen_the_inspector() {
        let mut h = Harness::new();
        let e = h.add_entity("A", hisab::Vec3::ZERO);
        let tags = (0..100).map(|i| format!("tag{i}")).collect();
        let world = &mut h.app.editor.world;
        world.insert_component(e, kiran::scene::Tags(tags)).unwrap();
        scene_edit::add_component(world, e, "Material", &mut h.app.history).unwrap();
        h.app.editor.state.select(e);
        let viewport_width = |h: &Harness| {
            let response = h.ctx.read_response(viewport_panel::viewport_id());
            response.unwrap().rect.width()
        };
        for _ in 0..3 {
            h.run(vec![]);
        }
        let before = viewport_width(&h);
        for _ in 0..20 {
            h.run(vec![]);
        }
        assert_eq!(viewport_width(&h), before);
        assert!(before > 600.0, "{before}");
    }

    #[test]
    fn added_entities_get_unique_names() {
        let mut h = Harness::new();
        let ctx = h.ctx.clone();
        for _ in 0..3 {
            h.app.run_command(&ctx, AppCommand::AddEntity);
        }
        let first = h.app.entities()[0];
        h.app.editor.state.select(first);
        h.app.run_command(&ctx, AppCommand::DeleteSelection);
        h.app.run_command(&ctx, AppCommand::AddEntity);

        let world = &h.app.editor.world;
        let names: std::collections::HashSet<_> = h
            .app
            .entities()
            .iter()
            .map(|&e| &world.get_component::<kiran::scene::Name>(e).unwrap().0)
            .collect();
        assert_eq!(names.len(), 3, "{names:?}");
    }

    #[test]
    fn clicking_empty_space_clears_the_selection() {
        let mut h = Harness::new();
        let e = h.add_entity("A", hisab::Vec3::new(3.0, 0.0, 0.0));
        h.app.editor.state.select(e);
        h.click(VIEWPORT);
        assert_eq!(h.app.editor.state.selected(), None);
    }

    #[test]
    fn a_full_asset_list_does_not_grow_its_panel() {
        let mut h = Harness::new();
        h.app.show_bottom_panel(BottomPanel::Assets);
        for i in 0..200 {
            h.app.asset_browser.entries.push(asset_browser::AssetEntry {
                name: format!("{i}.png"),
                path: format!("/assets/{i}.png").into(),
                kind: asset_browser::AssetKind::Texture,
                size: 1,
            });
        }
        h.app.asset_browser.selected = Some(0);
        let viewport_height = |h: &Harness| {
            let response = h.ctx.read_response(viewport_panel::viewport_id());
            response.unwrap().rect.height()
        };
        for _ in 0..5 {
            h.run(vec![]);
        }
        let before = viewport_height(&h);
        for _ in 0..20 {
            h.run(vec![]);
        }
        assert_eq!(viewport_height(&h), before);
    }

    #[test]
    fn unsaved_changes_hold_back_opening_and_quitting() {
        let mut h = Harness::new();
        assert!(!h.app.has_unsaved_changes());
        h.add_entity("A", hisab::Vec3::ZERO);
        assert!(h.app.has_unsaved_changes());

        let ctx = h.ctx.clone();
        for command in [AppCommand::OpenScene, AppCommand::Quit] {
            h.app.run_command(&ctx, command);
            assert_eq!(h.app.pending, Some(command));
            assert!(!h.app.closing);
            // The dialog is up: no shortcut may act on the scene behind it.
            h.press(egui::Modifiers::COMMAND, egui::Key::Z);
            assert_eq!(h.app.editor.entity_count(), 1);
            h.press(egui::Modifiers::NONE, egui::Key::Escape);
            assert_eq!(h.app.pending, None);
        }

        while h.app.history.can_undo() {
            h.app.run_command(&ctx, AppCommand::Undo);
        }
        assert!(!h.app.has_unsaved_changes(), "back at the saved state");
    }

    #[test]
    fn save_and_open_track_unsaved_changes() {
        let dir = std::env::temp_dir().join(format!("salai-{}-ui", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("level.toml");
        let path = path.to_str().unwrap();

        let mut h = Harness::new();
        h.add_entity("A", hisab::Vec3::ONE);
        assert!(h.app.save_scene(path));
        assert!(!h.app.has_unsaved_changes());
        let saved = kiran::scene::load_scene(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(saved.name, "level", "named after the file, not its path");

        h.add_entity("B", hisab::Vec3::ZERO);
        assert!(h.app.open_scene(path));
        assert_eq!(h.app.editor.entity_count(), 1);
        assert!(h.app.history.is_empty());
        assert!(!h.app.has_unsaved_changes());

        assert!(!h.app.open_scene("/nonexistent.toml"));
        assert_eq!(h.app.editor.entity_count(), 1);
        assert!(h.app.show_console, "the error has to be visible");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bottom_panels_replace_each_other() {
        let mut app = SalaiApp::new(None);
        app.show_bottom_panel(BottomPanel::Console);
        app.show_bottom_panel(BottomPanel::Assets);
        assert!(app.show_assets && !app.show_console && !app.show_profiler);
        assert_eq!(app.bottom_panel(), BottomPanel::Assets);
    }
}
