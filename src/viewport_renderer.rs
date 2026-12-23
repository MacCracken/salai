//! Viewport geometry — world-space lines and markers, and their projection to screen.
//!
//! Builds the ground-plane grid, the transform gizmo and one marker per entity.
//! The viewport panel projects them with [`project_line`] and [`world_to_screen`]
//! and draws them with egui's painter.

use hisab::{Mat4, Vec3, Vec4};

/// Most grid cells drawn to each side of the origin.
pub const MAX_GRID_COUNT: i32 = 1000;

/// Entity render data — position + optional color for viewport display.
#[derive(Debug, Clone)]
pub struct EntityVisual {
    pub entity_id: u64,
    pub position: Vec3,
    pub color: [f32; 4],
    pub selected: bool,
}

/// Generate a grid for the ground plane, `count` cells to each side of the origin.
///
/// `count` is clamped to `0..=`[`MAX_GRID_COUNT`].
#[must_use]
pub fn build_grid_lines(grid_size: f32, count: i32) -> Vec<(Vec3, Vec3, [f32; 4])> {
    let count = count.clamp(0, MAX_GRID_COUNT);
    let mut lines = Vec::with_capacity((2 * count as usize + 1) * 2);
    let extent = count as f32 * grid_size;
    let grid_color = [0.3, 0.3, 0.3, 0.4];
    let x_axis_color = [0.8, 0.2, 0.2, 0.6];
    let z_axis_color = [0.2, 0.2, 0.8, 0.6];

    for i in -count..=count {
        let offset = i as f32 * grid_size;
        let color = if i == 0 { z_axis_color } else { grid_color };
        // Lines along Z axis
        lines.push((
            Vec3::new(offset, 0.0, -extent),
            Vec3::new(offset, 0.0, extent),
            color,
        ));

        let color = if i == 0 { x_axis_color } else { grid_color };
        // Lines along X axis
        lines.push((
            Vec3::new(-extent, 0.0, offset),
            Vec3::new(extent, 0.0, offset),
            color,
        ));
    }
    lines
}

/// Generate gizmo lines for the selected entity's transform gizmo.
#[must_use]
pub fn build_gizmo_lines(
    position: Vec3,
    mode: crate::viewport::GizmoMode,
    scale: f32,
) -> Vec<(Vec3, Vec3, [f32; 4])> {
    let mut lines = Vec::with_capacity(72);
    let red = [1.0, 0.2, 0.2, 1.0];
    let green = [0.2, 1.0, 0.2, 1.0];
    let blue = [0.2, 0.2, 1.0, 1.0];

    match mode {
        crate::viewport::GizmoMode::Translate => {
            // Arrows along each axis
            lines.push((position, position + Vec3::new(scale, 0.0, 0.0), red));
            lines.push((position, position + Vec3::new(0.0, scale, 0.0), green));
            lines.push((position, position + Vec3::new(0.0, 0.0, scale), blue));
            // Arrowheads (small perpendicular lines)
            let tip = scale * 0.15;
            let end_x = position + Vec3::new(scale, 0.0, 0.0);
            lines.push((end_x, end_x + Vec3::new(-tip, tip, 0.0), red));
            lines.push((end_x, end_x + Vec3::new(-tip, -tip, 0.0), red));
            let end_y = position + Vec3::new(0.0, scale, 0.0);
            lines.push((end_y, end_y + Vec3::new(tip, -tip, 0.0), green));
            lines.push((end_y, end_y + Vec3::new(-tip, -tip, 0.0), green));
            let end_z = position + Vec3::new(0.0, 0.0, scale);
            lines.push((end_z, end_z + Vec3::new(0.0, tip, -tip), blue));
            lines.push((end_z, end_z + Vec3::new(0.0, -tip, -tip), blue));
        }
        crate::viewport::GizmoMode::Rotate => {
            // Circles around each axis (approximated with line segments)
            let segments = 24;
            for i in 0..segments {
                let a0 = (i as f32 / segments as f32) * std::f32::consts::TAU;
                let a1 = ((i + 1) as f32 / segments as f32) * std::f32::consts::TAU;
                let r = scale * 0.8;
                // X rotation ring (YZ plane)
                lines.push((
                    position + Vec3::new(0.0, a0.cos() * r, a0.sin() * r),
                    position + Vec3::new(0.0, a1.cos() * r, a1.sin() * r),
                    red,
                ));
                // Y rotation ring (XZ plane)
                lines.push((
                    position + Vec3::new(a0.cos() * r, 0.0, a0.sin() * r),
                    position + Vec3::new(a1.cos() * r, 0.0, a1.sin() * r),
                    green,
                ));
                // Z rotation ring (XY plane)
                lines.push((
                    position + Vec3::new(a0.cos() * r, a0.sin() * r, 0.0),
                    position + Vec3::new(a1.cos() * r, a1.sin() * r, 0.0),
                    blue,
                ));
            }
        }
        crate::viewport::GizmoMode::Scale => {
            // Lines with boxes at ends
            lines.push((position, position + Vec3::new(scale, 0.0, 0.0), red));
            lines.push((position, position + Vec3::new(0.0, scale, 0.0), green));
            lines.push((position, position + Vec3::new(0.0, 0.0, scale), blue));
            // Small cubes at tips (approximated as crosses)
            let b = scale * 0.08;
            for (axis, color) in [
                (Vec3::new(scale, 0.0, 0.0), red),
                (Vec3::new(0.0, scale, 0.0), green),
                (Vec3::new(0.0, 0.0, scale), blue),
            ] {
                let tip = position + axis;
                lines.push((
                    tip - Vec3::new(b, 0.0, 0.0),
                    tip + Vec3::new(b, 0.0, 0.0),
                    color,
                ));
                lines.push((
                    tip - Vec3::new(0.0, b, 0.0),
                    tip + Vec3::new(0.0, b, 0.0),
                    color,
                ));
                lines.push((
                    tip - Vec3::new(0.0, 0.0, b),
                    tip + Vec3::new(0.0, 0.0, b),
                    color,
                ));
            }
        }
    }
    lines
}

/// Compute camera view-projection matrix from viewport state.
#[must_use]
pub fn camera_view_proj(camera: &kiran::render::Camera, aspect: f32) -> Mat4 {
    let view = Mat4::look_at_rh(camera.position, camera.target, camera.up);
    let proj = Mat4::perspective_rh(camera.fov_y, aspect, camera.near, camera.far);
    proj * view
}

/// Build a frustum from the camera for culling.
#[must_use]
#[inline]
pub fn camera_frustum(camera: &kiran::render::Camera, aspect: f32) -> hisab::geo::Frustum {
    let vp = camera_view_proj(camera, aspect);
    hisab::geo::Frustum::from_view_projection(vp)
}

/// Filter entity visuals to only those inside the camera frustum.
#[must_use]
pub fn frustum_cull<'a>(
    visuals: &'a [EntityVisual],
    frustum: &hisab::geo::Frustum,
    entity_radius: f32,
) -> Vec<&'a EntityVisual> {
    visuals
        .iter()
        .filter(|v| {
            let sphere = hisab::geo::Sphere {
                center: v.position,
                radius: entity_radius,
            };
            frustum.contains_sphere(&sphere)
        })
        .collect()
}

/// Project a world-space point to screen coordinates.
///
/// Returns `(screen_x, screen_y, depth)`, with depth running from 0 at the near
/// plane to 1 at the far plane, or `None` for a point outside that range.
#[must_use]
#[inline]
pub fn world_to_screen(
    point: Vec3,
    mvp: Mat4,
    viewport_width: f32,
    viewport_height: f32,
) -> Option<(f32, f32, f32)> {
    let clip = mvp * point.extend(1.0);
    // Written so that NaN is rejected as well.
    if !(clip.w > 0.0 && clip.z >= 0.0 && clip.z <= clip.w) {
        return None;
    }
    let (x, y) = clip_to_screen(clip, viewport_width, viewport_height);
    Some((x, y, clip.z / clip.w))
}

/// Project a world-space line to screen coordinates, cutting it at the near plane.
///
/// Returns `None` if the whole line is in front of the near plane.
#[must_use]
pub fn project_line(
    start: Vec3,
    end: Vec3,
    mvp: Mat4,
    viewport_width: f32,
    viewport_height: f32,
) -> Option<[(f32, f32); 2]> {
    let mut a = mvp * start.extend(1.0);
    let mut b = mvp * end.extend(1.0);
    if !(a.z >= 0.0 || b.z >= 0.0) {
        return None;
    }
    if a.z < 0.0 {
        a = a.lerp(b, a.z / (a.z - b.z));
    } else if b.z < 0.0 {
        b = b.lerp(a, b.z / (b.z - a.z));
    }
    if !(a.w > 0.0 && b.w > 0.0) {
        return None;
    }
    Some([a, b].map(|clip| clip_to_screen(clip, viewport_width, viewport_height)))
}

fn clip_to_screen(clip: Vec4, viewport_width: f32, viewport_height: f32) -> (f32, f32) {
    (
        (clip.x / clip.w + 1.0) * 0.5 * viewport_width,
        (1.0 - clip.y / clip.w) * 0.5 * viewport_height, // Y is flipped
    )
}

/// Build entity visuals from world state.
#[must_use]
pub fn collect_entity_visuals(
    world: &kiran::World,
    entities: &[kiran::Entity],
    selected_entities: &[kiran::Entity],
) -> Vec<EntityVisual> {
    entities
        .iter()
        .filter(|&&e| world.is_alive(e))
        .filter_map(|&e| {
            let pos = world.get_component::<kiran::scene::Position>(e)?;
            let is_selected = selected_entities.contains(&e);
            let color = if is_selected {
                [1.0, 0.8, 0.2, 1.0]
            } else {
                [0.6, 0.6, 0.7, 1.0]
            };
            Some(EntityVisual {
                entity_id: e.id(),
                position: pos.0,
                color,
                selected: is_selected,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_lines_count() {
        let lines = build_grid_lines(1.0, 10);
        // 21 lines in each direction (from -10 to +10 inclusive)
        assert_eq!(lines.len(), 42);
    }

    #[test]
    fn grid_lines_axes_colored() {
        let lines = build_grid_lines(1.0, 5);
        let grid_color = lines[0].2;
        for (a, b, color) in &lines {
            let is_axis = (a.x == 0.0 && b.x == 0.0) || (a.z == 0.0 && b.z == 0.0);
            assert_eq!(is_axis, *color != grid_color, "{a} to {b}");
        }
        let axis_colors: std::collections::HashSet<_> = lines
            .iter()
            .map(|(_, _, color)| color.map(f32::to_bits))
            .collect();
        assert_eq!(axis_colors.len(), 3, "grid, x axis and z axis");
    }

    #[test]
    fn gizmo_translate_lines() {
        let lines = build_gizmo_lines(Vec3::ZERO, crate::viewport::GizmoMode::Translate, 1.0);
        // 3 main axes + 6 arrowhead lines = 9
        assert_eq!(lines.len(), 9);
    }

    #[test]
    fn gizmo_rotate_lines() {
        let lines = build_gizmo_lines(Vec3::ZERO, crate::viewport::GizmoMode::Rotate, 1.0);
        // 3 rings * 24 segments = 72
        assert_eq!(lines.len(), 72);
    }

    #[test]
    fn gizmo_scale_lines() {
        let lines = build_gizmo_lines(Vec3::ZERO, crate::viewport::GizmoMode::Scale, 1.0);
        // 3 axes + 3 tips * 3 cross lines = 12
        assert_eq!(lines.len(), 12);
    }

    #[test]
    fn gizmo_at_offset() {
        let pos = Vec3::new(5.0, 10.0, 15.0);
        let lines = build_gizmo_lines(pos, crate::viewport::GizmoMode::Translate, 1.0);
        // All lines should start at or near the position
        for (start, _, _) in &lines {
            assert!(start.x >= 4.0); // at least near the offset
        }
    }

    #[test]
    fn camera_view_proj_matches_the_engine() {
        let camera = kiran::render::Camera::default();
        let vp = camera_view_proj(&camera, 16.0 / 9.0);
        let expected = kiran::render::Camera {
            aspect: 16.0 / 9.0,
            ..camera
        };
        assert!(vp.abs_diff_eq(expected.view_projection(), 1e-6));
    }

    #[test]
    fn collect_visuals_empty() {
        let world = kiran::World::new();
        let visuals = collect_entity_visuals(&world, &[], &[]);
        assert!(visuals.is_empty());
    }

    #[test]
    fn collect_visuals_with_entities() {
        let mut world = kiran::World::new();
        let e1 = world.spawn();
        let e2 = world.spawn();
        world
            .insert_component(e1, kiran::scene::Position(Vec3::new(1.0, 0.0, 0.0)))
            .unwrap();
        world
            .insert_component(e2, kiran::scene::Position(Vec3::new(2.0, 0.0, 0.0)))
            .unwrap();

        let visuals = collect_entity_visuals(&world, &[e1, e2], &[e1]);
        assert_eq!(visuals.len(), 2);
        assert!(visuals[0].selected);
        assert!(!visuals[1].selected);
    }

    #[test]
    fn collect_visuals_skips_no_position() {
        let mut world = kiran::World::new();
        let e = world.spawn();
        world
            .insert_component(e, kiran::scene::Name("NoPos".into()))
            .unwrap();
        // No Position component

        let visuals = collect_entity_visuals(&world, &[e], &[]);
        assert!(visuals.is_empty());
    }

    #[test]
    fn collect_visuals_skips_dead() {
        let mut world = kiran::World::new();
        let e = world.spawn();
        world
            .insert_component(e, kiran::scene::Position(Vec3::ZERO))
            .unwrap();
        world.despawn(e).unwrap();

        let visuals = collect_entity_visuals(&world, &[e], &[]);
        assert!(visuals.is_empty());
    }

    #[test]
    fn camera_frustum_contains_origin() {
        let camera = kiran::render::Camera::default();
        let frustum = camera_frustum(&camera, 16.0 / 9.0);
        // The default camera looks at the origin, which should be inside the frustum
        let sphere = hisab::geo::Sphere {
            center: Vec3::ZERO,
            radius: 0.1,
        };
        assert!(frustum.contains_sphere(&sphere));
    }

    #[test]
    fn frustum_cull_filters_offscreen() {
        let visuals = vec![
            EntityVisual {
                entity_id: 1,
                position: Vec3::ZERO,
                color: [1.0; 4],
                selected: false,
            },
            EntityVisual {
                entity_id: 2,
                position: Vec3::new(9999.0, 9999.0, 9999.0),
                color: [1.0; 4],
                selected: false,
            },
        ];
        let camera = kiran::render::Camera::default();
        let frustum = camera_frustum(&camera, 16.0 / 9.0);
        let visible = frustum_cull(&visuals, &frustum, 0.5);
        let ids: Vec<u64> = visible.iter().map(|v| v.entity_id).collect();
        assert_eq!(ids, [1]);
    }

    #[test]
    fn world_to_screen_origin_visible() {
        let camera = kiran::render::Camera::default();
        let vp = camera_view_proj(&camera, 16.0 / 9.0);
        let result = world_to_screen(Vec3::ZERO, vp, 1280.0, 720.0);
        assert!(result.is_some());
        let (sx, sy, _) = result.unwrap();
        // Origin should project near center
        assert!((sx - 640.0).abs() < 100.0);
        assert!((sy - 360.0).abs() < 100.0);
    }

    /// Looks from 10 units away along -Z, with the near plane at 1.
    fn straight_ahead() -> Mat4 {
        let camera = kiran::render::Camera {
            position: Vec3::new(0.0, 0.0, 10.0),
            target: Vec3::ZERO,
            near: 1.0,
            far: 100.0,
            ..Default::default()
        };
        camera_view_proj(&camera, 1.0)
    }

    #[test]
    fn points_outside_of_the_depth_range_are_not_projected() {
        let depth = |z| {
            let point = world_to_screen(Vec3::new(0.0, 0.0, z), straight_ahead(), 100.0, 100.0);
            point.map(|(_, _, depth)| depth)
        };
        assert_eq!(depth(11.0), None, "behind the camera");
        assert_eq!(depth(9.5), None, "in front of the near plane");
        assert!(depth(8.99).unwrap() < 0.02);
        assert!(depth(-89.9).unwrap() > 0.99);
        assert_eq!(depth(-91.0), None, "beyond the far plane");
    }

    #[test]
    fn lines_are_cut_at_the_near_plane() {
        let project = |a, b| project_line(a, b, straight_ahead(), 100.0, 100.0);
        let ahead = Vec3::new(1.0, 0.0, 0.0);
        let behind = Vec3::new(1.0, 0.0, 20.0);
        assert_eq!(project(behind, Vec3::new(1.0, 0.0, 9.5)), None);

        // The visible part leaves the view on the same side, whichever end is behind.
        let [start, end] = project(ahead, behind).unwrap();
        assert!(start.0 > 50.0 && end.0 > start.0, "{start:?} {end:?}");
        assert!((start.1 - 50.0).abs() < 1e-3 && (end.1 - 50.0).abs() < 1e-3);
        let [end2, start2] = project(behind, ahead).unwrap();
        assert!((end2.0 - end.0).abs() < 1e-2 && (start2.0 - start.0).abs() < 1e-3);
    }
}
