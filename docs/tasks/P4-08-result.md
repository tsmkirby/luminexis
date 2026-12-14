# P4-08 result: Colour touch

Outcome: done. A horizontal drag on the photo edits Color Mixer saturation for the colour under the pointer, Ctrl edits hue, and Alt edits luminance. Vertical drag is still tone touch. Compare-character tiles now cover-fit the full fit render. `ports/`, `spikes/`, `lx-chroma` and `lx-pipe` were not edited. No git.

## Weighting

The weights are `colorequal`'s own periodic radial basis, solved at the sampled hue.

- Node `k` is at `deg2rad(k * 360/8 + hue_shift + 20)` (`_get_hue_node`, `colorequal.c:1642-1646`; `ANGLE_SHIFT` is +20° at `colorequal.c:437-441`). `hue_shift` is read from the loaded module and never written.
- Smoothing is `M_PI` for the saturation and brightness LUTs, and for the hue LUT while `smoothing_hue` is at its default of 1 (`commit_params`, `colorequal.c:1805-1822`).
- The kernel is `_periodic_RBF_interpolate` (`colorequal.c:1654-1707`): `m = ceil(3 * sqrt(smoothing))` terms, `coeff(l) = exp(−l² / smoothing)`, `kernel = exp(Σ coeff · cos(l · |hue − node|))`. Weights are `A⁻¹ φ(hue)` with `A_ij = kernel(node_i, node_j)`.
- Hue is UCS 22 `atan2(V, U)` (`colorspaces_inline_conversions.h` `dt_UCS_LUV_to_JCH`, 1314-1321), which is the angle the LUT is built at (`colorequal.c:1685-1692`). The sample is the displayed linear Rec.2020 float through `XYZ_D50_to_D65_CAT16 × Rec.2020 matrix_in` (`colorequal.c:1005`, CAT16 at `chromatic_adaptation.h:375-378`), at the module's default white `exp2(1)`.

Measured on that basis (`lx-semantic` mixer tests):

- A pure node is weight 1 on that band and 0 on the others. The eight weights sum to 1.
- Around the circle the sum stays in 0.998538..1.000000.
- A midpoint is not a 0.5/0.5 tent. It is about 0.598 on each neighbour, then −0.127, +0.036, −0.007, and that pattern rotates, including magenta/red. Up to four bands exceed 0.05. The negative lobe is the basis, so a drag nudges the next bands the other way. `value_i = start_i + w_i * d` uses these weights. Anything under `1e-4` is treated as zero; that floor is below the solver residual and does not drop a real lobe.
- The drag delta is 0.5 semantic units per pixel (0.01 for Exposure), ×0.25 while Shift is held. Each band keeps the value it already had.

The chroma gate is the UCS chroma of linear Rec.2020 `(0.19, 0.19, 0.20)`, which is the inspector's neutral cut. Measured `CHROMA_MIN=0.001288`. On the Nikon D750 fit render, chroma ran 0.000015..0.099353, and pixels under the gate are present. Below the gate the drag shows "No colour here — try a more saturated spot" and does not edit.

`sky` splits a relative command across the probe's bands with these weights. With no coloured probe it uses cyan 0.5 and blue 0.5. `aqua` is cyan and `purple` is lavender. The mapping is in `docs/ui/CONTROLS.md` (version 3; Basic and Rendering transfers are unchanged).

## Innovative and intuitive

- **Axis lock after about 6 px.** Innovative: one press does tone or colour, chosen by the direction, so the two tools do not need two modes. Intuitive: up and down still do what Tone Touch did, and left and right change saturation, which is the same direction the Mixer sliders move.
- **Ctrl for hue, Alt for luminance, horizontal only.** Innovative: the modifier picks the channel at the press, so a vertical slip cannot fall through into tone touch. Intuitive: the three Color Mixer channels are plain drag, Ctrl, and Alt, and a bare Alt press does not open the window menu.
- **Every band that affects the colour moves, in proportion, from its current value.** Innovative: a sky between blue and cyan moves both, and the basis's small opposite lobe moves the next bands the other way, which is what the curve actually does. Intuitive: sliders that already had a value are not reset, and the readout names each band that moved (`Saturation · Blue +37.7 · Cyan +6.9 · …`).
- **Readout beside the pointer.** Innovative: it lists the channel and every band that actually changed, in weight order, instead of a single number. Intuitive: it sits next to the cursor and gets out of the way at the edge of the photo, the same placement as the tone readout.
- **Range highlight while dragging.** Innovative: pixels the locked weights do not move are dimmed, from the same basis, with no separate "visualize" switch. Intuitive: the colour under the pointer stays bright and the rest falls back, so you see the range you are editing.
- **Near-neutral copy.** Innovative: a grey pixel refuses the edit instead of shoving a meaningless hue. Intuitive: the readout says "No colour here — try a more saturated spot".
- **Shift on the drag, Esc, one history step.** Innovative: fine control is Shift on the canvas (Alt is already luminance), at ×0.25, while the keyboard's Shift stays ×10, matching tone nudge. Intuitive: release is one undo step for every band that moved, Esc puts the start values back bit for bit, and a click or double-click changes nothing.
- **`C` and the arrows.** Innovative: the key edits the inspector probe's colour, not whatever is under the pointer now. Intuitive: ←/→ are saturation, Ctrl and Alt pick hue and luminance, Shift jumps by ten steps.
- **Command bar.** Innovative: `sky hue +5` lands on the probe's bands, or on blue and cyan when the probe has no colour. Intuitive: `blue saturation -20` is the same sentence shape as `shadows +20`, and `sat 500` is still Basic Saturation.
- **Mixer panel.** Innovative: Hue, Saturation, Luminance and All are views of one 24-control group, and a canvas drag moves the same sliders live. Intuitive: they are ordinary sliders — type a value, double-click to reset, wheel while focused, a dot when the value is off zero — and the header counts how many are edited.
- **Compare tiles fill the frame.** The four character tiles cover-crop the existing full fit render. The source is still 1600×1069; nothing is rendered smaller to fit the tile.

## Tests

`cargo test -p lx-semantic -p lx-app -- --test-threads=1` exited 0 (debug). That includes the mixer unit tests, `only_mixer_writes_colorequal`, parser cases (`blue saturation -20`, `sky hue +5`, `aqua`/`purple`, and `sat 500` / `less saturation` still Basic), and the app tests `basic`, `colour_touch`, `photo`, `pointer`, `rendering`, `screenshot`.

`colour_touch_uses_the_full_fit_preview` on the Nikon D750, fit 1600×1069:

- A horizontal drag on a blue/cyan pixel (weights about 0.94 blue, 0.17 cyan, and the smaller lobes) changes each saturation band by `w * 40`, and no hue or brightness field.
- A band set to +10 beforehand stays the start value: the drag adds to it.
- Ctrl changes only `hue_*`. Alt changes only `bright_*`. Shift ×0.25.
- Vertical drag still does tone touch, with the tone-range mask, and does not touch the mixer.
- Esc restores a `SemanticState` equal to the pre-drag snapshot, and the settled hash matches. Release is one history step; one undo restores the previous bands and the load hash.
- A near-neutral pixel shows the message and does not edit. A click and a double-click do not edit. A bare Alt press leaves the mode and the edit alone.
- `C` then → moves the probe's bands by one step; Shift+→ moves them by ten, from the restored start.
- `blue saturation -20` writes only blue saturation. `sky hue +5` splits +5 across the probe weights.
- The colour mask is the full fit size. The pressed pixel stays bright (alpha under 30) and some other pixel is dimmed (alpha over 120). `last_frame_px` stays 1600×1069 on every drag step.
- RAW SHA-256 unchanged. No sidecar.

Screenshots, offscreen only: `docs/ui/shots/p4-08-colour-touch.png` (mid-drag readout) and `p4-08-mixer.png` (Saturation tab, changed dots). `p4-06-compare.png` was regenerated with the tiles cover-fit.

## Latency

Debug build, eight sequential colour-touch steps, each waited until the frame was shown, so they did not collapse into one render. Full fit 1600×1069.

```
LATENCY colour-touch drag n=8 p50=314.9 p95=403.9 (debug)
```

That is input-to-shown-frame. The engine's own `render_ms` on those steps was about 140–310 ms. The range mask for one 1600×1069 frame was about 100 ms in debug and is computed once, at the axis lock, not on every move.

## Open issues

- "Make this a mask when the colour is too broad" is in the Develop UI table and is not built. There is no mask stack to attach it to.
- The hue sample is the display-referred linear Rec.2020 preview, not the scene-linear buffer `colorequal` sees inside the pipe. The gate and the weights are documented against that preview.
- The π-smoothed basis is wider than a two-band split. A midpoint carries about 0.60 on each neighbour and a −0.13 lobe on the next nodes. The drag follows that, and the readout lists the lobes, rather than hiding them.

## P4-08b revisions

The three review items are in. Gestures keep the strong positive lobes and scale them so the curve matches the drag. The neutral gate is OKLab chroma 0.05. The range highlight dims the rest of the frame to about 45% and draws one thin contour. `ports/`, `spikes/`, `lx-pipe`, `lx-dtbridge` and `lx-chroma` were not edited. `lx-semantic` depends on `lx-chroma` read-only. No git.

### Weights

`band_weights` is still the full periodic basis, and it stays a diagnostic. A midpoint is still about 0.598 on each neighbour, then −0.127, +0.036, −0.007. On a 0.1° grid the number of bands at or above 0.05 is still 4. Nothing in the readout, the mixer dots, or the history step uses that vector.

A drag, a key nudge, and `sky` call `edit_weights` on it:

1. Keep `b_i` only when `b_i ≥ 0.10`. That drops every negative lobe and the +0.04 lobe. If more than three bands qualify, keep the three strongest. On the same 0.1° grid the maximum kept count is 2.
2. Scale the survivors by `α = 1 / Σ_{kept} b_i²`. Then `Σ b_i · w_i = 1`, so adding `w_i · d` to node `i` moves the colorequal curve at the locked hue by `d`.

`α` is the basis dot product. It is not "divide so the kept weights sum to 1". At the cyan/blue midpoint the two kept basis weights sum to about 1.20, `α` is about 1.40, and each gesture weight is 0.837 (sum 1.673). Sum-normalising them to 0.5/0.5 would move the curve by about `0.60 · d`, because the dropped lobes are part of the interpolant and those nodes are left unchanged. A pure node stays weight 1.

Worked pixel on the D750 cloth, hue between red and magenta. Full basis: red 0.830, magenta 0.337, orange −0.135, and smaller terms. Kept and scaled: red 1.034, magenta 0.420. An 80 px drag (`d = 40`) reads `Saturation · Red +41.4 · Magenta +16.8`. The scope counts 2 changed. The orange lobe does not move.

`mid_hue_sky_keeps_two_bands_and_the_curve_moves_by_d` checks every 0.1° and the cyan/blue midpoint: at most two bands, all positive, and `curve_delta` equals `d` within 1e-4 (`d = 40`). It also finds a linear Rec.2020 pixel, about `(0.04, 0.13, 0.20)`, OKLab chroma 0.106, whose UCS hue sits between cyan and blue, and checks the same bound. The app test repeats the curve check on the locked cloth pixel.

### Neutral gate

The gate is OKLab chroma of the displayed linear Rec.2020 preview, `hypot(a, b)` from `lx_chroma::colour::linear_rec2020_to_oklab`. Threshold `OKLAB_CHROMA_MIN = 0.05`.

0.02 was the starting point. On this fit render it still treats the ball as a colour: the centre is 0.021, and a cool metal pixel edits as cyan/blue. 0.05 is above that cast and below the saturated cloth and the brass. Shadowed folds of the cloth (about 0.03–0.04) fall under it; the lit cloth does not.

Probes on the Nikon D750 fit render, 1600×1069, stride 4. OKLab chroma over the frame is 0.0002..0.2151.

| probe | pixel | luma | OKLab chroma | edits |
|---|---|---|---|---|
| silver highlight | 1056, 516 | 0.588 | 0.0002 | no |
| grey ball centre | 800, 555 | 0.153 | 0.0207 | no |
| strongest cyan/blue pixel | 844, 512 | 0.004 | 0.0393 | no |
| saturated cloth | 228, 436 | 0.027 | 0.1054 | yes |
| left cloth | 128, 481 | 0.022 | 0.0865 | yes |
| top cloth, in shadow | 800, 128 | 0.003 | 0.0322 | no |
| right cloth, in shadow | 1472, 534 | 0.003 | 0.0348 | no |
| lower cloth, in shadow | 352, 940 | 0.014 | 0.0408 | no |
| brass on the ball | 884, 628 | 0.076 | 0.2151 | yes |

A horizontal drag on the silver highlight and on the grey centre both show "No colour here — try a more saturated spot" and write nothing. The cloth drag above is the one that edits.

### Range highlight

Unaffected pixels are covered by black at alpha 140, which leaves `1 − 140/255 ≈ 45%` of the preview. The locked colour stays clear: the overlay alpha is `(1 − (0.45 + 0.55 · response)) · 255`, and `response` is 1 at the locked hue. The contour is a 2 px ring just outside blurred response 0.45. The blur is an 8 px box, so the weave and the ring texture do not stipple the line. The mask is still built once, at axis lock, at 1600×1069.

The cloth drag leaves the fabric at full brightness, dims the ball to about 45% with the rings still readable, and draws that line around the ball and between the cloth regions. The screenshot is `docs/ui/shots/p4-08-colour-touch.png`. `p4-08-mixer.png` is the Saturation tab after the same gesture: red and magenta only, both off zero.

### Tests and latency

`cargo test -p lx-semantic -p lx-app -- --test-threads=1` exited 0. That includes the mixer tests above and `colour_touch_uses_the_full_fit_preview` (two kept bands, both in the drag direction, curve within 1e-4, silver and grey refused, brass and cloth editable, mask at full fit, one history step).

Release, `LX_SWAP=all`. The pipe's known set is sharpen and exposure, which is what `all` installs (`swaps=sharpen,exposure`). Eight colour-touch steps, each waited until the frame was shown, full fit 1600×1069. The figure is input-to-shown-frame, the same metric as the debug line above, which does not count.

```
colour-touch drag input -> shown frame (1600x1069, n=8, release, swaps=sharpen,exposure): p50=209.1 ms p95=253.8 ms min=205.1 max=253.8
```
