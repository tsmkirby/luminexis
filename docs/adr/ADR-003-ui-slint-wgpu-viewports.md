# ADR-003: Slint for the whole UI, with wgpu viewports for every demanding view

**Status:** accepted by the owner, 2026-12-19.

## Decision

LUMINEXIS's interface stays on **Slint**, with **no Qt/QML or web fallback**. The goal is the best Slint
implementation there is.

**The rule:** every demanding visual is rendered by our own wgpu code and shown inside Slint as a GPU texture. This
covers:
- the photo canvas;
- the Library's Time River and Colour Constellation;
- burst-deck comparison;
- scopes, histograms and the colour strips' photo-derived content;
- any view with thousands of items or per-frame image work.

Slint owns the chrome: panels, controls, text, layout, input, focus, accessibility and animation of UI elements.

## Why

The owner's criteria were speed, platform support and power/flexibility.
- **Speed and flexibility:** these then live in our engine (instancing, level of detail, colour-managed display
  encode), not in the toolkit.
- **Platform support:** Slint and wgpu cover Windows, macOS and Linux.
- **The alternatives were rejected:**
  - GTK (darktable) is weak on Windows and for a modern layout.
  - Qt/QML is powerful, but its Rust bridge is early and it adds a heavy C++ toolchain.
  - A web UI (WebView2) clamps the display to the sRGB gamut on Windows, which disqualifies it for the photo view.
- **Precedent:** GreyCard proves Slint can carry a full Rust photo application, though it patched Slint and femtovg
  for its GPU integration.

## Consequences

- **First check:** wgpu texture sharing with Slint at our pinned wgpu version, without forking Slint. Measure frame
  time and colour accuracy with a 50k-thumbnail instanced stand-in.
- **If Slint lacks a capability,** we contribute upstream or keep a minimal, documented patch. We do not switch
  toolkits.
- **UI quality bar:** match the HTML prototypes' refinement (owner, P5-12).

## Amendment (owner, 2026-12-19): the engine moves to wgpu 30

- **Problem:** Slint 1.19.1 imports GPU textures only from wgpu 29/30, while `lx-pipe` and every GPU twin use
  wgpu 24. The Library's first wgpu viewport therefore ran a second device and copied each frame through the CPU
  (2.7–35 ms).
- **Decision:** upgrade the whole workspace to **wgpu 30**, the version Slint uses (GreyCard uses it too), so there
  is one device and zero-copy display for the photo canvas and the Library.
- **Order:**
  - Run after the in-flight highlights GPU (P4-68) and `lx-grade` (P5-14) work lands.
  - Do it on its own branch.
  - Merge only when every GPU twin gate re-passes unchanged: gpu_twin, Filmic, Base-curve fusion, toneequal,
    highlights modes, colorequal and `lx-grade`.
- **Precise path:** the precise SPIR-V path (NoContraction insertion over naga's output) must be re-validated on the
  new naga.
