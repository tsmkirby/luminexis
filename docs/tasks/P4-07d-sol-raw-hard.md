# P4-07d — Sol: highlights + RCD demosaic dossiers, and review of Luna's three (one batched call)

**Read:**
- `docs/tasks/P4-07-raw-side-breakdown.md`
- `docs/ports/raw-side-plan.md`
- `docs/ports/raw-side-map.md` (Haiku's map; verify its `[scan]` items)
- `docs/PORTING.md`
- the depth to match: your own reviews in `docs/ports/{sigmoid,exposure,colorequal}.md`
- Luna's open questions in `docs/tasks/P4-07bc-result.md`

## 1. New dossiers, with fixture plans in the `agx-fixtures.json` shape
- **`docs/ports/highlights.md`:**
  - **opposed first** (the default), then clip, segmentation (`hlreconstruct/segbased.c` and `segmentation.c`),
    laplacian and inpaint/LCH;
  - the ROI and tiling callback;
  - which modes have **no OpenCL path** (INPAINT and SEGMENTS fall through to the CLIP kernel, `highlights.c:649`);
  - the hazards.
- **`docs/ports/demosaic-rcd.md`:**
  - `rcd.c` (CPU at line 119, CL at 400): 112-px tiles, tile overlap and border handling, the PPG border pre-pass (126);
  - the `demosaic.c` dispatch (method selection 655–668), the zoomed-out `clip_and_zoom` path (701–707), and
    passthrough;
  - the X-Trans passthrough enum hazard (1027 and 1029 vs the test at 716–717).
  - Compiler lowering in the s4 DLLs: `libdemosaic.dll`, `libhighlights.dll` under
    `spikes/s4_dt_build/install/lib/darktable/plugins/`.
- **Fixture plans** for both, with:
  - the camera-RGB tap (`pre:colorin`) **and** the per-module taps;
  - synthetic CFA ramps, edges and fine-detail patterns (for maze and zipper);
  - blown highlights of several colours;
  - all the corpus cameras.

## 2. Review Luna's three dossiers
Append `## Sol review (2026-12-14)` to `docs/ports/{rawprepare,temperature,colorin}.md`, in your P3-03 format: the
verdict, numbered corrections with file:line evidence, and the missing fixture cases. Answer Luna's four open questions,
editing the fixture JSONs where they are wrong or missing cases.

**Rules:**
- No git.
- Write only the files above and `docs/tasks/P4-07d-result.md` (a one-screen summary: the verdicts and the riskiest point
  per module).
- Everything else is read-only.
