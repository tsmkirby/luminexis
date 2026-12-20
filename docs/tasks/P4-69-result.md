# P4-69 audit result — corrected comparison, 2026-12-20

**The original matrix-profile failure diagnosis is superseded.** Opus's concern is confirmed for the ordinary matrix/shaper profiles. The corrected comparison passes sRGB, Adobe RGB and linear Rec.2020 in both directions and all four intents. The non-matrix LUT gate still fails, and some forced matrix/shaper comparisons expose genuine moxcms issues. No shipping code or original test was edited. The tolerance remains ΔE00 ≤ 0.1 and max absolute linear-channel difference ≤ 1e-4.

## Reproduction and scope

`bench/p469_icc/tests/audit.rs` is a separate diagnostic gate using the original synthetic profile generator, cube, Lab packing and missing-intent experiment. It uses 117,649 samples per direction and intent. Run from the worktree root with `CARGO_BUILD_JOBS=8`, `LX_THREADS=8`, `LX_QUIET_CRASH=1` and `CARGO_TARGET_DIR` set to the existing worktree `target` directory:

```powershell
cargo test --offline --release --manifest-path bench/p469_icc/Cargo.toml --test audit audit -- --nocapture --test-threads=1
```

The two audit diagnostics ran successfully, with the three original gate functions filtered out. Successful execution means measurements were collected. The numerical acceptance results are separately printed below. Of 192 captured matrix profile/intent/direction comparisons, 92 meet both tolerances (56 input, 36 output). Of 16 synthetic LUT comparisons, six meet the physical XYZ criteria. Four v2 output cases pass both physical XYZ and the original synthetic device-channel bound; two v4 output cases meeting the physical XYZ criterion exceed 1e-4 in synthetic device coordinates and remain failures under the original synthetic bound. All eight input LUT cases fail. Construction fallback remains experimental: the original unsupported intent/profile cases are preserved in the historical section.

## Independent analytic anchors

The reference standard RGB-to-XYZ matrix was calculated from darktable's xy primaries and D65 xy=(0.31271, 0.32902), using primary columns [x/y, 1, (1-x-y)/y], scaled to the source white. The Bradford adaptation `inverse(B) * diag(B*D50 / B*D65) * B` maps those columns to ICC D50 XYZ=(0.9642, 1, 0.8249). B rows are (0.8951, 0.2664, -0.1614), (-0.7502, 1.7135, 0.0367), (0.0389, -0.0685, 1.0296). The independent calculation used the requested Python interpreter. The matrices are recorded in the audit source. TRCs use the sRGB piecewise function, Adobe gamma 563/256, and darktable's linear Rec.2020 respectively. The analytic oracle does not read ICC colorant or TRC tags. Small discrepancies from it are shared by both engines and consistent with ICC fixed-point tag quantization. Initial matrices using the conventional slightly different D65/D50 constants produced up to 0.00032 XYZ discrepancy in both engines, so matching darktable's constants matters at this tolerance.

| Anchor | lcms2 vs analytic max ΔE00 / XYZ | moxcms vs analytic max ΔE00 / XYZ | moxcms vs lcms2 input ΔE00 / XYZ | Original output ΔE00 → corrected |
|---|---:|---:|---:|---:|
| sRGB t1 | 0.00725499 / 0.00001532 | 0.00720879 / 0.00001544 | 0.00037959 / 0.00000077 | 2.85624359 → 0.00038646 |
| Adobe RGB t2 | 0.00307886 / 0.00000602 | 0.00308726 / 0.00000586 | 0.00024456 / 0.00000036 | 6.66672555 → 0.00011973 |
| Linear Rec.2020 t4 | 0.00234563 / 0.00001222 | 0.00234782 / 0.00001198 | 0.00017851 / 0.00000036 | 5.00581138 → 0.00013347 |

## Darktable source audit

Source examined read-only under `spikes/s4_dt_build/src/src`.

- `common/colorspaces.c:108–252`: extraction first requires `cmsIsMatrixShaper`; any CLUT for any of the four intents in the relevant direction rejects the matrix path. Missing TRCs/colorants, zero matrix, singular inverse or failed reversed TRC also reject it. Input uses D50 colorant columns and sampled forward TRCs, output inverts the matrix and samples reverse TRCs (`cmsReverseToneCurveEx(0x8000, ...)`). Intent is not applied in this fast path. `:255–258` creates Lab with `cmsCreateLab4Profile(cmsD50_xyY())`.
- `iop/colorin.c:1444–1501,1537–1544`: RGB goes in as `TYPE_RGBA_FLT`, XYZ as `TYPE_XYZA_FLT`; output is `TYPE_LabA_FLT`. `cmsCreateTransform(input,input_format,Lab,TYPE_LabA_FLT,p->intent,0)` is the fallback when matrix extraction fails. Optional normalization builds input→normalization RGB and normalization RGB→Lab, both with the same intent and flags zero. `:1122–1131,1169–1178` executes direct or two-stage transforms, clipping normalization RGB between stages, with blue mapping before the applicable transforms. `:1227–1229` dispatches valid matrices to the matrix path. No BPC flag, no 16-bit pixels, no COPY_ALPHA.
- `iop/colorout.c:559–645,691–733`: output format RGBA float or XYZA float for XYZ. The export/display pipe selects `out_intent`. Normal mode, unless forced or matrix extraction fails, uses the matrix path. Fallback is **always** `cmsCreateProofingTransform(Lab,TYPE_LabA_FLT,output,output_format,softproof,out_intent,INTENT_RELATIVE_COLORIMETRIC,transformFlags)`, with flags initialized to zero at :631 and null proof in normal mode. The audit uses that precise call, including RGBA/LabA stride and flags. On a full pipe with active proof, serialize and reopen the proof profile (`common/colorspaces.c:1053–1069`), then flags are SOFTPROOFING | NOCACHE | BLACKPOINTCOMPENSATION, plus GAMUTCHECK for gamut mode. `colorout.c:504–514` replaces any negative RGB in gamut mode with cyan [0,1,1,0]. Fallback to sRGB repeats the call. No COPY_ALPHA in colorout.
- `common/iop_profile.c:124–142,243–252`: separate profile helpers use RGBA↔LabA float with selected intent and flags zero, or RGBA→RGBA normal with zero flags. CMYK destination is a proof through linear Rec.2020 RGBA, with SOFTPROOFING | BLACKPOINTCOMPENSATION | COPY_ALPHA and matching proof intent. This is distinct from the colorout fallback.

All 24 captured ICCs satisfy the matrix-shaper/no-CLUT prerequisite in both directions. Their normal matrix paths are outside the substitution gate, with forced ICC results included as controls. Actual normalization, XYZA and gamut-check inputs were source-audited but not exercised numerically in this run. The captured RGB and synthetic LUT normal reference calls use the exact darktable formats/flags. Proof reference uses the already serialized narrow profile, loaded anew for each call.

## Error attribution

- **Harness route error:** `ColorProfile::new_lab()` defaults to XYZ PCS; the old gate rewrites it to Lab PCS and installs fallback LUTs. The resulting matrix↔Lab transform takes moxcms's generic LUT route and usually precomputes a 33³ grid. Highly nonlinear Lab→XYZ→TRC near black and gamut edges is especially sensitive to this resampling. Asking it to process a matrix profile this way is unnecessary. The corrected matrix test uses a linear identity RGB surrogate for physical D50 XYZ (three colorants equal to the identity columns, three identity TRCs, no CICP) and independent CIE Lab↔XYZ equations. This selects moxcms's direct matrix/Shaper transform rather than feeding Lab through the generic LUT. The three anchors above isolate the large old output discrepancy to this route. This is a proposed test-only adapter strategy, not a shipping implementation.
- **PCS/white point and units:** ICC XYZ LUT stages internally use the 16-bit PCS encoding scale 32768/65535; the direct matrix API uses physical XYZ. The old generic Lab normalized L/100, (a+128)/255, (b+128)/255 is consistent with moxcms's `lab.rs` PCS functions. The new explicit conversion uses physical Lab (L 0–100, a/b signed) from lcms2 and D50 XYZ for the score, never comparing Lab to XYZ. Both lcms2 and moxcms agree with analytic D50, excluding D65/normalized-Lab mismatch as the dominant three-anchor error. All tested lcms2 absolute and relative input results are identical (zero ΔE00/XYZ); repeated matrix intents are therefore expected for this corpus. This does not establish absolute adaptation for profiles with different media white points.
- **Reference flags/BPC:** previous normal reference used flags zero, so no explicit BPC mismatch. Exact RGBA/LabA reference now uses the C calls above. lcms2's cached `vendor/src/cmscnvrt.c:1144–1155` additionally forces BPC for v4 perceptual/saturation links, even with flags zero, and disables it for absolute. moxcms has no equivalent. The observed lcms2 perceptual→relative change is 7.97385055 ΔE00 for v2 LUT and 1.53403715 for v4 LUT. Those are intent/link differences, not exclusively BPC. Explicit BPC on the relative input controls changes neither synthetic LUT (0). In proof controls, toggling BPC alone gives 0 for sRGB and both generated LUTs, but the complete proof operation differs from normal output by up to 50.90271177 ΔE00 (sRGB) and 5.12156825 (v2 LUT). These proof comparisons measure reference behavior only; moxcms lacks the proofing API. BPC's standalone effect on nonzero-black printer profiles remains unmeasured.
- **Clamping and precision:** three extended-range sRGB probes [-0.1,0.2,1.2], [1.1,1.2,1.3], [0.1,-0.1,0.2] yield max 14.65664490 ΔE00 / 0.64127171 XYZ with bounded moxcms, and 0.00057467 / 0.00000038 with extended range. The original gate's cube is bounded, but output transform internals can produce out-of-range coordinates. The audit keeps extended-range enabled and compares unclipped float coordinates. A deliberate lcms2 RGB16→Lab16 control versus float gives 0.36543741 / 0.00014374; neither normal gate actually uses 16-bit pixels. The generated profile's CLUT storage is 16-bit, independently of pixel format.
- **Channel order/alpha/dE:** lcms2 dense sRGB RGB_FLT→Lab_FLT versus RGBA_FLT→LabA_FLT yields exactly zero difference in RGB/Lab components using a nonzero alpha sentinel (0.73). The fourth lane is excluded because darktable does not request COPY_ALPHA. The ΔE00 implementation is lcms2 CIEDE2000 with unit weights; the published Sharma example [50,2.6772,-79.7751] vs [50,0,-82.7485] returns 2.04245897 (expected 2.0425). The score is evaluated on actual D50 colors, with finite values checked.
- **Genuine moxcms mixed-shaper bug:** cached `trc.rs:1372–1409` checks `lut0 == lut1 || lut1 == lut2` (same OR for parametric curves), so two matching TRCs are incorrectly treated as all three matching. Synthetic masks 001, 011, 100 and 110 give 34.79–43.95 ΔE00 with the corrected test; disabling extended range does not resolve it (34.79–43.93 in input). This is a concrete upstream defect candidate independent of Lab packing. Other tabulated/mixed shapers have residual 0.10–1.08 output ΔE00 with direct matrix route due to LUT/curve precision and inverse evaluation, not yet fully decomposed. These matrix controls are separate from the darktable fallback requirement.
- **Remaining moxcms LUT deviations:** the corrected reference and direct independent Lab scoring leave v2 input errors 1.39716–7.97513 ΔE00, v4 input 1.44331–1.53404. Candidate intent tag completion still has to be performed explicitly; default moxcms construction failures remain as originally recorded. The v4 perceptual/saturation output residual is 0.18674 ΔE00, max XYZ 0.00073452, and raw device 0.00806628. v4 relative/absolute raw device 0.00091255 still exceeds the original bound, even though physical XYZ scores pass. The synthetic AToB and BToA maps are deliberately not inverses; both raw device and profile-mediated XYZ scores are shown. The moxcms LUT resampling/linear interpolation and lcms2's intent linking (including implicit v4 BPC) are remaining candidate causes. Their individual contributions have not been isolated, so these failures cannot all be attributed to a single upstream bug. Proofing and missing intent behavior are independent API gaps.

**Decision:** the original matrix profile blanket failure is withdrawn. Matrix parity for the three ordinary anchors is established at sub-0.001 ΔE00 between the engines; the non-matrix gate is still open. No tolerance change is justified. The corrected diagnostic does not exercise existing colorin/out pixel fixture arrays, CMYK, embedded camera profiles, normalization, or numerical gamut checking. Thread invariance and performance were not re-measured in this audit; the historical timings refer only to the original route.

## Corrected per-profile/intent data

`matrix=true` indicates a matrix/shaper control, not a required non-matrix fallback. `max_abs` is physical D50 XYZ; synthetic output device-coordinate results are separately listed and retain the original threshold. `pass` on control rows means that metric pair is inside the same bounds; it does not mean the whole gate passes.

```text
16-bit vs float: dE00=0.36543741 max_abs=0.00014374 pass=false
outliers extended=false: dE00=14.65664490 max_abs=0.64127171 pass=false
outliers actual=[[0.15576647, 0.08432264, 0.7171239], [0.9642018, 1.0, 0.8248848], [0.009094516, 0.004242073, 0.02377392]] reference=[[0.22633684, 0.11394501, 1.085969], [1.3868375, 1.4744502, 1.4661565], [0.0061257216, -0.001311683, 0.023023052]]
outliers extended=true: dE00=0.00057467 max_abs=0.00000038 pass=true
outliers actual=[[0.22633667, 0.113945216, 1.085969], [1.3868375, 1.4744501, 1.4661565], [0.0061256792, -0.0013120647, 0.023023363]] reference=[[0.22633684, 0.11394501, 1.085969], [1.3868375, 1.4744502, 1.4661565], [0.0061257216, -0.001311683, 0.023023052]]
test audited_gate ... builtins-t15i0-lcms.profile.icc Perceptual input matrix=true: dE00=0.03111158 max_abs=0.00010687 pass=false
builtins-t15i0-lcms.profile.icc Perceptual output matrix=true: dE00=0.31715996 max_abs=0.00010133 pass=false
builtins-t15i0-lcms.profile.icc RelativeColorimetric input matrix=true: dE00=0.03111158 max_abs=0.00010687 pass=false
builtins-t15i0-lcms.profile.icc RelativeColorimetric output matrix=true: dE00=0.31715996 max_abs=0.00010133 pass=false
builtins-t15i0-lcms.profile.icc Saturation input matrix=true: dE00=0.03111158 max_abs=0.00010687 pass=false
builtins-t15i0-lcms.profile.icc Saturation output matrix=true: dE00=0.31715996 max_abs=0.00010133 pass=false
INTENT builtins-t15i0-lcms.profile.icc absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
builtins-t15i0-lcms.profile.icc AbsoluteColorimetric input matrix=true: dE00=0.03111158 max_abs=0.00010687 pass=false
builtins-t15i0-lcms.profile.icc AbsoluteColorimetric output matrix=true: dE00=0.31715996 max_abs=0.00010133 pass=false
ANCHOR builtins-t1i0-lcms.profile.icc lcms: dE00=0.00725499 max_abs=0.00001532 pass=true
ANCHOR builtins-t1i0-lcms.profile.icc mox: dE00=0.00720879 max_abs=0.00001544 pass=true
builtins-t1i0-lcms.profile.icc Perceptual input matrix=true: dE00=0.00037959 max_abs=0.00000077 pass=true
BPC builtins-t1i0-lcms.profile.icc Perceptual proof only: dE00=0.00000000 max_abs=0.00000000 pass=true
PROOF builtins-t1i0-lcms.profile.icc Perceptual total: dE00=50.90271177 max_abs=0.57098019 pass=false
builtins-t1i0-lcms.profile.icc Perceptual output matrix=true: dE00=0.00038646 max_abs=0.00000089 pass=true
builtins-t1i0-lcms.profile.icc RelativeColorimetric input matrix=true: dE00=0.00037959 max_abs=0.00000077 pass=true
BPC builtins-t1i0-lcms.profile.icc RelativeColorimetric proof only: dE00=0.00000000 max_abs=0.00000000 pass=true
PROOF builtins-t1i0-lcms.profile.icc RelativeColorimetric total: dE00=50.90271177 max_abs=0.57098019 pass=false
builtins-t1i0-lcms.profile.icc RelativeColorimetric output matrix=true: dE00=0.00038646 max_abs=0.00000089 pass=true
builtins-t1i0-lcms.profile.icc Saturation input matrix=true: dE00=0.00037959 max_abs=0.00000077 pass=true
BPC builtins-t1i0-lcms.profile.icc Saturation proof only: dE00=0.00000000 max_abs=0.00000000 pass=true
PROOF builtins-t1i0-lcms.profile.icc Saturation total: dE00=50.90271177 max_abs=0.57098019 pass=false
builtins-t1i0-lcms.profile.icc Saturation output matrix=true: dE00=0.00038646 max_abs=0.00000089 pass=true
INTENT builtins-t1i0-lcms.profile.icc absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
builtins-t1i0-lcms.profile.icc AbsoluteColorimetric input matrix=true: dE00=0.00037959 max_abs=0.00000077 pass=true
BPC builtins-t1i0-lcms.profile.icc AbsoluteColorimetric proof only: dE00=0.00000000 max_abs=0.00000000 pass=true
PROOF builtins-t1i0-lcms.profile.icc AbsoluteColorimetric total: dE00=50.90271177 max_abs=0.57098019 pass=false
builtins-t1i0-lcms.profile.icc AbsoluteColorimetric output matrix=true: dE00=0.00038646 max_abs=0.00000089 pass=true
builtins-t20i0-lcms.profile.icc Perceptual input matrix=true: dE00=0.01486200 max_abs=0.00009936 pass=true
builtins-t20i0-lcms.profile.icc Perceptual output matrix=true: dE00=0.24584594 max_abs=0.00010115 pass=false
builtins-t20i0-lcms.profile.icc RelativeColorimetric input matrix=true: dE00=0.01486200 max_abs=0.00009936 pass=true
builtins-t20i0-lcms.profile.icc RelativeColorimetric output matrix=true: dE00=0.24584594 max_abs=0.00010115 pass=false
builtins-t20i0-lcms.profile.icc Saturation input matrix=true: dE00=0.01486200 max_abs=0.00009936 pass=true
builtins-t20i0-lcms.profile.icc Saturation output matrix=true: dE00=0.24584594 max_abs=0.00010115 pass=false
INTENT builtins-t20i0-lcms.profile.icc absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
builtins-t20i0-lcms.profile.icc AbsoluteColorimetric input matrix=true: dE00=0.01486200 max_abs=0.00009936 pass=true
builtins-t20i0-lcms.profile.icc AbsoluteColorimetric output matrix=true: dE00=0.24584594 max_abs=0.00010115 pass=false
builtins-t21i0-lcms.profile.icc Perceptual input matrix=true: dE00=0.00015376 max_abs=0.00000042 pass=true
builtins-t21i0-lcms.profile.icc Perceptual output matrix=true: dE00=0.00015842 max_abs=0.00000066 pass=true
builtins-t21i0-lcms.profile.icc RelativeColorimetric input matrix=true: dE00=0.00015376 max_abs=0.00000042 pass=true
builtins-t21i0-lcms.profile.icc RelativeColorimetric output matrix=true: dE00=0.00015842 max_abs=0.00000066 pass=true
builtins-t21i0-lcms.profile.icc Saturation input matrix=true: dE00=0.00015376 max_abs=0.00000042 pass=true
builtins-t21i0-lcms.profile.icc Saturation output matrix=true: dE00=0.00015842 max_abs=0.00000066 pass=true
INTENT builtins-t21i0-lcms.profile.icc absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
builtins-t21i0-lcms.profile.icc AbsoluteColorimetric input matrix=true: dE00=0.00015376 max_abs=0.00000042 pass=true
builtins-t21i0-lcms.profile.icc AbsoluteColorimetric output matrix=true: dE00=0.00015842 max_abs=0.00000066 pass=true
builtins-t22i0-lcms.profile.icc Perceptual input matrix=true: dE00=0.03479393 max_abs=0.00035924 pass=false
builtins-t22i0-lcms.profile.icc Perceptual output matrix=true: dE00=1.08446542 max_abs=0.00194630 pass=false
builtins-t22i0-lcms.profile.icc RelativeColorimetric input matrix=true: dE00=0.03479393 max_abs=0.00035924 pass=false
builtins-t22i0-lcms.profile.icc RelativeColorimetric output matrix=true: dE00=1.08446542 max_abs=0.00194630 pass=false
builtins-t22i0-lcms.profile.icc Saturation input matrix=true: dE00=0.03479393 max_abs=0.00035924 pass=false
builtins-t22i0-lcms.profile.icc Saturation output matrix=true: dE00=1.08446542 max_abs=0.00194630 pass=false
INTENT builtins-t22i0-lcms.profile.icc absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
builtins-t22i0-lcms.profile.icc AbsoluteColorimetric input matrix=true: dE00=0.03479393 max_abs=0.00035924 pass=false
builtins-t22i0-lcms.profile.icc AbsoluteColorimetric output matrix=true: dE00=1.08446542 max_abs=0.00194630 pass=false
builtins-t23i0-lcms.profile.icc Perceptual input matrix=true: dE00=0.48516923 max_abs=0.00053729 pass=false
builtins-t23i0-lcms.profile.icc Perceptual output matrix=true: dE00=0.82739655 max_abs=0.00148311 pass=false
builtins-t23i0-lcms.profile.icc RelativeColorimetric input matrix=true: dE00=0.03595292 max_abs=0.00021857 pass=false
builtins-t23i0-lcms.profile.icc RelativeColorimetric output matrix=true: dE00=0.82739655 max_abs=0.00148311 pass=false
builtins-t23i0-lcms.profile.icc Saturation input matrix=true: dE00=0.48516923 max_abs=0.00053729 pass=false
builtins-t23i0-lcms.profile.icc Saturation output matrix=true: dE00=0.82739655 max_abs=0.00148311 pass=false
INTENT builtins-t23i0-lcms.profile.icc absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
builtins-t23i0-lcms.profile.icc AbsoluteColorimetric input matrix=true: dE00=0.03595292 max_abs=0.00021857 pass=false
builtins-t23i0-lcms.profile.icc AbsoluteColorimetric output matrix=true: dE00=0.82739655 max_abs=0.00148311 pass=false
builtins-t24i0-lcms.profile.icc Perceptual input matrix=true: dE00=0.02991027 max_abs=0.00035924 pass=false
builtins-t24i0-lcms.profile.icc Perceptual output matrix=true: dE00=0.62181732 max_abs=0.00105332 pass=false
builtins-t24i0-lcms.profile.icc RelativeColorimetric input matrix=true: dE00=0.02991027 max_abs=0.00035924 pass=false
builtins-t24i0-lcms.profile.icc RelativeColorimetric output matrix=true: dE00=0.62181732 max_abs=0.00105332 pass=false
builtins-t24i0-lcms.profile.icc Saturation input matrix=true: dE00=0.02991027 max_abs=0.00035924 pass=false
builtins-t24i0-lcms.profile.icc Saturation output matrix=true: dE00=0.62181732 max_abs=0.00105332 pass=false
INTENT builtins-t24i0-lcms.profile.icc absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
builtins-t24i0-lcms.profile.icc AbsoluteColorimetric input matrix=true: dE00=0.02991027 max_abs=0.00035924 pass=false
builtins-t24i0-lcms.profile.icc AbsoluteColorimetric output matrix=true: dE00=0.62181732 max_abs=0.00105332 pass=false
builtins-t25i0-lcms.profile.icc Perceptual input matrix=true: dE00=0.48833534 max_abs=0.00053728 pass=false
builtins-t25i0-lcms.profile.icc Perceptual output matrix=true: dE00=0.34676366 max_abs=0.00058521 pass=false
builtins-t25i0-lcms.profile.icc RelativeColorimetric input matrix=true: dE00=0.02952402 max_abs=0.00021863 pass=false
builtins-t25i0-lcms.profile.icc RelativeColorimetric output matrix=true: dE00=0.34676366 max_abs=0.00058521 pass=false
builtins-t25i0-lcms.profile.icc Saturation input matrix=true: dE00=0.48833534 max_abs=0.00053728 pass=false
builtins-t25i0-lcms.profile.icc Saturation output matrix=true: dE00=0.34676366 max_abs=0.00058521 pass=false
INTENT builtins-t25i0-lcms.profile.icc absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
builtins-t25i0-lcms.profile.icc AbsoluteColorimetric input matrix=true: dE00=0.02952402 max_abs=0.00021863 pass=false
builtins-t25i0-lcms.profile.icc AbsoluteColorimetric output matrix=true: dE00=0.34676366 max_abs=0.00058521 pass=false
builtins-t26i0-lcms.profile.icc Perceptual input matrix=true: dE00=0.03573830 max_abs=0.00010681 pass=false
builtins-t26i0-lcms.profile.icc Perceptual output matrix=true: dE00=0.61639166 max_abs=0.00105393 pass=false
builtins-t26i0-lcms.profile.icc RelativeColorimetric input matrix=true: dE00=0.03573830 max_abs=0.00010681 pass=false
builtins-t26i0-lcms.profile.icc RelativeColorimetric output matrix=true: dE00=0.61639166 max_abs=0.00105393 pass=false
builtins-t26i0-lcms.profile.icc Saturation input matrix=true: dE00=0.03573830 max_abs=0.00010681 pass=false
builtins-t26i0-lcms.profile.icc Saturation output matrix=true: dE00=0.61639166 max_abs=0.00105393 pass=false
INTENT builtins-t26i0-lcms.profile.icc absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
builtins-t26i0-lcms.profile.icc AbsoluteColorimetric input matrix=true: dE00=0.03573830 max_abs=0.00010681 pass=false
builtins-t26i0-lcms.profile.icc AbsoluteColorimetric output matrix=true: dE00=0.61639166 max_abs=0.00105393 pass=false
ANCHOR builtins-t2i0-lcms.profile.icc lcms: dE00=0.00307886 max_abs=0.00000602 pass=true
ANCHOR builtins-t2i0-lcms.profile.icc mox: dE00=0.00308726 max_abs=0.00000586 pass=true
builtins-t2i0-lcms.profile.icc Perceptual input matrix=true: dE00=0.00024456 max_abs=0.00000036 pass=true
builtins-t2i0-lcms.profile.icc Perceptual output matrix=true: dE00=0.00011973 max_abs=0.00000069 pass=true
builtins-t2i0-lcms.profile.icc RelativeColorimetric input matrix=true: dE00=0.00024456 max_abs=0.00000036 pass=true
builtins-t2i0-lcms.profile.icc RelativeColorimetric output matrix=true: dE00=0.00011973 max_abs=0.00000069 pass=true
builtins-t2i0-lcms.profile.icc Saturation input matrix=true: dE00=0.00024456 max_abs=0.00000036 pass=true
builtins-t2i0-lcms.profile.icc Saturation output matrix=true: dE00=0.00011973 max_abs=0.00000069 pass=true
INTENT builtins-t2i0-lcms.profile.icc absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
builtins-t2i0-lcms.profile.icc AbsoluteColorimetric input matrix=true: dE00=0.00024456 max_abs=0.00000036 pass=true
builtins-t2i0-lcms.profile.icc AbsoluteColorimetric output matrix=true: dE00=0.00011973 max_abs=0.00000069 pass=true
builtins-t3i0-lcms.profile.icc Perceptual input matrix=true: dE00=0.00016967 max_abs=0.00000042 pass=true
builtins-t3i0-lcms.profile.icc Perceptual output matrix=true: dE00=0.00016468 max_abs=0.00000048 pass=true
builtins-t3i0-lcms.profile.icc RelativeColorimetric input matrix=true: dE00=0.00016967 max_abs=0.00000042 pass=true
builtins-t3i0-lcms.profile.icc RelativeColorimetric output matrix=true: dE00=0.00016468 max_abs=0.00000048 pass=true
builtins-t3i0-lcms.profile.icc Saturation input matrix=true: dE00=0.00016967 max_abs=0.00000042 pass=true
builtins-t3i0-lcms.profile.icc Saturation output matrix=true: dE00=0.00016468 max_abs=0.00000048 pass=true
INTENT builtins-t3i0-lcms.profile.icc absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
builtins-t3i0-lcms.profile.icc AbsoluteColorimetric input matrix=true: dE00=0.00016967 max_abs=0.00000042 pass=true
builtins-t3i0-lcms.profile.icc AbsoluteColorimetric output matrix=true: dE00=0.00016468 max_abs=0.00000048 pass=true
ANCHOR builtins-t4i0-lcms.profile.icc lcms: dE00=0.00234563 max_abs=0.00001222 pass=true
ANCHOR builtins-t4i0-lcms.profile.icc mox: dE00=0.00234782 max_abs=0.00001198 pass=true
builtins-t4i0-lcms.profile.icc Perceptual input matrix=true: dE00=0.00017851 max_abs=0.00000036 pass=true
builtins-t4i0-lcms.profile.icc Perceptual output matrix=true: dE00=0.00013347 max_abs=0.00000060 pass=true
builtins-t4i0-lcms.profile.icc RelativeColorimetric input matrix=true: dE00=0.00017851 max_abs=0.00000036 pass=true
builtins-t4i0-lcms.profile.icc RelativeColorimetric output matrix=true: dE00=0.00013347 max_abs=0.00000060 pass=true
builtins-t4i0-lcms.profile.icc Saturation input matrix=true: dE00=0.00017851 max_abs=0.00000036 pass=true
builtins-t4i0-lcms.profile.icc Saturation output matrix=true: dE00=0.00013347 max_abs=0.00000060 pass=true
INTENT builtins-t4i0-lcms.profile.icc absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
builtins-t4i0-lcms.profile.icc AbsoluteColorimetric input matrix=true: dE00=0.00017851 max_abs=0.00000036 pass=true
builtins-t4i0-lcms.profile.icc AbsoluteColorimetric output matrix=true: dE00=0.00013347 max_abs=0.00000060 pass=true
p434-proof-narrow.icc Perceptual input matrix=true: dE00=0.00015863 max_abs=0.00000036 pass=true
p434-proof-narrow.icc Perceptual output matrix=true: dE00=0.00017050 max_abs=0.00000072 pass=true
p434-proof-narrow.icc RelativeColorimetric input matrix=true: dE00=0.00015863 max_abs=0.00000036 pass=true
p434-proof-narrow.icc RelativeColorimetric output matrix=true: dE00=0.00017050 max_abs=0.00000072 pass=true
p434-proof-narrow.icc Saturation input matrix=true: dE00=0.00015863 max_abs=0.00000036 pass=true
p434-proof-narrow.icc Saturation output matrix=true: dE00=0.00017050 max_abs=0.00000072 pass=true
INTENT p434-proof-narrow.icc absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
p434-proof-narrow.icc AbsoluteColorimetric input matrix=true: dE00=0.00015863 max_abs=0.00000036 pass=true
p434-proof-narrow.icc AbsoluteColorimetric output matrix=true: dE00=0.00017050 max_abs=0.00000072 pass=true
p434-shaper-linear.icc Perceptual input matrix=true: dE00=0.00017431 max_abs=0.00000042 pass=true
p434-shaper-linear.icc Perceptual output matrix=true: dE00=0.00015860 max_abs=0.00000054 pass=true
p434-shaper-linear.icc RelativeColorimetric input matrix=true: dE00=0.00017431 max_abs=0.00000042 pass=true
p434-shaper-linear.icc RelativeColorimetric output matrix=true: dE00=0.00015860 max_abs=0.00000054 pass=true
p434-shaper-linear.icc Saturation input matrix=true: dE00=0.00017431 max_abs=0.00000042 pass=true
p434-shaper-linear.icc Saturation output matrix=true: dE00=0.00015860 max_abs=0.00000054 pass=true
INTENT p434-shaper-linear.icc absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
p434-shaper-linear.icc AbsoluteColorimetric input matrix=true: dE00=0.00017431 max_abs=0.00000042 pass=true
p434-shaper-linear.icc AbsoluteColorimetric output matrix=true: dE00=0.00015860 max_abs=0.00000054 pass=true
p434-shaper-mixed.icc Perceptual input matrix=true: dE00=0.02286674 max_abs=0.00008386 pass=true
p434-shaper-mixed.icc Perceptual output matrix=true: dE00=0.14629315 max_abs=0.00009227 pass=false
p434-shaper-mixed.icc RelativeColorimetric input matrix=true: dE00=0.02286674 max_abs=0.00008386 pass=true
p434-shaper-mixed.icc RelativeColorimetric output matrix=true: dE00=0.14629315 max_abs=0.00009227 pass=false
p434-shaper-mixed.icc Saturation input matrix=true: dE00=0.02286674 max_abs=0.00008386 pass=true
p434-shaper-mixed.icc Saturation output matrix=true: dE00=0.14629315 max_abs=0.00009227 pass=false
INTENT p434-shaper-mixed.icc absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
p434-shaper-mixed.icc AbsoluteColorimetric input matrix=true: dE00=0.02286674 max_abs=0.00008386 pass=true
p434-shaper-mixed.icc AbsoluteColorimetric output matrix=true: dE00=0.14629315 max_abs=0.00009227 pass=false
synthetic-fit-partial.icc Perceptual input matrix=true: dE00=0.02299993 max_abs=0.00007814 pass=true
synthetic-fit-partial.icc Perceptual output matrix=true: dE00=0.10269278 max_abs=0.00009525 pass=false
synthetic-fit-partial.icc RelativeColorimetric input matrix=true: dE00=0.02299993 max_abs=0.00007814 pass=true
synthetic-fit-partial.icc RelativeColorimetric output matrix=true: dE00=0.10269278 max_abs=0.00009525 pass=false
synthetic-fit-partial.icc Saturation input matrix=true: dE00=0.02299993 max_abs=0.00007814 pass=true
synthetic-fit-partial.icc Saturation output matrix=true: dE00=0.10269278 max_abs=0.00009525 pass=false
INTENT synthetic-fit-partial.icc absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
synthetic-fit-partial.icc AbsoluteColorimetric input matrix=true: dE00=0.02299993 max_abs=0.00007814 pass=true
synthetic-fit-partial.icc AbsoluteColorimetric output matrix=true: dE00=0.10269278 max_abs=0.00009525 pass=false
synthetic-mask-000.icc Perceptual input matrix=true: dE00=0.00017431 max_abs=0.00000042 pass=true
synthetic-mask-000.icc Perceptual output matrix=true: dE00=0.00015860 max_abs=0.00000054 pass=true
synthetic-mask-000.icc RelativeColorimetric input matrix=true: dE00=0.00017431 max_abs=0.00000042 pass=true
CONTROL synthetic-mask-000.icc bounded input: dE00=0.07673611 max_abs=0.00007209 pass=true
synthetic-mask-000.icc RelativeColorimetric output matrix=true: dE00=0.00015860 max_abs=0.00000054 pass=true
synthetic-mask-000.icc Saturation input matrix=true: dE00=0.00017431 max_abs=0.00000042 pass=true
synthetic-mask-000.icc Saturation output matrix=true: dE00=0.00015860 max_abs=0.00000054 pass=true
INTENT synthetic-mask-000.icc absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
synthetic-mask-000.icc AbsoluteColorimetric input matrix=true: dE00=0.00017431 max_abs=0.00000042 pass=true
synthetic-mask-000.icc AbsoluteColorimetric output matrix=true: dE00=0.00015860 max_abs=0.00000054 pass=true
synthetic-mask-001.icc Perceptual input matrix=true: dE00=34.78956512 max_abs=0.20176917 pass=false
synthetic-mask-001.icc Perceptual output matrix=true: dE00=34.78121642 max_abs=0.20163779 pass=false
synthetic-mask-001.icc RelativeColorimetric input matrix=true: dE00=34.78956512 max_abs=0.20176917 pass=false
CONTROL synthetic-mask-001.icc bounded input: dE00=34.79342633 max_abs=0.20174699 pass=false
synthetic-mask-001.icc RelativeColorimetric output matrix=true: dE00=34.78121642 max_abs=0.20163779 pass=false
synthetic-mask-001.icc Saturation input matrix=true: dE00=34.78956512 max_abs=0.20176917 pass=false
synthetic-mask-001.icc Saturation output matrix=true: dE00=34.78121642 max_abs=0.20163779 pass=false
INTENT synthetic-mask-001.icc absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
synthetic-mask-001.icc AbsoluteColorimetric input matrix=true: dE00=34.78956512 max_abs=0.20176917 pass=false
synthetic-mask-001.icc AbsoluteColorimetric output matrix=true: dE00=34.78121642 max_abs=0.20163779 pass=false
synthetic-mask-010.icc Perceptual input matrix=true: dE00=0.02734238 max_abs=0.00008136 pass=true
synthetic-mask-010.icc Perceptual output matrix=true: dE00=0.14630197 max_abs=0.00009558 pass=false
synthetic-mask-010.icc RelativeColorimetric input matrix=true: dE00=0.02734238 max_abs=0.00008136 pass=true
CONTROL synthetic-mask-010.icc bounded input: dE00=0.08582554 max_abs=0.00009549 pass=true
synthetic-mask-010.icc RelativeColorimetric output matrix=true: dE00=0.14630197 max_abs=0.00009558 pass=false
synthetic-mask-010.icc Saturation input matrix=true: dE00=0.02734238 max_abs=0.00008136 pass=true
synthetic-mask-010.icc Saturation output matrix=true: dE00=0.14630197 max_abs=0.00009558 pass=false
INTENT synthetic-mask-010.icc absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
synthetic-mask-010.icc AbsoluteColorimetric input matrix=true: dE00=0.02734238 max_abs=0.00008136 pass=true
synthetic-mask-010.icc AbsoluteColorimetric output matrix=true: dE00=0.14630197 max_abs=0.00009558 pass=false
synthetic-mask-011.icc Perceptual input matrix=true: dE00=43.84280916 max_abs=0.22920094 pass=false
synthetic-mask-011.icc Perceptual output matrix=true: dE00=43.95065947 max_abs=0.22905160 pass=false
synthetic-mask-011.icc RelativeColorimetric input matrix=true: dE00=43.84280916 max_abs=0.22920094 pass=false
CONTROL synthetic-mask-011.icc bounded input: dE00=43.84742668 max_abs=0.22916463 pass=false
synthetic-mask-011.icc RelativeColorimetric output matrix=true: dE00=43.95065947 max_abs=0.22905160 pass=false
synthetic-mask-011.icc Saturation input matrix=true: dE00=43.84280916 max_abs=0.22920094 pass=false
synthetic-mask-011.icc Saturation output matrix=true: dE00=43.95065947 max_abs=0.22905160 pass=false
INTENT synthetic-mask-011.icc absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
synthetic-mask-011.icc AbsoluteColorimetric input matrix=true: dE00=43.84280916 max_abs=0.22920094 pass=false
synthetic-mask-011.icc AbsoluteColorimetric output matrix=true: dE00=43.95065947 max_abs=0.22905160 pass=false
synthetic-mask-100.icc Perceptual input matrix=true: dE00=43.92180611 max_abs=0.22920091 pass=false
synthetic-mask-100.icc Perceptual output matrix=true: dE00=42.68108048 max_abs=0.22916658 pass=false
synthetic-mask-100.icc RelativeColorimetric input matrix=true: dE00=43.92180611 max_abs=0.22920091 pass=false
CONTROL synthetic-mask-100.icc bounded input: dE00=43.93341535 max_abs=0.22925588 pass=false
synthetic-mask-100.icc RelativeColorimetric output matrix=true: dE00=42.68108048 max_abs=0.22916658 pass=false
synthetic-mask-100.icc Saturation input matrix=true: dE00=43.92180611 max_abs=0.22920091 pass=false
synthetic-mask-100.icc Saturation output matrix=true: dE00=42.68108048 max_abs=0.22916658 pass=false
INTENT synthetic-mask-100.icc absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
synthetic-mask-100.icc AbsoluteColorimetric input matrix=true: dE00=43.92180611 max_abs=0.22920091 pass=false
synthetic-mask-100.icc AbsoluteColorimetric output matrix=true: dE00=42.68108048 max_abs=0.22916658 pass=false
synthetic-mask-101.icc Perceptual input matrix=true: dE00=0.02892788 max_abs=0.00007468 pass=true
synthetic-mask-101.icc Perceptual output matrix=true: dE00=0.21327720 max_abs=0.00009525 pass=false
synthetic-mask-101.icc RelativeColorimetric input matrix=true: dE00=0.02892788 max_abs=0.00007468 pass=true
CONTROL synthetic-mask-101.icc bounded input: dE00=0.16393512 max_abs=0.00008923 pass=false
synthetic-mask-101.icc RelativeColorimetric output matrix=true: dE00=0.21327720 max_abs=0.00009525 pass=false
synthetic-mask-101.icc Saturation input matrix=true: dE00=0.02892788 max_abs=0.00007468 pass=true
synthetic-mask-101.icc Saturation output matrix=true: dE00=0.21327720 max_abs=0.00009525 pass=false
INTENT synthetic-mask-101.icc absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
synthetic-mask-101.icc AbsoluteColorimetric input matrix=true: dE00=0.02892788 max_abs=0.00007468 pass=true
synthetic-mask-101.icc AbsoluteColorimetric output matrix=true: dE00=0.21327720 max_abs=0.00009525 pass=false
synthetic-mask-110.icc Perceptual input matrix=true: dE00=34.78616737 max_abs=0.20176917 pass=false
synthetic-mask-110.icc Perceptual output matrix=true: dE00=34.76014988 max_abs=0.20173901 pass=false
synthetic-mask-110.icc RelativeColorimetric input matrix=true: dE00=34.78616737 max_abs=0.20176917 pass=false
CONTROL synthetic-mask-110.icc bounded input: dE00=34.80197223 max_abs=0.20182826 pass=false
synthetic-mask-110.icc RelativeColorimetric output matrix=true: dE00=34.76014988 max_abs=0.20173901 pass=false
synthetic-mask-110.icc Saturation input matrix=true: dE00=34.78616737 max_abs=0.20176917 pass=false
synthetic-mask-110.icc Saturation output matrix=true: dE00=34.76014988 max_abs=0.20173901 pass=false
INTENT synthetic-mask-110.icc absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
synthetic-mask-110.icc AbsoluteColorimetric input matrix=true: dE00=34.78616737 max_abs=0.20176917 pass=false
synthetic-mask-110.icc AbsoluteColorimetric output matrix=true: dE00=34.76014988 max_abs=0.20173901 pass=false
synthetic-mask-111.icc Perceptual input matrix=true: dE00=0.00021326 max_abs=0.00000036 pass=true
synthetic-mask-111.icc Perceptual output matrix=true: dE00=0.00012890 max_abs=0.00000060 pass=true
synthetic-mask-111.icc RelativeColorimetric input matrix=true: dE00=0.00021326 max_abs=0.00000036 pass=true
CONTROL synthetic-mask-111.icc bounded input: dE00=0.16393512 max_abs=0.00010496 pass=false
synthetic-mask-111.icc RelativeColorimetric output matrix=true: dE00=0.00012890 max_abs=0.00000060 pass=true
synthetic-mask-111.icc Saturation input matrix=true: dE00=0.00021326 max_abs=0.00000036 pass=true
synthetic-mask-111.icc Saturation output matrix=true: dE00=0.00012890 max_abs=0.00000060 pass=true
INTENT synthetic-mask-111.icc absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
synthetic-mask-111.icc AbsoluteColorimetric input matrix=true: dE00=0.00021326 max_abs=0.00000036 pass=true
synthetic-mask-111.icc AbsoluteColorimetric output matrix=true: dE00=0.00012890 max_abs=0.00000060 pass=true
LUT-v2.1 Perceptual input matrix=false: dE00=7.97512656 max_abs=0.01490732 pass=false
BPC LUT-v2.1 Perceptual proof only: dE00=0.00000000 max_abs=0.00000000 pass=true
PROOF LUT-v2.1 Perceptual total: dE00=5.12156825 max_abs=0.01822264 pass=false
LUT-v2.1 Perceptual output matrix=false: dE00=0.00596023 max_abs=0.00001188 pass=true
LUT-v2.1 Perceptual output device max_abs=0.00001255
BPC LUT-v2.1 explicit input relative: dE00=0.00000000 max_abs=0.00000000 pass=true
INTENT LUT-v2.1 perceptual vs relative lcms: dE00=7.97385055 max_abs=0.01490732 pass=false
LUT-v2.1 RelativeColorimetric input matrix=false: dE00=1.39715784 max_abs=0.01016571 pass=false
BPC LUT-v2.1 RelativeColorimetric proof only: dE00=0.00000000 max_abs=0.00000000 pass=true
PROOF LUT-v2.1 RelativeColorimetric total: dE00=5.12156825 max_abs=0.01822264 pass=false
LUT-v2.1 RelativeColorimetric output matrix=false: dE00=0.00596023 max_abs=0.00001188 pass=true
LUT-v2.1 RelativeColorimetric output device max_abs=0.00001255
LUT-v2.1 Saturation input matrix=false: dE00=1.39715784 max_abs=0.01016571 pass=false
BPC LUT-v2.1 Saturation proof only: dE00=0.00000000 max_abs=0.00000000 pass=true
PROOF LUT-v2.1 Saturation total: dE00=5.12156825 max_abs=0.01822264 pass=false
LUT-v2.1 Saturation output matrix=false: dE00=0.00596023 max_abs=0.00001188 pass=true
LUT-v2.1 Saturation output device max_abs=0.00001255
INTENT LUT-v2.1 absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
LUT-v2.1 AbsoluteColorimetric input matrix=false: dE00=1.39715784 max_abs=0.01016571 pass=false
BPC LUT-v2.1 AbsoluteColorimetric proof only: dE00=0.00000000 max_abs=0.00000000 pass=true
PROOF LUT-v2.1 AbsoluteColorimetric total: dE00=5.12156825 max_abs=0.01822264 pass=false
LUT-v2.1 AbsoluteColorimetric output matrix=false: dE00=0.00596023 max_abs=0.00001188 pass=true
LUT-v2.1 AbsoluteColorimetric output device max_abs=0.00001255
LUT-v4.3 Perceptual input matrix=false: dE00=1.53403715 max_abs=0.00740169 pass=false
BPC LUT-v4.3 Perceptual proof only: dE00=0.00000000 max_abs=0.00000000 pass=true
PROOF LUT-v4.3 Perceptual total: dE00=4.91427579 max_abs=0.01772768 pass=false
LUT-v4.3 Perceptual output matrix=false: dE00=0.18673660 max_abs=0.00073452 pass=false
LUT-v4.3 Perceptual output device max_abs=0.00806628
BPC LUT-v4.3 explicit input relative: dE00=0.00000000 max_abs=0.00000000 pass=true
INTENT LUT-v4.3 perceptual vs relative lcms: dE00=1.53403715 max_abs=0.00343352 pass=false
LUT-v4.3 RelativeColorimetric input matrix=false: dE00=1.44331476 max_abs=0.01039165 pass=false
BPC LUT-v4.3 RelativeColorimetric proof only: dE00=0.00000000 max_abs=0.00000000 pass=true
PROOF LUT-v4.3 RelativeColorimetric total: dE00=5.05102538 max_abs=0.01806537 pass=false
LUT-v4.3 RelativeColorimetric output matrix=false: dE00=0.02588587 max_abs=0.00009282 pass=true
LUT-v4.3 RelativeColorimetric output device max_abs=0.00091255
LUT-v4.3 Saturation input matrix=false: dE00=1.53403715 max_abs=0.00740169 pass=false
BPC LUT-v4.3 Saturation proof only: dE00=0.00000000 max_abs=0.00000000 pass=true
PROOF LUT-v4.3 Saturation total: dE00=4.91427579 max_abs=0.01772768 pass=false
LUT-v4.3 Saturation output matrix=false: dE00=0.18673660 max_abs=0.00073452 pass=false
LUT-v4.3 Saturation output device max_abs=0.00806628
INTENT LUT-v4.3 absolute vs relative lcms: dE00=0.00000000 max_abs=0.00000000 pass=true
LUT-v4.3 AbsoluteColorimetric input matrix=false: dE00=1.44331476 max_abs=0.01039165 pass=false
BPC LUT-v4.3 AbsoluteColorimetric proof only: dE00=0.00000000 max_abs=0.00000000 pass=true
PROOF LUT-v4.3 AbsoluteColorimetric total: dE00=5.05102538 max_abs=0.01806537 pass=false
LUT-v4.3 AbsoluteColorimetric output matrix=false: dE00=0.02588587 max_abs=0.00009282 pass=true
LUT-v4.3 AbsoluteColorimetric output device max_abs=0.00091255
CIEDE2000 known pair 2.04245897
``` 

## Historical baseline (before audit; superseded where indicated above)


## Source and dependency audit

- Cached moxcms versions: 0.8.1 and 0.8.2. Selected 0.8.2 for evaluation. Neither a changelog nor a release history is packaged with 0.8.2; README and source are the local evidence.
- Default features enable LUTs and SSE/AVX/NEON acceleration. Optional features include `any_to_any`, `options` (tetrahedral interpolation), and `extended_range` (matrix-shaper floating point).
- ICC v2 mft1/mft2 and v4 mAB/mBA LUTs are parsed (profile.rs, tag.rs); AToB/BToA tags are selected by intent (transform.rs:1201–1214). Absolute and relative select the same colorimetric tag; absolute adaptation requires separate verification.
- The f32 API uses normalized values and describes its precision as 14-bit. RGB LUT transforms normally resample into a 33³ grid (conversions/lut_transforms.rs:620 onwards). `any_to_any` uses staged evaluation only when its analysis requires it. Interpolation options explicitly force linear interpolation for Lab/XYZ and scene-linear RGB, unlike the lcms2 default tetrahedral interpolation.
- BPC is unavailable: TransformOptions.black_point_compensation and the implementation in conversions/bpc.rs and lut_transforms.rs are commented out. No proofing transform API, gamut-check, or alarm-code API is exposed.
- The referenced C source root `spikes/s4_dt_build/src/src/iop` is missing in this worktree. The existing dossiers docs/ports/colorin.md and docs/ports/colorout.md were read; they are secondary evidence only. No other worktree was accessed.

Darktable requirements from the local dossiers:
- colorin: RGB(A) float → Lab(A) float, selected intent, optional normalization via a second transform and blue mapping. No late correction argument in the lcms2 blue-mapping path. Exact creation flags require the missing C source.
- colorout: cmsCreateProofingTransform, Lab v4 D50 input, TYPE_LabA_FLT → TYPE_RGBA_FLT (TYPE_XYZA_FLT for XYZ). Output intent selected by pipe; proof intent relative colorimetric. Proof profile serialized and reopened; SOFTPROOFING | NOCACHE | BLACKPOINTCOMPENSATION, plus GAMUTCHECK in gamut mode. No COPY_ALPHA flag. Gamut mode replaces negative RGB with [0,1,1,0]. Normal mode uses a two-profile transform. Recovery tries built-in sRGB.
- Proofing cannot be faithfully mirrored with the cached public moxcms API. An unqualified shipping substitution would silently change behavior.


## Reproducible gate (test-only)

The isolated test crate bench/p469_icc has moxcms, lcms2, lcms2-sys and lx-par as dev-dependencies only. The shipping crates and their locks are unchanged. Generated ICCs use lcms2 serialization of 16-bit CLUTs, v2.1 and v4.3, AToB0/BToA0, identity shapers and a cross-channel term. This exercises interpolation and absent-intent fallback. Each direction and intent uses 49³ = 117,649 samples. The test uses normalized Lab packing for moxcms and native Lab float for lcms2. Linear D50 XYZ scores input and captured output profile differences; synthetic RGB output coordinates are directly scored. Delta E is lcms2 CIEDE2000. These diagnostic comparisons use the ordinary two-profile lcms2 float transform and default flags; exact darktable input flags could not be verified without its C source.

Run from the worktree root with CARGO_BUILD_JOBS=8, LX_THREADS=8, LX_QUIET_CRASH=1 and CARGO_TARGET_DIR set to the worktree target directory.

    cargo test --offline --release --manifest-path bench/p469_icc/Cargo.toml -- --nocapture --test-threads=1

**Gate failed.** Baseline synthetic: 15/16 failed (14 construction errors, one numerical failure). Experimental fallback (explicitly fill missing intent tags with perceptual; use generic Lab with Lab PCS) constructed all 16 but 12 failed. The 24 captured output profile files each failed all four intents (96/96). These include built-in profiles captured from darktable, synthetic shapers and p434-proof-narrow tested as an ordinary output profile. The workaround is experimental and does not establish an accurate Lab transform for all profiles. Matrix-shaper results here test the forced ICC route only. Existing exact matrix routines remain separate.

No standalone ICC files were found in the runtime share tree. Corpus contains CR3, NEF and DNG files; no JPEG/TIFF or standalone camera/CMYK ICC files were found there. Existing capture ICC profiles were used, but fixture pixel arrays, CMYK, embedded RAW/JPEG previews, and the actual darktable proof transform were not fully gated.

The synthetic successful constructions were bit-pattern invariant between a direct transform and lx-par bands with LX_THREADS=8. Timings below are single-thread moxcms versus single-thread lcms2, excluding construction. They are diagnostic rather than darktable best-path benchmarks. No GPU twin was evaluated because correctness is the immediate blocker.

### Per-profile and intent measurements

```text
builtins-t15i0-lcms.profile.icc Perceptual: dE00=3.38620133 max_abs_xyz=0.03123891 pass=false
builtins-t15i0-lcms.profile.icc RelativeColorimetric: dE00=3.38620133 max_abs_xyz=0.03123891 pass=false
builtins-t15i0-lcms.profile.icc Saturation: dE00=3.38620133 max_abs_xyz=0.03123891 pass=false
builtins-t15i0-lcms.profile.icc AbsoluteColorimetric: dE00=3.38620133 max_abs_xyz=0.03123891 pass=false
builtins-t1i0-lcms.profile.icc Perceptual: dE00=2.85624359 max_abs_xyz=0.02441108 pass=false
builtins-t1i0-lcms.profile.icc RelativeColorimetric: dE00=2.85624359 max_abs_xyz=0.02441108 pass=false
builtins-t1i0-lcms.profile.icc Saturation: dE00=2.85624359 max_abs_xyz=0.02441108 pass=false
builtins-t1i0-lcms.profile.icc AbsoluteColorimetric: dE00=2.85624359 max_abs_xyz=0.02441108 pass=false
builtins-t20i0-lcms.profile.icc Perceptual: dE00=3.40083421 max_abs_xyz=0.02949142 pass=false
builtins-t20i0-lcms.profile.icc RelativeColorimetric: dE00=3.40083421 max_abs_xyz=0.02949142 pass=false
builtins-t20i0-lcms.profile.icc Saturation: dE00=3.40083421 max_abs_xyz=0.02949142 pass=false
builtins-t20i0-lcms.profile.icc AbsoluteColorimetric: dE00=3.40083421 max_abs_xyz=0.02949142 pass=false
builtins-t21i0-lcms.profile.icc Perceptual: dE00=12.20467874 max_abs_xyz=0.43640324 pass=false
builtins-t21i0-lcms.profile.icc RelativeColorimetric: dE00=12.20467874 max_abs_xyz=0.43640324 pass=false
builtins-t21i0-lcms.profile.icc Saturation: dE00=12.20467874 max_abs_xyz=0.43640324 pass=false
builtins-t21i0-lcms.profile.icc AbsoluteColorimetric: dE00=12.20467874 max_abs_xyz=0.43640324 pass=false
builtins-t22i0-lcms.profile.icc Perceptual: dE00=6.58714783 max_abs_xyz=0.06607886 pass=false
builtins-t22i0-lcms.profile.icc RelativeColorimetric: dE00=6.58714783 max_abs_xyz=0.06607886 pass=false
builtins-t22i0-lcms.profile.icc Saturation: dE00=6.58714783 max_abs_xyz=0.06607886 pass=false
builtins-t22i0-lcms.profile.icc AbsoluteColorimetric: dE00=6.58714783 max_abs_xyz=0.06607886 pass=false
builtins-t23i0-lcms.profile.icc Perceptual: dE00=5.01513338 max_abs_xyz=0.06574935 pass=false
builtins-t23i0-lcms.profile.icc RelativeColorimetric: dE00=5.01513338 max_abs_xyz=0.06574935 pass=false
builtins-t23i0-lcms.profile.icc Saturation: dE00=5.01513338 max_abs_xyz=0.06574935 pass=false
builtins-t23i0-lcms.profile.icc AbsoluteColorimetric: dE00=5.01513338 max_abs_xyz=0.06574935 pass=false
builtins-t24i0-lcms.profile.icc Perceptual: dE00=6.42478499 max_abs_xyz=0.03383264 pass=false
builtins-t24i0-lcms.profile.icc RelativeColorimetric: dE00=6.42478499 max_abs_xyz=0.03383264 pass=false
builtins-t24i0-lcms.profile.icc Saturation: dE00=6.42478499 max_abs_xyz=0.03383264 pass=false
builtins-t24i0-lcms.profile.icc AbsoluteColorimetric: dE00=6.42478499 max_abs_xyz=0.03383264 pass=false
builtins-t25i0-lcms.profile.icc Perceptual: dE00=2.69812953 max_abs_xyz=0.02810264 pass=false
builtins-t25i0-lcms.profile.icc RelativeColorimetric: dE00=2.69812953 max_abs_xyz=0.02810264 pass=false
builtins-t25i0-lcms.profile.icc Saturation: dE00=2.69812953 max_abs_xyz=0.02810264 pass=false
builtins-t25i0-lcms.profile.icc AbsoluteColorimetric: dE00=2.69812953 max_abs_xyz=0.02810264 pass=false
builtins-t26i0-lcms.profile.icc Perceptual: dE00=3.44489922 max_abs_xyz=0.02757311 pass=false
builtins-t26i0-lcms.profile.icc RelativeColorimetric: dE00=3.44489922 max_abs_xyz=0.02757311 pass=false
builtins-t26i0-lcms.profile.icc Saturation: dE00=3.44489922 max_abs_xyz=0.02757311 pass=false
builtins-t26i0-lcms.profile.icc AbsoluteColorimetric: dE00=3.44489922 max_abs_xyz=0.02757311 pass=false
builtins-t2i0-lcms.profile.icc Perceptual: dE00=6.66672555 max_abs_xyz=0.02297729 pass=false
builtins-t2i0-lcms.profile.icc RelativeColorimetric: dE00=6.66672555 max_abs_xyz=0.02297729 pass=false
builtins-t2i0-lcms.profile.icc Saturation: dE00=6.66672555 max_abs_xyz=0.02297729 pass=false
builtins-t2i0-lcms.profile.icc AbsoluteColorimetric: dE00=6.66672555 max_abs_xyz=0.02297729 pass=false
builtins-t3i0-lcms.profile.icc Perceptual: dE00=1.02646850 max_abs_xyz=0.01134360 pass=false
builtins-t3i0-lcms.profile.icc RelativeColorimetric: dE00=1.02646850 max_abs_xyz=0.01134360 pass=false
builtins-t3i0-lcms.profile.icc Saturation: dE00=1.02646850 max_abs_xyz=0.01134360 pass=false
builtins-t3i0-lcms.profile.icc AbsoluteColorimetric: dE00=1.02646850 max_abs_xyz=0.01134360 pass=false
builtins-t4i0-lcms.profile.icc Perceptual: dE00=5.00581138 max_abs_xyz=0.06700775 pass=false
builtins-t4i0-lcms.profile.icc RelativeColorimetric: dE00=5.00581138 max_abs_xyz=0.06700775 pass=false
builtins-t4i0-lcms.profile.icc Saturation: dE00=5.00581138 max_abs_xyz=0.06700775 pass=false
builtins-t4i0-lcms.profile.icc AbsoluteColorimetric: dE00=5.00581138 max_abs_xyz=0.06700775 pass=false
p434-proof-narrow.icc Perceptual: dE00=6.99740914 max_abs_xyz=0.06361157 pass=false
p434-proof-narrow.icc RelativeColorimetric: dE00=6.99740914 max_abs_xyz=0.06361157 pass=false
p434-proof-narrow.icc Saturation: dE00=6.99740914 max_abs_xyz=0.06361157 pass=false
p434-proof-narrow.icc AbsoluteColorimetric: dE00=6.99740914 max_abs_xyz=0.06361157 pass=false
p434-shaper-linear.icc Perceptual: dE00=1.02202129 max_abs_xyz=0.01134187 pass=false
p434-shaper-linear.icc RelativeColorimetric: dE00=1.02202129 max_abs_xyz=0.01134187 pass=false
p434-shaper-linear.icc Saturation: dE00=1.02202129 max_abs_xyz=0.01134187 pass=false
p434-shaper-linear.icc AbsoluteColorimetric: dE00=1.02202129 max_abs_xyz=0.01134187 pass=false
p434-shaper-mixed.icc Perceptual: dE00=3.25797019 max_abs_xyz=0.02956182 pass=false
p434-shaper-mixed.icc RelativeColorimetric: dE00=3.25797019 max_abs_xyz=0.02956182 pass=false
p434-shaper-mixed.icc Saturation: dE00=3.25797019 max_abs_xyz=0.02956182 pass=false
p434-shaper-mixed.icc AbsoluteColorimetric: dE00=3.25797019 max_abs_xyz=0.02956182 pass=false
synthetic-fit-partial.icc Perceptual: dE00=3.95906089 max_abs_xyz=0.02883869 pass=false
synthetic-fit-partial.icc RelativeColorimetric: dE00=3.95906089 max_abs_xyz=0.02883869 pass=false
synthetic-fit-partial.icc Saturation: dE00=3.95906089 max_abs_xyz=0.02883869 pass=false
synthetic-fit-partial.icc AbsoluteColorimetric: dE00=3.95906089 max_abs_xyz=0.02883869 pass=false
synthetic-mask-000.icc Perceptual: dE00=1.02202129 max_abs_xyz=0.01134187 pass=false
synthetic-mask-000.icc RelativeColorimetric: dE00=1.02202129 max_abs_xyz=0.01134187 pass=false
synthetic-mask-000.icc Saturation: dE00=1.02202129 max_abs_xyz=0.01134187 pass=false
synthetic-mask-000.icc AbsoluteColorimetric: dE00=1.02202129 max_abs_xyz=0.01134187 pass=false
synthetic-mask-001.icc Perceptual: dE00=35.00235731 max_abs_xyz=0.20804760 pass=false
synthetic-mask-001.icc RelativeColorimetric: dE00=35.00235731 max_abs_xyz=0.20804760 pass=false
synthetic-mask-001.icc Saturation: dE00=35.00235731 max_abs_xyz=0.20804760 pass=false
synthetic-mask-001.icc AbsoluteColorimetric: dE00=35.00235731 max_abs_xyz=0.20804760 pass=false
synthetic-mask-010.icc Perceptual: dE00=3.33695240 max_abs_xyz=0.02933675 pass=false
synthetic-mask-010.icc RelativeColorimetric: dE00=3.33695240 max_abs_xyz=0.02933675 pass=false
synthetic-mask-010.icc Saturation: dE00=3.33695240 max_abs_xyz=0.02933675 pass=false
synthetic-mask-010.icc AbsoluteColorimetric: dE00=3.33695240 max_abs_xyz=0.02933675 pass=false
synthetic-mask-011.icc Perceptual: dE00=43.96184397 max_abs_xyz=0.23474035 pass=false
synthetic-mask-011.icc RelativeColorimetric: dE00=43.96184397 max_abs_xyz=0.23474035 pass=false
synthetic-mask-011.icc Saturation: dE00=43.96184397 max_abs_xyz=0.23474035 pass=false
synthetic-mask-011.icc AbsoluteColorimetric: dE00=43.96184397 max_abs_xyz=0.23474035 pass=false
synthetic-mask-100.icc Perceptual: dE00=42.72446468 max_abs_xyz=0.23284116 pass=false
synthetic-mask-100.icc RelativeColorimetric: dE00=42.72446468 max_abs_xyz=0.23284116 pass=false
synthetic-mask-100.icc Saturation: dE00=42.72446468 max_abs_xyz=0.23284116 pass=false
synthetic-mask-100.icc AbsoluteColorimetric: dE00=42.72446468 max_abs_xyz=0.23284116 pass=false
synthetic-mask-101.icc Perceptual: dE00=4.07440627 max_abs_xyz=0.02908510 pass=false
synthetic-mask-101.icc RelativeColorimetric: dE00=4.07440627 max_abs_xyz=0.02908510 pass=false
synthetic-mask-101.icc Saturation: dE00=4.07440627 max_abs_xyz=0.02908510 pass=false
synthetic-mask-101.icc AbsoluteColorimetric: dE00=4.07440627 max_abs_xyz=0.02908510 pass=false
synthetic-mask-110.icc Perceptual: dE00=34.79497610 max_abs_xyz=0.20622551 pass=false
synthetic-mask-110.icc RelativeColorimetric: dE00=34.79497610 max_abs_xyz=0.20622551 pass=false
synthetic-mask-110.icc Saturation: dE00=34.79497610 max_abs_xyz=0.20622551 pass=false
synthetic-mask-110.icc AbsoluteColorimetric: dE00=34.79497610 max_abs_xyz=0.20622551 pass=false
synthetic-mask-111.icc Perceptual: dE00=6.01384387 max_abs_xyz=0.03181124 pass=false
synthetic-mask-111.icc RelativeColorimetric: dE00=6.01384387 max_abs_xyz=0.03181124 pass=false
synthetic-mask-111.icc Saturation: dE00=6.01384387 max_abs_xyz=0.03181124 pass=false
synthetic-mask-111.icc AbsoluteColorimetric: dE00=6.01384387 max_abs_xyz=0.03181124 pass=false
workaround=false v2.1 Perceptual output=false: construction FAILED UnsupportedProfileConnection
workaround=false v2.1 Perceptual output=true: dE00=0.00688462 max_abs=0.00001255 invariant=true lcms=11.0996ms moxcms=5.8832ms pass=true
workaround=false v2.1 RelativeColorimetric output=false: construction FAILED UnsupportedLutRenderingIntent(Perceptual)
workaround=false v2.1 RelativeColorimetric output=true: construction FAILED UnsupportedLutRenderingIntent(Perceptual)
workaround=false v2.1 Saturation output=false: construction FAILED UnsupportedLutRenderingIntent(Perceptual)
workaround=false v2.1 Saturation output=true: construction FAILED UnsupportedLutRenderingIntent(Perceptual)
workaround=false v2.1 AbsoluteColorimetric output=false: construction FAILED UnsupportedLutRenderingIntent(Perceptual)
workaround=false v2.1 AbsoluteColorimetric output=true: construction FAILED UnsupportedLutRenderingIntent(Perceptual)
workaround=false v4.3 Perceptual output=false: construction FAILED UnsupportedProfileConnection
workaround=false v4.3 Perceptual output=true: dE00=0.19449512 max_abs=0.00806628 invariant=true lcms=21.1009ms moxcms=1.3413ms pass=false
workaround=false v4.3 RelativeColorimetric output=false: construction FAILED UnsupportedLutRenderingIntent(Perceptual)
workaround=false v4.3 RelativeColorimetric output=true: construction FAILED UnsupportedLutRenderingIntent(Perceptual)
workaround=false v4.3 Saturation output=false: construction FAILED UnsupportedLutRenderingIntent(Perceptual)
workaround=false v4.3 Saturation output=true: construction FAILED UnsupportedLutRenderingIntent(Perceptual)
workaround=false v4.3 AbsoluteColorimetric output=false: construction FAILED UnsupportedLutRenderingIntent(Perceptual)
workaround=false v4.3 AbsoluteColorimetric output=true: construction FAILED UnsupportedLutRenderingIntent(Perceptual)
workaround=true v2.1 Perceptual output=false: dE00=7.97513050 max_abs=0.01490732 invariant=true lcms=19.04ms moxcms=6.6643ms pass=false
workaround=true v2.1 Perceptual output=true: dE00=0.00688462 max_abs=0.00001255 invariant=true lcms=11.0667ms moxcms=6.9133ms pass=true
workaround=true v2.1 RelativeColorimetric output=false: dE00=1.39716133 max_abs=0.01016568 invariant=true lcms=11.4373ms moxcms=9.0447ms pass=false
workaround=true v2.1 RelativeColorimetric output=true: dE00=0.00596284 max_abs=0.00001255 invariant=true lcms=14.2731ms moxcms=10.9541ms pass=true
workaround=true v2.1 Saturation output=false: dE00=1.39716133 max_abs=0.01016568 invariant=true lcms=15.2846ms moxcms=8.169ms pass=false
workaround=true v2.1 Saturation output=true: dE00=0.00596284 max_abs=0.00001255 invariant=true lcms=11.7144ms moxcms=5.8475ms pass=true
workaround=true v2.1 AbsoluteColorimetric output=false: dE00=1.39716133 max_abs=0.01016568 invariant=true lcms=18.4011ms moxcms=10.5724ms pass=false
workaround=true v2.1 AbsoluteColorimetric output=true: dE00=0.00596284 max_abs=0.00001255 invariant=true lcms=19.3057ms moxcms=10.7787ms pass=true
workaround=true v4.3 Perceptual output=false: dE00=1.53403733 max_abs=0.00740166 invariant=true lcms=21.9815ms moxcms=1.7206ms pass=false
workaround=true v4.3 Perceptual output=true: dE00=0.19449512 max_abs=0.00806628 invariant=true lcms=21.5103ms moxcms=1.3349ms pass=false
workaround=true v4.3 RelativeColorimetric output=false: dE00=1.44331819 max_abs=0.01039162 invariant=true lcms=17.1357ms moxcms=1.163ms pass=false
workaround=true v4.3 RelativeColorimetric output=true: dE00=0.02671311 max_abs=0.00095356 invariant=true lcms=15.5445ms moxcms=1.0514ms pass=false
workaround=true v4.3 Saturation output=false: dE00=1.53403733 max_abs=0.00740166 invariant=true lcms=22.9893ms moxcms=1.934ms pass=false
workaround=true v4.3 Saturation output=true: dE00=0.19449512 max_abs=0.00806628 invariant=true lcms=25.2777ms moxcms=1.4296ms pass=false
workaround=true v4.3 AbsoluteColorimetric output=false: dE00=1.44331819 max_abs=0.01039162 invariant=true lcms=15.7432ms moxcms=1.5055ms pass=false
workaround=true v4.3 AbsoluteColorimetric output=true: dE00=0.02671311 max_abs=0.00095356 invariant=true lcms=17.1623ms moxcms=1.0527ms pass=false
```

## Existing gates

Ran both unmodified crates with cargo test --offline --release, shared worktree target, CARGO_BUILD_JOBS=8, LX_QUIET_CRASH=1 and LX_THREADS=8, then LX_THREADS=1. All passed, including colorin 4 gate1 + 9 oracle tests and colorout 18 unit + 9 gate1 + 6 gate3 + 2 thread invariance + 1 timing test. No tolerances changed.

## Upstream issue draft (local, unsent)

**Title:** ICC float LUT compatibility: missing intent fallback, Lab PCS connection failures, precision and proofing/BPC gaps in 0.8.2

**Reproduction:** run the isolated gate above. It generates matrixless display-class RGB/Lab profiles serialized by Little CMS, with v2/v4 CLUT tags. Perceptual-only tags are accepted by Little CMS for all four intents. moxcms rejects non-perceptual transforms with UnsupportedLutRenderingIntent and RGB→Lab using the serialized Lab v4 profile with UnsupportedProfileConnection. Filling missing tags and explicitly setting generic Lab PCS permits construction but still produces material errors (see data above). For example v4 perceptual Lab→RGB yields dE00 0.19449512 and max abs 0.00806628. Expected: equivalent intent selection and stage evaluation with tetrahedral interpolation, including ICC v2/v4 PCS encoding, absolute colorimetry and black-point handling. Please provide a precision-preserving staged float path without 33³ resampling, intent fallback semantics, BPC, and proofing/gamut-check support. Investigate the v4 perceptual discrepancy independently of the missing intent tags. A reduced reproduction is in tests/parity.rs.

## Status

P4-69 is blocked at acceptance. Direct source verification requires the darktable source tree in this worktree (the documented cref source path is absent). Cached moxcms lacks required proofing/BPC features and fails numerical comparisons even with explicit intent fallback. No production fallback wired because the tested implementation cannot satisfy the approved tolerance and would silently change behavior. No lcms2 shipping dependency added. No existing tests weakened. The test-only gate intentionally fails on the current implementation and is isolated from existing shipping crates. The remaining work is to obtain the source in this worktree, address the moxcms compatibility issues, complete corpus/fixture and darktable flags verification, integrate both fallback entry points, and benchmark against darktable with only passing transforms.
Verified with cargo tree --offline --edges normal on colorin, colorout, and the isolated gate: neither lcms2 nor lcms2-sys occurs in any normal dependency graph. All builds used the shared worktree target directory.


# P4-69 lcms2 implementation (2026-12-20)

Owner dropped moxcms; the previous diagnostic is historical. New acceptance is bit-exact darktable lcms2 parity through lx-cms.


## Initial lcms2 gate

The static MSVC build (lcms2-sys 4.2.0, encoded version 2200) matches the shipped GCC DLL on all 60 new direct-call fixture cases at LX_THREADS=8, 4913 pixels/case, all four lanes including alpha. No DLL substitution is required for this measured set. The new capture script uses the exact C APIs from colorin and colorout, with synthetic printer-class v2/v4 LUTs, captured sRGB and narrow proof profile. The fixture directory is owned by this worktree, outside the read-only junction. Existing module-oracle captures are separate evidence; the module oracle has hardcoded paths into the forbidden original tree and its extended bridge is absent here.


## Final implementation and gate

The initial direct-call gate has been superseded by 155 cases. The existing module_oracle extended bridge could not be used from this worktree, so `bench/p469_icc/capture_lcms2.py` calls the real shipped `libcolorin.dll` and `libcolorout.dll` exported CPU `process()` callbacks in a headless process. It assembles the committed ICC pieces using offsets verified against the pinned DLL disassembly, checks SHA-256 for all three darktable binaries before invoking callbacks, and uses the exact lcms2 creation calls from the darktable source. It does not invoke `commit_params` or the live registry. The only files written by the capture script are under `bench/p469_icc/lcms2-fixtures`. This is a separate synthetic fixture set, backed by the shipped binaries rather than a reimplementation of their pixel arithmetic.

- 107 actual module process captures, each checked for byte-identical darktable outputs at 1 and 8 OpenMP threads. 48 additional direct DLL controls isolate explicit BPC flags and proof without BPC. 155 × 4913 × 4 = 3,046,060 float lanes per Rust thread mode. All lanes match **exactly** (zero differing bits, maximum absolute error zero) at LX_THREADS=1 and LX_THREADS=8, including all alpha lanes. This also establishes thread invariance.
- Profiles: synthetic printer-class RGB/Lab v2.1 and v4.3 with AToB0/BToA0 CLUTs, darktable's captured sRGB, Adobe RGB and linear Rec.2020 profiles, XYZ, a captured narrow proof profile and a generated lifted-black v2.4 RGB profile. All four intents for the main profiles are covered. Lifted-black BPC on/off produces distinct outputs for perceptual, relative and saturation intents; BPC off/on is a real numerical control. Absolute intent has no difference, as expected. The ordinary narrow proof roundtrip does not reveal a standalone BPC difference in this set.
- colorin: direct RGBA/XYZA to LabA, legacy blue mapping (ignores late correction), late correction (four-channel multiplication), and normalization via two transforms with clipping and in-place Lab conversion. Normalization construction follows the source's direct + two-transform sequence with direct fallback if clipping creation fails. An unsupported input transform retries the existing linear Rec.709 matrix path.
- colorout: LabA to RGBA/XYZA uses `cmsCreateProofingTransform` with relative proof intent, mode-dependent flags, temporary proof serialization/reopen, and cyan replacement for negative RGB in gamut mode. In the fixture that forces gamut mode without an active temporary proof, there are 2676 cyan pixels. The standard positive lcms2 alarm values are also checked by the gamut fixtures, and isolated custom red and green alarm contexts are independently tested by `lx-cms/tests/api.rs`. Normal-mode unsupported output retries the existing sRGB matrix path; proof-mode retry builds the darktable D65 sRGB output profile through the wrapper. The commit APIs take resolved profiles and effective pipe mode, preserving the existing ordinary matrix and Lab-copy entry points.
- `lx-cms` is a safe Rust API over bundled static lcms2-sys 4.2.0 (encoded version 2200). File and memory profile opening enforce a 16 MiB cap. Four-lane packed float formats, bounded buffer lengths, alpha preservation, COPY_ALPHA and per-context custom alarms are tested. The float transform's C implementation has local pixel state and immutable pipelines; native handles are reference-counted, and only these float transforms are shared over lx-par bands. No plugins or changes to the default context are exposed. A private context for each default transform caused gamut-alarm pixels to contend on lcms2's context lookup mutex. The final implementation uses the static library's unchanged default context just as darktable does and allocates isolated contexts for custom alarm codes. This restored gamut throughput while preserving all exact comparisons.
- Backend decision: **bundled lcms2 2.20 built with MSVC**. Zero observed numerical discrepancies against the GCC-built darktable DLL across the complete new fixture set. No compiler flag changes or runtime DLL substitution are needed for the tested paths.

## Speed versus darktable

The capture records the best of five `process()` calls at 1 and 8 OpenMP workers, excluding transform construction, using aligned 17 × 289 RGBA buffers. Compare each Rust minimum against the faster of the two darktable measurements for that exact pixel fixture. `bench/p469_icc/lcms2-single.log` and `lcms2-eight.log` include per-case pixel differences and nanoseconds. The 48 direct DLL BPC controls are excluded from module-speed calculations because they do not correspond to standalone darktable mode selections.

At 8 Rust workers, median ratios (darktable best / Rust, greater than 1 is faster) are input 1.782× (33 module cases), ordinary output 1.728× (25), proofing 1.575× (24), gamut 2.200× (25). The minimum ratios are 0.762× input, 1.051× ordinary output, 0.914× proofing, 1.372× gamut. Small-frame thread scheduling causes some input/proof cases to trail the best darktable timing. At one Rust worker against darktable's best of 1/8, the medians are 0.329×, 0.338×, 0.304× and 0.389× respectively. These are synthetic small-frame CPU measurements, not a full export/UI benchmark. The ICC branch is CPU-only in darktable (`process_cl_ready = FALSE`).

## Reproduction and existing gates

Run all commands from the worktree root with `CARGO_BUILD_JOBS=8`, `LX_QUIET_CRASH=1`, `CARGO_TARGET_DIR` pointing to this worktree's `target`, and `LX_THREADS=8` (repeat tests with `LX_THREADS=1`).

```powershell
C:/msys64/ucrt64/bin/python.exe bench/p469_icc/capture_lcms2.py
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-cms
cargo test --offline --release --manifest-path ports/lx-op-colorin/Cargo.toml
cargo test --offline --release --manifest-path ports/lx-op-colorout/Cargo.toml
cargo check --offline --manifest-path luminexis/Cargo.toml -p lx-pipe
```

Both original gates pass unchanged in both thread modes: colorin 13 tests, colorout 36 tests (18 unit, 9 gate1, 6 gate3, 2 thread invariance, 1 timing). The new ICC integration gate and two wrapper API tests also pass at both widths. `lx-pipe` checks successfully. No existing test source or tolerance was weakened; the superseded, intentionally failing moxcms experiment's manifest and lock were renamed with `.moxcms-retired` suffixes so they do not constitute an active second direct linking crate. Its test source and measured data remain intact in `bench/p469_icc/tests` and the earlier report sections.

`cargo tree --offline --edges normal -i lcms2-sys` in the application workspace shows only `lx-cms` directly depending on it, then colorin and lx-pipe. The standalone colorout crate also depends only on `lx-cms` for ICC. Neither port uses moxcms. The pre-existing application dependency `image 0.25.10` (via lx-app, lx-library, and Slint) itself includes moxcms 0.8.2 transitively. Only image 0.25.10 is cached and both application crates explicitly require it. Removing that unrelated transitive dependency would require changing the existing image/UI dependency stack, so the owner should distinguish this from the dropped P4-69 ICC backend. README and third-party license documentation record the sanctioned wrapper.

All commands ran only from this worktree with a single offline target directory. The read-only junctions were used only as inputs. No git commands or GUI windows were used. No access-denied error occurred.

Source cross-check: `common/iop_profile.c:124-142` uses the same LabA/RGBA float transforms and zero flags for RGB/Lab helpers; its CMYK proofing helper at 243-252 intentionally differs from colorout, using an RGB working output and COPY_ALPHA, with the same selected intent for both intent arguments. That independent helper is outside the two module fallback ports. `common/colorspaces.c:108-145` rejects any CLUT in the selected direction for any of the four intents before matrix extraction. The new commit APIs consume the result of that profile-resolution/matrix-rejection decision; the full live darktable registry and arbitrary matrix extraction remain outside this fixture gate. 
