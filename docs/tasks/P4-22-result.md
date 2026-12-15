# P4-22 result: toneequal and channelmixerrgb oracle fixtures

Status: done, **every planned case captured, none dropped**. No git, no GUI; edits only in `tools/module_oracle/`
(`c/dtbridge.{c,h}`, new `src/bin/p422.rs`), writes only under `ports/fixtures/{toneequal,channelmixerrgb}/`
(git-ignored). Originals unchanged: `p422` hashes the Z 6 II NEF before and after every run
(`1b67d158…621030`, asserted at startup, equal to P4-15's) and prints `originals unchanged: true`; the Leica
(`26be5e06…325f95e`) is the synthetic host. `plan.rs`/`rawplan.rs` untouched.

**Harness.** New `src/bin/p422.rs`: `capture|opencl|det|verify|validate|clean|one`. Bridge: `dtb_init_ex` (OpenCL
switch), `dtb_opencl_state`/`dtb_opencl_device`, `dtb_process_direct_prof` (profile derivation + `use_opencl` +
`cl_state`), `dtb_pipe_profiles`, `dtb_set_params_blob`/`dtb_get_params_blob`, `dtb_legacy_params`,
`dtb_module_version`, `dtb_chroma_from_temperature`. These measured facts drove it:
- **One process per case.** `dt_init` is a singleton and both modules keep file-static state; batched, toneequal
  hung, while each case alone terminates in ~1 s. `capture` spawns `one <module> --case X` with a deadline (status
  in `work/p422_isolated_status.txt`), and a `det`/`verify` parent never opens the library — two processes on one
  config dir gave an intermittent `0xC0000374`.
- **channelmixerrgb's `process()` dereferences `input_profile->matrix_out`** (channelmixerrgb.c:2147), absent from
  a colorin-less scratch pipe, so `derive_profiles` runs colorin's own `commit_params` (colorin.c:1573-1576).
- **`modify_roi_in` stores toneequal's radius** and the pipe, not `process()`, calls it (toneequal.c:1178-1193);
  `commit_dump_ex` now makes that call, so the piece dumped is the one `process()` saw (radius 5 at the default, 31
  at `blending 100` × scale 0.25 — not the 0 commit leaves). **`chroma.wb_coeffs` is filled only by temperature's
  `commit_params`** (temperature.c:704-726); left at 1.0, channelmixerrgb's CAMERA path takes the no-op branch
  (channelmixerrgb.c:626-644). `chroma_before_process` is now the real as-shot `1.7265625/1.0/1.3359375`.

**Counts.** toneequal 16/16 planned, 22 JSONs, 90 files, 22.26 MB; channelmixerrgb 30/30, 49 JSONs, 149 files,
0.42 MB. **Total 46/46, 71 JSONs, 239 files, 22.68 MB.** 71 from 46 because two plans ask for a sweep and each
variant is its own capture: `none-and-luminance-estimators` → estimators 0–6 (+6); `cpu-opencl-parity` → 5
adaptations × clip on/off (+9 as CPU+OpenCL halves), so 10 of the 71 are `__opencl`.

**Directives now driven.** `$profile: "raw-camera-wb"` (NEF with its loaded history, only the case's native fields
overlaid); `$backends` (same case twice, each backend its own process, reset piece); channelmixerrgb's six
`float[4]` arrays lane by lane through darktable's setter (the only interface a `float[4]` member exposes); `$legacy`
(packed little-endian struct → the module's own `legacy_params()` → return, size, version, bytes, then pixels from
the migrated blob); `$tile`/`$compareFullFrame`.
**Not captured: none.** `bad-feathering-zero` was expected to be non-terminating; measured it returns (the fast
filters clamp the radius to ≥1) with finite output, so it is a fixture — the only refused params would be an
out-of-range `method`/`details`, and no plan case has one. **Clamping: 0 fields**: `validate` compares every
requested scalar with the committed piece (71/71) and checks derived values against their derivation
(`blending→/100`, `feathering→1/p`, boosts→`exp2`, `gamut→1/p`, `MIX` rows ÷ row sum under `normalize_*`) — all match.

**Determinism.** `det`: 5 cases per module, each twice from cold processes — 10/10 byte-identical and equal to the
fixture on disk (the five include the NEF as-shot case). `verify`: all 46 cases twice, 92 cold captures,
**0 differ**, legacy migrations included. The 10 OpenCL halves need the runtime up so they sit outside `det`;
re-captured separately, 10/10 identical across two cold runs.

**Findings recorded.** (1) toneequal seams: 0/12 halo runs bitwise-equal, worst |Δ| 4.34e-3, unchanged at halo
0/4/8/16/32 and only 3.39e-4 at 48 — both causes are in the source: the radius comes from `piece->iwidth/iheight`
(toneequal.c:1178-1193) and the guided filter downsamples by a fixed 4 with bilinear resampling
(`fast_guided_filter.h:284-306`), so a pixel's mask depends on that buffer's size and phase; no tolerance asserted.
(2) OpenCL is not bit-identical to CPU: 10 adaptation × clip pairs on the RTX 4090 (CUDA, OpenCL 3.0), worst |Δ|
1.31e-6, mean ~1e-7, 0/10 identical; device, flags and `delta_vs_cpu` sit in each JSON. (3) Z 6 II as-shot is
illuminant 6 (BB), 4075.5 K, x/y 0.3777/0.3755; CONTROLS.md's 4833.9 K / 0.3502 / 0.3550 is a **Nikon D750** NEF
(`CONTROLS.md:198`) — same selector, different chromaticity, per-image. (4) `D65coeffs[3] = +inf`,
`as_shot[3] = 0.0` here; every non-finite value is a bit pattern. cat16-special-pixels keeps 7 NaN / 1 +Inf / 1 −Inf
and passes alpha through; `lut-boundaries-and-alpha` keeps a −0.0.

**Commands** (`tools/module_oracle`; bridge via MSYS2 as P4-04, then `cargo build --release --bin p422`):
`p422 clean` → `capture` → `opencl` → `det` → `verify` → `validate`; logs `work/p422_<module>_<case>.{log,err}`,
reports `work/p422_{capture,opencl,det,verify,validate}_*.txt`. Not covered: masks/blending, tiling, multi-instance,
the AI/detect modes (`AI_ACTIVATED` is off in s4).
