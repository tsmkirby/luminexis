# P2-03 result: bridge add_module + lx-semantic baseline/neutral/engine tests

## Bridge
- Shim source of truth: `luminexis/crates/lx-dtbridge/c/dtbridge.{c,h}` (already inside luminexis; no spike copy needed). Built by
  `crates/lx-dtbridge/build_shim.sh` (MSYS2 UCRT64) to `crates/lx-dtbridge/build/dtbridge.dll`. **The runtime loads
  `luminexis/runtime/darktable/bin/dtbridge.dll`**. I rebuilt and copied only that DLL (39445 bytes) and patched its size and the total in
  `dll-manifest.txt`, instead of rerunning `stage_runtime.ps1` (it deletes the whole runtime while lx-app may be using it). A full restage gives the same result.
- `tools/module_oracle/c/dtbridge.{c,h}` is a separate fork (P1-03 indexed-field and P1-08 profile patches) and does not feed the runtime.
  I added the identical `dtb_add_module` to its source for consistency; **not rebuilt**.
- New C export `dtb_add_module(id, module)`: finds the module in `g_dev.iop` (multi_priority 0), resets params to `default_params`, calls
  darktable's `dt_dev_add_history_item_ext(dev, m, TRUE, TRUE)`, then `dt_dev_write_history`. Pipe position is the module's `iop_order`.
  No-op if already in history; error "unknown module" otherwise.
- Rust: `Engine::add_module(id, module) -> Result<(), Error>` (`Req::AddModule`, `Bridge::add_module`). Additive; the whole workspace builds, lx-app included.

## Finding that shapes the semantic layer
A neutral render after add is **not bit-identical**: toneequal at all-zero bands differs from the pre-add render by max 6.7e-3 (mean 1.2e-4;
sum-of-gaussians ripple in `pixel_correction`), colorbalancergb by mean 5e-7, max 2.9e-2 on the most saturated pixels (perceptual-space round trip).
Render repeatability of the same state is exactly 0, so the tolerance is not "within repeatability". Disabling the added modules gives a render
bit-identical to the original, so **neutral = module disabled** (consistent with decision 6). The bridge test bounds the default-param difference
(< 5e-2), asserts disabled == baseline bit for bit, asserts params back to default == default render, and checks set/get round trips. Originals: sha256, length, mtime unchanged, no sidecar.

## lx-semantic
- Decision 4: `SemanticState::baseline` (`baseline.exposure` plus every owned field) read via `capture_baseline(|m, f| engine.get_param(id, m, f).ok())`.
  Test NEF: exposure reads 0.7 (f32). Contrast scales the loaded sigmoid value. `as_shot_xy` is captured too.
- Decision 6: `compose()` writes only fields owned by non-neutral controls (neutral = empty, incl. channelmixerrgb; Auto without estimate too).
  `compose_restoring(&mut applied)` re-emits the baseline for fields written earlier and neutral again; `compose_all()` keeps the old full list.
  `illum_fluo` and `illum_led` added to `FIELDS` so they restore. Caller protocol: enable `required_modules()`, disable added modules that become neutral.
  The P2-02 exception (neutral WB wrote illuminant 10 vs loaded 6) is gone.
- Existing tests adapted to the new contract (neutral empty; full lists use `compose_all`; exposure reset uses `compose_restoring`). No tolerance weakened, no test deleted.
- New unit test `baseline_is_read_not_assumed_and_restore_is_exact`.
- New `tests/engine_controls.rs` (real engine, Nikon NEF): neutral apply is bit-identical and adds no modules; Exposure and WB change-then-reset are bit-identical to
  load and the channelmixerrgb fields return exactly; Highlights/Shadows/Whites/Blacks/Vibrance/Saturation each: neutral after use bit-identical, effect strictly
  monotonic and in the expected direction across -100/-50/+50/+100 (scene and display).
- `cargo test -p lx-semantic -p lx-dtbridge -- --test-threads=1`: all pass.

## Measured effect sizes (calibration data; weights NOT retuned; full table in `docs/ui/CONTROLS.md`)
Mean EV change in a scene-luminance region, at +100 (scene): Highlights +0.59 (main band 0.75), Shadows +0.46 (0.75), Whites +0.80 (0.65/1.0),
Blacks +0.155 (0.4-0.8, weakest). After sigmoid: Highlights +0.60, Shadows +0.65, Whites +0.44 (shoulder), Blacks +0.19. Chroma proxy at +100/-100:
Vibrance +70%/-82%, Saturation +83%/-94%. Signs symmetric within about 10%. One image.

## Notes
- Regions must be absolute scene EV bands. Output-luminance quantile bands failed on this dark image (Highlights looked inverted).
- The tap `pre:<op>` runs `<op>` itself, so scene taps use `pre:channelmixerrgb`, not `pre:sigmoid`.
- Tests share one engine per binary; run with `--test-threads=1` when running whole packages (the new file serialises itself).
