# P4-62 result

## Step 1 (Luna)

Implemented and ran `tools/module_oracle/src/bin/p462.rs` with `cargo run --offline --bin p462`.

- **Cases captured:** 21/21 from `docs/ports/colorbalancergb-fixtures.json`; fixtures are under `ports/fixtures/colorbalancergb/p462/`. This includes the two OpenCL requests, both of which captured successfully. The `special-inputs` diagnostic also captured in its isolated backend as directed by the plan.
- **Cases skipped:** none. No case failed or timed out.
- **Existing pairs:** the 18 pre-existing `in.f32`/`out.f32` pairs were left intact; the new run wrote to the separate `p462` directory.
- **Process isolation:** one fresh child process per plan case.
- **Struct assertions:** all passed. Params v5 is 132 bytes with `saturation_formula` at byte 128. Piece data is 256 bytes, 16-byte aligned, with checked offsets: gamut LUT 168, max chroma 176, checker pixels 192/208, formula 224, checker size 232, LUT-valid flag 240, profile pointer 248. These match the s4 debug-record layout in `docs/ports/colorbalancergb.md`.
- **Build/run:** offline build succeeded; 21 cases reported captured.

Original RAW SHA-256 before and after the run:

| Original | Before | After | Result |
|---|---|---|---|
| `spikes/s3_oracle/fixtures/leica_m10.dng` | `26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e` | `26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e` | unchanged |
| `C:\Dev\LUMINEXIS_data\corpus\nikon\Nikon_-_Z_6_2_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF` | `1b67d15817dbd4143a1f1089e2f09e319a2a2327c124e2643284509dd7621030` | `1b67d15817dbd4143a1f1089e2f09e319a2a2327c124e2643284509dd7621030` | unchanged |

## Step 2 (zero-tolerance gates)

Added two tests in `ports/lx-op-colorbalancergb/tests/oracle.rs`, retaining the existing oracle test:

- **Gate 1:** compare the port's committed numeric piece fields and all 512 gamut-LUT values against each normalized `p462/*/piece.bin` snapshot. The saturation-formula enum is checked exactly. The GUI checkerboard fields are not represented by `Committed` and are not part of this comparison.
- **Gate 2:** compare output RGBA against the CPU fixture output. OpenCL cases use a separate device baseline and `special-inputs` has non-portable non-finite hue-to-bin behavior, so those three cases are omitted from this CPU pixel gate. The other 18 cases are included.
- Both gates use tolerance 0 and report max absolute residual, differing value lanes, and the worst flattened comparison lane. For Gate 2, the lane index is the flattened RGBA value index (`pixel * 4 + channel`). For Gate 1, it is the concatenated committed-field/LUT value index.

Ran `cargo test --release --offline` twice from `ports/lx-op-colorbalancergb`: once with `LX_THREADS=1`, then with `LX_THREADS` unset. Both runs compiled and reported identical P4-62 results. Both commands exited 101 because the zero-tolerance gates fail; the retained pre-existing `oracle_cases_max_abs_error_le_1e_5` test also continues to fail its 1e-5 gate. No port changes were made.

### Gate 1: committed data

| Case | Max abs | Differing lanes | Worst lane |
|---|---:|---:|---:|
| all-wheels-and-zones | 8.840428665e-3 | 521 | 149 |
| defaults | 8.840428665e-3 | 512 | 149 |
| hue-ring-minus180 | 8.840428665e-3 | 513 | 149 |
| hue-ring-plus180 | 8.840428665e-3 | 513 | 149 |
| jz-opencl-alpha | 1.160015965e1 | 512 | 169 |
| jz-rec709-gamut | 9.003994942e0 | 512 | 173 |
| jz-saturation-limits | 1.160015965e1 | 512 | 169 |
| jz-signed-hdr-alpha | 1.160015965e1 | 512 | 169 |
| roi-base | 8.840428665e-3 | 512 | 149 |
| roi-offset-scale | 8.840428665e-3 | 512 | 149 |
| singular-midtone-power | NaN | 513 | 16 |
| special-inputs | 8.840428665e-3 | 512 | 149 |
| ucs-opencl-alpha | 8.840428665e-3 | 512 | 149 |
| ucs-rec709-gamut | 9.556989186e-3 | 512 | 149 |
| ucs-saturation-limits | 8.840428665e-3 | 512 | 149 |
| ucs-signed-hdr-alpha | 8.840428665e-3 | 512 | 149 |
| ucs-zero-brilliance | 8.840428665e-3 | 512 | 149 |
| white-ev-high | 8.840428665e-3 | 512 | 149 |
| white-ev-low | 8.840428665e-3 | 512 | 149 |
| zero-grey-fulcrum | 8.840428665e-3 | 512 | 149 |
| zero-mask-fulcrum | 8.840428665e-3 | 512 | 149 |

### Gate 2: CPU pixels

| Case | Max abs | Differing lanes | Worst lane |
|---|---:|---:|---:|
| all-wheels-and-zones | 2.838026977e11 | 699 | 2918 |
| defaults | 3.144110441e0 | 523776 | 72489 |
| hue-ring-minus180 | 4.128000736e0 | 16 | 22 |
| hue-ring-plus180 | 4.127996445e0 | 16 | 22 |
| jz-rec709-gamut | 1.603512878e2 | 32 | 50 |
| jz-saturation-limits | 2.160114288e0 | 39 | 44 |
| jz-signed-hdr-alpha | 6.314861298e1 | 38 | 49 |
| roi-base | 5.022162795e-1 | 18 | 21 |
| roi-offset-scale | 5.022162795e-1 | 18 | 21 |
| singular-midtone-power | 0 | 0 | 0 |
| ucs-rec709-gamut | 1.998235360e8 | 37 | 48 |
| ucs-saturation-limits | 2.884063040e8 | 34 | 44 |
| ucs-signed-hdr-alpha | 2.542303955e3 | 39 | 54 |
| ucs-zero-brilliance | 3.950005470e-17 | 39 | 45 |
| white-ev-high | 1.094767761e2 | 39 | 54 |
| white-ev-low | 6.553856000e7 | 39 | 49 |
| zero-grey-fulcrum | 0 | 0 | 0 |
| zero-mask-fulcrum | 2.542303955e3 | 39 | 54 |

The P4-62 results above are unchanged between `LX_THREADS=1` and the unset thread mode. Step 2 only; no port arithmetic was changed.

## Step 2b (diagnosis)

Verified the Gate 1 and Gate 2 harness contracts before interpreting the residuals:

- `p460_snapshot` writes 164 raw piece bytes, then `max_chroma` (4), checker fields including formula (36), checker-size/valid/padding (12), then the pointed-to 512-float LUT. Thus the normalized snapshot LUT starts at byte 216. The trailing profile type starts at 2264, `matrix_in` at 2268 and `matrix_out` at 2304. Gate 1's formula read at 200 and LUT read at 216 agree with this serialized layout; Gate 2 uses the same profile-matrix offsets. Confirmed against `tools/module_oracle/c/p460_capture.h:6-64` and `tools/module_oracle/c/p460_layout.h:2-11`.
- LUT values are compared in original bin order and original units: the UCS table stores mean M²; the Jz table stores smoothed C/J. The capture copies the pointed-to 512 floats without a transpose, wrap, normalization or unit conversion. Gate 1 appends those 512 bins in index order.
- Pixel buffers are `w*h*4` little-endian f32, tightly packed RGBA. `p462.rs` serializes each `Pixel([f32; 4])` channel in order, and the test reads those files as little-endian f32 and uses each case directory's own `in.f32` and `out.f32`. Dimensions are checked against the input. OpenCL and `special-inputs` remain excluded from the CPU pixel comparison for the documented backend/special-value reasons.
- Params v5 is parsed as 32 f32 slots plus the enum at byte 128; the fixture cases' formula enum and each captured piece formula agree. The normalized piece length and profile matrix bounds are also consistent. I found no harness mismatch and made no test-code changes.

The corrected/revalidated zero-tolerance residual tables are therefore the original measurements. They were reproduced by full `cargo test --release --offline -- --nocapture` runs with `LX_THREADS=1` and with `LX_THREADS` unset; P4-62 values were identical in both modes. Both runs exit 101 because Gate 1, Gate 2 and the retained `oracle_cases_max_abs_error_le_1e_5` test fail. The Gate 1 lane index is the compact committed-fields-plus-LUT comparison index; 41 committed scalar lanes precede the LUT, so subtract 41 from Gate 1 lanes within the LUT. Gate 2 lanes are flattened RGBA indices.

### Gate 1: committed data (revalidated)

| Case | Max abs | Differing lanes | Worst lane |
|---|---:|---:|---:|
| all-wheels-and-zones | 8.840428665e-3 | 521 | 149 |
| defaults | 8.840428665e-3 | 512 | 149 |
| hue-ring-minus180 | 8.840428665e-3 | 513 | 149 |
| hue-ring-plus180 | 8.840428665e-3 | 513 | 149 |
| jz-opencl-alpha | 1.160015965e1 | 512 | 169 |
| jz-rec709-gamut | 9.003994942e0 | 512 | 173 |
| jz-saturation-limits | 1.160015965e1 | 512 | 169 |
| jz-signed-hdr-alpha | 1.160015965e1 | 512 | 169 |
| roi-base | 8.840428665e-3 | 512 | 149 |
| roi-offset-scale | 8.840428665e-3 | 512 | 149 |
| singular-midtone-power | NaN | 513 | 16 |
| special-inputs | 8.840428665e-3 | 512 | 149 |
| ucs-opencl-alpha | 8.840428665e-3 | 512 | 149 |
| ucs-rec709-gamut | 9.556989186e-3 | 512 | 149 |
| ucs-saturation-limits | 8.840428665e-3 | 512 | 149 |
| ucs-signed-hdr-alpha | 8.840428665e-3 | 512 | 149 |
| ucs-zero-brilliance | 8.840428665e-3 | 512 | 149 |
| white-ev-high | 8.840428665e-3 | 512 | 149 |
| white-ev-low | 8.840428665e-3 | 512 | 149 |
| zero-grey-fulcrum | 8.840428665e-3 | 512 | 149 |
| zero-mask-fulcrum | 8.840428665e-3 | 512 | 149 |

### Gate 2: CPU pixels (revalidated)

| Case | Max abs | Differing lanes | Worst lane |
|---|---:|---:|---:|
| all-wheels-and-zones | 2.838026977e11 | 699 | 2918 |
| defaults | 3.144110441e0 | 523776 | 72489 |
| hue-ring-minus180 | 4.128000736e0 | 16 | 22 |
| hue-ring-plus180 | 4.127996445e0 | 16 | 22 |
| jz-rec709-gamut | 1.603512878e2 | 32 | 50 |
| jz-saturation-limits | 2.160114288e0 | 39 | 44 |
| jz-signed-hdr-alpha | 6.314861298e1 | 38 | 49 |
| roi-base | 5.022162795e-1 | 18 | 21 |
| roi-offset-scale | 5.022162795e-1 | 18 | 21 |
| singular-midtone-power | 0 | 0 | 0 |
| ucs-rec709-gamut | 1.998235360e8 | 37 | 48 |
| ucs-saturation-limits | 2.884063040e8 | 34 | 44 |
| ucs-signed-hdr-alpha | 2.542303955e3 | 39 | 54 |
| ucs-zero-brilliance | 3.950005470e-17 | 39 | 45 |
| white-ev-high | 1.094767761e2 | 39 | 54 |
| white-ev-low | 6.553856000e7 | 39 | 49 |
| zero-grey-fulcrum | 0 | 0 | 0 |
| zero-mask-fulcrum | 2.542303955e3 | 39 | 54 |

### Largest confirmed port departure

The largest direct numeric departure is the Jz gamut LUT builder at `ports/lx-op-colorbalancergb/src/color.rs:459-495`, compared with the Jz sampling and 5-tap smoothing in `spikes/s4_dt_build/src/src/iop/colorbalancergb.c:1194-1236`. For the Jz fixtures, all 512 LUT bins differ; the largest residual is 11.60015965 at comparison lane 169 (LUT bin 128), where the port's LUT is 0 and the captured C LUT is 11.60016. This is a genuine port departure, not a serialization/indexing or normalization artifact. It is reported only; no port arithmetic was changed.

Stopped after diagnosis as requested.

## Step 3 (builder parity attempt)

Ran the requested release suite from `ports/lx-op-colorbalancergb` with `LX_THREADS=1` and with `LX_THREADS` unset. Both commands exited 101. Gate 1 and Gate 2 remained identical to Step 2b, and the retained `oracle_cases_max_abs_error_le_1e_5` test also failed. A builder-local fast-math contraction attempt did not change the measured Gate 1 residuals and introduced an all-zero UCS/Jz LUT segment in diagnostics; that attempt and its instrumentation were removed. No faithful builder fix was established, so the requested parity target remains unresolved. No fixture, test, tolerance, or other implementation code was changed.

### Gate 1: committed data (LX_THREADS=1 and unset)

| Case | Max abs | Differing lanes | Worst lane |
|---|---:|---:|---:|
| all-wheels-and-zones | 8.840428665e-3 | 521 | 149 |
| defaults | 8.840428665e-3 | 512 | 149 |
| hue-ring-minus180 | 8.840428665e-3 | 513 | 149 |
| hue-ring-plus180 | 8.840428665e-3 | 513 | 149 |
| jz-opencl-alpha | 1.160015965e1 | 512 | 169 |
| jz-rec709-gamut | 9.003994942e0 | 512 | 173 |
| jz-saturation-limits | 1.160015965e1 | 512 | 169 |
| jz-signed-hdr-alpha | 1.160015965e1 | 512 | 169 |
| roi-base | 8.840428665e-3 | 512 | 149 |
| roi-offset-scale | 8.840428665e-3 | 512 | 149 |
| singular-midtone-power | NaN | 513 | 16 |
| special-inputs | 8.840428665e-3 | 512 | 149 |
| ucs-opencl-alpha | 8.840428665e-3 | 512 | 149 |
| ucs-rec709-gamut | 9.556989186e-3 | 512 | 149 |
| ucs-saturation-limits | 8.840428665e-3 | 512 | 149 |
| ucs-signed-hdr-alpha | 8.840428665e-3 | 512 | 149 |
| ucs-zero-brilliance | 8.840428665e-3 | 512 | 149 |
| white-ev-high | 8.840428665e-3 | 512 | 149 |
| white-ev-low | 8.840428665e-3 | 512 | 149 |
| zero-grey-fulcrum | 8.840428665e-3 | 512 | 149 |
| zero-mask-fulcrum | 8.840428665e-3 | 512 | 149 |

### Gate 2: CPU pixels (LX_THREADS=1 and unset)

| Case | Max abs | Differing lanes | Worst lane |
|---|---:|---:|---:|
| all-wheels-and-zones | 2.838026977e11 | 699 | 2918 |
| defaults | 3.144110441e0 | 523776 | 72489 |
| hue-ring-minus180 | 4.128000736e0 | 16 | 22 |
| hue-ring-plus180 | 4.127996445e0 | 16 | 22 |
| jz-rec709-gamut | 1.603512878e2 | 32 | 50 |
| jz-saturation-limits | 2.160114288e0 | 39 | 44 |
| jz-signed-hdr-alpha | 6.314861298e1 | 38 | 49 |
| roi-base | 5.022162795e-1 | 18 | 21 |
| roi-offset-scale | 5.022162795e-1 | 18 | 21 |
| singular-midtone-power | 0 | 0 | 0 |
| ucs-rec709-gamut | 1.998235360e8 | 37 | 48 |
| ucs-saturation-limits | 2.884063040e8 | 34 | 44 |
| ucs-signed-hdr-alpha | 2.542303955e3 | 39 | 54 |
| ucs-zero-brilliance | 3.950005470e-17 | 39 | 45 |
| white-ev-high | 1.094767761e2 | 39 | 54 |
| white-ev-low | 6.553856000e7 | 39 | 49 |
| zero-grey-fulcrum | 0 | 0 | 0 |
| zero-mask-fulcrum | 2.542303955e3 | 39 | 54 |

Stopped after the two requested thread-mode runs. No git commands were run.

## Step 3 (Terra)

The builder-only parity target remains unresolved. Both `cargo test --release --offline -- --nocapture` runs, with `LX_THREADS=1` and unset, exited 101; both gate reports were identical, and the existing 1e-5 oracle test also failed. No builder arithmetic was changed.

The apparent structural LUT difference comes from the gate profile decoder: `p460_snapshot` writes `sizeof p->matrix_in` and `sizeof p->matrix_out` (`tools/module_oracle/c/p460_capture.h:49-50`); each is a 4x4 float array (`spikes/s4_dt_build/src/src/common/iop_profile.h:43-44`, `common/dttypes.h:63`). Input starts at 2268 with a 16-byte row stride; output starts at 2332, also with a 16-byte stride. `matrix9_at` reads nine consecutive floats and the gates read output at 2304 (`ports/lx-op-colorbalancergb/tests/oracle.rs:271-272,361-362,454-465`). The Step 2b claim that these matrices occupy 36 bytes is incorrect.

A temporary LUT dump compared the port and fixture at byte 216. With the existing decoder both UCS and Jz have large contiguous zero regions in the port while the fixture covers the circle. Correctly decoding the input matrices makes the shapes coincide: defaults UCS has 379 unequal bins, max 2.793967724e-9 at bin 137; Rec.709 UCS has 377, max 6.344635040e-9 at bin 4; Jz saturation-limits has 266, max 5.531311035e-5 at bin 115. These residuals still prevent zero tolerance. The profile decoder is outside the requested builder-only edit scope; changing the builders to compensate would misinterpret valid profiles. The temporary diagnostic was removed.
### Gate 1: committed data (LX_THREADS=1 and unset)

| Case | Max abs | Differing lanes | Worst lane |
|---|---:|---:|---:|
| all-wheels-and-zones | 8.840428665e-3 | 521 | 149 |
| defaults | 8.840428665e-3 | 512 | 149 |
| hue-ring-minus180 | 8.840428665e-3 | 513 | 149 |
| hue-ring-plus180 | 8.840428665e-3 | 513 | 149 |
| jz-opencl-alpha | 1.160015965e1 | 512 | 169 |
| jz-rec709-gamut | 9.003994942e0 | 512 | 173 |
| jz-saturation-limits | 1.160015965e1 | 512 | 169 |
| jz-signed-hdr-alpha | 1.160015965e1 | 512 | 169 |
| roi-base | 8.840428665e-3 | 512 | 149 |
| roi-offset-scale | 8.840428665e-3 | 512 | 149 |
| singular-midtone-power | NaN | 513 | 16 |
| special-inputs | 8.840428665e-3 | 512 | 149 |
| ucs-opencl-alpha | 8.840428665e-3 | 512 | 149 |
| ucs-rec709-gamut | 9.556989186e-3 | 512 | 149 |
| ucs-saturation-limits | 8.840428665e-3 | 512 | 149 |
| ucs-signed-hdr-alpha | 8.840428665e-3 | 512 | 149 |
| ucs-zero-brilliance | 8.840428665e-3 | 512 | 149 |
| white-ev-high | 8.840428665e-3 | 512 | 149 |
| white-ev-low | 8.840428665e-3 | 512 | 149 |
| zero-grey-fulcrum | 8.840428665e-3 | 512 | 149 |
| zero-mask-fulcrum | 8.840428665e-3 | 512 | 149 |

### Gate 2: CPU pixels (LX_THREADS=1 and unset)

| Case | Max abs | Differing lanes | Worst lane |
|---|---:|---:|---:|
| all-wheels-and-zones | 2.838026977e11 | 699 | 2918 |
| defaults | 3.144110441e0 | 523776 | 72489 |
| hue-ring-minus180 | 4.128000736e0 | 16 | 22 |
| hue-ring-plus180 | 4.127996445e0 | 16 | 22 |
| jz-rec709-gamut | 1.603512878e2 | 32 | 50 |
| jz-saturation-limits | 2.160114288e0 | 39 | 44 |
| jz-signed-hdr-alpha | 6.314861298e1 | 38 | 49 |
| roi-base | 5.022162795e-1 | 18 | 21 |
| roi-offset-scale | 5.022162795e-1 | 18 | 21 |
| singular-midtone-power | 0 | 0 | 0 |
| ucs-rec709-gamut | 1.998235360e8 | 37 | 48 |
| ucs-saturation-limits | 2.884063040e8 | 34 | 44 |
| ucs-signed-hdr-alpha | 2.542303955e3 | 39 | 54 |
| ucs-zero-brilliance | 3.950005470e-17 | 39 | 45 |
| white-ev-high | 1.094767761e2 | 39 | 54 |
| white-ev-low | 6.553856000e7 | 39 | 49 |
| zero-grey-fulcrum | 0 | 0 | 0 |
| zero-mask-fulcrum | 2.542303955e3 | 39 | 54 |

## Step 3b (profile decoder correction)

Corrected only the P4-62 test harness profile decoder in `tests/oracle.rs`. The normalized snapshot stores each profile matrix as a 4x4 `f32` array: `matrix_in` begins at byte 2268 and `matrix_out` at byte 2332. The decoder now reads the top-left 3x3 with a 16-byte row stride for both matrices. No port source or tolerance changed.

Ran `cargo test --release --offline` with `LX_THREADS=1` and with `LX_THREADS` unset. Both runs reported identical P4-62 Gate 1 and Gate 2 results and exited 101: both zero-tolerance P4-62 gates fail, as does the retained `oracle_cases_max_abs_error_le_1e_5` test.

### Gate 1: committed data (LX_THREADS=1 and unset)

| Case | Max abs | Differing lanes | Worst lane |
|---|---:|---:|---:|
| all-wheels-and-zones | 1.001358032e-5 | 388 | 14 |
| defaults | 2.793967724e-9 | 379 | 178 |
| hue-ring-minus180 | 2.384185791e-7 | 380 | 34 |
| hue-ring-plus180 | 2.384185791e-7 | 380 | 34 |
| jz-opencl-alpha | 5.531311035e-5 | 266 | 156 |
| jz-rec709-gamut | 3.814697266e-5 | 254 | 185 |
| jz-saturation-limits | 5.531311035e-5 | 266 | 156 |
| jz-signed-hdr-alpha | 5.531311035e-5 | 266 | 156 |
| roi-base | 2.793967724e-9 | 379 | 178 |
| roi-offset-scale | 2.793967724e-9 | 379 | 178 |
| singular-midtone-power | NaN | 380 | 16 |
| special-inputs | 2.793967724e-9 | 379 | 178 |
| ucs-opencl-alpha | 2.793967724e-9 | 379 | 178 |
| ucs-rec709-gamut | 6.344635040e-9 | 377 | 45 |
| ucs-saturation-limits | 2.793967724e-9 | 379 | 178 |
| ucs-signed-hdr-alpha | 2.793967724e-9 | 379 | 178 |
| ucs-zero-brilliance | 2.793967724e-9 | 379 | 178 |
| white-ev-high | 2.793967724e-9 | 379 | 178 |
| white-ev-low | 2.793967724e-9 | 379 | 178 |
| zero-grey-fulcrum | 2.793967724e-9 | 379 | 178 |
| zero-mask-fulcrum | 2.793967724e-9 | 379 | 178 |

### Gate 2: CPU pixels (LX_THREADS=1 and unset)

| Case | Max abs | Differing lanes | Worst lane |
|---|---:|---:|---:|
| all-wheels-and-zones | 5.548277760e8 | 326 | 2918 |
| defaults | 2.145767212e-5 | 441072 | 29134 |
| hue-ring-minus180 | 3.814697266e-6 | 12 | 22 |
| hue-ring-plus180 | 3.814697266e-6 | 12 | 22 |
| jz-rec709-gamut | 4.257202148e-3 | 12 | 48 |
| jz-saturation-limits | 1.499652863e-4 | 24 | 49 |
| jz-signed-hdr-alpha | 2.308011055e-3 | 18 | 48 |
| roi-base | 1.490116119e-6 | 16 | 14 |
| roi-offset-scale | 1.490116119e-6 | 16 | 14 |
| singular-midtone-power | 0 | 0 | 0 |
| ucs-rec709-gamut | 2.080000000e2 | 23 | 48 |
| ucs-saturation-limits | 1.824000000e3 | 17 | 44 |
| ucs-signed-hdr-alpha | 2.365112305e-4 | 35 | 49 |
| ucs-zero-brilliance | 2.549693248e-19 | 34 | 42 |
| white-ev-high | 3.051757812e-4 | 31 | 44 |
| white-ev-low | 6.150000000e1 | 34 | 50 |
| zero-grey-fulcrum | 0 | 0 | 0 |
| zero-mask-fulcrum | 2.365112305e-4 | 35 | 49 |

Stopped after the two requested test runs. No git commands were run.

## Step 4 (diagnosis)

Read each Gate 2 flattened lane as `pixel = lane / 4`, `channel = lane % 4`. The fixtures are tightly packed RGBA f32. I added temporary stage prints to the Rust path and darktable `process()`, captured the selected CPU cases, then removed the prints, temporary test, capture scratch, and restored the installed darktable plugin byte-for-byte. The original Leica DNG hash remained `26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e`.

### Worst-lane pixels

| Case | Lane (pixel, channel) | Input RGBA | Expected RGBA | Port RGBA |
|---|---:|---|---|---|
| all-wheels-and-zones | 2918 (729, 2) | `[0.84511095, 21.127773, 5.2819433, 0.625]` | `[23232831000, 0, 283882060000, 0]` | `[23278117000, 0, 284436900000, 0]` |
| ucs-saturation-limits | 44 (11, 0) | `[64, 0.005, 0.004, -0.25]` | `[326813440, 0, 0, 0]` | `[326811620, 0, 0, 0]` |
| ucs-rec709-gamut | 48 (12, 0) | `[0.005, 64, 0.004, 1]` | `[237381810, 0, 238262060, 0]` | `[237381600, 0, 238262020, 0]` |
| white-ev-low | 50 (12, 2) | `[0.005, 64, 0.004, 1]` | `[6205857, 65538560, 6763309, 0]` | `[6205842, 65538572, 6763247.5, 0]` |
| jz-rec709-gamut | 48 (12, 0) | `[0.005, 64, 0.004, 1]` | `[142.21394, 0, 160.35129, 0]` | `[142.2182, 0, 160.35194, 0]` |
| jz-saturation-limits | 49 (12, 1) | `[0.005, 64, 0.004, 1]` | `[0, 1.3096712, 0, 0]` | `[0, 1.3095212, 0, 0]` |
| jz-signed-hdr-alpha | 48 (12, 0) | `[0.005, 64, 0.004, 1]` | `[1.5866784, 63.148613, 1.5868831, 0]` | `[1.5843704, 63.149803, 1.5874019, 0]` |

### First observed stage split

At the selected pixels, input values and `clipneg` agree. The first stage at which the temporary traces showed different values was input RGB→LMS: darktable calls `dt_apply_transposed_color_matrix(RGB, input_matrix_trans, LMS)` at `spikes/s4_dt_build/src/src/iop/colorbalancergb.c:672`; the port calls `apply_transposed(rgb, pipe.input_t)` at `ports/lx-op-colorbalancergb/src/lib.rs:293`, using the explicit three-term accumulation in `ports/lx-op-colorbalancergb/src/math.rs:124-132`. The C helper is `spikes/s4_dt_build/src/src/common/colorspaces_inline_conversions.h:121-128`. The traces showed low-ULP LMS differences at that boundary, before `LMS_to_Yrg` (`colorbalancergb.c:687`, port `color.rs:96-105`), the color grade, contrast, or perceptual branch. The likely common cause is different compiler contraction/evaluation of the three-term matrix dot; the source expresses the C dot as one sum while the Rust port stages the additions explicitly.

The exact shipped-oracle first divergent intermediate could not be proven from these prints: inserting `fprintf` into `process()` changed the optimized/vectorized execution. Evidence is that the instrumented C output differed from the committed fixture for `white-ev-low` (red `6205922.5` vs fixture `6205857`) and `jz-saturation-limits` (green `1.30956209` vs fixture `1.3096712`). Therefore the input matrix multiply is the first split observed in the trace build and the best common source-level cause, but not a bitwise-validated claim about the shipped build. No matrix, gamut, or perceptual stage was changed.

### Outlier groups

- **Shared front-end matrix drift, amplified by UCS inverse/gamut math:** `all-wheels-and-zones`, `ucs-saturation-limits`, and `ucs-rec709-gamut`. Their worst pixels enter the same input matrix stage with high or extreme channel ratios. Later UCS/JCH and xyY inversion turns small front-end changes into very large absolute RGBA values. For `all-wheels-and-zones`, the scalar trace reached UCS JCH `[1.7684404, 1.1534445, -1.2384564]` before projection; the large residual is an ill-conditioned out-of-range HDR/gamut result, not a large relative pixel change.
- **Shared drift with low-white-fulcrum conditioning:** `white-ev-low`. Its trace reached JCH brightness around `1123.6` and HSB brightness around `1.26e3`; the subsequent UCS inverse/projection produces million-scale RGBA, so small stage differences create tens of units of absolute error.
- **Shared drift through Jz and final projection:** `jz-rec709-gamut`, `jz-saturation-limits`, and `jz-signed-hdr-alpha`. Their worst pixels diverge at the same observed input matrix boundary; Jz conversion, gamut clipping, and output projection leave milliscale final differences (about `1.5e-4` to `4.3e-3`). The traces do not establish a separate Jz-only first cause.

No fix was made. Temporary source instrumentation and the diagnostic test were removed; the installed plugin was restored to its original hash (`7a48145e2631969a99b1de1c93cb919aff143197379c7df7cec0eb6ccfbccfa0`). No git commands were run.

## Step 5 (matrix-apply association)

Inspected `libcolorbalancergb.dll` with `objdump -d -Mintel`, focusing on `process._omp_fn.0`, the CPU pixel loop. At the input RGB→LMS site (RVA `0x64561`, corresponding to `colorbalancergb.c:672`), the packed multiply/add sequence accumulates the `M[1]·v[1]` and `M[0]·v[0]` products first, then adds `M[2]·v[2]`; there is no FMA. The other three-term transposed-matrix applies in this CPU loop likewise use two `addps` instructions with the first two products paired and the third added last. This includes the matrix applications in the Yrg/grading path, the Jz transforms and gamut test, and the final projection to pipeline RGB. The final projection has no separate back-association in this object. The helper now spells the sequence as `(b + a) + c`, matching `channelmixerrgb`'s `apply_transposed`; all transposed-matrix applies in colorbalancergb use this shared helper.

Ran `cargo test --release --offline` from `ports/lx-op-colorbalancergb` with `LX_THREADS=1` and then with `LX_THREADS` unset. Both commands exited 1 with the same Gate 1, Gate 2, and retained `oracle_cases_max_abs_error_le_1e_5` failures. Gate results were identical across modes.

### Gate 1: committed data (both thread modes)

| Case | Max abs | Differing lanes | Worst lane |
|---|---:|---:|---:|
| all-wheels-and-zones | 1.001358032e-5 | 388 | 14 |
| defaults | 2.793967724e-9 | 379 | 178 |
| hue-ring-minus180 | 2.384185791e-7 | 380 | 34 |
| hue-ring-plus180 | 2.384185791e-7 | 380 | 34 |
| jz-opencl-alpha | 5.531311035e-5 | 266 | 156 |
| jz-rec709-gamut | 3.814697266e-5 | 254 | 185 |
| jz-saturation-limits | 5.531311035e-5 | 266 | 156 |
| jz-signed-hdr-alpha | 5.531311035e-5 | 266 | 156 |
| roi-base | 2.793967724e-9 | 379 | 178 |
| roi-offset-scale | 2.793967724e-9 | 379 | 178 |
| singular-midtone-power | NaN | 380 | 16 |
| special-inputs | 2.793967724e-9 | 379 | 178 |
| ucs-opencl-alpha | 2.793967724e-9 | 379 | 178 |
| ucs-rec709-gamut | 6.344635040e-9 | 377 | 45 |
| ucs-saturation-limits | 2.793967724e-9 | 379 | 178 |
| ucs-signed-hdr-alpha | 2.793967724e-9 | 379 | 178 |
| ucs-zero-brilliance | 2.793967724e-9 | 379 | 178 |
| white-ev-high | 2.793967724e-9 | 379 | 178 |
| white-ev-low | 2.793967724e-9 | 379 | 178 |
| zero-grey-fulcrum | 2.793967724e-9 | 379 | 178 |
| zero-mask-fulcrum | 2.793967724e-9 | 379 | 178 |

### Gate 2: CPU pixels (both thread modes)

| Case | Max abs | Differing lanes | Worst lane |
|---|---:|---:|---:|
| all-wheels-and-zones | 5.548277760e8 | 326 | 2918 |
| defaults | 2.145767212e-5 | 441072 | 29134 |
| hue-ring-minus180 | 3.814697266e-6 | 12 | 22 |
| hue-ring-plus180 | 3.814697266e-6 | 12 | 22 |
| jz-rec709-gamut | 4.257202148e-3 | 12 | 48 |
| jz-saturation-limits | 1.499652863e-4 | 24 | 49 |
| jz-signed-hdr-alpha | 2.308011055e-3 | 18 | 48 |
| roi-base | 1.490116119e-6 | 16 | 14 |
| roi-offset-scale | 1.490116119e-6 | 16 | 14 |
| singular-midtone-power | 0 | 0 | 0 |
| ucs-rec709-gamut | 2.080000000e2 | 23 | 48 |
| ucs-saturation-limits | 1.824000000e3 | 17 | 44 |
| ucs-signed-hdr-alpha | 2.365112305e-4 | 35 | 49 |
| ucs-zero-brilliance | 2.549693248e-19 | 34 | 42 |
| white-ev-high | 3.051757812e-4 | 31 | 44 |
| white-ev-low | 6.150000000e1 | 34 | 50 |
| zero-grey-fulcrum | 0 | 0 | 0 |
| zero-mask-fulcrum | 2.365112305e-4 | 35 | 49 |

No fixture, tolerance, or test code changed. Stopped after the requested two thread-mode runs. No git commands were run.


## Step 6 (Terra)

Incomplete: no shipped-loop fixture driver or non-perturbing stage trace was established, so the first divergent stage per outlier group remains unproven. No port fix or decision to revert either existing `math.rs` edit is justified by this evidence. No implementation, fixture, or tolerance was changed.

The s4 CMake object `introspection_colorbalancergb.c.obj` has local `process._omp_fn.0` and exported `process`; its SHA-256 is `b534f99ed6fe6f514bff20d6a24347af35de2b4cccae414c97ce28d49a0c6e64`. Its loop prologue matches the installed DLL disassembly, but this is not proof of byte identity or fixture parity. `nm -a` exposes no individual LMS/Yrg conversion functions for direct calls: they are inlined in the loop. A faithful trace needs a non-perturbing instruction-level tap or other verified extraction; the Step 4 printed intermediates cannot establish the first divergence.

Ran `cargo test --release --offline -- --nocapture` with `LX_THREADS=1` and unset. Both exited 101; both zero-tolerance gates and the existing 1e-5 oracle test failed. All 39 gate rows matched across thread modes. Gate 1 lane indices concatenate committed fields and LUT; Gate 2 indices flatten RGBA.

### Gate 1 (both thread modes)

| Case | Max abs | Differing lanes | Worst lane |
|---|---:|---:|---:|
| all-wheels-and-zones | 1.001358032e-5 | 388 | 14 |
| defaults | 2.793967724e-9 | 379 | 178 |
| hue-ring-minus180 | 2.384185791e-7 | 380 | 34 |
| hue-ring-plus180 | 2.384185791e-7 | 380 | 34 |
| jz-opencl-alpha | 5.531311035e-5 | 266 | 156 |
| jz-rec709-gamut | 3.814697266e-5 | 254 | 185 |
| jz-saturation-limits | 5.531311035e-5 | 266 | 156 |
| jz-signed-hdr-alpha | 5.531311035e-5 | 266 | 156 |
| roi-base | 2.793967724e-9 | 379 | 178 |
| roi-offset-scale | 2.793967724e-9 | 379 | 178 |
| singular-midtone-power | NaN | 380 | 16 |
| special-inputs | 2.793967724e-9 | 379 | 178 |
| ucs-opencl-alpha | 2.793967724e-9 | 379 | 178 |
| ucs-rec709-gamut | 6.344635040e-9 | 377 | 45 |
| ucs-saturation-limits | 2.793967724e-9 | 379 | 178 |
| ucs-signed-hdr-alpha | 2.793967724e-9 | 379 | 178 |
| ucs-zero-brilliance | 2.793967724e-9 | 379 | 178 |
| white-ev-high | 2.793967724e-9 | 379 | 178 |
| white-ev-low | 2.793967724e-9 | 379 | 178 |
| zero-grey-fulcrum | 2.793967724e-9 | 379 | 178 |
| zero-mask-fulcrum | 2.793967724e-9 | 379 | 178 |


### Gate 2 (both thread modes)

| Case | Max abs | Differing lanes | Worst lane |
|---|---:|---:|---:|
| all-wheels-and-zones | 5.548277760e8 | 326 | 2918 |
| defaults | 2.145767212e-5 | 441072 | 29134 |
| hue-ring-minus180 | 3.814697266e-6 | 12 | 22 |
| hue-ring-plus180 | 3.814697266e-6 | 12 | 22 |
| jz-rec709-gamut | 4.257202148e-3 | 12 | 48 |
| jz-saturation-limits | 1.499652863e-4 | 24 | 49 |
| jz-signed-hdr-alpha | 2.308011055e-3 | 18 | 48 |
| roi-base | 1.490116119e-6 | 16 | 14 |
| roi-offset-scale | 1.490116119e-6 | 16 | 14 |
| singular-midtone-power | 0.000000000e0 | 0 | 0 |
| ucs-rec709-gamut | 2.080000000e2 | 23 | 48 |
| ucs-saturation-limits | 1.824000000e3 | 17 | 44 |
| ucs-signed-hdr-alpha | 2.365112305e-4 | 35 | 49 |
| ucs-zero-brilliance | 2.549693248e-19 | 34 | 42 |
| white-ev-high | 3.051757812e-4 | 31 | 44 |
| white-ev-low | 6.150000000e1 | 34 | 50 |
| zero-grey-fulcrum | 0.000000000e0 | 0 | 0 |
| zero-mask-fulcrum | 2.365112305e-4 | 35 | 49 |
