# Salai

> **Salai** (Arabic: سالاي — apprentice/helper) — game editor for the [Kiran](https://github.com/MacCracken/kiran) engine

Visual editor for creating game scenes and inspecting entities. Built with egui, powered by kiran + soorat + muharrir.

## Features

- **Scene editing** — add/delete entities, add/remove components, save/load kiran's TOML scenes (comments and formatting of the file are not kept)
- **Inspector panel** — shows Name, Position, Light, Tags and Material components
- **Hierarchy panel** — collapsible parent-child entity tree with multi-selection
- **Viewport** — orbit camera, ground grid, entity markers with click-to-select, gizmo display
- **Undo/redo** — every scene change, in a tamper-evident history via muharrir (libro audit chain)
- **Prefabs** — turn the selected entity into a scene prefab
- **Asset browser** — textures, audio files and scenes of a folder
- **Console and profiler** — editor messages, frame cost and scene statistics
- **Toolbar** — play/pause/step the game clock, gizmo mode selector, entity creation
- **Menu bar** — File (open/save), Scene (prefabs), Edit (undo/redo/delete), View (panel toggles)

### Library only

These work as part of the `salai` crate, but the editor window does not offer them yet
(see the [roadmap](docs/development/roadmap.md)):

- **Expression evaluation** — `2*pi`, `sin(45)`, `sqrt(2)/2` for numeric fields
- **Hardware detection** — GPU capabilities and a suggested quality tier
- **NPC authoring** — personality traits (15 dimensions) and mood vectors via bhava, with a panel
- **Animation timeline and terrain** — keyframe and heightmap editing, with panels
- **Asset analysis** — texture thumbnails (ranga), audio waveforms and approximate loudness (dhvani)

## Architecture

```
salai
├── editor.rs        — EditorApp, PlayState, EditorState, entity tracking
├── ui/              — egui/eframe interface
│   ├── mod.rs       — SalaiApp (eframe::App), panel layout
│   ├── menu.rs      — File/Scene/Edit/View menus
│   ├── toolbar.rs   — play controls, gizmo selector, + Entity
│   ├── hierarchy_panel.rs  — collapsible entity tree
│   ├── inspector_panel.rs  — component display, add/remove
│   ├── viewport_panel.rs   — orbit camera, grid, markers, picking
│   ├── asset_browser.rs, console_panel.rs, profiler_panel.rs
│   └── animation_panel.rs, personality_panel.rs, terrain_panel.rs  — library only
├── scene_edit.rs    — entity CRUD, component editing, undo/redo, scene files
├── hierarchy.rs     — kiran-specific parent-child tree builder
├── inspector.rs     — ECS component inspection
├── viewport.rs      — camera, orbit controller, gizmo modes
├── viewport_renderer.rs — grid, gizmo and marker geometry, projection
├── picking.rs       — click-to-select raycasting
├── personality.rs   — NPC personality/emotion editing (bhava)
├── texture.rs       — thumbnail generation, color analysis (ranga)
└── audio.rs         — audio inspection, waveform, loudness (dhvani)
```

## Dependencies

| Crate | Purpose |
|-------|---------|
| **kiran** | Game engine — ECS, scenes, camera |
| **soorat** | Animation clip and terrain types |
| **muharrir** | Shared editor primitives — undo/redo, expr eval, hardware detection |
| **bhava** | NPC personality/emotion engine |
| **ranga** | Image processing — thumbnails, color analysis |
| **dhvani** | Audio engine — waveforms, loudness, playback |
| **egui/eframe** | Immediate-mode UI (wgpu backend) |
| **hisab** | Math types (Vec3, etc.) |

## Usage

```sh
salai                    # Launch editor with empty scene
salai level.toml         # Open a scene file
```

Needs Rust 1.100 or newer.

## Development

```sh
make check               # fmt + clippy + test + audit
make bench               # criterion benchmarks with CSV history
make coverage            # HTML coverage report
make doc                 # generate documentation
```

## License

GPL-3.0-only — see [LICENSE](LICENSE).
