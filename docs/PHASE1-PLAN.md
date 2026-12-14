# Phase 1 plan — a usable RAW editor (per ADR-001, approved 2026-12-13)

**Goal (spec §13 Phase 1):** a photographer completes a full global RAW edit and export without seeing darktable's
module stack. Everything renders through the darktable bridge from day one; Rust/GPU ports replace modules as they pass
their oracle tests.

## Crate layout (Cargo workspace `luminexis/`)
| Crate | Role |
|---|---|
| `lx-core` | Image buffers, colour spaces (OKLab, Rec.2020, ICC via lcms2), units, errors |
| `lx-dtbridge` | `dtbridge.dll` C shim plus a safe Rust wrapper (from S6), pinned to the darktable commit; one engine thread |
| `lx-pipe` | Rust pipeline: stage graph in darktable order, CPU reference plus WGSL twin per stage, pipe taps for swapping |
| `lx-semantic` | Lightroom-style controls → native params (spec §6.1 contract: stable IDs, ranges, ownership, mapping version) |
| `lx-edit` | Versioned edit state, transactions, undo/redo, snapshots, sidecars in the app's own store (never beside originals) |
| `lx-chroma` | ChromaScope intelligence in Rust (S2 slice, extended): relationships, Hue Orbit data, looks, match, protect |
| `lx-oracle` | Differential test harness: darktable-cli / bridge and ChromaScope Python fixtures, tolerances from measured sensitivity |
| `lx-app` | Slint UI: Library, Develop, Color Intelligence, Export; GPU canvas |

## Panel map → engine (Phase 1)
| Panel | Day-one engine (bridge) | First Rust/GPU port |
|---|---|---|
| Profile and WB | temperature, colorin, channelmixerrgb | temperature (easy) |
| Basic: exposure, contrast, highlights, shadows, whites, blacks | exposure, sigmoid/AgX, toneequal | exposure + sigmoid (S1 has both) |
| Presence | local contrast (bilat), hazeremoval | later |
| Color: vibrance, saturation; Color Grading | colorbalancergb | colorbalancergb |
| Color Mixer (8 hues H/S/L) | colorequal | colorequal (medium) |
| Tone Curve | rgbcurve | rgbcurve |
| Detail | sharpen, denoiseprofile | sharpen |
| Optics | lens, cacorrect | later (hard) |
| Geometry | crop, flip | crop, flip |
| Effects | grain, vignette | grain, vignette |
| Color Intelligence | — | lx-chroma (relationships, Hue Orbit, Looks with non-FiveK LUTs, Match, Protect) |

## Order of work (each item lands with oracle tests)
1. **Workspace and bridge.** `lx-dtbridge` from S6, packaged so the app ships the darktable runtime (DLLs, data) in its
   own folder.
2. **Decode coverage.** Run rawler and darktable over the whole corpus, including the Nikon Z8/Z9 high-efficiency
   NEFs; record a support matrix.
3. **Develop canvas.** Slint window plus a wgpu canvas, 1600 px preview from the bridge, colour-managed display.
   Measure slider-to-frame latency.
4. **Semantic Basic panel** on the bridge: exposure, contrast, highlights/shadows/whites/blacks via sigmoid and the tone
   equalizer, with the §6.1 contract and calibration ramps.
5. **First swaps:** exposure and sigmoid moved to Rust/WGSL (S1) with pipe-tap parity tests; preview latency target
   p95 < 150 ms at fit-to-screen.
6. **WB, Color, Color Grading, Color Mixer, Tone Curve** on the bridge, then porting in the order easy → medium.
7. **lx-chroma:** finish the S2 slice, then wheel/relationship analysis on the rendered preview, Hue Orbit data, and
   Looks (CC BY-SA set only, with attribution; no FiveK Retoucher looks).
8. **Library and export:** folder browse, ratings and flags, JPEG/TIFF export with ICC (via the bridge, then Rust).
9. **Undo/redo, snapshots, presets, sidecars** in the app store.

## Tooling and agents
- Specs in `docs/tasks/`, one task per module or feature.
- **Roles:**
  - Grok 4.7 High-Fast: native and bridge work;
  - Luna: bounded ports in the workspace sandbox (the oracle fixtures are exported for it beforehand);
  - Sol: dossiers, independent verification, UI and integration (replaces Sonnet, owner 2026-12-14);
  - Terra: UX review of offscreen screenshots;
  - Haiku: repo intelligence (inventories, call-site maps, log summaries).
- Full roster and the Rust migration order: `docs/MIGRATION.md`.
- **Opus:** architecture, oracle tolerances (measured), verification and integration.
- CI: `cargo test` plus the oracle suite on the corpus; fixture hashes are checked.
