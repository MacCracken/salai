# Salai Architecture

## Overview

Salai is a visual game editor for the Kiran engine. It provides an egui-based GUI for building game scenes and inspecting entities.

## Module Map

```
salai
├── editor.rs          — EditorApp state machine, entity tracking, scene loading and saving
├── ui/                — egui/eframe editor interface
│   ├── mod.rs         — SalaiApp (eframe::App impl), panel layout, commands, unsaved-changes dialog
│   ├── menu.rs        — File (open/save), Scene (prefabs), Edit (undo/redo/delete), View (panel toggles)
│   ├── toolbar.rs     — play/pause/step, gizmo mode, + Entity button
│   ├── hierarchy_panel.rs  — collapsible entity tree, click-to-select
│   ├── inspector_panel.rs  — component display, add/remove components
│   ├── viewport_panel.rs   — orbit camera, grid, entity markers, gizmo, picking
│   ├── asset_browser.rs, console_panel.rs, profiler_panel.rs  — tabs of the bottom panel
│   └── animation_panel.rs, personality_panel.rs, terrain_panel.rs  — not used by SalaiApp yet
├── scene_edit.rs      — entity CRUD + component editing, undo/redo, scene files
├── hierarchy.rs       — kiran-specific parent-child tree (World, Entity, Parent)
├── inspector.rs       — ECS component inspection (Name, Position, Light, Tags, Material)
├── viewport.rs        — ViewportState, OrbitController, GizmoMode
├── viewport_renderer.rs — grid, gizmo and marker geometry, projection to the screen
├── picking.rs         — ray casting from a click to an entity
├── personality.rs     — NPC personality editing via bhava
├── texture.rs         — texture thumbnails and analysis via ranga
├── audio.rs           — audio preview and analysis via dhvani
└── lib.rs             — crate root, re-exports muharrir primitives
```

## Dependency Graph

```
salai
├── kiran (game engine)
│   └── hisab (math)
├── soorat (animation clip and terrain types)
│   └── wgpu 29
├── muharrir (editor primitives, from crates.io)
│   ├── libro (undo/redo audit chain)
│   ├── abaco (expression evaluation)
│   └── ai-hwaccel (hardware detection)
├── bhava (personality/emotion)
├── ranga (image processing)
├── dhvani (audio engine)
├── egui + eframe (UI, wgpu 30 backend)
└── toml (scene serialization)
```

## Data Flow

```
User Input (mouse/keyboard)
    │
    ├─→ Menu, Toolbar, Shortcuts ─→ AppCommand ─→ SalaiApp::run_command()
    │       (run after the panels are laid out: file dialogs block)
    ├─→ Toolbar ───→ EditorState.toggle_play() / EditorApp.step_frame()
    ├─→ Hierarchy ─→ EditorState.select()
    ├─→ Inspector ─→ scene_edit::add_component() / remove_component()
    └─→ Viewport ──→ ViewportState.rotate() / zoom(), pick_entity() → EditorState.select()

Scene Editing (scene_edit module)
    │
    ├─→ every edit ───→ change World + History.record(state before and after)
    ├─→ undo / redo ──→ move the History cursor + write the recorded state back
    ├─→ spawn_scene() → World entities + SceneInfo (resource) + SceneSource (component)
    └─→ extract_scene() → SceneDefinition → TOML → temporary file → rename

Rendering
    │
    └─→ viewport_panel → viewport_renderer (world space → screen) → egui Painter
```

## Key Design Decisions

1. **muharrir for shared primitives** — expr, hw, history modules come from the shared editor library rather than local implementations. Keeps salai focused on game-specific logic.

2. **Entity tracking** — kiran's World doesn't expose an entity iterator, so EditorApp maintains a `tracked_entities` list of the scene's root entities, updated on spawn/despawn/load. Children are found through kiran's `Children` component.

3. **wgpu backend** — eframe configured with wgpu (not glow) for future soorat texture sharing in the viewport. Currently they use different wgpu versions, see [ADR-002](../decisions/002-wgpu-backend.md).

4. **History via libro** — undo/redo uses libro's tamper-evident audit chain through muharrir, providing verifiable action history. muharrir only moves a cursor; `scene_edit::undo()` and `redo()` apply the change.

5. **Stable entity ids in history** — kiran never reuses an entity handle, so undoing a deletion creates a new entity. History entries refer to a stable id, which `scene_edit` maps to the current handle.

6. **Scene round-trip** — `extract_scene()` reconstructs `SceneDefinition` from live ECS state, enabling save-to-TOML without a separate document model. What kiran drops when spawning a scene (description, prefabs, prefab links, sound and physics) is kept in `SceneInfo` and `SceneSource`.

7. **Prefab links** — an instance in a scene file can override values of its prefab, but not remove them or sit at the origin if the prefab does not. An entity edited that way is saved with its full values and without the link.
