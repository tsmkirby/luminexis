# P2-02 result: lx-semantic

## Decisions needing Opus confirmation
1. **BLOCKER for tone and colour controls:** `lx-dtbridge` `set_param/get_param/set_enabled` only act on modules already in the image history. On a freshly loaded NEF the history is rawprepare, demosaic, colorin, colorout, gamma, temperature, highlights, channelmixerrgb, exposure, flip, sigmoid. `toneequal` and `colorbalancergb` are NOT present ("module not in history"), so Highlights/Shadows/Whites/Blacks/Vibrance/Saturation compose correctly but cannot be applied or verified on the engine yet. Need an `Engine::add_module(id, name)` (or enable-with-defaults) in the bridge.
2. Highlights/Shadows/Whites/Blacks bind to **tone equalizer bands** (EV bands -8..0); Blacks does not use `exposure.black`. Overlaps (`deep_blacks`, `whites`) are declared SumClamped. Band weights are uncalibrated starting points.
3. Contrast binds to **sigmoid** `middle_grey_contrast` (default mapper is sigmoid), native = 1.5 * 2^(v/100). Changing mapper needs mapping version 2.
4. Exposure is `exposure.exposure = 0.7 + EV` where 0.7 is the scene-referred raw default baked in as a constant. The EXIF bias and highlight compensations (context-dependent, dossier hazard 3) are left untouched, so "0 EV" means "the module's loaded default".
5. Temp/Tint/WB go to **channelmixerrgb (CAT16)**, not `temperature` (which is camera reference in scene-referred; writing it would double-correct). Temp is a mired shift and Tint a duv offset around the preset baseline (own convention, not Kelvin and not any other editor's numbers). The as-shot xy must be read by the caller from `channelmixerrgb.x/.y` right after load (`as_shot_xy`).
6. Neutral WB writes `illuminant=10 (CAMERA)`, whereas the loaded default on the test NEF is `illuminant=6 (BB)`, 4833.9 K (reload_defaults picks BB/D when close to the locus). Same chromaticity at commit within the curve-fit error, but not field-identical. This is the one neutral-vs-default exception.
7. **Auto** WB cannot be a native param (darktable detect modes are GUI/AI-only): it consumes a caller-supplied `auto_xy`; with none it equals As Shot.
8. Parser convention: signed number = relative (`shadows +20`), unsigned or `=n`/`to n` = absolute.
9. Out of scope: local (masked) instances; scope is declared in the registry only.

## Tests (`cargo test -p lx-semantic`, all passing)
- `tests/semantic.rs`, 8 passed: neutral = defaults (exposure 0.7, sigmoid 1.5, tone eq 0, colour 0), ownership check (shared fields exactly `deep_blacks` and `whites`, all SumClamped/additive), idempotence and history independence (same final values by different paths give identical writes), shared-field sum/clamp, endpoints and monotonic sweeps in native range, WB presets and Temp/Tint sign checks, reset and version semantics, parser table (relative, absolute, aliases, presets, reset, unknown text as search, NaN input).
- `tests/bridge.rs`, 2 passed on the Nikon D750 NEF (originals only read; length and mtime unchanged, no sidecar):
  - neutral vs loaded defaults: exposure.exposure and sigmoid.middle_grey_contrast equal; channelmixerrgb defaults reported (exception 6); toneequal/colorbalancergb not in history (blocker 1).
  - **+1 EV through the semantic layer and the bridge: mean linear ratio 1.99921** (tap `pre:exposure`, within 3%; target 2); reset returns to the baseline mean within 1e-6.

## Files
- `luminexis/crates/lx-semantic/` (`src/lib.rs`, `wb.rs`, `command.rs`, `tests/semantic.rs`, `tests/bridge.rs`); dependencies: none (dev: lx-core, lx-dtbridge).
- Workspace `luminexis/Cargo.toml`: added `"crates/lx-semantic"` to members (additive, `lx-app` entry left as the other agent had it).
- `docs/ui/CONTROLS.md` (mapping dossier with source references).
