//! Regression tests for bugs found in the P(-1) hardening pass.

use kiran::scene::{Children, LightComponent, Name, Position};
use muharrir::History;
use salai::{EditorApp, scene_edit};

/// A scene that uses every field of kiran's scene format.
const FULL_SCENE: &str = r#"
name = "Harbour"
description = "Opening level"

[[prefabs]]
name = "Lamp"
position = [0.0, 3.0, 0.0]
light_intensity = 2.0
tags = ["lamp"]

[prefabs.material]
color = [1.0, 0.9, 0.5, 1.0]
metallic = 0.25
roughness = 0.75

[[entities]]
name = "Lamp A"
prefab = "Lamp"

[[entities]]
name = "Lamp B"
prefab = "Lamp"
position = [4.0, 0.0, 0.0]
light_intensity = 9.0
tags = ["broken"]

[[entities]]
name = "Crate"
position = [1.0, 2.0, 3.0]

[entities.sound]
source = "creak.ogg"
volume = 0.5
spatial = false
looping = true

[entities.physics]
body_type = "dynamic"

[entities.physics.collider]
shape = "box"
half_extents = [0.5, 0.5, 0.5]

[[entities.children]]
name = "Lid"
position = [0.0, 1.0, 0.0]

[entities.children.sound]
source = "lid.ogg"
"#;

struct TempScene(std::path::PathBuf);

impl TempScene {
    fn new(name: &str, contents: &str) -> Self {
        let path = std::env::temp_dir().join(format!("salai-{}-{name}.toml", std::process::id()));
        std::fs::write(&path, contents).unwrap();
        Self(path)
    }

    fn path(&self) -> &str {
        self.0.to_str().unwrap()
    }
}

impl Drop for TempScene {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn names(app: &EditorApp) -> Vec<String> {
    let mut names: Vec<String> = app
        .world
        .query::<Name>()
        .into_iter()
        .map(|(_, n)| n.0.clone())
        .collect();
    names.sort();
    names
}

#[test]
fn saving_keeps_every_scene_field() {
    let file = TempScene::new("roundtrip", FULL_SCENE);
    let mut app = EditorApp::new();
    app.load_scene(file.path()).unwrap();

    let saved = scene_edit::extract_scene(&app.world, app.entities(), "Harbour");
    assert_eq!(saved, kiran::scene::load_scene(FULL_SCENE).unwrap());
}

#[test]
fn opening_a_scene_replaces_the_current_one() {
    let first = TempScene::new("first", "name = \"1\"\n[[entities]]\nname = \"One\"\n");
    let second = TempScene::new("second", "name = \"2\"\n[[entities]]\nname = \"Two\"\n");
    let mut app = EditorApp::new();
    app.load_scene(first.path()).unwrap();
    app.state.select(app.entities()[0]);

    app.load_scene(second.path()).unwrap();
    assert_eq!(names(&app), ["Two"]);
    assert_eq!(app.entities().len(), 1);
    assert_eq!(app.state.selected(), None);
}

#[test]
fn failed_open_keeps_the_current_scene() {
    let good = TempScene::new("good", "name = \"1\"\n[[entities]]\nname = \"One\"\n");
    let bad = TempScene::new("bad", "name = \"2\"\n[[entities]]\nposition = 3\n");
    let mut app = EditorApp::new();
    app.load_scene(good.path()).unwrap();

    assert!(app.load_scene(bad.path()).is_err());
    assert_eq!(names(&app), ["One"]);
    assert_eq!(app.state.scene_path.as_deref(), Some(good.path()));
}

#[test]
fn despawning_a_parent_takes_its_children() {
    let file = TempScene::new("despawn", FULL_SCENE);
    let mut app = EditorApp::new();
    app.load_scene(file.path()).unwrap();
    let parent = app.entities()[2];
    let lid = app.world.get_component::<Children>(parent).unwrap().0[0];
    app.state.select(lid);

    app.despawn_entity(parent).unwrap();
    assert!(
        !app.world.is_alive(lid),
        "orphans are invisible and never saved"
    );
    assert_eq!(app.state.selected(), None);
    assert_eq!(app.entity_count(), 2);
}

#[test]
fn despawning_a_child_updates_its_parent() {
    let file = TempScene::new("child", FULL_SCENE);
    let mut app = EditorApp::new();
    app.load_scene(file.path()).unwrap();
    let parent = app.entities()[2];
    let lid = app.world.get_component::<Children>(parent).unwrap().0[0];

    app.despawn_entity(lid).unwrap();
    assert!(
        app.world
            .get_component::<Children>(parent)
            .unwrap()
            .0
            .is_empty()
    );
}

#[test]
fn stale_handles_do_not_touch_the_new_occupant() {
    let mut app = EditorApp::new();
    let mut history = History::new();
    let stale = app.spawn_entity();
    app.despawn_entity(stale).unwrap();
    let reused = app.spawn_entity();
    assert_eq!(stale.index(), reused.index());
    app.world
        .insert_component(reused, Position(hisab::Vec3::ONE))
        .unwrap();

    scene_edit::remove_component(&mut app.world, stale, "Position", &mut history);
    assert!(app.world.has_component::<Position>(reused));
    assert!(history.is_empty());
    assert!(salai::inspect_entity(&app.world, stale).is_empty());
    let prefab = scene_edit::extract_prefab(&app.world, stale, "P");
    assert_eq!(prefab.position, [0.0; 3]);
}

#[test]
fn adding_a_component_twice_keeps_its_values() {
    let mut app = EditorApp::new();
    let mut history = History::new();
    let e = app.spawn_entity();
    app.world
        .insert_component(e, LightComponent { intensity: 7.0 })
        .unwrap();

    scene_edit::add_component(&mut app.world, e, "Light", &mut history).unwrap();
    assert_eq!(
        app.world
            .get_component::<LightComponent>(e)
            .unwrap()
            .intensity,
        7.0
    );
    assert!(history.is_empty());
}

#[test]
fn non_finite_values_are_rejected() {
    let mut app = EditorApp::new();
    let mut history = History::new();
    let e = app.spawn_entity();
    let nan = hisab::Vec3::new(f32::NAN, 0.0, 0.0);
    assert!(scene_edit::set_position(&mut app.world, e, nan, &mut history).is_err());
    assert!(
        scene_edit::set_light_intensity(&mut app.world, e, f32::INFINITY, &mut history).is_err()
    );
    assert!(history.is_empty());

    let file = TempScene::new(
        "nan",
        "name = \"n\"\n[[entities]]\nname = \"E\"\nposition = [nan, 0.0, 0.0]\n",
    );
    assert!(app.load_scene(file.path()).is_err());
}

#[test]
#[cfg(unix)]
fn saving_follows_symlinks_and_leaves_no_temporary_files() {
    let dir = std::env::temp_dir().join(format!("salai-{}-save", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let target = dir.join("real.toml");
    let link = dir.join("link.toml");
    std::fs::write(&target, "old").unwrap();
    std::os::unix::fs::symlink(&target, &link).unwrap();

    let scene = scene_edit::extract_scene(&kiran::World::new(), &[], "S");
    scene_edit::save_scene(&scene, link.to_str().unwrap()).unwrap();

    assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
    assert!(std::fs::read_to_string(&target).unwrap().contains("\"S\""));
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[cfg(unix)]
fn scene_must_be_a_regular_file() {
    let mut app = EditorApp::new();
    // Parsing the empty content would fail as well, so look at the reason.
    let error = app.load_scene("/dev/null").unwrap_err();
    assert!(error.to_string().contains("not a regular file"), "{error}");
}

#[test]
fn camera_uses_its_own_field_of_view() {
    let camera = kiran::render::Camera {
        aspect: 2.0,
        near: 0.5,
        far: 50.0,
        ..Default::default()
    };
    let ours = salai::viewport_renderer::camera_view_proj(&camera, camera.aspect);
    assert!(ours.abs_diff_eq(camera.view_projection(), 1e-5));
}

#[test]
fn negative_grid_count_leaves_only_the_axes() {
    assert_eq!(salai::viewport_renderer::build_grid_lines(1.0, -1).len(), 2);
}

#[test]
fn scenes_beyond_the_limits_are_refused() {
    let file = std::env::temp_dir().join(format!("salai-{}-limits.toml", std::process::id()));
    let path = file.to_str().unwrap();
    let mut app = EditorApp::new();
    let mut error = |contents: &str| {
        std::fs::write(&file, contents).unwrap();
        app.load_scene(path).unwrap_err().to_string()
    };
    let padding = "#".repeat(10 * 1024 * 1024);
    assert!(error(&format!("name = \"S\"\n{padding}")).contains("larger than"));
    let children = "{ name = \"C\" },".repeat(20_001);
    let scene = format!("name = \"S\"\nentities = [{{ name = \"E\", children = [{children}] }}]");
    assert!(error(&scene).contains("more than 20000 children"));
    std::fs::remove_file(&file).unwrap();
}

#[test]
fn a_scene_that_could_not_be_opened_again_is_not_saved() {
    let file = std::env::temp_dir().join(format!("salai-{}-refused.toml", std::process::id()));
    std::fs::write(&file, "name = \"Old\"").unwrap();
    let mut app = EditorApp::new();
    let e = app.spawn_entity();
    app.world
        .insert_component(e, Position(hisab::Vec3::new(f32::INFINITY, 0.0, 0.0)))
        .unwrap();
    let error = app.save_scene(file.to_str().unwrap()).unwrap_err();
    assert!(error.to_string().contains("not finite"), "{error}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "name = \"Old\"");
    std::fs::remove_file(&file).unwrap();
}
