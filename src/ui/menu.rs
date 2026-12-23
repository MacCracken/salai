//! Editor menu bar — File, Scene, Edit, View menus.

use super::{AppCommand, BottomPanel};
use crate::editor::EditorState;
use egui::containers::menu::MenuConfig;
use muharrir::History;

/// Render the menu bar. Chosen commands are pushed onto `commands`.
pub(super) fn menu_bar(
    ui: &mut egui::Ui,
    state: &mut EditorState,
    history: &History,
    show_grid: &mut bool,
    bottom: &mut BottomPanel,
    commands: &mut Vec<AppCommand>,
) {
    let mut item = |ui: &mut egui::Ui, enabled: bool, label: &str, command: AppCommand| {
        if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
            commands.push(command);
            ui.close();
        }
    };

    // Commands close their menu themselves; the View menu stays open so that
    // several panels can be toggled at once.
    let config = MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    egui::MenuBar::new().config(config).ui(ui, |ui| {
        // File menu
        ui.menu_button("File", |ui| {
            item(ui, true, "Open Scene...", AppCommand::OpenScene);
            item(ui, true, "Save Scene", AppCommand::SaveScene);
            item(ui, true, "Save Scene As...", AppCommand::SaveSceneAs);
            ui.separator();
            item(ui, true, "Quit", AppCommand::Quit);
        });

        // Scene menu
        ui.menu_button("Scene", |ui| {
            item(
                ui,
                state.selected().is_some(),
                "Create Prefab from Selection",
                AppCommand::CreatePrefab,
            );
        });

        // Edit menu
        ui.menu_button("Edit", |ui| {
            item(ui, history.can_undo(), "Undo", AppCommand::Undo);
            item(ui, history.can_redo(), "Redo", AppCommand::Redo);
            ui.separator();
            item(
                ui,
                state.selected().is_some(),
                "Delete",
                AppCommand::DeleteSelection,
            );
        });

        // View menu
        ui.menu_button("View", |ui| {
            ui.checkbox(&mut state.show_inspector, "Inspector");
            ui.checkbox(&mut state.show_hierarchy, "Hierarchy");
            ui.checkbox(&mut state.show_viewport, "Viewport");
            ui.checkbox(show_grid, "Grid");
            ui.separator();
            for (panel, label) in [
                (BottomPanel::Console, "Console"),
                (BottomPanel::Profiler, "Profiler"),
                (BottomPanel::Assets, "Assets"),
            ] {
                let mut shown = *bottom == panel;
                if ui.checkbox(&mut shown, label).changed() {
                    *bottom = if shown { panel } else { BottomPanel::None };
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use crate::editor::EditorState;
    use muharrir::History;

    #[test]
    fn menu_state_defaults() {
        let state = EditorState::default();
        assert!(state.show_inspector);
        assert!(state.show_hierarchy);
        assert!(state.show_viewport);
    }

    #[test]
    fn history_undo_redo_state() {
        let history = History::new();
        assert!(!history.can_undo());
        assert!(!history.can_redo());
    }
}
