//! Inspector panel — view and edit components on the selected entity.

use crate::editor::EditorState;
use crate::inspector::inspect_entity;
use crate::scene_edit;

/// Render the inspector panel for the currently selected entity.
pub fn inspector_panel(
    ui: &mut egui::Ui,
    world: &mut kiran::World,
    state: &EditorState,
    history: &mut muharrir::History,
) {
    ui.heading("Inspector");
    ui.separator();

    let Some(entity) = state.selected() else {
        ui.label("No entity selected");
        return;
    };

    if !world.is_alive(entity) {
        ui.colored_label(egui::Color32::RED, "Entity no longer alive");
        return;
    }

    ui.label(format!("Entity: {entity}"));

    // Add component dropdown
    ui.horizontal(|ui| {
        ui.menu_button("+ Component", |ui| {
            for &comp_type in scene_edit::COMPONENT_TYPES {
                let missing = !scene_edit::has_component(world, entity, comp_type);
                if ui
                    .add_enabled(missing, egui::Button::new(comp_type))
                    .clicked()
                {
                    if let Err(e) = scene_edit::add_component(world, entity, comp_type, history) {
                        tracing::error!(error = %e, component = comp_type, "failed to add component");
                    }
                    ui.close();
                }
            }
        });

        if state.selection_count() > 1 {
            ui.label(format!("({} selected)", state.selection_count()));
        }
    });
    ui.separator();

    let components = inspect_entity(world, entity);

    if components.is_empty() {
        ui.label("No components");
        return;
    }

    egui::ScrollArea::vertical().show(ui, |ui| {
        for comp in &components {
            egui::CollapsingHeader::new(comp.name)
                .default_open(true)
                .show(ui, |ui| {
                    ui.label(&comp.details);
                    // An entity without a position cannot be expressed in a scene
                    // file: it would be at the origin after loading.
                    if comp.name != "Position"
                        && scene_edit::COMPONENT_TYPES.contains(&comp.name)
                        && ui.small_button("Remove").clicked()
                    {
                        scene_edit::remove_component(world, entity, comp.name, history);
                    }
                });
        }
    });
}

/// Render an expression-evaluable numeric field.
///
/// Enter applies the expression. Returns whether that changed the value.
// Not used yet: the inspector cannot edit values so far, see docs/development/roadmap.md.
#[allow(dead_code)]
pub fn expr_field(ui: &mut egui::Ui, label: &str, value: &mut f64, buf: &mut String) -> bool {
    ui.horizontal(|ui| {
        ui.label(label);
        let response = ui.text_edit_singleline(buf);
        response.lost_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Enter))
            && apply_expression(label, value, buf)
    })
    .inner
}

/// Evaluate `buf` into `value`, and show the result in `buf` without rounding it,
/// so that applying it again changes nothing.
fn apply_expression(label: &str, value: &mut f64, buf: &mut String) -> bool {
    let Ok(result) = muharrir::eval_f64(buf) else {
        return false;
    };
    *buf = result.to_string();
    let changed = *value != result;
    *value = result;
    tracing::debug!(label, value = result, "expression evaluated");
    changed
}

#[cfg(test)]
mod tests {
    use crate::editor::EditorState;
    use crate::inspector::inspect_entity;

    #[test]
    fn inspector_no_selection() {
        let state = EditorState::default();
        assert!(state.selected().is_none());
    }

    #[test]
    fn inspector_dead_entity() {
        let mut world = kiran::World::new();
        let e = world.spawn();
        world
            .insert_component(e, kiran::scene::Name("Test".into()))
            .unwrap();
        world.despawn(e).unwrap();
        assert!(!world.is_alive(e));
        assert!(inspect_entity(&world, e).is_empty());
    }

    #[test]
    fn inspector_with_components() {
        let mut world = kiran::World::new();
        let e = world.spawn();
        world
            .insert_component(e, kiran::scene::Name("Player".into()))
            .unwrap();
        world
            .insert_component(e, kiran::scene::Position(hisab::Vec3::new(1.0, 2.0, 3.0)))
            .unwrap();
        let info = inspect_entity(&world, e);
        assert_eq!(info.len(), 2);
    }

    #[test]
    fn applying_an_expression_twice_changes_nothing() {
        for (expression, expected) in [
            ("2 * pi", std::f64::consts::TAU),
            ("1 / 3", 1.0 / 3.0),
            ("0.00001", 0.00001),
        ] {
            let mut value = 0.0;
            let mut buf = expression.to_string();
            assert!(super::apply_expression("x", &mut value, &mut buf));
            assert!((value - expected).abs() < 1e-12, "{value}");

            let first = value;
            assert!(!super::apply_expression("x", &mut value, &mut buf));
            assert_eq!(value, first);
        }

        let mut value = 5.0;
        let mut buf = String::from("2 *");
        assert!(!super::apply_expression("x", &mut value, &mut buf));
        assert_eq!((value, buf.as_str()), (5.0, "2 *"));
    }
}
