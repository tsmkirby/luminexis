# Phase 0 spikes: specs (each spike writes `docs/phase0/<ID>-result.md` with measurements)

Common rules:
- Work only in `C:\Dev\LUMINEXIS\spikes\<id>`. ChromaScope is read-only (import or run it, never edit).
- Hash every fixture before and after: originals never change.
- Run headless; never open windows on the desktop.
- Record exact tool versions and hardware: RTX 4090, Windows 11.
- Fixtures (read-only):
  - `C:/Users/tsmki/AppData/Local/Temp/claude/ff880137324c2f54/b3604184-b6e5-4642-8a0b-9a7b4f1e0e71/scratchpad/raw_dl/leica_m10.dng`
  - `.../raw_dl/canon_r6.cr3`
  - `C:/Dev/ChromaScope/tests/data/astronaut.png`

## S3 — darktable-cli oracle harness (Python, in `spikes/s3_oracle`)
- Render each RAW fixture with darktable-cli at the stock defaults and with three pinned XMPs: exposure +1 EV,
  color balance rgb saturation +25%, and the stock rendering (sigmoid or filmic, whatever the default is).
- Output 32-bit float TIFF in linear Rec.2020, and 16-bit sRGB TIFF.
- Measure:
  - repeatability: render twice, report the maximum absolute difference;
  - CPU vs OpenCL difference;
  - render time.
- Deliver `oracle.py render(raw, xmp, out_profile) -> ndarray`, reused by S1 and S4.

## S2 — ChromaScope core slice in Rust: the oracle-driven method demo (in `spikes/s2_chroma_rs`)
- **Port to a Rust library crate:**
  - sRGB↔linear, XYZ, OKLab, OKLCh;
  - the standard-wheel mapping (`oklab_to_wheel` / `wheel_to_oklab`);
  - the chroma-weighted 360-bin wheel histogram;
  - the six relationship fits (score and best rotation);
  - 17³ LUT apply (trilinear, colour-only, lightness kept).
- **Read the Python source** in `C:/Dev/ChromaScope/chromascope/{color,harmony,looks}` and treat it as the
  specification.
- **Differential tests:** a Python script exports fixture inputs and the oracle outputs (`.npy`) by importing
  ChromaScope read-only. A Rust test compares against them:
  - colour transforms: max abs 1e-5;
  - histogram: L1 1e-6;
  - fit score: 0.05;
  - rotation: 0.5°;
  - LUT apply: max 1/255.
- Report LOC ported, timings against Python, and every mismatch with its cause.

## S1 — Rust RAW pipeline slice (in `spikes/s1_raw_rs`)
- **Pipeline:** decode the DNG and CR3 (crate chosen from R1) → black/white levels → white balance → demosaic
  (a simple bilinear or the best available crate) → camera matrix → linear Rec.2020 f32 → exposure → one tone mapper
  (port sigmoid from darktable as the oracle) → sRGB output.
- **Comparison:** against S3's darktable-cli renders with the matching XMP. Report ΔE_OK median/p99 and explain the
  differences (demosaic, highlight handling, tone mapper).
- **GPU:** the exposure + tone-map stage as a wgpu compute shader. Measure the time to re-render at 1600×1067 after a
  slider change (p50/p95), offscreen.

## S4 — darktable from source (options A and B), in `spikes/s4_dt_build`
- Follow the official Windows (MSYS2 UCRT64) build for the pinned stable tag.
- Record:
  - the dependency install commands;
  - build time;
  - success or blockers;
  - the size of the output.
- Run `darktable-cli` from the source build on one fixture and diff it against the installed release (S3).
- **Option B question:** can libdarktable's pipeline be called headless from a small C program (`dt_init` without a
  GUI, then pixelpipe processing)? Answer it with a working stub or a concrete blocker.

## S6 — Rust → libdarktable bridge: the day-one engine of the "strangler" hybrid (Grok, `spikes/s6_dt_bridge`)
Goal: prove a Rust application can drive darktable's full pipeline in-process, get the float buffer back, and later
swap individual modules for Rust ports.

- **Starting point:** spike S4. `spikes/s4_dt_build` holds darktable 5.6.2 built from source (MSYS2 UCRT64, `install/`).
  The C stub `stub/dt_stub.c` already renders headless and bit-identical to the oracle via `dt_init(...)` and
  `dt_imageio_export_with_flags` (read docs/phase0/S4-result.md).
- **Tasks:**
  1. **C shim.** Build a small C shim library (`dtbridge.dll`) over libdarktable, exposing a minimal stable C ABI:
     - `dtb_init(datadir, configdir, cachedir)`;
     - `dtb_load(path) -> image id`;
     - `dtb_apply_xmp(id, xmp_path)`;
     - `dtb_set_param(id, module, field, value)`, at least exposure.exposure and sigmoid contrast, via darktable's
       introspection or params structs;
     - `dtb_render(id, max_w, max_h, out_ptr, out_len) -> w, h` (linear Rec.2020 RGBA f32);
     - `dtb_shutdown()`.

     Build it with the MSYS2 UCRT64 toolchain against the S4 build.
  2. **Rust crate.** Create `dt_bridge` (bindgen or hand-written `extern "C"`), plus a CLI example. It renders both
     fixtures (copies only; isolated config and cache dirs), compares them against the oracle
     (`spikes/s3_oracle/oracle.py`; the target is bit-identical or max abs 1e-6), and measures:
     - init time;
     - first render;
     - re-render after `dtb_set_param` exposure changes at 1600 px wide (p50/p95 over 50 changes).
  3. **Module seam.** Show (or precisely document the blocker for) a seam where one module could be replaced by Rust:
     disable darktable's exposure module in the history and apply exposure in Rust on the bridge's output. Compare
     the result against darktable-with-exposure.
- **Deliverables:** code, `docs/phase0/S6-result.md` (what works, numbers, ABI, build steps, blockers, risks: GTK link,
  singleton `dt_init`, DLL placement, commit pinning).
- **Rules:** never open windows; never modify ChromaScope, the fixtures or the S4 tree (copy what you need); no git
  operations.
