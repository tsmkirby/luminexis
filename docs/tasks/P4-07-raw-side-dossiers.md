# P4-07 — RAW-side track: source dossiers + fixture plans (Sol, one batched task)

**Why.** ADR-002, as amended: total efficiency, with the RAW side going native **in parallel** with the editing pipeline.
The RAW side (decode → linear Rec.2020 working space) sets how fast a photo opens, how fast you can switch photos, and
full export time.

**Scope** (darktable 5.6.2, `spikes/s4_dt_build/src/src/`, read-only; the modules are in default pipe order):
- `iop/rawprepare.c`;
- `iop/temperature.c`;
- `iop/highlights.c`, with every mode: clip, inpaint opposed (the default), segmentation, laplacian; the
  `common/`/`iop/hlreconstruct/` helpers;
- `iop/demosaic.c` and `iop/demosaicing/*`, **RCD first** (darktable's default for Bayer), then PPG, AMaZE, VNG4, dual,
  and Markesteijn for X-Trans;
- `iop/colorin.c`: the camera matrix path to linear Rec.2020, the ICC/lcms2 fallback, and `common/iop_profile.c`.

**Read:**
- `docs/PORTING.md`
- `docs/ports/sharpen.md` and `docs/ports/sigmoid.md` (the expected depth, including compiler lowering seen in the
  compiled s4 objects)
- `docs/tasks/P3-07b-result.md` (your own GreyCard RAW-side review: each departure noted there is a point to verify on
  the darktable side)
- `docs/SOURCING.md`
- `docs/tasks/P3-04-inventory.md`
- `docs/tasks/P1-02-result.md` (decode matrix, crops, black and white levels)

## For each module, write `docs/ports/<module>.md` covering
1. **Call graph,** with file:line references and LOC.
2. **commit_params and process,** for every mode.
3. **Data layout and size.**
4. **Numerics,** including compiler lowering.
5. **Neighbourhood behaviour:** ROI expansion and tiling.
6. **CFA phase handling** after crop.
7. **The OpenCL kernel's differences from the CPU path.**
8. **The ranked hazards.**

**And a fixture plan**, `docs/ports/<module>-fixtures.json`, in the same shape as P4-03 (`{case, params, note}`). It
must be precise enough for DeepSeek to capture without reading C, and include:
- **the taps:** the camera-RGB boundary (before colorin) and the working-RGB boundary (after colorin), so that matrix
  differences cannot mask demosaic differences;
- **the corpus cameras:** the Nikons, the Leica DNG and the Canon CR3;
- **synthetic CFA phase ramps;**
- **odd crops.**

**Also write `docs/ports/raw-side-plan.md`** (at most 1 page):
- the port order;
- the decode strategy: upstream rawler behind a per-format parity gate, with darktable's decoder as the fallback;
- the camera colour data strategy: whose matrices and white levels, and how they are verified;
- the GPU plan per stage, referencing GreyCard's WGSL files as a guide only;
- an effort estimate.

**Rules:**
- No git.
- Write only the new `docs/ports/*` files and `docs/tasks/P4-07-result.md`.
- Everything else is read-only.

**Deliverable.** `docs/tasks/P4-07-result.md`: a one-screen summary.
