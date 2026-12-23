# Salai Roadmap

> Game editor for the Kiran engine.

## Completed

| Milestone | Date |
|-----------|------|
| V0.1 — Scaffold | 2026-03-23 |
| P0 — Ecosystem Integration (abaco, ai-hwaccel, libro, bhava, ranga, dhvani) | 2026-03-23 |
| V0.2 — egui Integration | 2026-03-23 |
| V0.3 — Viewport | 2026-03-23 |
| V0.4 — Scene Editing | 2026-03-23 |
| V1.0 — Production | 2026-03-23 |
| Post-V1.0 — 3D rendering, picking, gizmos, file dialogs, shortcuts, prefabs, personality UI | 2026-03-23 |
| Animation timeline editor + Terrain editing | 2026-03-24 |
| V0.5.0 — P(-1): Rust 1.100, dependency refresh, audit and repairs | 2026-12-23 |

## Next

Listed as completed above, but not usable from the editor window yet.

### Editing

- **Inspector values** — edit Name, Position, Light, Tags and Material. `scene_edit::set_*` and `expr_field` exist, nothing calls them. Record one history entry per finished edit, not per frame.
- **Gizmos** — drag the Move/Rotate/Scale handles. They are drawn, but do not react to the mouse.
- **Parenting** — change an entity's parent in the hierarchy.
- **Prefabs** — place instances, link the source entity, and list, rename and delete prefabs. The window can only create them; using one means editing the scene file.
- **Live preview** — Play only advances the game clock. Running systems needs a copy of the world, so that Stop can restore the edited scene.

### Panels without a place in the app

- **NPC personality** — also needs a field in kiran's scene format, or edits are lost on save.
- **Animation timeline** — needs a way to load clips and to add keys in the panel.
- **Terrain** — needs brush input in the heightmap preview, a place in the scene format, and texture painting (the Paint brush does nothing).

### Assets and rendering

- **Asset preview** — thumbnails, waveforms and loudness need image and audio decoding.
- **3D viewport** — render with soorat instead of drawing markers. Blocked until soorat and egui use the same wgpu version, see [ADR-002](../decisions/002-wgpu-backend.md).
- **Hardware-based quality** — choose viewport settings from `HardwareProfile`.
- **Debug shapes** — `ViewportState::show_debug_shapes` has no effect.

### Platforms

- **Quitting on macOS** — Cmd+Q and Quit in the system menu or the Dock end the app without asking about unsaved changes. winit's default menu ends the process directly. Turning it off (`with_default_menu(false)`) leaves Cmd+Q to egui, which asks, but also removes Hide and Services.
- **More scripts** — Chinese, Japanese, Korean, Arabic and Hindi names show as boxes. eframe's `system_fonts` feature should fix that, at the cost of a new dependency.

### Dependencies

- **Loudness** — `dhvani::analysis::measure_r128` reads a full-scale 997 Hz sine about 1 dB too low in mono and 4 dB too low in stereo, so salai keeps the simpler level measurement for now.
- **Unmaintained crates** — `chrono` (through bhava and libro) and `ttf-parser` (through winit) have security advisories saying they are unmaintained. Neither is a known vulnerability.
