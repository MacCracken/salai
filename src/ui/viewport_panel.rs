//! Viewport panel — scene view with orbit camera, grid, entity markers and gizmo.
//!
//! Projects the scene with the viewport camera and draws it with egui's painter.
//! Handles mouse interaction for camera orbit, zoom, and entity selection.

use crate::editor::EditorState;
use crate::viewport::{GizmoMode, ViewportState};
use crate::viewport_renderer as renderer;

/// How close to an entity a click has to be, in world units.
const PICK_RADIUS: f32 = 0.5;
/// Size of the entity markers, in points.
const MARKER_RADIUS: f32 = 4.0;
const SELECTED_MARKER_RADIUS: f32 = 6.0;
/// Grid cells drawn to each side of the origin.
const GRID_CELLS: i32 = 10;

/// Id of the widget that receives the viewport's mouse input.
pub(super) fn viewport_id() -> egui::Id {
    egui::Id::unique("scene_viewport")
}

/// Render viewport with camera controls, scene display, and entity picking.
pub fn viewport_panel_with_picking(
    ui: &mut egui::Ui,
    viewport: &mut ViewportState,
    world: &kiran::World,
    state: &mut EditorState,
) {
    let rect = ui.available_rect_before_wrap();
    let response = ui.interact(rect, viewport_id(), egui::Sense::click_and_drag());
    if rect.width() < 1.0 || rect.height() < 1.0 {
        return;
    }

    // Drawing and picking both rely on the camera matching the panel's shape.
    viewport.camera.aspect = rect.width() / rect.height();
    handle_mouse_input(ui, &response, viewport);
    let view_proj = viewport.camera.view_projection();

    // Children are not in the editor's list of root entities, so ask the world.
    let entities: Vec<kiran::Entity> = world
        .query::<kiran::scene::Position>()
        .into_iter()
        .map(|(entity, _)| entity)
        .collect();

    // Handle entity picking on click
    if response.clicked()
        && let Some(pointer_pos) = response.interact_pointer_pos()
    {
        let query = crate::picking::PickQuery {
            camera_pos: viewport.camera.position,
            view_proj,
            pixel_x: pointer_pos.x - rect.left(),
            pixel_y: pointer_pos.y - rect.top(),
            viewport_width: rect.width(),
            viewport_height: rect.height(),
            pick_radius: PICK_RADIUS,
        };
        let modifiers = ui.input(|i| i.modifiers);
        // Markers first: they are what the user sees and aims at, while the sphere
        // of a closer entity may well cover the marker of another one.
        let hit = marker_at(world, &entities, view_proj, rect, pointer_pos).or_else(|| {
            crate::picking::pick_entity(world, &entities, &query).map(|hit| hit.entity)
        });
        if let Some(entity) = hit {
            if modifiers.shift {
                state.select_add(entity);
            } else if modifiers.command {
                state.select_toggle(entity);
            } else {
                state.select(entity);
            }
            tracing::info!(entity = %entity, "entity picked in viewport");
        } else if !modifiers.shift && !modifiers.command {
            state.deselect();
        }
    }

    // Draw viewport background
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, egui::Color32::from_rgb(30, 30, 35));

    if viewport.show_grid {
        let grid = renderer::build_grid_lines(viewport.grid_size, GRID_CELLS);
        draw_lines(&painter, rect, view_proj, &grid, 1.0);
    }
    draw_entities(&painter, rect, viewport, view_proj, world, &entities, state);

    // Draw gizmo indicator
    draw_gizmo_indicator(&painter, rect, viewport.gizmo_mode);

    // Draw viewport info overlay
    draw_info_overlay(&painter, rect, viewport);
}

/// The entity whose marker is closest to `pointer`, if there is one within reach.
///
/// Of markers in the same place, the one in front counts.
fn marker_at(
    world: &kiran::World,
    entities: &[kiran::Entity],
    view_proj: hisab::Mat4,
    rect: egui::Rect,
    pointer: egui::Pos2,
) -> Option<kiran::Entity> {
    entities
        .iter()
        .filter_map(|&entity| {
            let position = world.get_component::<kiran::scene::Position>(entity)?.0;
            let (x, y, depth) =
                renderer::world_to_screen(position, view_proj, rect.width(), rect.height())?;
            let marker = rect.min + egui::vec2(x, y);
            let distance = marker.distance(pointer);
            (distance <= SELECTED_MARKER_RADIUS).then_some((entity, distance, depth))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.2.total_cmp(&b.2)))
        .map(|(entity, ..)| entity)
}

/// Handle mouse drag for orbit, scroll for zoom.
fn handle_mouse_input(ui: &mut egui::Ui, response: &egui::Response, viewport: &mut ViewportState) {
    // Left-drag: orbit camera
    if response.dragged_by(egui::PointerButton::Primary) {
        let delta = response.drag_delta();
        viewport.rotate(delta.x, delta.y);
    }

    // Scroll or pinch: zoom, unless the pointer is over another panel
    if response.hovered() {
        let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
        let mut delta = scroll * 0.1;
        // Ctrl+scroll arrives as a pinch: a factor by which the scene grows.
        if pinch > 0.0 {
            delta += viewport.orbit.distance * (1.0 - 1.0 / pinch);
        }
        if delta != 0.0 {
            viewport.zoom(delta);
        }
    }

    // Right-click: context menu (future)
    // Middle-drag: pan (future V0.4)
}

/// Draw world-space lines.
fn draw_lines(
    painter: &egui::Painter,
    rect: egui::Rect,
    view_proj: hisab::Mat4,
    lines: &[(hisab::Vec3, hisab::Vec3, [f32; 4])],
    width: f32,
) {
    for &(start, end, color) in lines {
        if let Some(points) =
            renderer::project_line(start, end, view_proj, rect.width(), rect.height())
        {
            painter.line_segment(
                points.map(|(x, y)| rect.min + egui::vec2(x, y)),
                egui::Stroke::new(width, to_color32(color)),
            );
        }
    }
}

/// Draw a marker for every entity, and the gizmo at the primary selection.
fn draw_entities(
    painter: &egui::Painter,
    rect: egui::Rect,
    viewport: &ViewportState,
    view_proj: hisab::Mat4,
    world: &kiran::World,
    entities: &[kiran::Entity],
    state: &EditorState,
) {
    let visuals = renderer::collect_entity_visuals(world, entities, &state.selected_all());
    for visual in &visuals {
        if let Some((x, y, _)) =
            renderer::world_to_screen(visual.position, view_proj, rect.width(), rect.height())
        {
            let radius = if visual.selected {
                SELECTED_MARKER_RADIUS
            } else {
                MARKER_RADIUS
            };
            painter.circle_filled(
                rect.min + egui::vec2(x, y),
                radius,
                to_color32(visual.color),
            );
        }
    }

    let primary = state.selected().map(|e| e.id());
    if let Some(visual) = visuals.iter().find(|v| Some(v.entity_id) == primary) {
        // Scaled with the distance, to keep its size on screen.
        let scale = viewport.camera.position.distance(visual.position) * 0.15;
        let gizmo = renderer::build_gizmo_lines(visual.position, viewport.gizmo_mode, scale);
        draw_lines(painter, rect, view_proj, &gizmo, 2.0);
    }
}

fn to_color32([r, g, b, a]: [f32; 4]) -> egui::Color32 {
    egui::Rgba::from_rgba_unmultiplied(r, g, b, a).into()
}

/// Draw the active gizmo mode indicator in the corner.
fn draw_gizmo_indicator(painter: &egui::Painter, rect: egui::Rect, mode: GizmoMode) {
    let (label, color) = match mode {
        GizmoMode::Translate => ("Move", egui::Color32::from_rgb(80, 180, 80)),
        GizmoMode::Rotate => ("Rotate", egui::Color32::from_rgb(80, 120, 220)),
        GizmoMode::Scale => ("Scale", egui::Color32::from_rgb(220, 160, 60)),
    };

    let pos = egui::pos2(rect.left() + 10.0, rect.top() + 10.0);
    painter.text(
        pos,
        egui::Align2::LEFT_TOP,
        label,
        egui::FontId::proportional(12.0),
        color,
    );
}

/// Draw camera info overlay in the bottom-right.
fn draw_info_overlay(painter: &egui::Painter, rect: egui::Rect, viewport: &ViewportState) {
    let text = format!(
        "dist: {:.1}  yaw: {:.0}  pitch: {:.0}",
        viewport.orbit.distance,
        viewport.orbit.yaw.to_degrees(),
        viewport.orbit.pitch.to_degrees(),
    );

    let pos = egui::pos2(rect.right() - 10.0, rect.bottom() - 10.0);
    painter.text(
        pos,
        egui::Align2::RIGHT_BOTTOM,
        text,
        egui::FontId::proportional(11.0),
        egui::Color32::from_rgb(150, 150, 150),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a point in front of the camera appears on a 100x100 screen.
    fn project(viewport: &ViewportState) -> (f32, f32) {
        let near_side = viewport.camera.position.normalize();
        let view_proj = viewport.camera.view_projection();
        let (x, y, _) = renderer::world_to_screen(near_side, view_proj, 100.0, 100.0).unwrap();
        (x, y)
    }

    #[test]
    fn the_scene_follows_the_pointer_when_dragged() {
        for (dx, dy) in [(20.0, 0.0), (0.0, 20.0)] {
            let mut vp = ViewportState::default();
            let point = vp.camera.position.normalize();
            let (x0, y0) = project(&vp);
            vp.rotate(dx, dy);
            let view_proj = vp.camera.view_projection();
            let (x, y, _) = renderer::world_to_screen(point, view_proj, 100.0, 100.0).unwrap();
            if dx > 0.0 {
                assert!(x > x0 + 0.1, "dragged right, moved from {x0} to {x}");
            } else {
                assert!(y > y0 + 0.1, "dragged down, moved from {y0} to {y}");
            }
        }
    }

    #[test]
    fn zoom_clamps() {
        let mut vp = ViewportState::default();
        vp.zoom(10000.0);
        assert_eq!(vp.orbit.distance, vp.orbit.min_distance);
        vp.zoom(-10000.0);
        assert_eq!(vp.orbit.distance, vp.orbit.max_distance);
    }
}
