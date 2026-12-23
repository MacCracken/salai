# Changelog

## [0.5.0] - 2026-12-23

### Breaking
- MSRV raised from 1.89 to 1.100, and declared in `Cargo.toml`.
- `EditorApp::load_scene()` replaces the current scene. It used to add the file's entities to it.
- `EditorApp::despawn_entity()` also removes the entity's children.
- `add_entity()` gives the new entity a position at the origin, as loading it from a scene file does.
- `add_component()` keeps a component the entity already has. It used to reset it to defaults.
- `inspect_audio_with_loudness()` returns `None` for the loudness of silence instead of `Some(-inf)`.
- The public API uses the types of the new major versions of kiran, egui/eframe, bhava, dhvani and ranga. For example, `SalaiApp` implements `eframe::App::ui()` and `logic()` instead of `update()`, and `History::applied_entries()` returns a `Vec`.
- `SalaiApp` has private fields; create it with `SalaiApp::new()`.
- `ViewportState::rotate()` turns the other way horizontally, so that the scene follows the pointer.
- `set_position()` and `set_light_intensity()` fail for values that are not finite, and saving fails for a scene that could not be opened again.
- `AssetBrowser` has a new public field, `error`, and `asset_browser_panel()` returns whether to ask for another folder.

### Added
- **expr** module — math expression evaluator for inspector property fields, powered by `abaco`.
  - `eval_f64()`, `eval_or()`, `eval_or_parse()` for evaluating user input like `2*pi`, `sin(45)`, `sqrt(2)/2`.
  - Supports arithmetic, trig functions, constants (pi, e, tau), scientific notation.
- **hw** module — hardware capability detection via `ai-hwaccel`.
  - `HardwareProfile::detect()` probes system GPUs/accelerators.
  - `QualityTier` (Low/Medium/High/Ultra) and `gpu_memory_display()`. The editor does not use them yet.
- **history** module — undo/redo system backed by `libro` audit chain.
  - `History::record()`, `undo()`, `redo()` with cursor-based navigation.
  - `verify()` for tamper-evident integrity checking of action history.
  - `applied_entries()`, `page()` for history display.
- **personality** module — NPC personality and emotion editing via `bhava`.
  - `NpcPersonality` wraps 15-dimension trait profile + mood vector.
  - `inspector_summary()` for panel display, `compatibility()`, `blend()` for NPC authoring.
  - `ALL_TRAITS`, `ALL_LEVELS` constants for building editor UI.
- **texture** module — image processing utilities via `ranga`.
  - `generate_thumbnail()` with aspect-preserving resize.
  - `inspect_texture()`, `average_color()`, `luminance_histogram()`, `color_to_hex()`.
- **audio** module — audio asset preview via `dhvani`.
  - `inspect_audio()` / `inspect_audio_with_loudness()` for metadata extraction.
  - `waveform()` for visualization data, `format_duration()`, `amplitude_to_db_str()`.
  - `buffer_from_samples()`, `normalize()` for playback preparation.
- **ui** module — egui/eframe editor interface.
  - `SalaiApp` eframe wrapper with full panel layout.
  - Menu bar (File open/save, Scene prefabs, Edit undo/redo/delete, View panel toggles).
  - Toolbar (play/pause/step, gizmo mode selector, entity count status).
  - Hierarchy panel with collapsible entity tree and click-to-select.
  - Inspector panel showing selected entity components.
  - `expr_field()` widget for expression-evaluable numeric inputs (not used by the inspector yet).
- `EditorApp::spawn_entity()` and `entities()` for tracked entity management.
- **viewport_panel** — interactive 2D viewport with egui painter.
  - Orbit camera: left-drag to rotate, scroll or pinch to zoom.
  - Ground grid, entity markers and the gizmo of the selected entity, projected with the camera.
  - Gizmo mode indicator (color-coded Move/Rotate/Scale). The gizmo is display only.
  - Camera info overlay (distance, yaw, pitch).
- **scene_edit** module — entity CRUD and scene serialization with undo/redo.
  - `add_entity()`, `set_position()`, `set_name()`, `set_light_intensity()` — all recorded in history.
  - `extract_scene()` — serialize world state back to kiran `SceneDefinition`.
  - `save_scene()` / `scene_to_toml()` — write scene to TOML file.
  - Toolbar "+ Entity" button wired to `add_entity`.
  - File > Save Scene wired to `extract_scene` + `save_scene`.
- `EditorApp::despawn_entity()` with selection cleanup.
- Switched eframe backend from glow to wgpu for soorat compatibility.
- **asset_browser** panel — scan directories, filter by type (IMG/SND/SCN), select assets to see their details.
- **console_panel** — ring-buffer log viewer with severity filtering (DBG/INF/WRN/ERR), auto-scroll, clear.
- **profiler_panel** — frame cost and the frame rate it allows, graph with 60fps target line, entity/history stats.
- **Multi-selection** — `select_add()` (shift-click), `select_toggle()` (ctrl-click), `selected_all()`, `is_selected()`, `selection_count()`. Hierarchy panel wired for shift/ctrl multi-select.
- **personality_panel** — NPC personality editing UI with bhava integration (not part of the editor window yet).
  - 15 trait sliders grouped by Social/Cognitive/Behavioral/Professional.
  - Mood vector display with 6 emotion bars (joy, arousal, dominance, trust, interest, frustration).
  - Summary bar showing active trait count and mood label.
  - Color-coded trait levels (Lowest→Highest).
- **picking** module — entity selection via raycasting in the viewport.
  - `pick_entity()` casts ray through click point, tests sphere intersection against entity positions.
  - `pixel_to_ndc()` coordinate conversion, `PickResult` with entity/distance/position.
  - Viewport click wired to picking with shift/ctrl multi-select support.
- **Component add/remove** in inspector — "+ Component" dropdown for Position, Light, Tags, Material with undo/redo.
  - `add_component()`, `remove_component()` in scene_edit, `COMPONENT_TYPES` constant.
- **Prefab creation** — Scene > Create Prefab from Selection menu extracts entity to `PrefabDef`.
  - `extract_prefab()` in scene_edit.
- **File dialogs** — Ctrl+O opens native file dialog for `.toml` scenes, Ctrl+S saves (with Save As dialog if no path).
  - Uses `rfd` crate for cross-platform native dialogs.
- **Keyboard shortcuts** — Delete (despawn selected), Ctrl+Z (undo), Ctrl+Y/Ctrl+Shift+Z (redo), Ctrl+S (save), Ctrl+O (open).
  - All actions logged to console panel.
- **viewport_renderer** module — geometry of the viewport and its projection to the screen.
  - `build_grid_lines()` — ground-plane grid with color-coded X/Z axes.
  - `build_gizmo_lines()` — translate arrows, rotate rings, scale handles (all three modes).
  - `camera_view_proj()` — compute view-projection matrix from kiran Camera.
  - `collect_entity_visuals()` — gather entity positions with selection highlighting.
  - `world_to_screen()`, `project_line()` — projection with near-plane clipping.
- **animation_panel** — animation timeline editor (not part of the editor window yet).
  - `AnimationEditor` with playhead, play/pause/stop, speed control.
  - Load soorat `AnimationClip` into editor representation.
  - `add_keyframe()`, `remove_keyframe()` with sorted insertion.
  - Timeline UI with track lanes, keyframe diamonds, playhead scrubber.
- **terrain_panel** — terrain/landscape editing (not part of the editor window yet).
  - `TerrainEditor` with grid-based heightmap and brush system.
  - 4 brush tools: Raise, Lower, Smooth, Flatten. `Paint` is reserved and has no effect.
  - Brush radius, strength, falloff. Flatten target height.
  - Heightmap preview (top-down grayscale), height range stats.
  - `to_terrain_config()` bridges to soorat's `TerrainConfig`.
- **Unsaved changes** — a Save/Discard/Cancel dialog before opening another scene, quitting or closing the window. Known gap: on macOS, Cmd+Q and Quit in the system menu or the Dock do not ask.
- **Undo for everything** — `scene_edit::undo()` / `redo()`, `delete_entities()`, `add_prefab()`, `has_component()`.
- `SceneInfo` (world resource) and `SceneSource` (component) keep scene-file data that kiran does not store on entities.
- `EditorApp::save_scene()`, `SalaiApp::open_scene()`, `save_scene()`, `has_unsaved_changes()`.
- File > Save Scene As (Ctrl+Shift+S), View > Grid, "Remove" buttons for Light, Tags and Material in the inspector, "Open Folder..." and "Refresh" in the asset browser.
- 39 criterion benchmarks, including undo, saving and a whole UI frame.

### Changed
- **Migrated to muharrir** — `expr`, `hw`, `history` modules now re-exported from `muharrir` shared editor library instead of local copies. Removes direct deps on abaco, ai-hwaccel, libro.
- `EditorState` selection refactored from `Option<u64>` to `Vec<u64>` for multi-selection support.
- `EditorState::selected_entity` replaced by `select()`, `select_add()`, `select_toggle()`, `selected()`, `selected_all()`, `is_selected()` API.
- `ViewportState::default()` now delegates to `OrbitController::apply()` instead of duplicating orbit math.
- `ComponentInfo` now derives `PartialEq, Eq`.
- `lib.rs` re-exports all key types from submodules.
- eframe backend switched from glow to wgpu for soorat GPU texture sharing.
- Dependencies: `egui`/`eframe` 0.31 → 0.38, `muharrir` 0.23 → 0.24, `bhava` 0.23 → 2.1, `dhvani` 0.22 → 1.1, `ranga` 0.24 → 1.0, `hisab` 1.1 → 1.4, `rfd` 0.15 → 0.18, `toml` 0.8 → 1.2, `criterion` 0.5 → 0.8.
- `rustix` 1.1 is a direct dependency on Linux, to find access control lists. egui already used it.
- `kiran` 1.0 and `soorat` 1.2 come from crates.io instead of sibling directories, so a plain checkout builds.
- eframe uses wgpu 30 and soorat wgpu 29. They cannot share textures until the versions match, see ADR-002.
- `license` is the SPDX identifier `GPL-3.0-only`; `GPL-3.0` is deprecated.
- Panels of the bottom area replace each other instead of hiding behind the console, and the area can be resized.
- The profiler records what a frame costs. The time between frames says little, as egui only repaints on demand.
- Only the visible rows of the hierarchy, console and asset list are laid out. With 2,000 entities, the layout of a frame takes 0.15 ms instead of 1.95 ms (`ui_frame_2000_entities`, both versions measured side by side).
- CI checks the minimum Rust version and lints and tests with all features.

### Fixed
- **save**: description, prefabs, prefab links, sound and physics were dropped, and the scene was renamed to its file path.
- **save**: the file was truncated in place, so a full disk or a crash destroyed the only copy. It is now written to a temporary file and renamed, unless the place does not allow that or the file has hard links or an access control list.
- **open**: the previous scene stayed loaded and was saved into the newly opened file. Selection, history and clock are reset as well.
- **undo/redo**: only moved a cursor and logged a message; the scene never changed. Deleting was not recorded at all.
- **delete**: children of a deleted entity stayed alive, invisible and unreachable.
- **delete**: Delete and Backspace removed the selected entity while a text field was being edited.
- **menu**: Open Scene, Save Scene As, Quit and Create Prefab did nothing, and Save Scene without a file failed silently.
- **errors**: failures to open or save were only visible in the terminal or in the hidden console panel. They now open the console.
- **viewport**: entities were never drawn, and the grid was a fixed pattern unrelated to the camera.
- **viewport**: clicks missed entities away from the center, because picking assumed a 16:9 window. Children could not be picked.
- **viewport**: scrolling over any other panel zoomed the camera; clicking empty space did not clear the selection.
- **picking**: an entity around the camera was hit by every click.
- **viewport_renderer**: the field of view was converted from degrees although kiran uses radians, and depth used the OpenGL range.
- **play**: the clock advanced 1/60 s per repaint, so it ran too fast on fast displays.
- **profiler**: always showed 60 FPS.
- **shortcuts**: did not use Cmd on macOS.
- **toolbar**: "+ Entity" reused names after a deletion.
- **inspector**, **prefab**: a stale entity handle showed or changed the entity that had taken its place.
- **inspector**: metallic and roughness of a material were not shown.
- **personality**: `blend()` reset the mood, a third of the mood directions were labeled "Neutral", and a neutral profile claimed a dominant group.
- **personality_panel**: sliders rounded down and lost the drag when the group average changed.
- **animation**: rotations were interpolated per component instead of along the shortest arc, negative speed ran past the start and could not be entered, and adding a keyframe at an existing one created a duplicate.
- **terrain**: large sizes overflowed, a zero brush radius wrote NaN, smoothing was lopsided, and noise was flat when the frequency was a multiple of the grid size.
- **texture**: `average_color()` was wrong for buffers with trailing data.
- **audio**: `format_duration()` could print `0:60.000`, `normalize()` could produce infinite samples, and the loudness was described as EBU R128, which it is not.
- **asset_browser**: scan errors looked like an empty folder, and symlinks showed the size of the link.
- **console**, **profiler**: a capacity of 0 kept one entry, and `usize::MAX` panicked on allocation.
- **cli**: a scene path that is not valid UTF-8 panicked.
- **scripts**: `bench-history.sh` hid build errors and recorded results of modified code under the unmodified commit; `version-bump.sh` accepted anything as a version.

### Security
- Scene files are limited to 10 MiB while reading, not afterwards. Devices and pipes are refused.
- Scene files with NaN or infinite positions, lights or materials, or more than 20,000 children on one entity, are refused.
- `cargo audit` finds no vulnerabilities. Two transitive dependencies are reported as unmaintained: `chrono` (RUSTSEC-2026-0543) and `ttf-parser` (RUSTSEC-2026-0192).

## [0.1.0] - 2026-03-23

### Added
- EditorApp with play/pause/step state machine.
- Entity inspector — gathers component info (Name, Position, Light, Tags, Material).
- Scene hierarchy builder — parent-child tree with depth-first flattening.
- ViewportState with OrbitController, gizmo modes (translate/rotate/scale), grid toggle.
- CLI: `salai [scene.toml]`.
