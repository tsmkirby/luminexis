# Phase 0 — foundation options, spikes and decision gate

Goal: choose the foundation on evidence. Owner constraints: GPL with source, Windows first, explore Rust.

**Owner direction (2026-12-13): option E is the primary hypothesis.**
- Port darktable's image pipeline and ChromaScope's colour intelligence to Rust.
- Re-engineer the result into a Lightroom-style panel workflow, with ChromaScope's creative tools fully integrated.

**Scope of the port:**
- **Port:** the pipeline core plus the modules behind each Phase 1 panel (sized by R2).
- **Keep as test references, not ported:** darktable (darktable-cli) and ChromaScope (Python). Every ported module
  must match its reference within a stated tolerance.
- **Not ported:** the GTK UI, catalogue and legacy code.

The other options (A–D) remain as fallbacks. Phase 0 sizes E (LOC and modules), demonstrates the port-and-verify
method on both originals (S1 and S2), and records the result in ADR-001.

## Options
| ID | Engine | UI | darktable's role |
|---|---|---|---|
| A | darktable fork (C) | GTK, redesigned views | is the engine |
| B | darktable as a library (libdarktable / extracted pipeline) | Qt or Rust | is the engine |
| C | darktable-cli renders behind a Python/Qt prototype | PySide6 | background renderer |
| D | New Rust engine (decoding, scene-referred pipeline, GPU) | Rust (egui / iced / Slint) or Qt via cxx-qt | test oracle; selected algorithms ported |
| G | Build on GreyCard (Rust + Slint + WGSL, GPL-3.0, scene-referred Rec.2020, darktable/RawTherapee-derived; owner suggestion): G1 fork, G2 contribute upstream, G3 code source/reference | Slint | test oracle |
| F | Build on or learn from RapidRAW (Rust, Tauri, rawler, wgpu, AGPL-3.0; found by R1) | Tauri (webview) | test oracle |
| E | Hybrid "oracle-driven port": a Rust core holding the RAW pipeline and ChromaScope's colour intelligence | Rust or Qt | test oracle for the pipeline; ChromaScope Python is the oracle for colour intelligence |

## Oracle-driven porting (the method behind D/E)
1. Pin the oracles: a darktable release (darktable-cli with XMP sidecars) and the ChromaScope commit.
2. Port a module and write a differential test against the oracle on a fixture corpus, with an explicit per-module
   tolerance (ΔE_OK, max abs, p99).
3. A module is accepted only when it reproduces the oracle within tolerance; deviations must be documented and
   intentional.
4. GPL-compatible: ported darktable code stays GPL (LUMINEXIS is GPL).

## Work items
| ID | Type | Question it answers | Owner |
|---|---|---|---|
| R1 | research | Rust ecosystem: RAW decode, colour/ICC, GPU, UI, ML; licences, maturity, Windows | agent |
| R2 | research | darktable: modules needed for Phase 1 panels, size, dependencies, Windows build, library and CLI oracle | agent |
| S1 | spike | Rust: decode DNG/CR3 → demosaic → camera matrix → linear Rec.2020 → tone map → GPU preview; latency; compare with darktable-cli | after installs |
| S2 | spike | ChromaScope core slice in Rust (OKLab, wheel, hue histogram, relationship fit, one look applied), differential test against Python | after installs |
| S3 | spike | darktable-cli oracle harness: render the fixture corpus with pinned XMPs; repeatability | after installs |
| S4 | spike | Option A/B feasibility: build stock darktable on Windows (MSYS2); measure build time and blockers | after installs |
| S5 | spike | GreyCard: build on Windows, render the fixtures against the darktable oracle, inventory modules, layout, architecture and code size, assess quality and maintainability | agent |
| G | gate | Score A–E on colour fidelity, latency, Windows/macOS path, team fit, licence, effort to Phase 1 → ADR-001 | Opus |

## Gate criteria (measured, not asserted)
- Neutral and parity: S1/S3 renders agree within the stated ΔE on the corpus.
- Interactivity: p95 slider-to-frame latency at fit-to-screen on named hardware.
- Effort: estimated person-weeks to Phase 1 from the module inventory (R2) and ported LOC.
- Risk: build reproducibility on Windows, macOS path, licence findings.

## Measured so far (2026-12-13)
- **S3:** darktable-cli is a bit-exact repeatable oracle; CPU is the oracle, since OpenCL differs on isolated pixels
  only. A 24 MP render takes 5–7 s.
- **S4:**
  - darktable 5.6.2 builds from source in about 10 min (13 cold), bit-identical to the release.
  - **Option B was proven:** a small C stub drives the full pipeline headless through libdarktable, bit-identical to
    the oracle, in about 2 s. It has no stable API and is tied to the commit.
- **Measured size (darktable 5.6.2, non-blank, non-comment C):**

  | Part | Lines |
  |---|---:|
  | Phase 1 module set (31 modules, including their GUI code) | 49,029 |
  | `src/develop` (pipeline, blend, masks) | 40,319 |
  | `src/common` (partly needed) | 75,767 |
  | OpenCL kernels | 13,293 |
- **Emerging recommendation — "strangler" hybrid:**
  1. A Rust app with darktable's pipeline behind an FFI bridge from day one, giving complete, correct output.
  2. Replace modules one at a time with Rust and WGSL ports, each switched over only after passing a differential test
     against darktable.
  3. ChromaScope intelligence ported the same way (S2).
