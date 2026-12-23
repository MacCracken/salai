# ADR-002: Switch eframe from glow to wgpu backend

**Status**: Accepted
**Date**: 2026-03-23

## Context

Salai's viewport needs to display 3D scene rendering from soorat, which uses wgpu for GPU access. The initial eframe configuration used the glow (OpenGL) backend, creating a backend mismatch — soorat's wgpu textures cannot be shared with glow.

## Decision

Switch eframe features from `glow` to `wgpu`:

```toml
eframe = { version = "0.31", features = ["default_fonts", "wgpu", "persistence"] }
```

This allows future texture sharing between soorat's `RenderTarget` and egui's wgpu renderer without CPU readback.

## Consequences

- Enables zero-copy viewport rendering from soorat in V1.0
- wgpu backend may have different platform compatibility vs glow (wider GPU support but requires Vulkan/Metal/DX12)
- Slightly larger binary due to wgpu shader compilation
- No functional regression — all tests pass on both backends

## Update 2026-12-22: two wgpu versions

eframe 0.38 uses wgpu 30, soorat 1.2 (the last Rust release) uses wgpu 29. Types of the two are not interchangeable, so the texture sharing this decision was made for is not possible with this combination. egui 0.35 is the last release on wgpu 29.

salai stays on the latest egui, because nothing shares textures yet: the viewport is drawn with egui's painter, and salai only uses soorat's animation and terrain types. Before rendering the viewport with soorat, one of these has to happen:

- soorat moves to the wgpu version of the egui in use, or
- salai pins egui to a release that matches soorat, or
- frames are copied through the CPU.

The cost until then is that both versions are compiled.

The feature list is now:

```toml
eframe = { version = "0.38", default-features = false, features = ["default_fonts", "clipboard", "wgpu", "persistence", "wayland", "x11"] }
```
