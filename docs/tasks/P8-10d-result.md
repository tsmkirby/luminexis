# P8-10d: Colour looks and lens controls

Engine and saved edit work is in the working tree. No panel changes. See
[rendering choices and source credits](../ports/looks.md).

## Behaviour

- One SHA-256 look revision per photo, with optional percentage, undo, reset
  and a separate Sync selection off by default. Existing DCP/LCP identifiers
  stay unchanged. The worker caches failed loads and warns once per selection.
  The offscreen edit accepts `LX_BENCH_EXPORT_EDIT=look=<path>[@<percent>]`.
- The worker temporarily substitutes an installed DCP matched by name and
  camera. A missing match leaves the previous DCP in place. Removing the look
  or setting adjustable Amount to zero restores it. A fixed look runs at 100%.
  A supplied base uses the existing profile curve switch when a camera profile
  was selected. With no prior profile it defaults on and cannot independently
  be disabled in that state.
- XMP supports HSV LookTable, RGB table and its strength, composite and RGB
  PV2012 curves and GrayMixer monochrome. Unsupported settings are exposed on
  the parsed look. Cube supports 1D and 3D through 65 with domain limits in
  encoded sRGB after tone mapping. No Adobe rendering oracle was available.
  The chosen order, blend above 100%, curve interpolation and mixer are
  approximations. The base profile changes discretely above zero.
- Manual lens matching bypasses maker and name checks. RAW, projection,
  focal length and calibration checks remain. Sync accepts the same lens
  name ignoring case and surrounding whitespace, or an unnamed destination.
  Older target edits can use catalogue metadata. Distortion, fringing and
  vignetting default on. All off bypasses correction. Distortion off leaves
  drawn mask geometry unchanged.
- Profile hashes cover Amount and switches in stock, Fit and presence/local
  checkpoints. A corrected camera buffer is tied to its lens settings.
  CPU processing joins tone strips where available. Whole and observed
  routes can apply the point transform in place at the stage boundary.
  The GPU uses the camera shader helpers and a separate resident dispatch
  after tone mapping. The pre-tone camera pass cannot apply a finished-picture
  cube. The presence/local path can finish on CPU after GPU tone processing.
  No added image pass or table upload without a look.

## Installed inventory

Read-only scan with LX_LOOK_INVENTORY set to the installed Settings directory.
1,022 XMP files, 619 looks. **481 fully supported, 41 partial, 97 refused or
unavailable.** Twelve have ProfileGainTableMap, including the two Adaptive
looks. The other 85 reference an absent embedded table. External table lookup
is unavailable. Counts measure parsing and preparation, not visual equivalence.
The SHA-256 of the concatenated file digests in path order was identical before
and after, `adb57d653583a8095ab43545bfdfacd9ea969709d96a30579ba8dea58120ad3d`.
Each key below counts once per partial look. Refused files are excluded.

| Count per key | Unsupported settings |
|---:|---|
| 26 | `Clarity2012` |
| 20 | `Contrast2012` |
| 12 | `CurveRefineSaturation`, `Shadows2012`, `SplitToningBalance`, `SplitToningHighlightHue`, `SplitToningHighlightSaturation`, `SplitToningShadowHue`, `SplitToningShadowSaturation` |
| 10 | `Exposure2012` |
| 9 | `ColorGradeBlending`, `ColorGradeGlobalHue`, `ColorGradeGlobalLum`, `ColorGradeGlobalSat`, `ColorGradeHighlightLum`, `ColorGradeMidtoneHue`, `ColorGradeMidtoneLum`, `ColorGradeMidtoneSat`, `ColorGradeShadowLum`, `ParametricDarks`, `ParametricHighlightSplit`, `ParametricHighlights`, `ParametricLights`, `ParametricMidtoneSplit`, `ParametricShadowSplit`, `ParametricShadows` |
| 8 | `Saturation` |
| 7 | `SaturationAdjustmentBlue` |
| 6 | `Highlights2012`, `Vibrance`, `Whites2012` |
| 5 | `HueAdjustmentBlue`, `HueAdjustmentGreen`, `IncrementalTemperature`, `IncrementalTint`, `SaturationAdjustmentGreen` |
| 4 | `HueAdjustmentRed`, `SaturationAdjustmentOrange` |
| 3 | `HueAdjustmentYellow`, `LuminanceAdjustmentBlue`, `LuminanceAdjustmentGreen`, `SaturationAdjustmentRed` |
| 2 | `HueAdjustmentAqua`, `LuminanceAdjustmentOrange`, `LuminanceAdjustmentYellow`, `SaturationAdjustmentAqua`, `SaturationAdjustmentYellow` |
| 1 | `Blacks2012`, `ColorVariance`, `HueAdjustmentOrange`, `LuminanceAdjustmentAqua`, `LuminanceAdjustmentRed`, `PointColors`, `PostCropVignetteAmount`, `PostCropVignetteFeather`, `PostCropVignetteHighlightContrast`, `PostCropVignetteMidpoint`, `PostCropVignetteRoundness`, `PostCropVignetteStyle` |

## Verification

Offscreen Windows, RTX 4090 Vulkan. Commands from luminexis, all with
`cargo test --offline` followed by the listed arguments. 73 distinct passing
tests across these selections. No full workspace suite.

| Arguments | Passed |
|---|---:|
| `-p lx-semantic --lib` | 44 |
| `-p lx-library --test profiles` | 2 |
| `-p lx-profiles --test discover` | 8 |
| `-p lx-profiles --test looks -- --nocapture` including inventory | 5 |
| `-p lx-profiles --test bigtable xmp_` | 4 |
| `-p lx-app --lib profile_` including injected base restoration and undo | 6 |
| `-p lx-app --lib grouped_masks_follow_the_lens_profile -- --nocapture` | 1 |
| `-p lx-pipe --lib creative_ -- --nocapture --test-threads=1` | 3 |

Independent f64 maxima were 1.672e-7 for tetrahedral sampling and Amount,
9.196e-7 for curve and Amount. Tests include neutral ramps, scalar tails,
bitwise zero and removal, all lens corrections off and repeated changes
through a single PresencePreview. The drawn-mask test checked shading-only
geometry within 0.2 px and local look changes within 1.312e-6. Its RAW
SHA-256 before and after was
`C24A103E579089EF845C347E08B7E969F574A1C9EFDFDE54AF51F2E1A4FC0900`.

Final eight-worker linear RGB maxima with a noisy 6244 x 1824 Bayer frame,
3D cube at 120%. Lab routes converted back to working RGB for comparison.

| Comparison | Max abs |
|---|---:|
| Fit CPU / GPU | 3.011e-6 |
| Whole CPU / GPU export | 6.795e-6 |
| StockCache::render_window whole / GPU export | 6.795e-6 |
| 700 x 500 interior CPU window / whole crop and GPU detail | 4.948e-6 |
| Half-size CPU / GPU | 1.729e-6 |
| GPU bands / whole | 0 |
| Masked CPU / GPU | 7.630e-6 |

All below 1e-5, within one rounded linear 16-bit code. No encoded file
comparison. Additional 384 x 288 Bayer and X-Trans crop/rotation tests with
XMP curves and GrayMixer covered sigmoid, filmicrgb, AgX and BaseCurve
(max 1.610e-6). Fit with DCP curve off/on and cache changes stayed below
1.729e-6. One-worker route suite passed before the last matrix refinement
(max 7.451e-6), eight-worker suite passed after it. The drawn-mask run
also predates the matrix refinement. No tolerances changed.

## Performance and failures

Release median of nine in-place runs in ms, 1,048,576 RGBA pixels at 150%.
Input restoration and preparation excluded. Run with `LX_LOOK_KERNEL_MS=1`
and `LX_THREADS` set per column, `cargo test --offline --release -p lx-profiles
--test looks creative_lanes -- --nocapture`.

| Kernel | 1 | 8 | 32 | Output fingerprint at all counts |
|---|---:|---:|---:|---|
| 1D size 3 | 18.177 | 3.029 | 2.470 | aef62a6b65ff1390 |
| 3D size 2 | 21.393 | 2.930 | 2.293 | ead471d947f88bbe |

- A cold RCD window on noisy 6244 x 1200 input differed by 0.564421.
  Look-enabled bare RCD detail now includes complete tiles. BaseCurve bin
  truncation caused 3.2663e-5 differences. Pointwise BaseCurve interpolates
  adjacent bins with a look on both engines. Exposure fusion keeps its old path.
- An uneven Fit showed a 0.692069 discrepancy with eight workers. The camera
  curve split flat floats across workers in the middle of RGBA pixels. Using
  pixel-aligned bands fixes this even for existing DCP-only edits affected by
  the bug. Those previously incorrect pixels can change without a look.
  **Guide proposal:** include odd Fit dimensions and vary worker counts.
  For interleaved pixels use par_bands_mut with the channel stride. The
  minimum chunk size of zip_chunks_mut does not guarantee pixel alignment.
- An early route process exited with c0000005 after bands. Cause unconfirmed.
  Releasing whole-frame test buffers before masks allowed subsequent runs,
  including the larger frame, to complete. Release assembly generation also
  hit c0000005 once with a 32 MiB stack and succeeded with 128 MiB.
  No command timed out. Task-specific `cargo clean --offline` removed 5.0 GiB.
  Final target size **0 bytes**.

## Performance guide section 9

- [x] Parity at 1 and 8 workers as scoped above. Identical final release
  kernel fingerprints. No pre-existing end-to-end look baseline.
- [x] lx-vmath each3! eight-lane tests against scalar including NaN and -0.
- [x] `cargo rustc --offline --release -p lx-profiles --lib -- --emit=asm=<target>/end.s -C codegen-units=1`
  produced 0 calls matching `__mm256_` and 58 vgather matches.
- [x] No new image-sized allocation per frame, tile or band for the look.
  Immutable CPU tables and resident GPU storage keyed by revision. Amount
  changes update a scalar.
- [x] Parallel strips or pixel bands. See 1 and 32 worker timings above.
- [x] Neutral bypass before base override and processing for adjustable looks.
- [x] Point processing joins strips. RCD window alignment checked against crop.
- [x] Stage hashes, Fit, corrected lens buffers and CheckpointKey.profiles
  tested by warm changes and restoration.
- [ ] Fit, detail, whole, bands, half, crop, rotation and both sensors sampled.
  No exhaustive cross-product, separate Loupe interaction or real app run.
- [x] f32 prewarmed GPU path uses the resident image and cached look data,
  no extra readback. Active look uses a separate dispatch.
- [ ] No equivalent combined operation in the shipped darktable oracle for
  an equal-work comparison. No GPU timing or peak memory comparison.

## Remaining verification and limits

- Real app integration and GPU timing belong to the integrator. No GUI,
  end-to-end bench export, actual installed DCP selection test or cold scan
  timing. Matching currently searches installed DCPs on selection changes.
  No Metal host here. No new Windows-only dependencies or bridge use.
- The GPU route fixtures exercise cube and XMP curves/gray. Embedded HSV
  and RGB payload fixtures were checked on CPU only. No installed table data
  was copied for GPU fixtures. Separate Mixer Auto candidate analysis was
  outside the tested render routes and has no dedicated look integration.
- Missing external table payloads prevent the 85 references from rendering.
  Proprietary Adobe processing and unsupported slider combinations remain
  unverified. No real-photo Delta E or encoded 16-bit parity claim.

## Integration

Real exports of a D750, X-T5, Canon R5 and a JPEG, nine looks each (five of the Adobe Raw group, Artistic 01, Vintage 01 at 0, 100 and 200 %,
a cube): CPU and GPU within 1 code at 16 bit, one single pixel at 4. Amount 0 gives the original file. 24 exports without a look are
identical to `main`.

Changed while integrating:

- The hue and saturation table of a look ran after the tone curve. It belongs behind the table of the camera profile, before the curve
  (sources in `docs/ports/looks.md`). It now runs in the camera stage, also without a camera profile. The test compares it with the same
  table inside a camera profile. The pictures moved by up to about 12 of 255 levels at the strongest spots.
- A look searched Adobe's folder (4,439 files here) for its camera profile while rendering. The edit now stores the profile (`LookEdit.base`) and
  reads it from the LUMINEXIS library. `Catalogue::camera_profile_named` finds it when a look is chosen.
- Copied settings use the camera profile of the same name for the body of each photo, for looks and for a chosen camera profile.

Exposure drag on a Canon R5, median ms, `main` / no profile / Adobe Color / Vintage 01 / cube:

| | GPU | CPU |
|---|---|---|
| Fit | 4.7 / 5.0 / 4.7 / 4.9 / 5.0 | 16.6 / 17.1 / 20.1 / 18.2 / 17.8 |
| 1.2x | 5.0 / 5.0 / 5.1 / 5.1 / 4.7 | 19.3 / 19.8 / 24.0 / 24.1 / 21.0 |
| 2x | 7.6 / 7.6 / 6.7 / 6.7 / 7.2 | 33.8 / 35.2 / 48.2 / 42.8 / 40.1 |
| 100 % | 6.2 / 6.5 / 6.5 / 6.3 / 6.4 | 33.4 / 32.3 / 40.9 / 38.8 / 36.9 |

No Adobe program was available for comparison, so how close a look comes to Lightroom is not measured. 85 of 619 looks name a colour table that
is in none of the installed files, and are refused.

## Proposed STATUS row

| P8-10d | Saved colour looks and manual lens switches | Native CPU and Vulkan routes passed targeted tests. 481 installed looks supported, 41 partial, 97 unavailable. App integration and comparative timing pending. |

## Proposed README text

A photo can store one Adobe XMP look or a 1D or 3D cube LUT. Adjustable
looks range from 0 to 200%. Removing a look restores the previous camera
profile. Sync can copy the look separately. Lens distortion, colour fringing
and vignetting can be switched independently.
