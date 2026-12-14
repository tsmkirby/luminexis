# P2-05 result: persistent, cached preview pipe in the darktable bridge

Outcome: done. `preview_render` is bit-identical to `render` at the same Fit size in every tested state, and an
exposure-only change costs about 22 ms at 800 px and 41 ms at 1600 px (was about 170-200 ms through `render`).

## What was built
Shim (`luminexis/crates/lx-dtbridge/c/dtbridge.{c,h}`), additive; `dtb_render*` untouched:
- `dtb_preview_open(id, max_w, max_h)`, `dtb_preview_render(id, out, out_len, &w, &h, revision)`, `dtb_preview_close(id)`,
  plus `dtb_preview_stats` (cache hits/tests/runs/last revision) and `dtb_trace_pipe(on)` (darktable's own `-d pipe` trace).
- The preview is bound to the cached `g_dev` (the develop that `set_param`/`add_module`/`set_enabled` already edit), so
  there is no history copying. One `dt_dev_pixelpipe_t` is kept: `init_cached(entries=40, fraction=4)`, `type = EXPORT`,
  levels RGB|FLOAT, ICC lin Rec.2020 / relative colorimetric, input = the `DT_MIPMAP_FULL` buffer (held until close).
- Per render: `dt_dev_pixelpipe_synch_all` (re-commits history; unchanged pieces get the same hash), `get_dimensions`,
  the same scale / `distort_backtransform_plus` logic as `dt_imageio_export_with_flags`, finalscale disabled,
  `dt_dev_pixelpipe_process_no_gamma` (non-high-quality path = early downscale, same as `dtb_render` for Fit sizes), copy of `pipe->backbuf`.
- Why `type = EXPORT` still caches: `process()` sets `nocache = dt_pipe_is_image(pipe)`, and that tests the separate IMAGE flag, not
  EXPORT. The export function never caches only because it builds the pipe with 2 cache lines (`DT_PIPECACHE_MIN`) and throws it away.
  Keeping EXPORT type is what makes the output identical (module code and cache hash depend on pipe type).
- `dev_close()` (develop switch, `apply_xmp`) tears the pipe down; `preview_render` rebuilds it lazily. Only one image holds a preview
  (the shim has one develop); opening another image's preview replaces it. Changing the size reopens.
- Rust (`lx-dtbridge`): `Engine::preview_open(id, max_w, max_h)`, `preview_render(id, RenderSize::Fit(w,h))` (opens/reopens on demand,
  `Full` rejected), `preview_close(id)`, `preview_stats(id) -> PreviewStats`, `preview_trace(bool)`. `PreviewStats` is exported.
  `revision` is an internal monotonic counter passed to the shim.
- Deployed only `dtbridge.dll` (46993 bytes) to `luminexis/runtime/darktable/bin/`; `dll-manifest.txt` size and `total_bytes`
  (341979482) patched. `stage_runtime.ps1` not run. Built with `build_shim.sh` (MSYS2 UCRT64).

## Parity (tests `preview_parity_nikon`, `preview_parity_leica` in `tests/bridge.rs`)
Steps per file and size (800 and 1600): after load; exposure +1; `add_module(toneequal)` with whites +0.6 / shadows -0.5; exposure back to 0
and whites back to 0; toneequal disabled; exposure -1.5. Each compares `render` (fresh pipe) against `preview_render` (kept pipe), all four channels.

Result: max abs diff 0, mean 0, 0 differing floats in all 24 comparisons (Nikon D750 NEF 800x534 / 1600x1069; Leica M10 DNG 800x533 / 1600x1066).
No scaling-path or demosaic difference arises: both use the same non-hq early-downscale path and the same pipe type. The test also checks
original sha256, length, mtime, directory listing and absence of a sidecar after the run.
Full `cargo test --release -p lx-dtbridge -- --test-threads=1`: 11 passed. Workspace builds (lx-app untouched).

## Timing (`examples/bench_preview.rs`, release, i9-13900K, CPU, 20 exposure changes per size; nearest-rank percentiles)
| file | size | preview_render p50 / p95 | `render()` p50 / p95 | set_param p50 | first preview (cold) |
|---|---|---|---|---|---|
| Nikon D750 | 800 | 22.2 / 24.1 ms | 167 / 182 ms | 0.5 ms | 154 ms |
| Nikon D750 | 1600 | 40.4 / 50.8 ms | 176 / 187 ms | 0.4 ms | 154 ms |
| Leica M10 | 800 | 21.7 / 24.7 ms | 190 / 196 ms | 0.5 ms | 179 ms |
| Leica M10 | 1600 | 41.6 / 47.2 ms | 198 / 208 ms | 0.4 ms | 196 ms |
So the p95 <= 150 ms slider budget of P2-04 is met with margin (about 25 ms interactive, about 50 ms full Fit 1600). Render time now scales with size.

## Cache hit confirmed
After 21 runs: 20 hits over 125 lookups (one hit per warm run, none on the cold run). Trace of one exposure change (both files, both sizes):
`cache HIT demosaic`, then `process` only for exposure, colorin, channelmixerrgb, sigmoid, colorout. rawprepare, temperature, highlights, demosaic are not run.
(Full traces are in the example's stdout when run with `-- <raw>`.)

## Notes and limits
- Memory: the cache holds up to 40 module outputs (about 500 MB at 800 px, about 1.2 GB at 1600 px for a 24 MP raw, including full-resolution raw-domain lines
  that are written but never read after the first render). `fraction=4` makes darktable trim the oldest lines if cache exceeds 1/4 of available memory;
  trimming only costs speed, not correctness. A later tuning could free the pre-demosaic lines.
- A change to an early module (white balance, highlights) recomputes from that module on; only the cost differs, not the output.
- Opening a preview, then loading another image, replaces the preview of the first (single develop). The old preview must be reopened (lazy on next render).
- The lx-app agent can switch `render_frame` to `Engine::preview_render(id, RenderSize::Fit(..))`; for `Full` frames keep `render`.
- Run dtbridge tests with `--test-threads=1` (shared develop).
