# P5-06 — Tone curve research: darktable rgbcurve/tonecurve and GreyCard

Read-only research (no builds, no git, nothing run). Paths are relative to `C:\Dev\LUMINEXIS\` unless absolute.
`dt/` = `spikes/s4_dt_build/src/src/`; `gc/` = `spikes/s5_greycard/src/crates/`.
Unverified items are marked **[UNVERIFIED]**.

## Headline findings

1. **"Desaturation near clip" is not a control in `rgbcurve` or `tonecurve`.** TONE-CURVE.md says both "already expose"
   these behaviours; only the preserve-colour norms and linked/independent modes exist. The nearest darktable feature is
   filmic rgb's **saturation** control (section 1.5).
2. **darktable's preserve-colour norm scales the whole pixel** (`rgb *= curve(norm)/norm`), keeping channel ratios.
3. **GreyCard has the Lightroom-shaped controls**: parametric region amounts plus three draggable splits, a monotone point
   curve, and R/G/B point curves. It has **no** luminance-only mode, no norms and no desaturation near clip.
4. **GreyCard's parametric curve is applied per channel to encoded values** (`gc/greycard-edit/src/curve.rs:338-398`), not
   to luminance. A luminance-only option has to be added.
5. **Licences are compatible.** darktable and LUMINEXIS are GPL-3.0-or-later. GreyCard crates are declared the same, but
   `curve.rs` has no per-file header. Whether GreyCard is the owner's own code is **[UNVERIFIED]**.

---

## 1. darktable 5.6.2

### 1.1 `rgbcurve` (`dt/iop/rgbcurve.c`, 1953 lines, GPL-3.0-or-later)

- **Params** (`dt_iop_rgbcurve_params_t`, rgbcurve.c:62-71): `curve_nodes[3][20]` of `{x,y}` in 0..1;
  `curve_num_nodes[3]`; `curve_type[3]`; `curve_autoscale`; `compensate_middle_grey` (gboolean);
  `preserve_colors` (`dt_iop_rgb_norms_t`).
- **Defaults conflict**: the `$DEFAULT` comments say nodes 2, type MONOTONE_HERMITE, compensate 0, preserve LUMINANCE.
  `default_params` sets nodes 6/7/7, CUBIC_SPLINE, compensate TRUE, preserve 1 (rgbcurve.c:152-160).
  **[UNVERIFIED which is live.]**
- **Channel mode enum** (rgbcurve.c:50-54): `DT_S_SCALE_AUTOMATIC_RGB = 0` "RGB, linked channels" (default);
  `DT_S_SCALE_MANUAL_RGB = 1` "RGB, independent channels". No Lab mode.
- **Linked** uses only the R table for all channels (rgbcurve.c:1906-1917). **Independent** uses R, G and B tables
  separately (1880-1886). When independent and G and B are identity, R nodes are copied to G and B (380-393).
- **Nodes**: max 20 (`MAX_ANCHORS`, `common/curve_tools.h:33`); min x gap 0.0025 (rgbcurve.c:35, 594). Draw resolution
  256; LUT 65536 per channel (rgbcurve.c:33, 99).
- **Interpolation** (`common/curve_tools.h:27-29`): `CUBIC_SPLINE 0`, `CATMULL_ROM 1`, `MONOTONE_HERMITE 2`.
  Catmull-Rom tangents are the uniform form `(y[i+1]-y[i-1])/(x[i+1]-x[i-1])` (`common/curve_tools.c:467-500`), not
  centripetal. Monotone Hermite: `monotone_hermite_set` (curve_tools.c:393).
  Extrapolation past the ends: exponential tail fit (rgbcurve.c:803, 1146).

**Preserve-colour norms** (`common/rgb_norms.h:22-31`, formulas 33-70). Shown only in linked mode (rgbcurve.c:353-354):

| value | enum | label | formula |
|---|---|---|---|
| 0 | DT_RGB_NORM_NONE | none | each channel through the curve |
| 1 | DT_RGB_NORM_LUMINANCE | luminance (default) | Y from the work-profile matrix |
| 2 | DT_RGB_NORM_MAX | max RGB | max(R,G,B) |
| 3 | DT_RGB_NORM_AVERAGE | average RGB | (R+G+B)/3 (also the fallback) |
| 4 | DT_RGB_NORM_SUM | sum RGB | R+G+B |
| 5 | DT_RGB_NORM_NORM | norm RGB | sqrt(R²+G²+B²) |
| 6 | DT_RGB_NORM_POWER | basic power | (R³+G³+B³)/(R²+G²+B²) |

Operation (rgbcurve.c:1906-1917): `lum = norm(rgb)`, `ratio = curve(lum)/lum` (1 if lum ≤ 0), `out = ratio*rgb`.

- **Middle grey**: `compensate_middle_grey` maps input and output through `dt_ioppr_compensate_middle_grey` so middle grey is
  0.5 (rgbcurve.c:309-333, 396-425). The histogram follows (425, 1649).
- **Clip**: `process()` has no clip. CLIP appears only in the picker path (344) and node movement (627-629).
- **GUI** (rgbcurve.c:645-1433) **[UNVERIFIED for exact modifiers and double-click; read from callbacks, not run]**:
  Ctrl+press on empty area adds a node (1291+); press near a node selects it, motion drags (1168; `_move_point_internal`
  611); double-click resets (1372-1403); right-click on a selected node deletes it, end nodes reset to corners (1416-1428);
  scroll moves the selected node's y (645-667); arrow keys move it, independent mode only (701-747); the colour picker
  places a node (`_add_node_from_picker` 500, `color_picker_apply` 534); histogram drawn behind (760).

### 1.2 `tonecurve` (`dt/iop/tonecurve.c`, 1970 lines, GPL-3.0-or-later)

- **Params** (tonecurve.c:96-106): `tonecurve[3][20]` for L, a, b; `tonecurve_nodes[3]`; `tonecurve_type[3]`;
  `tonecurve_autoscale_ab`; `tonecurve_unbound_ab` (default 1); `preserve_colors`.
- **Default conflict**: `$DEFAULT` says preserve AVERAGE (tonecurve.c:105). `default_params` does `memset(0)` and never sets
  it, so NONE unless introspection applies **[UNVERIFIED]** (tonecurve.c:533-545).
- **Mode enum** (tonecurve.c:81-94): `DT_S_SCALE_AUTOMATIC = 1` Lab linked; `DT_S_SCALE_MANUAL = 0` Lab independent;
  `DT_S_SCALE_AUTOMATIC_XYZ = 2` XYZ linked; `DT_S_SCALE_AUTOMATIC_RGB = 3` RGB linked (default, line 542).
- **Channels**: L, a, b (tonecurve.c:67-73). In any linked mode, **a and b curves are ignored** (1106-1107).
- **Nodes**: max 20 (tonecurve.c:46); draw 256; LUT 65536 (136). Min gap and L default count **[UNVERIFIED]**.
- **Interpolation**: same three types as rgbcurve.
- **Norms**: used only with RGB linked (tonecurve.c:466-488): Lab to ProPhoto RGB, then the same ratio step as rgbcurve,
  then back to Lab. NONE goes per channel (470-478).
- **Chroma by lightness** (Lab linked, tonecurve.c:442-455): `a` and `b` scale by `L_out/L_in`. Chroma falls wherever the L
  curve compresses. Below L = 0.01 a fixed approximation is used (453-454). This is the only chroma-reducing behaviour
  tied to the curve, and it is not a clip control.
- **GUI** (tonecurve.c:50-1831) **[UNVERIFIED for modifiers; from callbacks]**: L/a/b tabs (1268-1272); picker with
  Ctrl or right-click area (1280); Ctrl+click adds a node; drag moves; scroll moves y (`_scrolled` 1160); arrow keys
  (1190); graph-scale combobox and semilog toggle (1326).

### 1.3 Owner-requirement mapping

| need | rgbcurve | tonecurve |
|---|---|---|
| luminance-only | yes: LUMINANCE norm (linked RGB only) | yes: norm (linked RGB only) |
| preserve colour by norm (7) | yes | yes (RGB linked only) |
| independent RGB curves | yes (independent mode) | no (independent is Lab a/b) |
| Lab | no | yes |
| middle-grey compensation | yes | no |
| desaturation near clip | **no** | **no** (chroma by L_out/L_in only) |

### 1.4 Preserve-colour norms summary
The seven norms are in the 1.1 table. Only LUMINANCE needs the work-profile matrix; the others use RGB directly.

### 1.5 Where "desaturation near clip" lives (grep of `iop/` for desat / clip / highlight)

Searched rgbcurve, tonecurve, sigmoid, filmicrgb, agx, filmic, basecurve, basicadj, colorbalancergb.
- **rgbcurve, tonecurve**: nothing.
- **filmicrgb.c**: the **saturation** slider. Tooltip (4528-4532): "desaturates the output of the module specifically at
  extreme luminances". Latitude has "no desaturation in the latitude range" (4514-4517). Formula
  `filmic_desaturate_v1` (1001-1011): Gaussian in x and 1-x (toe and shoulder) over `saturation`, so it acts only near black
  and white. Also `preserve_color` modes (187) and `filmic_desaturate_v4` (1614).
- **agx.c**: red / green / blue **inset** purity, "desaturate reds in highlights faster" (2302-2328).
- **sigmoid.c**: `hue_preservation` default 100 (64); primary purity attenuation (940-945). The "desaturat" hits at
  411/495/593/739 concern negative values, not clip.
- **colorbalancergb.c**: highlight chroma/saturation masked by luminance (69-90). A user control, not automatic.
- **basicadj.c:1060**: "clipping" in the exposure estimator only.

**Most likely meaning of the owner's phrase**: filmic rgb saturation (desaturation at extreme luminances, 4530). Second
candidate: tonecurve Lab-linked chroma scaling (442-455). **[UNVERIFIED as the owner's intent.]**

---

## 2. GreyCard (`gc/`)

Files read: `greycard-edit/src/curve.rs` (1143 lines; tests from 532, so ~531 non-test); `greycard-edit/src/grading.rs`;
`greycard-render/src/finish.rs` (curve parts: 15, 39-47, 338-340, 961-969, 1137-1158); `greycard-ui/src/panel/curve.rs`
(1973 lines; tests from 970); `greycard-slint/ui/panel/curve.slint` (185); `greycard-slint/ui/widgets/curve-editor.slint` (85).
`greycard-core/src/tone_curve.rs` is a DCP profile tone curve, not the panel curve; excluded.

### 2.1 Controls (verified)
- **Parametric**: `Parametric` (curve.rs:131-141): amounts `highlights, lights, darks, shadows` in -1..1 and three splits
  `splits[3]`, defaults 0.25/0.5/0.75 (157). Sliders labelled Highlights/Lights/Darks/Shadows, percent steps
  (`curve.slint:114-162`).
- **Point mode** channels: RGB (master), Red, Green, Blue, plus Oklab colour curves R/G and B/Y against lightness
  (curve.rs:41-50; `curve.slint:56-62`). Segmented `Parametric | Point` (46-51). Pick (point mode), Reset (169-180), typed
  point in/out (92, 109).

### 2.2 Data model (verified)
- `Point = [f32; 2]`, 0..1 (curve.rs:14). `Curves { enabled, parametric, rgb, red, green, blue, red_green, blue_yellow }`
  (251-265); `serde` with `#[serde(default)]`; each point list is a `Vec<Point>`.
- Colour curves: y = 0.5 neutral; shift `(y-0.5)*COLOR_RANGE`, `COLOR_RANGE = 0.4` (23).
- `Parametric` stores four amounts and three splits; the six nodes are derived (`nodes()`, 202-220).

### 2.3 Composition and interpolation (verified)
- Order (`bake_with` 338-398; `TakenIn::at` 419-441): parametric, then own R/G/B, then master. Colour curves read lightness
  after that, then add the grading wheels' shift.
- **Point curves**: Fritsch-Carlson monotone cubic Hermite (`Spline` 443-510). Points sorted, deduplicated at 1e-6.
  Tangents zeroed on sign change; limited when `s > 9`. Flat beyond the ends.
- **Parametric**: each region node sits at its middle, offset `amount * REACH(0.3) * width` (112-119, 202-220). Blended with
  a smoothstep between nodes (222-242). Splits kept ordered with `SPLIT_GAP = 0.05` (112, 183-200).
- **LUT**: 256 entries (`LUT_SIZE`, 18), linear lookup (512-523).
- **Per channel**: `bake_with` calls `self.parametric.at(i/255)` and then each channel's own curve (355-362). The parametric
  curve is therefore **not luminance-based**. (verified)
- Applied after the display curve in `finish.rs:1137-1158` (`lookup`, `color_shift`).

### 2.4 UI (verified)
- `curve-editor.slint`: `pressed`, `moved`, `released`, `double-clicked` in 0..1 (10-13, 60-82); crosshair cursor; held
  keys. **No scroll-wheel callback.**
- `greycard-ui/src/panel/curve.rs`: Parametric press takes nearest split (736), drag sets it (788); double-click resets a split
  to default (826-829). Point press takes nearest point (741; `HIT = 0.05`, curve.rs:91) or adds one; double-click removes
  an interior point (838-845).
- Histogram behind the curve: `histogram_taken_in` (284) and `draw_curve` (390), each curve drawn over what it takes in.
- **Not found**: hover marker on the curve for the pixel under the pointer; scroll-to-change; on-photo targeted adjustment
  **[UNVERIFIED absence, grep only]**.

### 2.5 Preserve-colour options
**None.** A grep for preserve / luminance / norm / desat over curve.rs and the UI panel gives no curve hits. Colour side is
Oklab a/b shifts (curve.rs:6, 14). The only "desaturat" in finish.rs are test comments (8215, 8352).

### 2.6 Coupling and size
- `curve.rs` imports `serde` and `crate::grading::Grading` (9-11). `grading.rs` has no `greycard-*` imports. The maths is
  portable: ~530 lines plus `grading.rs`.
- `greycard-edit` Cargo deps: `greycard-core`, `serde`, `serde_json`, `thiserror`, `dirs`, `blake3`, `gethostname`.
  `curve.rs` does not use `greycard-core`.
- `greycard-ui/src/panel/curve.rs` imports `greycard_edit::curve`, `greycard_viewport::render::Tap`, `crate::worker::Worker`,
  `crate::{App, Shared, finish}`, `slint` (1-9), and `crate::owners::Develop`. The widget is tied to the GreyCard app.
- Slint: `curve.slint` imports `../theme.slint` and `../controls.slint`; `curve-editor.slint` imports `../kit/globals.slint`.
  These are GreyCard's design system.
- Tests: about 22 in `curve.rs` (532-1143) and about 20 in the UI (970-1973); they pin monotonicity, split order and identity.

### 2.7 Licence (verified)
- `spikes/s5_greycard/src/LICENSE` is GPL v3 text. `greycard-edit/Cargo.toml:5` and `greycard-ui/Cargo.toml:5`:
  `GPL-3.0-or-later`.
- `curve.rs` and `curve-editor.slint` have **no per-file copyright or licence header**. darktable files have full GPL headers
  and "darktable developers" copyright.
- LUMINEXIS: `LICENSE` is GPL v3; `luminexis/Cargo.toml:8` is `GPL-3.0-or-later`. Compatible.

---

## 3. Side-by-side

Lightroom column is general knowledge, **[UNVERIFIED — not checked against Adobe material]**.

| feature | Lightroom | rgbcurve | tonecurve | GreyCard |
|---|---|---|---|---|
| parametric region sliders | yes: Highlights, Lights, Darks, Shadows | no | no | **yes** (percent) |
| movable region splits | yes (three) | no | no | **yes** (three, drag, gap 0.05) |
| point curve | yes | yes, ≤20 nodes | yes, ≤20 nodes | yes, no cap found |
| curve type | [UNVERIFIED] | cubic / Catmull-Rom (uniform) / monotone Hermite | same | monotone cubic only |
| per-channel R/G/B | yes | yes (independent only) | no (Lab L/a/b) | **yes** (+ master RGB) |
| linked vs independent | [UNVERIFIED] | R-only linked / R,G,B independent | Lab, RGB, XYZ linked / Lab independent | stacked; no toggle |
| curve colour space | [UNVERIFIED] | RGB, work profile | Lab (RGB linked) | encoded RGB; colour in Oklab |
| luminance-only | [UNVERIFIED] | yes (LUMINANCE norm) | yes (RGB linked) | **no** (per channel) |
| preserve norms (7) | [UNVERIFIED] | yes | yes (RGB linked) | **no** |
| desaturation near clip | [UNVERIFIED] | **no** | **no** (chroma by L ratio) | **no** |
| middle-grey compensation | [UNVERIFIED] | yes | no | no |
| sample-on-photo | [UNVERIFIED] | yes (adds node) | yes | "Pick" (point mode) |
| hover marker on pixel | [UNVERIFIED] | [UNVERIFIED] | [UNVERIFIED] | not found |
| histogram behind curve | yes | yes | yes | yes (per curve) |
| Ctrl+click add node | [UNVERIFIED] | yes | yes | press on empty space adds |
| scroll changes node | [UNVERIFIED] | yes | yes | **no** |
| arrow keys | [UNVERIFIED] | yes (independent) | yes | not found |
| right-click delete | [UNVERIFIED] | yes; ends reset | [UNVERIFIED] | double-click removes |
| LUT | [UNVERIFIED] | 65536 | 65536 | 256 |
| engine | [UNVERIFIED] | C / OpenCL LUT | C / OpenCL LUT | Rust, LUT, CPU/GPU finish |
| size (non-test) | — | 1953 lines (whole file) | 1970 lines (whole file) | ~530 curve.rs + ~970 UI + ~270 Slint |
| licence | — | GPL-3.0-or-later | GPL-3.0-or-later | GPL-3.0-or-later (crates) |

---

## 4. Facts for "borrow GreyCard curve UI vs build our own"

**Fits the owner's list (verified):**
- Parametric curve with the four Lightroom-named amounts and three draggable splits (curve.rs:131-242; UI 736-788).
- Monotone point curve with draggable points (curve.rs:443-510; UI 741-750).
- Independent R/G/B point curves plus master (curve.rs:251-265).
- Histogram behind the curve, per curve (UI 284, 390).
- Tests that pin monotonicity and split order.
- Licence GPL-3.0-or-later, compatible.

**Gaps against the owner's requirements (verified absence):**
- Luminance-only mode: absent; parametric is per channel.
- Preserve-colour norms: absent.
- Desaturation near clip: absent in GreyCard and in both darktable curve modules.
- Scroll-to-change, hover marker, Ctrl+click add, arrow keys: absent or only partly present.
- Coupling: the widget is tied to the GreyCard app and its Slint design system. The maths is portable.

**Reading for the decision (not decided here):**
- Borrowing the maths (`curve.rs`) and building our own editor avoids most coupling. The owner's extras (luminance mode,
  norms, scroll, hover marker) must be added either way.
- Borrowing the whole panel brings the app's theme and worker coupling and gives none of the darktable engine options.
- The darktable norm and LUT logic (rgbcurve.c:1906-1917, tonecurve.c:466-488) is what to port for the engine options.

## 5. Open questions for the owner
1. Is "desaturation near clip" filmic's saturation (near black and white), or tonecurve's chroma-by-lightness scaling?
2. Is GreyCard the owner's own code? That decides licence and attribution.
3. Should the parametric curve be luminance-based by default? GreyCard's is per channel; Lightroom's basis is
   **[UNVERIFIED]**.

## 6. Not verified
- darktable runtime defaults where `$DEFAULT` and `default_params` disagree (1.1, 1.2).
- GUI modifiers and double-click results (1.1, 1.2): read from callbacks, not run.
- Tonecurve min x gap and L node default.
- Lightroom behaviour (column 3): general knowledge only.
- GreyCard hover marker and scroll: absence checked by grep only.
- Whether the LUMINEXIS rgbcurve port (`docs/tasks/P1-04-port-rgbcurve.md`) is complete: not read.
