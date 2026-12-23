//! Editor toolbar — play/pause/step controls and gizmo mode selector.

use super::AppCommand;
use crate::editor::{EditorApp, PlayState};
use crate::viewport::{GizmoMode, ViewportState};

/// Gizmo modes and their button labels.
const GIZMO_MODES: [(GizmoMode, &str); 3] = [
    (GizmoMode::Translate, "Move"),
    (GizmoMode::Rotate, "Rotate"),
    (GizmoMode::Scale, "Scale"),
];

/// Label of the button that starts or pauses the simulation.
fn play_label(state: PlayState) -> &'static str {
    match state {
        PlayState::Editing => "Play",
        PlayState::Playing => "Pause",
        PlayState::Paused => "Resume",
    }
}

/// Render the editor toolbar. Chosen commands are pushed onto `commands`.
pub(super) fn toolbar(
    ui: &mut egui::Ui,
    editor: &mut EditorApp,
    viewport: &mut ViewportState,
    commands: &mut Vec<AppCommand>,
) {
    ui.horizontal(|ui| {
        // Play/Pause/Stop controls
        ui.group(|ui| {
            ui.horizontal(|ui| {
                if ui.button(play_label(editor.state.play_state)).clicked() {
                    editor.state.toggle_play();
                    tracing::info!(state = ?editor.state.play_state, "play state toggled");
                }

                let can_stop = editor.state.play_state != PlayState::Editing;
                if ui
                    .add_enabled(can_stop, egui::Button::new("Stop"))
                    .clicked()
                {
                    editor.state.stop();
                    tracing::info!("stopped playback");
                }

                let can_step = editor.state.play_state == PlayState::Paused;
                if ui
                    .add_enabled(can_step, egui::Button::new("Step"))
                    .clicked()
                {
                    editor.step_frame();
                    tracing::debug!("stepped one frame");
                }
            });
        });

        ui.separator();

        // Add entity button
        ui.group(|ui| {
            if ui.button("+ Entity").clicked() {
                commands.push(AppCommand::AddEntity);
            }
        });

        ui.separator();

        // Gizmo mode selector
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.label("Gizmo:");
                for (mode, label) in GIZMO_MODES {
                    if ui
                        .selectable_label(viewport.gizmo_mode == mode, label)
                        .clicked()
                    {
                        viewport.gizmo_mode = mode;
                        tracing::debug!(?mode, "gizmo mode changed");
                    }
                }
            });
        });

        ui.separator();

        // Status
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(format!("Entities: {}", editor.entity_count()));
            match editor.state.play_state {
                PlayState::Editing => ui.label("Editing"),
                PlayState::Playing => ui.label("Playing"),
                PlayState::Paused => ui.label("Paused"),
            };
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_button_names_what_it_does_next() {
        let mut state = crate::editor::EditorState::default();
        assert_eq!(play_label(state.play_state), "Play");
        state.toggle_play();
        assert_eq!(play_label(state.play_state), "Pause");
        state.toggle_play();
        assert_eq!(play_label(state.play_state), "Resume");
    }

    #[test]
    fn every_gizmo_mode_can_be_selected() {
        let mut viewport = ViewportState::default();
        for (mode, _) in GIZMO_MODES {
            assert_eq!(viewport.gizmo_mode, mode);
            viewport.cycle_gizmo();
        }
        assert_eq!(viewport.gizmo_mode, GIZMO_MODES[0].0);
    }
}
