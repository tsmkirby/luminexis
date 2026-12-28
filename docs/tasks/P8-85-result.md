# P8-85 Colour Calibration

## Implementation

The six primary controls use darktable 5.6.2 RGB primaries with zero tint. Hue spans ±12 degrees. Saturation maps to purity 0.6–1.4. Each rotation measures distance to the working triangle along the new ray. The RGB white is Rec.2020 D65, expressed in the adapted ICC coordinates used by Sigmoid. See [the source trace](../ports/primaries.md).

A single matrix combines the primary transform and the output rows. Its coordinates are R−B, G−B and B, so the third coefficient is the requested row sum. Equal RGB inputs remain exactly equal when all three sums are 100%. An unbalanced row deliberately changes grey. Make 100 % scales the row and distributes integer rounding by largest remainder. The action is disabled for zero sums and proportional results outside ±200%, where no proportional solution exists.

Calibration follows camera adaptation and scene profile tables. Moving it through clipping or nonlinear tables changes pixels. It shares the post-adaptation strip and in-place GPU dispatch with the camera look. Without a look the shader skips profile conversions. Without calibration there is no calibration matrix or extra dispatch. A raster with no camera adaptation uses a separate CPU boundary in working RGB. Neutral primary controls bypass the primary calculation even for a mixer-only edit. This matters because darktable's enabled zero-angle, unit-purity operation can differ from identity.

The stored edit adds an optional 15-value array. Existing edits default to unchanged. The 15 transfer settings and panel ID 9 are appended so earlier indices retain their meanings. Old layouts insert the closed card after Colour. Reset leaves white balance and camera settings alone. Fold and output selection are view state. Copy and sync use the existing empty dialog selection.

The white picker samples the sensor using geometry registration. Light Auto keeps calibration while resetting its eight controls. The Mixer measures the working image after calibration and before its own adjustment. History hashes change at the camera adaptation boundary. Fit, presence, mask and document keys include calibration.

## Verification

* Generated the text fixture with the shipped s4 darktable-cli and synthetic PFM patches using `python -B bench/primaries.py <s4-install>/bin/darktable-cli.exe`. The CPU module dumps capture input and output independently of other modules. No bridge or new platform dependency.
* In ports/lx-op-sigmoid, `cargo test --offline --release --lib primaries:: -- --nocapture` passed 3 tests. All 648 raw components across 27 parameter sets matched the CLI bits. The grey-preserving application differed by at most 2.8312206e-7 linear. All 64 corners preserved greys and had positive determinant, minimum 0.16997093. The AVX2 test includes a scalar tail, NaN, signed zero and alpha.
* `cargo rustc --offline --release --lib -- --emit=asm=<target>/kernel.s -C codegen-units=1` in the same crate found zero calls matching `call.*__mm256_`.
* In luminexis, `cargo test --offline --release -p lx-pipe --lib calibration -- --nocapture --test-threads=1` passed 8/8 with LX_THREADS=1 and 8/8 with LX_THREADS=8. Maximum reported linear difference 1.4305115e-6. Lens windows differed by zero 16-bit codes. GPU bands matched whole GPU output exactly. The suite covers the hash boundary, pre-Mixer capture, 1,031 exact GPU neutrals, odd Fit and off/on/off reuse, Bayer, X-Trans, raster CPU, camera profiles and curves, rotated crop, lens, detail, mask, whole and half exports. Some routes check an edit changes pixels rather than comparing both engines directly.
* `cargo test --offline --release -p lx-semantic --lib transfer` passed 18/18, including every individual copy setting, reset, storage and sync. The lx-app panel_settings_migrate_and_round_trip test passed.
* `cargo test --offline --release -p lx-app --test calibration_panel` passed the offscreen JPEG test. All 15 callbacks changed pixels and one undo restored each drag. Typed input, balancing and reset passed. Inspected six LX_PANEL_SHOTS captures, neutral, changed and expanded at 100% and 150%. All rows, totals and header actions fit.
* With LX_CALIBRATION_PHOTO set to the D750, the same integration binary with `--include-ignored --nocapture --test-threads=1` passed 2/2. The Vulkan Loupe crop changed with a primary and a mixer edit, reverted on reset, and matched Before, After and reopened history at every step. The original hash was unchanged.
* Ran the ignored lx-app library test calibration_sheet twice with LX_CALIBRATION_PHOTO and LX_PANEL_SHOTS. Both D750 and Z 6II passed saved-edit and copy pixel checks, picker equality and Light Auto input checks. Inspected 90 renders. Rows follow the six primary controls then the nine output coefficients in RGB order. Columns are −100, 0 and +100, so diagonal mixer entries are neutral on the right. No visible spatial breaks on fabric, metal highlights, branches or rails at sheet scale. Negative and unbalanced rows can produce heavy casts and blocked shadows. Original SHA-256 checks passed for both photos and the D850.

## Speed

Ignored lx-app library test calibration_drag_benchmark, LX_CALIBRATION_PHOTO set to a D850 45 MP NEF, LX_CALIBRATION_CPU_ONLY=1, offscreen Document path at 2880 × 1620. Each row shows median milliseconds and range over nine warm steps. Exposure also had calibration active.

| Control | CPU Fit | CPU 100% | GPU |
| --- | --- | --- | --- |
| Exposure | 40.59 (40.03–45.03) | 59.24 (57.24–61.19) | pending |
| Red hue | 41.84 (39.39–47.01) | 55.65 (54.35–59.66) | pending |
| Blue from green | 40.10 (39.17–41.91) | 56.77 (54.78–59.71) | pending |

The calibration ranges overlap Exposure and the sampled steps stayed below 60 ms. These are single-run measurements. Run without CPU_ONLY for both devices outside the sandbox.

## Performance guide §9

- [x] CLI parity and scalar/AVX2 checks passed. Route suites passed at 1 and 8 workers with unchanged tolerances.
- [x] lx-vmath lanes checked against scalar, including NaN and signed zero.
- [x] Assembly has 0 calls to __mm256_.
- [x] No new image-sized scratch in the normal CPU or GPU camera path. Raster uses the existing working buffer with copy-on-write.
- [ ] Parallel strips or bands, no serial frame walk. Default worker timing above. No single-thread speed comparison.
- [x] Neutral skips matrix preparation, pixel processing and dispatch.
- [x] Point operation joins both existing strip walks. No halo.
- [x] Hash test, cached off/on/off, profile and presence keys.
- [ ] Fit, detail, bands, resize, crop and rotation exercised on both mosaic families. See coverage limits below.
- [x] f32 WGSL uses the existing prewarmed camera-look pipeline, in place, without additional readback.
- [ ] Equal-work darktable timing, external GPU measurements and peak process and graphics memory remain open.

No guide correction proposed. The measured CPU ranges support keeping point operations inside the strip walk.

## Remaining verification and limits

* GPU latency below 10 ms needs the external benchmark. Sandbox GPU timings are excluded. No main-build binary or equal-work darktable drag replay was available for an alternating neutral regression comparison. The CPU sample covers two controls sharing the same kernel, without a full zoom, mask and Presence timing sweep.
* The native GPU graph accepts only mosaics. JPEG and TIFF use the CPU raster boundary. JPEG pixels were tested, TIFF was not separately exercised. RAW histories that explicitly disable base adaptation fall back to CPU for this edit.
* The synthetic route tests reuse the existing profile harness. Its mask and rotated-crop assertions check changes and recovery, its resized-export comparison checks CPU strips against stages, and its band comparison checks GPU against GPU. These do not prove cross-engine parity for every combination. The Loupe test compares GPU captures through edits and reopening. An independent CPU Loupe coordinate comparison and a pre-change export hash baseline remain outstanding.
* Hardware key presses, double-click and preset dialog round trips were not separately automated. They use the existing ParamRow and semantic transfer paths. The panel harness dispatches the header pointer and calls the row callbacks directly. The two-photo picker test checks identical answers, including identical rejection, and Auto checks retained calibration in the analysis state. It does not measure Auto recommendations against a reference.
* No new Windows-only code. Metal execution remains unverified on this Windows host. The shared target occupies 3.62 GB decimal after removing temporary oracle files and assembly. No scratch build trees retained.

## Proposed STATUS row

| P8-85 | Colour Calibration | Six primary controls and an RGB channel mixer, saved edits, selective transfer, native CPU and Vulkan RAW rendering. CLI parity and offscreen panel checks passed. External GPU timing and full cross-route verification pending. |

## Proposed README text

Colour Calibration adjusts the hue and saturation of the red, green and blue primaries in linear Rec.2020 after white balance and camera profiling, before tone mapping. The primary controls preserve greys. Open Channel mixer to choose an output and set how much each input contributes. Make 100 % scales a row to preserve greys when the result fits the slider range. Double-click a label to restore one value. Reset restores all six primary controls and the three mixer rows without changing your camera profile or white balance.

## Integrator check

* GPU outside the sandbox, D850 45 MP, 2880 x 1620, median ms in Fit / at 100 %: Exposure 3.8 / 9.2, Red hue 3.6 / 7.8, Blue from green 3.6 / 8.3. CPU: 40 / 60, 40 / 56, 41 / 57.
* All suites pass; 24 exports with the panel neutral identical to the previous build; Exposure drags level with it on GPU and CPU.
* The Channel mixer fold uses the common disclosure row. The copy test covers the new settings. `sharpening_panel` scrolls its card into view first, because one more card pushes Detail below its window.
