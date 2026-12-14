# RAW-side plan: decode and camera data (P4-07e, Opus, 2026-12-14)

**Goal (ADR-002, total efficiency).** Make RAW → linear Rec.2020 native Rust and GPU-accelerated, so that opening,
switching and exporting are fast. The bridge then stays only as a test oracle.

**Sources:**
- `docs/ports/raw-side-map.md` (Haiku, 07a)
- `docs/tasks/P3-07b-result.md` (Sol's GreyCard RAW-side review)
- `docs/tasks/P1-02-result.md` (decode matrix)
- `docs/SOURCING.md`

## 1. Port order (each stage gated against darktable at its own tap)
1. **rawprepare** (945 LOC): levels, crop, CFA phase after crop, gain maps. Small, per-pixel, so it is the first native
   stage.
2. **temperature** (2250 LOC): white-balance gains and presets; `_find_coeffs` and the bogus-daylight fallback.
3. **highlights** (1355 + 3484 LOC): **opposed first** (the default), then clip, then segmentation and laplacian.
   - INPAINT and SEGMENTS have no OpenCL path (they fall through to the CLIP kernel, `highlights.c:649`). Our GPU twin is
     therefore new work, not a port of a darktable kernel.
4. **demosaic, RCD first** (`rcd.c`, 573 LOC: CPU at line 119, CL at 400, 112-px tiles, a PPG border pre-pass at 126).
   Then PPG, VNG4, AMaZE, dual and Markesteijn.
   - AMaZE, LMMSE and dual have no CL path (`demosaic.c:1426-1437`), so for those GreyCard's WGSL (`amaze.wgsl`,
     `dual.wgsl`) is the only GPU reference.
   - Hazard to check (07a): the X-Trans passthrough enums 1027 and 1029 are not in the passthru test at
     `demosaic.c:716-717`.
5. **colorin** (2090 LOC): the **matrix path first** (`process_cmatrix` → fastpath, proper or blue-mapping). The lcms2
   fallback comes after, behind our own lcms2 binding.

Taps: camera RGB (pre-colorin) **and** working RGB (post-colorin) for every fixture, so a matrix difference cannot mask a
demosaic difference.

## 2. Decode strategy
- **Rust decoding uses upstream `rawler`** (LGPL-2.1, used as a library dependency; review the LGPL obligations before
  release). It sits behind a LUMINEXIS-owned adapter, **promoted per format** only after it passes a parity gate against
  darktable's decode on the same file:
  - the same sensor dimensions, CFA phase, black/white levels, crop and WB;
  - a bit-identical mosaic where the definitions agree.
- **darktable's decoders (rawspeed, LibRaw) stay as the fallback** for any format not yet promoted, through the bridge,
  until rawler covers it.
- P1-02 baseline: rawler and darktable both decode 9 of 10 corpus files. Neither decodes the Nikon Z8 high-efficiency
  NEF. White levels differ on the Z9 (15520 vs 15892), and crop conventions differ, so the gate must reconcile both.
- **Not promised:** Nikon HE/HE* (TicoRAW/JPEG XS). GreyCard's experimental fork path stays out until clean upstream
  support and clearance exist.
- **Corpus gap:** add CC0 Sony ARW, Fujifilm RAF (X-Trans), OM ORF and Panasonic RW2 before claiming those formats.

## 3. Camera colour data
- **darktable's sources:**
  - rawspeed's `cameras.xml` (1,391 cameras, 732 KB), handed off at `imageio_rawspeed.cc:220,272`;
  - LibRaw's `colordata.cpp`.
  - There is no `adobe_coeff.c` in this tree.
- **GreyCard's sources:** black and white levels from rawler (`rawler_backend.rs:1867-1873`), matrices via
  `calibrations_of` (2199). `rawcolor` only solves WB and CAT.
- **Policy:**
  - Use the camera's own metadata when it is authoritative: DNG ColorMatrix/ForwardMatrix, the maker's WB.
  - Otherwise use one **LUMINEXIS camera table**, generated from rawler's and darktable's data with each entry's source
    recorded. Where the two disagree, darktable's value wins while darktable is the oracle, and the disagreement is
    logged.
  - This table is also the **camera-characterization layer** of rendering profiles (`docs/design/RENDERING-PROFILES.md`),
    so it has to be clean and versioned.
- **Verification:** compare the camera-RGB and working-RGB taps per corpus camera against darktable. Any matrix or white
  difference shows up as a uniform per-channel ratio, which separates it from demosaic differences.

## 4. GPU plan
Every stage gets a WGSL twin, tested against its CPU reference:
- **per-pixel** (rawprepare, temperature, the colorin matrix path): trivial;
- **neighbourhood** (highlights opposed/segmentation, the demosaics): GreyCard's `rcd.wgsl`, `amaze.wgsl`, `vng4.wgsl`,
  `dual.wgsl`, `xtrans.wgsl`, `ca.wgsl` are **references only** (`SOURCING.md` tier 3), and the darktable CL kernels
  where they exist.

The whole RAW side runs once per image, and the result is cached for the editing pipeline (split pipe, ADR-002).

## 5. Effort (rough, engineer-days including fixtures and a WGSL twin)
| Stage | Days |
|---|---|
| rawprepare | 3–5 |
| temperature | 3–5 |
| highlights opposed (+ others) | 6–10 (+5–9) |
| RCD (+ the other demosaics) | 6–9 (+25–40) |
| colorin matrix (+ lcms2) | 5–9 (+3–5) |
| rawler adapter and per-format gate | 8–14 |
| camera table | 3–5 |

Run with the tiered agent split in `docs/tasks/P4-07-raw-side-breakdown.md`.
