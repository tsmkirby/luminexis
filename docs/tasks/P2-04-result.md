# P2-04 result: slider latency (progressive preview) and keyboard/wheel/pointer

Outcome: the p95 <= 150 ms budget is NOT met. The progressive-preview machinery is built, gated and tested, but a
render costs about 200 ms at any size, so interactive frames do not get faster. The cause is in the bridge (no
persistent pipe); the fix is a larger bridge change, written up below and not attempted (P2-03 owns lx-dtbridge).
No lx-dtbridge, lx-semantic, ports/ or spikes/ file was touched.

## Built (lx-app only)
- `RenderReq.full` and `Frame.full`. While a slider is dragged, `exposure_live` sends a reduced interactive render
  (long edge `LX_INTERACTIVE_PX`, default 800; shown scaled up by the canvas `contain` fit). Release (`exposure_commit`) or
  120 ms idle sends the full Fit 1600 frame. The idle clock starts when an interactive frame is shown and never fires
  while a render is outstanding (`controller.rs`, `IDLE_FULL`).
- Revision IDs still gate both kinds: one monotonic counter; a frame is shown only if newer than the last shown, so a late
  interactive frame never replaces a newer full one. Queued renders coalesce to the newest as before.
- `--bench-latency` now reports first-visible (interactive) and full-quality latency, with frame sizes. Per-frame log lines
  carry `interactive|full WxH`.

## Measurements (i9-13900K, CPU darktable, 20 drags, software-rendered 1920x1080 window)
Interactive size sweep, input -> first visible frame, p50 / p95 ms:
| long edge | frame | p50 | p95 |
|---|---|---|---|
| 1600 (= full) | 1600x1069 | 232 | 248 |
| 1200 | 1200x802 | 223 | 286 |
| 1000 | 1000x668 | 226 | 287 |
| **800 (default)** | 800x534 | **213** | **223** |
| 640 | 640x427 | 215 | 225 |
| 480 | 480x320 | 213 | 221 |

Default (800), final numbers:
- slider input -> first visible frame (800x534): p50 213 ms, p95 223 ms.
- slider input -> full-quality frame (1600x1069), drag held until the interactive frame showed, then release: p50 452, p95 464 ms (two renders in series).
- release -> full-quality frame: p50 238, p95 245 ms.
- Before this task (full-only): p50 210, p95 270 (P2-01). The only gain is a tighter tail (p95 270 -> 223) and about 20 ms less app time; nothing near 150.

Render time is flat from 1600 down to 480 px, so no size meets the budget. A 25x cheaper frame would not help.

## Pipeline cache: not hit (confirmed by reading the code)
- `spikes/s6_dt_bridge/c/dtbridge.c`, `dtb_render_filter` calls `dt_imageio_export_with_flags`. That builds its own develop and
  a fresh pixelpipe for every call (S6-result.md line 114 says the same). darktable's module-hash cache lives inside a
  pipe, so it is thrown away each render. Only `dt_dev_write_history` and the cached `g_dev` for `set_param` are reused.
- Also visible in the numbers: cost is independent of output size, so it is dominated by the per-render RAW decode,
  rawprepare, demosaic and the other full-resolution stages, which a persistent pipe would run once.

### Proposed bridge change (not done)
Needs new C in the shim (`spikes/s6_dt_bridge/c`, rebuilt) plus additive `ffi.rs`/`engine.rs` entries, which collides with P2-03:
1. `dtb_preview_open(id, max_w, max_h)`: build one `dt_dev_pixelpipe_t` from the cached `g_dev` (`dt_dev_pixelpipe_set_input`,
   `dt_dev_pixelpipe_create_nodes`, `dt_dev_pixelpipe_synch_all`) at the preview size and keep it per image.
2. `dtb_preview_render(id, out)`: `dt_dev_pixelpipe_synch_all`/`synch_top` after history edits (changed hash invalidates only
   exposure and later modules), `dt_dev_pixelpipe_process`, copy `pipe->backbuf` to the caller, same Rec.2020 output
   profile as the export path. Output must stay bit-identical to `dtb_render` at the same size; verify against it.
3. Rust: `Engine::open_preview(id, size)` / `render_preview(id)`; lx-app swaps `render_frame` to it for both frame kinds.
Expected: stages before exposure reused, so a slider move should cost roughly the exposure-and-later stages plus encode.
Not yet measured; this is the next task once P2-03 lands.

## Open list from P2-01
- Arrow keys: the slider is a focus scope (click or Tab-less click focuses it; 2 px underline shows focus). Left/Right = +-0.05 EV,
  Shift x10, Alt x0.1; live on press, history entry on key release. Step is the `step` property of `ParamRow`.
- Scroll wheel adjusts only while the slider has focus (one notch = one step, same modifiers); otherwise ignored.
- Synthetic pointer test `tests/pointer.rs` works with Slint's software window (`WindowEvent` pointer/key/scroll through
  `Headless`): drag, Alt-fine, arrow keys, Shift/Alt arrows, wheel with and without focus, double-click reset. All pass.
- Bug found and fixed by that test: a plain click committed `drag-value` on release AFTER Slint's `double-clicked` fired
  (Slint calls `double-clicked` before the Up pointer-event), overwriting the reset. Release now commits only if the pointer moved.
  The double-click reset in P2-01 was therefore broken in the real UI.
- Test note: Slint counts clicks on the platform clock, which advances only in `update_timers_and_animations`; the test sleeps 600 ms and updates it before the double-click. Slint's platform is process-global, hence a separate test binary.

## Run / test
- `lx-app --bench-latency` (offscreen); `LX_INTERACTIVE_PX=<n>` to sweep.
- `cargo test --release -p lx-app`: 8 unit + screenshot + pointer pass.
- `cargo test --workspace` shows 2 failures in `lx-semantic/tests/bridge.rs` (`neutral_matches_loaded_defaults_on_raw`,
  `exposure_plus_one_ev_doubles_linear_mean`). I did not touch lx-semantic or lx-dtbridge; likely P2-03's work in progress. Not investigated.
