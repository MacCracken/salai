//! Hierarchy panel — collapsible entity tree view.

use std::borrow::Cow;

use egui::collapsing_header::{CollapsingState, paint_default_icon};
use egui::{Context, Id};
use kiran::scene::{Name, Parent};
use kiran::{Entity, World};

use crate::editor::{EditorApp, EditorState};
use crate::scene_edit::live_children;

/// Render the hierarchy panel showing the entity tree.
///
/// Only the rows in view are laid out, so large scenes stay responsive.
pub fn hierarchy_panel(ui: &mut egui::Ui, editor: &mut EditorApp) {
    let world = &editor.world;
    let state = &mut editor.state;
    ui.heading("Hierarchy");
    ui.separator();

    let tree_id = ui.scope_id().with(("tree", &editor.loaded_from));
    let rows = visible_rows(world, &editor.tracked_entities, |e| {
        is_open(ui.ctx(), tree_id.with(e.id()))
    });
    if rows.is_empty() {
        ui.label("No entities in scene");
        return;
    }

    let row_height = ui.spacing().interact_size.y;
    // Scrolls sideways too, or long names and deep nesting would widen the panel.
    egui::ScrollArea::both()
        .id_salt(tree_id)
        .auto_shrink(false)
        .show_rows(ui, row_height, rows.len(), |ui, range| {
            for row in &rows[range] {
                ui.horizontal(|ui| {
                    let indent = ui.spacing().indent;
                    ui.add_space(row.depth as f32 * indent);
                    if row.expandable {
                        toggle_button(ui, tree_id.with(row.entity.id()));
                    } else {
                        ui.allocate_space(egui::vec2(indent, 0.0));
                    }
                    let selected = state.is_selected(row.entity);
                    let name = display_name(world, row.entity);
                    if ui.selectable_label(selected, &*name).clicked() {
                        click(ui.input(|i| i.modifiers), row.entity, state);
                    }
                });
            }
        });
}

/// Whether the children of an entity are shown.
///
/// Remembered until the editor is closed, not longer: entity ids start over then,
/// so the state would end up at a different entity.
fn is_open(ctx: &Context, id: Id) -> bool {
    ctx.data(|data| data.get_temp(id)).unwrap_or(true)
}

/// The arrow that shows or hides the children of an entity.
fn toggle_button(ui: &mut egui::Ui, id: Id) {
    let mut state = CollapsingState::load_with_default_open(ui.ctx(), id, is_open(ui.ctx(), id));
    state.show_toggle_button(ui, paint_default_icon);
    ui.data_mut(|data| data.insert_temp(id, state.is_open()));
}

fn display_name(world: &World, entity: Entity) -> Cow<'_, str> {
    match world.get_component::<Name>(entity) {
        Some(name) => Cow::Borrowed(&name.0),
        None => Cow::Owned(format!("Entity {entity}")),
    }
}

/// Select a clicked entity, or change the selection if a modifier key is held.
fn click(modifiers: egui::Modifiers, entity: Entity, state: &mut EditorState) {
    if modifiers.shift {
        state.select_add(entity);
    } else if modifiers.command {
        state.select_toggle(entity);
    } else {
        state.select(entity);
    }
    tracing::debug!(entity = %entity, count = state.selection_count(), "entity selected");
}

/// A line of the tree view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Row {
    entity: Entity,
    depth: usize,
    expandable: bool,
}

/// The rows of the tree, top to bottom, without the children of closed entities.
fn visible_rows(world: &World, roots: &[Entity], is_open: impl Fn(Entity) -> bool) -> Vec<Row> {
    let mut rows = Vec::with_capacity(roots.len());
    // Entities still to visit, next one last.
    let mut pending: Vec<(Entity, usize)> = roots
        .iter()
        .rev()
        .filter(|&&e| world.is_alive(e) && !world.has_component::<Parent>(e))
        .map(|&e| (e, 0))
        .collect();
    while let Some((entity, depth)) = pending.pop() {
        let first_child = pending.len();
        pending.extend(live_children(world, entity).map(|child| (child, depth + 1)));
        let expandable = pending.len() > first_child;
        if expandable && !is_open(entity) {
            pending.truncate(first_child);
        }
        pending[first_child..].reverse();
        rows.push(Row {
            entity,
            depth,
            expandable,
        });
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use kiran::scene::set_parent;

    #[test]
    fn rows_follow_the_tree_depth_first() {
        let mut world = World::new();
        let [a, a1, a11, a2, b, dead] = std::array::from_fn(|_| world.spawn());
        set_parent(&mut world, a1, a).unwrap();
        set_parent(&mut world, a11, a1).unwrap();
        set_parent(&mut world, a2, a).unwrap();
        world.despawn(dead).unwrap();
        let roots = [a, dead, a1, b]; // children are listed under their parent only

        let list = |closed: Option<Entity>| -> Vec<_> {
            visible_rows(&world, &roots, |e| Some(e) != closed)
                .iter()
                .map(|row| (row.entity, row.depth, row.expandable))
                .collect()
        };
        assert_eq!(
            list(None),
            [
                (a, 0, true),
                (a1, 1, true),
                (a11, 2, false),
                (a2, 1, false),
                (b, 0, false)
            ]
        );
        assert_eq!(
            list(Some(a1)),
            [(a, 0, true), (a1, 1, true), (a2, 1, false), (b, 0, false)]
        );
        assert_eq!(list(Some(a)), [(a, 0, true), (b, 0, false)]);
        assert!(visible_rows(&world, &[], |_| true).is_empty());
    }

    #[test]
    fn modifier_keys_change_the_selection() {
        let mut world = World::new();
        let [a, b] = std::array::from_fn(|_| world.spawn());
        let mut state = EditorState::default();
        click(egui::Modifiers::NONE, a, &mut state);
        click(egui::Modifiers::SHIFT, b, &mut state);
        assert_eq!(state.selected_all(), [a, b]);
        click(egui::Modifiers::COMMAND, a, &mut state);
        assert_eq!(state.selected_all(), [b]);
        click(egui::Modifiers::NONE, a, &mut state);
        assert_eq!(state.selected_all(), [a]);
    }

    #[test]
    fn unnamed_entities_show_their_id() {
        let mut world = World::new();
        let e = world.spawn();
        assert_eq!(display_name(&world, e), format!("Entity {e}"));
        world.insert_component(e, Name("Lamp".into())).unwrap();
        assert_eq!(display_name(&world, e), "Lamp");
    }
}
