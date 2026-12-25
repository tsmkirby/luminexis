# P8-51 — D750 4K Fit edge parity

## Cause and fix

The paired harness gave both engines the same 2785 × 1862 Fit bounds. The D750's decoded mosaic and prepared extent were both 6032 × 4032, with no sensor crop or orientation change in this replay. Both engines decoded mosaic SHA-256 `1e95d9203b356758e786a932f5011dd752753e2f2a858947cf0259017ea98578`, used the same enabled module parameters, and rendered the same terminal ROI `(0, 0, 2785, 1861)` with scale bits `0x3eec6480`. The output height comes from flooring the non-limiting scaled dimension. The darktable pipe log confirms full RCD at sensor scale followed by the demosaic resampler.

The first disagreement was the **input ROI negotiated by demosaic**, which also sets the size of the preceding Highlights output. Darktable requested 6031 × 4030 from the full 6032 × 4032 mosaic. The native CPU and GPU paths requested 6032 × 4030. The CPU Rawprepare and Temperature taps were bit-identical. On GPU their maximum differences were `1.1920929e-7` and `2.38418579e-7` respectively, with zero lanes above `1e-5`. The next comparable RGB tap, scaled demosaic, had maximum absolute errors of `0.00112466514` on CPU and `0.00112466142` on GPU, with 18,947 and 19,205 RGB lanes above `1e-5` respectively.

Darktable's `src/iop/demosaic.c:508` expresses inverse scaling as division. Disassembly of the shipped `libdemosaic.dll` with `objdump -d --disassemble=modify_roi_in` shows one `divss` for `1.0f / scale`, followed by `mulss` and a truncating `cvttss2si` for each field. At this scale direct binary32 division produces `6032.0` for the width. Multiplying by the rounded binary32 reciprocal produces `6031.99951171875`, which truncates to 6031. The extra native column moved the RCD and Lanczos boundary support. Darktable applied its normal ROI and border rules for the shared request.

The demosaic port now uses the shipped operation order in the shared ROI helper, including the source's lower bounds for origins and extents. The edge remains part of the paired comparison. The proof harness now compares step zero and captures CPU Fit taps through the existing stage observer. GPU tracing uses the existing GPU taps. Tracing is opt-in and the matrix uses the normal cached render paths.

## Verification

The regression `d750_fit_roi_uses_shipped_reciprocal_rounding` failed on the original code with observed width 6032 and expected width 6031.

Proof commands used `C:/msys64/ucrt64/bin/python.exe` and the P8-44 runner in
`D:/Dev-temp/luminexis/P8-51/run_p844.py`. The wrapper redirects the build,
captures and OpenCL cache to P8-51 and leaves the shared P8-44 result ledger
alone. `build` compiled the isolated oracle against shipped
`libdarktable.dll` SHA-256
`ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`.
The shipped `libdemosaic.dll` SHA-256 was
`eea2aba19d32b8a309a7390065aaed46865f35c2cbcec8f81773d804d731aeb9`.

- `develop-proof d750 --windows 4k --backends cpu,gpu --cases fit --trace`
  reproduced the failure with the stage captures described above.
- `develop-proof d750 d850 xt5 --windows 1080p,1440p,4k,4k-150 --backends cpu,gpu --cases fit`
  was used for the before/after matrix, with 32 workers per engine. The
  fixed build started the same matrix with 4K.

### Fit matrix

All 24 camera, size and backend combinations completed before and after. The
20 unaffected native frames were byte-identical between builds. The four
changed frames improved. The gate passed 18 of 24 fixed rows, up from 16 of
24. CPU passed all 12 fixed rows. The paired gate still reports six GPU rows
above the perceptual limit, four with byte-identical pictures to the baseline.

Values below are the maximum absolute linear difference where the linear gate
passed, otherwise maximum ΔE2000 with the count at or above 0.5 in parentheses.
An arrow marks a changed native frame.

| Camera | Fit bounds | CPU | GPU |
| --- | --- | --- | --- |
| D750 | 1080p | `4.17233e-6` linear | 0.27559413 (0) |
| D750 | 1440p | `1.90735e-6` linear | 0.44911743 (0) |
| D750 | 4K | 1.60785236 (231) → `3.57628e-6` linear | 1.6077972 (232) → 1.01881858 (1) |
| D750 | 4K-150 | `2.38419e-6` linear | 1.6255565 (5) |
| D850 | 1080p | `3.25963e-9` linear | 0.0916300091 (0) |
| D850 | 1440p | `6.8103e-9` linear | 0.114654603 (0) |
| D850 | 4K | `7.45058e-8` linear | 0.303325681 (0) |
| D850 | 4K-150 | `1.14553e-7` linear | 0.627408457 (3) |
| X-T5 | 1080p | exact | 0.357837152 (0) |
| X-T5 | 1440p | 1.59780887 (59) → `3.0268e-9` linear | 1.59710144 (68) → 0.77111524 (9) |
| X-T5 | 4K | `3.52156e-9` linear | 1.69900911 (101) |
| X-T5 | 4K-150 | exact | 3.24571661 (490) |

X-T5 1440p had the same ROI error. For output 1708 × 1138 at scale bits
`0x3e6251a0`, the sensor ROI changed from 7728 × 5148 to 7727 × 5148.
The GPU outlier depth in this row remains 496 pixels from the edge.

The before and after logs are under P8-51 `target/develop-proof-e8l6ahwe` and
`target/develop-proof-etdu92_q`. The traces for the initial CPU and GPU
failures are in `target/develop-proof-7mr4dky5` and
`target/develop-proof-ql39acnr` respectively. The original NEF and RAF file
hashes agreed before and after every Fit row.

### Remaining D750 OpenCL pixel

The GPU row still fails against the shipped OpenCL reference. A four-way
offscreen trace reproduced all four terminal hashes from the fixed Fit
matrix. In the 5,182,885-pixel frame, the only above-limit comparison is
at `(455, 1858)`, two pixels in from the bottom edge. Darktable OpenCL
versus darktable CPU gives ΔE2000 `1.01881464` at that same pixel. LUMINEXIS
Vulkan versus darktable CPU gives ΔE2000 `6.78057e-6` there. Across the full
frame, LUMINEXIS Vulkan versus darktable CPU and versus LUMINEXIS CPU both
give maximum linear error `5.30481339e-6`, with zero pixels over the
linear limit.

The output error is already present at the scaled demosaic tap. Darktable
CPU and both LUMINEXIS backends produce the same three camera-RGB words
`(0.0239905547, 0.0110019939, 0.0115128607)` at the affected pixel.
Darktable OpenCL produces `(0.0241706986, 0.0111821461, 0.0111161694)`.
The same isolated edge error occurs within darktable, so the native
demosaic pixel follows the matching CPU reference. The pair comparator
continues to reject it against OpenCL under the existing limit.

The four-way comparison ran with
`C:/msys64/ucrt64/bin/python.exe -B D:/Dev-temp/luminexis/P8-51/isolate_d750.py`.
The summaries are in `isolation.log` and the stage routes in
`isolation-route.log` in that task folder. The source NEF SHA-256 was
`f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665`
before and after.

### Test suites

- `cargo test --offline --locked --release -j 32 --no-fail-fast --manifest-path ports/lx-op-demosaic-rcd/Cargo.toml`
  passed 29 tests with zero failures and zero ignored, including the new
  regression and the serial versus banded invariance tests.
- `cargo test --offline --locked --release -j 32 --no-fail-fast --manifest-path luminexis/Cargo.toml -p lx-pipe`
  passed 147 tests with 22 ignored by their existing annotations. Six
  tests stopped in setup. The four CR3 tests needed `CARGO_TARGET_TMPDIR`
  redirected from their access-denied P8-07 fallback to
  `D:/Dev-temp/luminexis/P8-51/target/cr3-scratch`. The two Presence tests
  needed `P534_ORACLE_DIR=D:/Dev-temp/luminexis/P5-34/target/oracle`.
  All six passed on retry with the same command and
  `--test cr3_p807 --test presence_twin`, for 153 passing tests across both
  runs. The logs are `verify.log` and `retest.log`.
- The 24-entry suite input hash ledger matched before and after the main
  and retry runs. Final checks of the three Fit originals matched the
  Fit ledgers. The task removed its temporary captures, the baseline
  executable copy, the proof OpenCL cache and temporary test folders.
  The final P8-51 `target/` size was 2,741,165,252 bytes (2.553 GiB),
  including the reusable Cargo build and proof logs.

### Speed

| Fit path | Before | After |
| --- | --- | --- |
| CPU | Deferred | Deferred |
| GPU | Deferred | Deferred |

The owner postponed timing. The ROI calculation is constant work done once
per plan. Runtime impact has no timing measurement in this task.

### Remaining items

- D750 4K OpenCL paired acceptance remains blocked by the one reference
  pixel described above. The CPU and native GPU comparisons pass.
- D750 4K-150, D850 4K-150 and X-T5 4K and 4K-150 GPU paired failures
  reproduce with identical baseline and fixed frames. X-T5 1440p GPU
  improves from 68 rejected pixels to 9 but still exceeds the gate.
  Those residuals need separate CPU/OpenCL/Vulkan stage comparisons.
- Speed and macOS Metal measurements are pending. This task changed
  portable Rust arithmetic and added no platform dependencies.

## Proposed STATUS row

| P8-51 | Fit demosaic ROI | Fixed sensor-width rounding on CPU and GPU. D750 4K and X-T5 1440p pass on CPU. D750 4K Vulkan matches darktable CPU within `5.31e-6` linear, with one shipped OpenCL edge outlier still failing the paired gate. All 24 tested rows are unchanged or improved. |

## Proposed README text

Fit now uses darktable 5.6.2’s demosaic ROI rounding on CPU and GPU. This
corrects the edge differences on the Nikon D750 at 4K and Fujifilm X-T5
at 1440p. One pixel in the D750 4K OpenCL reference still differs from both
CPU renders and LUMINEXIS Vulkan.

## Integrator's check

- darktable's source and the disassembly of its shipped `libdemosaic.dll` confirm the reciprocal. The CPU proof was repeated for the D750 and
  X-T5 at 4K and 1440p: 4 of 4 pass.
- The five other rows the GPU gate rejects were compared four ways (`D:/Dev-temp/luminexis/P8-51/fourway.py`; X-T5 4K-150, 4K and 1440p, D850
  and D750 4K-150). darktable OpenCL against darktable CPU fails in all five with the same pixel counts (490, 101, 9, 3, 5). LUMINEXIS GPU
  against darktable CPU passes in all five (colour difference at most 0.005). They are differences inside darktable, not ours.
- `lx-op-finalscale` had the same rounding for its width and height (its origin is a true division in the shipped program, unchanged). Fixed,
  with a test. Highlights divides in the shipped program, as ours does.
- Final suites: lx-op-finalscale 31, lx-op-demosaic-rcd 29, lx-pipe 153 passed, 22 ignored, 0 failed.
