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

## Step 6 (Sol)

### Shipped translation unit and trace validation

`ports/lx-op-colorbalancergb/cref/build.py` reads the exact colorbalancergb entry from the s4 `compile_commands.json` (including the forced headers, OpenMP and `-ffast-math -fno-finite-math-only`), changes only the output object path, and adds `-fdump-tree-optimized`. The original object and rebuilt object have identical extracted .text, 40,448 bytes, SHA-256 `92ad0909849a9a33272d785fef4a624ef46d57fdaf8c6ba6090e8722a7527cde`. Both sections were compared byte-for-byte. The GIMPLE dump therefore describes a build whose generated code is identical to the shipped TU. The object is linked against the CMake module's link libraries in a separate DLL.

The headless `cref/driver.c` reconstructs the piece from the normalized snapshot (including the 512-float LUT and full 4x4 matrices), supplies the actual work profile through the darktable profile lookup, uses the fixture ROI dimensions and single-thread OpenMP, and invokes the DLL's process export with MXCSR 0x9fc0. Every one of the 18 Gate 2 CPU fixture buffers is byte-identical to the rebuilt DLL output, including singular and zero-fulcrum cases. Next the script generates a copy of the introspection TU and module source in cref, with volatile stage-plane stores at nine boundaries and an explicit OpenMP shared clause. The traced DLL also produces byte-identical final buffers for all 18 cases (see `cref/validation.log`). The original build tree and installed plugin were not changed.

Reproduction from project root with the UCRT64 Python:

    C:/msys64/ucrt64/bin/python.exe ports/lx-op-colorbalancergb/cref/build.py
    C:/msys64/ucrt64/bin/python.exe ports/lx-op-colorbalancergb/cref/trace_port.py

The second script uses a temporary Rust stage probe calling the existing port helpers with the original fixture params and profile; it writes before/after logs and restores the source and test files. The nine stages are input LMS, Yrg, Ych, opacities, gamut-checked Ych, reconstructed Yrg, reconstructed LMS, grading RGB and XYZ after the front-end grade. The retained `stages-before.log` and `stages-after.log` contain all four lanes of each stage at the Step 4 worst pixels. The C trace is independently validated by the fixture equality above.

### First divergent stages and fix

All seven worst-pixel input LMS vectors are exactly equal (all four lanes). Input matrix production and application are also consistent with the original optimized GIMPLE (process, lines 8110-8230 and process._omp_fn.0, lines 4830-4860). Keep the existing math.rs association edit: the input accumulation pairs the first two products and adds the third, and the measured output of that helper agrees exactly; swapping the order of the paired operands did not change prior residuals.

The first unequal stage at each worst pixel is below. Values are exact IEEE-754 f32 hex bits from the validated C trace and Rust probe. The preceding traced boundaries are equal. For UCS saturation limits a normalization intermediate differs by one bit (see stages.py), but the Yrg result is equal, making the first unequal stage output the subsequent Yrg-to-LMS conversion.

| Case | Pixel | First unequal stage output | Lane | C | Rust before | Rust after |
|---|---:|---|---:|---|---|---|
| all-wheels-and-zones | 729 | LMS to Yrg | r (1) | 3df67b25 | 3df67b21 | 3df67b25 |
| ucs-saturation-limits | 11 | Yrg to LMS | S (2) | 00000000 | b5648ff6 | 00000000 |
| ucs-rec709-gamut | 12 | Yrg to LMS | S (2) | 42ccb1fa | 42ccb1fb | 42ccb1fa |
| white-ev-low | 12 | LMS to Yrg | r (1) | 3e02a292 | 3e02a290 | 3e02a292 |
| jz-rec709-gamut | 12 | Yrg to LMS | S (2) | 42ccb1fa | 42ccb1fb | 42ccb1fa |
| jz-saturation-limits | 12 | LMS to Yrg | r (1) | 3e02a292 | 3e02a290 | 3e02a292 |
| jz-signed-hdr-alpha | 12 | LMS to Yrg | r (1) | 3e02a292 | 3e02a290 | 3e02a292 |

The causes are directly recoverable from the byte-identical build's `real.gimple`:

- LMS_to_Yrg: source `common/colorspaces_inline_conversions.h:1052-1070` LMS_to_Yrg, called at colorbalancergb.c:687, is lowered in process._omp_fn.0 (GIMPLE lines 4865-4904) as `reciptmp_1661 = 1.0e+0 / a_636` followed by `vect_iftmp.16_642.1287_1385 = vect__400.1303_1350 * _1394`. The prior Rust code divides each lane by a separately. The same reciprocal lowering is present in the second LMS_to_Yrg call (`reciptmp_1627`). Use the single rounded reciprocal and multiply each lane, preserving the zero-sum branch. `cref/stages.py` independently evaluates this lowering and the former Rust expression at each selected pixel.
- Yrg_to_LMS: source `common/colorspaces_inline_conversions.h:1072-1095`, called at colorbalancergb.c:723, the first GIMPLE lowering at lines 5266-5320 computes `_2820 = r_413 + g_415; b_681 = 1.0e+0 - _2820`; the second call likewise uses `_2142 = _668 + _670; b_832 = 1.0e+0 - _2142`. The Rust expression was left-associated `(1-r)-g`. Change it to `1-(r+g)`. In UCS saturation limits this difference takes the reconstructed S lane from a small negative number to exact zero.

The only new port arithmetic changes are these two Yrg conversions in color.rs:96-124. After them the initial divergent outputs match the trace at all seven pixels. At six of seven pixels every traced front-end boundary through XYZ also matches. The all-wheels-and-zones pixel still differs at gamut-checked Ych and final front-end XYZ; subsequent grading/perceptual/gamut residuals are outside this first-stage edit. The observed Gate 2 improvements are especially strong for Jz and UCS saturation limits. All-wheels-and-zones and UCS Rec.709 maximum absolute residuals increased, and white-ev-low is unchanged; these are still failing gates. Gate 1 remains unchanged. Thus this is a proven first-stage correction, with full bitwise module parity still outstanding.

Both full release/offline runs with --nocapture exited 101 (LX_THREADS=1 and unset); all 39 Gate rows matched across modes, and the retained 1e-5 oracle test still failed. No fixture, original photo, test, or tolerance was changed. No git commands were run.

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
| all-wheels-and-zones | 6.032588800e8 | 327 | 2918 |
| defaults | 4.291534424e-6 | 337376 | 13658 |
| hue-ring-minus180 | 1.192092896e-5 | 11 | 22 |
| hue-ring-plus180 | 9.536743164e-6 | 11 | 22 |
| jz-rec709-gamut | 3.373622894e-5 | 10 | 21 |
| jz-saturation-limits | 1.555308700e-7 | 10 | 6 |
| jz-signed-hdr-alpha | 3.114342690e-6 | 12 | 6 |
| roi-base | 8.940696716e-7 | 16 | 18 |
| roi-offset-scale | 8.940696716e-7 | 16 | 18 |
| singular-midtone-power | 0.000000000e0 | 0 | 0 |
| ucs-rec709-gamut | 2.400000000e2 | 18 | 48 |
| ucs-saturation-limits | 2.000000000e0 | 11 | 18 |
| ucs-signed-hdr-alpha | 6.055831909e-5 | 24 | 46 |
| ucs-zero-brilliance | 9.926167351e-24 | 30 | 20 |
| white-ev-high | 1.116991043e-4 | 30 | 46 |
| white-ev-low | 6.150000000e1 | 31 | 50 |
| zero-grey-fulcrum | 0.000000000e0 | 0 | 0 |
| zero-mask-fulcrum | 6.055831909e-5 | 24 | 46 |

## Step 7 (Luna high)

Rebuilt the shipped-TU C reference with `cref/build.py`; `real.text` and `shipped.text` both hashed to `92ad0909849a9a33272d785fef4a624ef46d57fdaf8c6ba6090e8722a7527cde`. The traced DLL remained byte-identical to all 18 CPU fixture outputs. Replayed `cref/trace_port.py` and probed the requested Gate 2 pixels (flattened lane / 4): all-wheels-and-zones pixel 729, UCS Rec.709 gamut pixel 12, white EV low pixel 12, and UCS saturation limits pixel 4.

### Traced boundaries

The nine boundaries are input LMS, Yrg, Ych, opacities, gamut-checked Ych, reconstructed Yrg, reconstructed LMS, grading RGB, and XYZ after the front-end grade. At all-wheels-and-zones pixel 729, the first unequal boundary is stage 4, gamut-checked Ych: `C [4172020c, 3e75aa4b, bebd2d84, 3f6de261]`, Rust before `[..., 3e75aa49, bebd2d87, ...]`. After the edit below, the cos-h lane matches (`bebd2d84`), while chroma still differs (`3e75aa4b` vs `3e75aa49`).

At UCS Rec.709 gamut pixel 12 and white EV low pixel 12, all nine boundaries match lane-for-lane. The current trace therefore does not reach either first divergence. The next boundary needed is `XYZ_D65` after the perceptual color-adjustment/gamut-mapping branch and before the final output matrix at `colorbalancergb.c:901` (`dt_apply_transposed_color_matrix(XYZ_D65, output_matrix_trans, pix_out)`). If that boundary matches, add the post-output-matrix `pix_out` boundary to isolate the final conversion.

The batch probe also reports a first unequal value for UCS saturation limits pixel 4 at stage 3 (opacities lane 1: C `33d3ae47`, Rust `33d3ae48`). Per the stop condition, no additional stage lowering was attempted after UCS Rec.709 exposed a divergence beyond the existing trace.

### One stage transcription

Changed only `gamut_check_yrg` in `src/color.rs`. In the shipped GIMPLE, `process._omp_fn.0` forms the chroma offsets as `_699 = _105 * _124` (line 7514) and `_701 = _109 * _124` (line 7518), tests `_699 < -2.1902142465114593505859375e-1` (line 7543) and `_701 < -5.43713986873626708984375e-1` (line 5194), then tests `_699 + _701 > 2.37264573574066162109375e-1` (lines 5209-5210). The clipping bounds use the same folded upper constant and `fminf` (lines 5217-5219). Rust now tests those offsets directly instead of reconstructing Yrg and adding the D65 offsets before comparing. The gamut-checked Ych stage still has a two-ULP chroma residual at the all-wheels pixel, so that stage remains the first divergence there.

Ran `trace_port.py` and `cargo test --release --offline` with `LX_THREADS=1` and with `LX_THREADS` unset after the edit. Both release test runs exited 101 on the same three retained failing tests (Gate 1, Gate 2, and the existing 1e-5 oracle test). Gate rows were identical across thread modes and no Gate row worsened relative to Step 6; all Gate values are unchanged. The full tables follow.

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
| all-wheels-and-zones | 6.032588800e8 | 327 | 2918 |
| defaults | 4.291534424e-6 | 337376 | 13658 |
| hue-ring-minus180 | 1.192092896e-5 | 11 | 22 |
| hue-ring-plus180 | 9.536743164e-6 | 11 | 22 |
| jz-rec709-gamut | 3.373622894e-5 | 10 | 21 |
| jz-saturation-limits | 1.555308700e-7 | 10 | 6 |
| jz-signed-hdr-alpha | 3.114342690e-6 | 12 | 6 |
| roi-base | 8.940696716e-7 | 16 | 18 |
| roi-offset-scale | 8.940696716e-7 | 16 | 18 |
| singular-midtone-power | 0 | 0 | 0 |
| ucs-rec709-gamut | 2.400000000e2 | 18 | 48 |
| ucs-saturation-limits | 2.000000000e0 | 11 | 18 |
| ucs-signed-hdr-alpha | 6.055831909e-5 | 24 | 46 |
| ucs-zero-brilliance | 9.926167351e-24 | 30 | 20 |
| white-ev-high | 1.116991043e-4 | 30 | 46 |
| white-ev-low | 6.150000000e1 | 31 | 50 |
| zero-grey-fulcrum | 0 | 0 | 0 |
| zero-mask-fulcrum | 6.055831909e-5 | 24 | 46 |

No Git commands were run.

## Step 8 (Luna high)

Extended `cref/build.py`, `cref/driver.c`, and `cref/trace_port.py` with the downstream process boundaries. The original nine remain stages 0–8; new stages are 9: post saturation/brilliance adjustment (UCS HCB or Jz JC), 10: post gamut mapping (UCS JCH or clipped JzAzBz coordinates), 11: final `XYZ_D65`, and 12: `pix_out` after the output matrix at `colorbalancergb.c:901`. The Rust probe derives its perceptual-stage probe from the current Rust implementation, and the driver writes all 13 planes.

Before trusting the trace, reran `C:/msys64/ucrt64/bin/python.exe ports/lx-op-colorbalancergb/cref/build.py`. The rebuilt object's `.text` is still byte-identical to the shipped object (40,448 bytes; SHA-256 `92ad0909849a9a33272d785fef4a624ef46d57fdaf8c6ba6090e8722a7527cde`). Both the rebuilt and traced DLLs reproduced all 18 CPU fixture outputs byte-for-byte. The original darktable build tree and installed plugin were not modified.

### First unequal boundaries

After comparing every probe lane in order:

| Case / pixel | First unequal boundary | C bits | Rust bits |
|---|---|---|---|
| UCS Rec.709 gamut / 12 | Stage 9, perceptual saturation/brilliance adjustment (HCB lane 1) | `3f86d9ec` | `3f86d9eb` |
| White EV low / 12 | Stage 9, perceptual saturation/brilliance adjustment (HCB lane 1) | `435f0fbe` | `435f0fbd` |
| UCS saturation limits / 4, before edit | Stage 3 opacity (midtones lane 1) | `33d3ae47` | `33d3ae48` |

At the two stage-9 pixels, stages 0–8 match exactly. The next boundary also differs: stage 10 Rec.709 lane 0 is `4012dc4e` vs `4012dc4f`; stage 10 white-EV lane 0 is `449d0359` vs `449d0356`. Stage 11 and final matrix output stage 12 differ downstream as well. In UCS saturation-limits pixel 4, the opacity correction below makes stage 3 exact and stages 4–10 exact; the next mismatch is stage 11 XYZ lane 2 (`4bf2699a` vs `4bf2699b`), followed by stage 12 RGB lane 2 (`4bd821f0` vs `4bd821f1`).

### Opacity lowering and retained change

In the validated shipped GIMPLE, opacity gamma at `cref/real.gimple:5037-5047` is lowered as `_608 = fulcrum - x`, `_1408 = x_offset * _608`, `_611 = _1408 * (midtones_weight * 0.25)`, `_612 = expf(_611)`, `_1411 = _612 * 8`, then `reassocpow = alpha_comp * beta_comp`, `square = reassocpow * reassocpow`, and `gamma = square * _1411`. Changed `opacity_masks` to preserve that association. The specified one-ULP opacity now matches the C trace; all other probed front-end stages remain unchanged.

I also checked the stage-9 lowering at `real.gimple:6245-6248, 6369-6401`: the port's `W`, `P_prime`, `W_prime`, and two HCB rotation expressions already follow those emitted operations. A local opacity dot-product reassociation attempt did not change either stage-9 vector, so it was removed. No unsupported stage-9 arithmetic change was kept.

### Release gates

Ran `cargo test --release --offline` from `ports/lx-op-colorbalancergb` with `LX_THREADS=1` and with `LX_THREADS` unset. Both runs exited 101 on the same three existing failing tests: Gate 1, Gate 2, and `oracle_cases_max_abs_error_le_1e_5`. The Gate 1 and Gate 2 rows are identical to Step 7 in both modes; no Gate row worsened. The opacity change does not yet alter aggregate fixture Gate 2 rows. No fixture, tolerance, or failing test changed. No Git commands were run.

## Step 9 (Terra)

Extended the C and Rust probes with stage 13, UCS HCB immediately after `dt_UCS_JCH_to_HCB` and **before** the saturation/brilliance adjustment. The fourth lane records `L_white`. Rebuilt with `cref/build.py`: the original `.text` remained byte-identical to the shipped object (40,448 bytes, SHA-256 `92ad0909849a9a33272d785fef4a624ef46d57fdaf8c6ba6090e8722a7527cde`); both the rebuilt DLL and this traced DLL reproduced all 18 CPU fixture outputs byte-for-byte. `cref/trace_port.py` reproduced the following stage-13 bits:

| Case / pixel | C HCB (H, C, B), L_white | Rust HCB (H, C, B), L_white |
|---|---|---|
| UCS Rec.709 gamut / 12 | `bf3260a6 3f0174a2 402bda38 3f7cf0e2` | `bf3260a6 3f0174a1 402bda39 3f7cf0e2` |
| White EV low / 12 | `4028aeed 435f0fbe 49bcef9d 3addca4a` | `4028aeed 435f0fbd 49bcef9b 3addca4a` |
| UCS saturation limits / 4 | `3fc88a70 3c849189 3fa8f679 3f7cf0e2` | `3fc88a70 3c849189 3fa8f679 3f7cf0e2` |

Thus the first divergence is earlier than the stage-9 adjustment: its HCB input already differs. In the C source `common/colorspaces_inline_conversions.h:1405` the HCB chroma is directly copied from JCH chroma, as it is in `src/color.rs`; the JCH chroma produced by the preceding XYZ-to-xyY-to-UCS conversion is consequently already unequal. The white-EV case's stage-9 chroma is unchanged from this input, while Rec.709's adjustment propagates the pre-existing difference. This evidence does not isolate whether the earlier cause is an operation association, a transcendental implementation, or another input to JCH; no numerical port change was made without evidence.

Attempts to add multiple intermediate taps, or to record JCH directly, changed the traced DLL's all-wheels-and-zones fixture output. Those traces failed the required fixture validation and were discarded; their values were not used as evidence. The retained single HCB tap passed all 18 fixtures. A next investigation needs a less intrusive probe of `xyY_to_dt_UCS_JCH` and its `powf` inputs/results, while retaining the 18/18 validation.

Ran `cargo test --release --offline -- --nocapture` with `LX_THREADS=1` and unset. Both exited 101 on the existing Gate 1, Gate 2 and `oracle_cases_max_abs_error_le_1e_5` tests. All 39 reported Gate rows agree between thread modes and with Step 7; no Gate row worsened. Logs are `cref/step9-threads1.log` and `cref/step9-threads-default.log`. No fixture, tolerance, failing test, or port arithmetic changed. No Git commands were run.

## Step 10 (Luna high)

Read `cref/real.gimple` for the inlined `dt_D65_XYZ_to_xyY` to `xyY_to_dt_UCS_JCH` path in `process._omp_fn.0` (lines 6009-6196). The lowered form sums the clipped XYZ lanes as `(X + Y) + Z`, divides X and Y by that sum, then forms each UCS UV lane as `X_factor * x + Y_factor * y`, adds its offset, divides by the guarded signed `FLT_MIN` denominator, and computes each UV-star lane as `(value * factor) / (abs(value) + half)`. The `uv_star_prime` transform uses separately multiplied operands and the shown subtraction/addition order. JCH chroma forms `M2` as `v^2 + u^2`, calls `powf(L*, 0.6523997783660889)` and `powf(M2, 0.6007556915283203)`, multiplies those results, then multiplies by `(1 / L_white) * 15.93299388885498`. The lowered HCB code copies JCH chroma into HCB chroma. No taps were added.

Tried those lowered float32 constants and associations in `src/color.rs` for this conversion. The requested `py -3 cref/trace_port.py` could not run: the Windows launcher reports "No installed Python found," and `python` is not on PATH. Therefore stage-13 equality for the two requested pixels was not verified in this step.

Ran `cargo test --release --offline -- --nocapture` with `LX_THREADS=1` and unset. Both runs exited 101 on the pre-existing zero-tolerance Gate 1/Gate 2 and retained `oracle_cases_max_abs_error_le_1e_5` failures. Compared with Step 9, most changed Gate 2 rows improved or stayed even, but `ucs-signed-hdr-alpha` and `zero-mask-fulcrum` worsened in maximum residual (`6.055831909e-5` to `9.155273438e-5`). Per the no-worsening keep rule, reverted the conversion trial; `src/color.rs` remains unchanged. The two run logs are `cref/step10-threads1.log` and `cref/step10-threads-default.log`. No fixtures, tests, tolerances, or taps were changed. No Git commands were run.

## Step 10b (Luna high)

Retried the `real.gimple:6009-6196` XYZ-to-xyY-to-UCS-JCH lowering from the Step 9 source state, using `C:/msys64/ucrt64/bin/python.exe ports/lx-op-colorbalancergb/cref/trace_port.py` for every trace run. Each isolated trial was followed by `cargo test --release --offline -- --nocapture`.

- Made the `(X + Y) + Z` sum and the `X/sum`, `Y/sum` divisions explicit. Neither moved stage-13 bits or Gate rows.
- Applied the emitted float constants and separate multiply/add/offset order to UV lane 0, then lane 1, one lane per trial. Neither moved stage-13 bits or Gate rows.
- Checked the signed `FLT_MIN` denominator guard against the emitted branch/PHI lowering; the current code already selects the same denominator for these pixels.
- Reversed the `M²` sum to `v² + u²` and used the emitted `powf` exponents as separate trials. Neither moved stage-13 bits or Gate rows.
- Isolated the final JCH chroma scale, `((1 / L_white) * 15.93299388885498) * (powf(L*, 0.6523997783660889) * powf(M², 0.6007556915283203))`. This moved Rec.709 stage-13 chroma from `3f0174a1` to the C value `3f0174a2`; white-EV-low chroma moved from `435f0fbd` to the C value `435f0fbe`. White-EV-low B also moved one ULP closer, while Rec.709 B was unchanged. However, Gate 2 worsened for `ucs-signed-hdr-alpha` and `zero-mask-fulcrum` from `6.055831909e-5` to `9.155273438e-5`. This isolated white-scale association is the regressing term and was rejected.

Restored the pre-Step-10 arithmetic after the failed keep condition; no conversion arithmetic changes remain. The final trace again reports Step 9 stage-13 values: UCS Rec.709 pixel 12 C `bf3260a6 3f0174a2 402bda38 3f7cf0e2`, Rust `bf3260a6 3f0174a1 402bda39 3f7cf0e2`; white-EV-low pixel 12 C `4028aeed 435f0fbe 49bcef9d 3addca4a`, Rust `4028aeed 435f0fbd 49bcef9b 3addca4a`.

Final `cargo test --release --offline -- --nocapture` runs with `LX_THREADS=1` and with `LX_THREADS` unset produced identical Gate 1/Gate 2 rows and exited 101 on the existing Gate 1, Gate 2, and `oracle_cases_max_abs_error_le_1e_5` failures. The final Gate 2 table matches Step 9; in particular, `ucs-signed-hdr-alpha` and `zero-mask-fulcrum` are back to `6.055831909e-5`. Logs: `cref/step10b-threads1.log` and `cref/step10b-threads-default.log`. No fixture, test, tolerance, or trace tap was changed. No Git commands were run.

## P4-62b (Sol)

Investigation started from the Step 10b source state. The shipped GIMPLE at lines 6009-6196 emits the chroma white scale together with HCB brightness as L_star * ((powf(C, 1.3365422487258911) + 1) * reciprocal_L_white). Validate the existing trace again before using its intermediate values.

The rebuilt .text matched the shipped 40,448-byte object (SHA-256 92ad0909849a9a33272d785fef4a624ef46d57fdaf8c6ba6090e8722a7527cde). Both the uninstrumented and traced DLL reproduced 18/18 CPU fixtures byte for byte. See cref/p462b-validation.log.

### Transcribed lowerings

- color.rs/lib.rs: replaced the separate XYZ/xyY-to-JCH-to-HCB calls with the inlined HCB path from real.gimple:6174-6201. Both C and Rust stage 13 are now exactly bf3260a6 3f0174a2 402bda38 3f7cf0e2 at UCS Rec.709 pixel 12, and 4028aeed 435f0fbe 49bcef9d 3addca4a at white-EV-low pixel 12. Stage 9 also matches at both pixels.
- real.gimple:4777-4779, 6380-6460: use the emitted multiplication for the gamut lookup coordinate and the shared reciprocal white chroma scale at the UCS gamut boundary.
- real.gimple:6570-6712: apply the inverse chroma negative power and folded white factor, and preserve the sum of the undivided xy numerators for the inverse XYZ Z lane. Stages 10-12 now also match at those two pixels and UCS saturation-limits pixel 4, including the previous Z-lane error.
- real.gimple:5090-5130: accumulate the chroma dot as (shadow + highlight) + midtone and add vibrance before adding 1. The all-wheels pixel 729 stage 4 now matches C exactly, with chroma 3e75aa4b. Stage 8 remains different (C 44262bc9 42d66371 4540a7e3, Rust 44262c18 42d66363 4540a853). The expanded trace probe includes the remaining worst pixels. UCS saturation-limits pixel 7 first diverges at stage 10, chroma C 3e87b00c vs Rust 3e87b00b, consistent with a remaining gamut boundary discrepancy. The LUT itself still differs.

### Decision needed for the singular gate

The singular-midtone-power case is a comparator issue at committed scalar lane 16, not a NaN LUT lane. The params snapshot has midtones_Y=-1 (bf800000) at byte 12. The expected committed field at byte 64 is positive infinity (7f800000). GIMPLE 10765-10768 explicitly computes 1/(midtones_Y+1). A temporary Rust evidence probe confirmed actual=7f800000 expected=7f800000, yet residual returned max_abs=NaN, differing=1. tests/oracle.rs:390-407 subtracts the equal infinities, producing NaN and forcing a failure. The probe was removed. Even a bit-identical port cannot pass this gate under its current comparator. An owner decision is needed to permit an exact equality check before subtraction for matching infinities, or otherwise specify the gate treatment of non-finite values. No tolerance or retained test was changed.

### Gate measurements

Both release/offline suites (LX_THREADS=1 and unset) failed the same three tests. All 39 gate rows agree. Gate 1 still has finite LUT and grading residuals. Gate 2 now passes 4/18 CPU cases, including white-EV-low and UCS-zero-brilliance, and defaults has 130 differing lanes. The retained 1e-5 test still fails on six older fixture cases. Staleness has not been established. Some maximum residuals increased despite the verified stage corrections, notably UCS signed HDR and zero-mask-fulcrum. The remaining gate rows are below. Logs: cref/p462b-single.log, cref/p462b-default.log.

#### Gate 1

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

#### Gate 2

| Case | Max abs | Differing lanes | Worst lane |
|---|---:|---:|---:|
| all-wheels-and-zones | 5.790760960e8 | 322 | 2918 |
| defaults | 3.457069397e-6 | 130 | 564822 |
| hue-ring-minus180 | 1.287460327e-5 | 10 | 22 |
| hue-ring-plus180 | 7.629394531e-6 | 10 | 22 |
| jz-rec709-gamut | 3.373622894e-5 | 8 | 21 |
| jz-saturation-limits | 1.555308700e-7 | 10 | 6 |
| jz-signed-hdr-alpha | 3.114342690e-6 | 12 | 6 |
| roi-base | 6.631016731e-7 | 5 | 2 |
| roi-offset-scale | 6.631016731e-7 | 5 | 2 |
| singular-midtone-power | 0.000000000e0 | 0 | 0 |
| ucs-rec709-gamut | 3.814697266e-5 | 10 | 52 |
| ucs-saturation-limits | 3.337860107e-6 | 3 | 30 |
| ucs-signed-hdr-alpha | 9.155273438e-5 | 12 | 49 |
| ucs-zero-brilliance | 0.000000000e0 | 0 | 0 |
| white-ev-high | 1.116991043e-4 | 9 | 46 |
| white-ev-low | 0.000000000e0 | 0 | 0 |
| zero-grey-fulcrum | 0.000000000e0 | 0 | 0 |
| zero-mask-fulcrum | 9.155273438e-5 | 12 | 49 |

Stopped at the required non-finite comparator decision. Full parity remains open. No fixture, tolerance, original photo, or retained test was changed.

### Opus decision (2026-12-19)
**Yes, correct the comparator.** A tolerance-0 gate means **bit-identical**. Compare the f32 bit patterns first, so equal
bits pass, including matching ±inf and identical NaN payloads, and only compute residuals for unequal lanes. This is
not a loosening. Apply it to Gate 1 and Gate 2. Then continue the investigation to parity.

### P4-62b continuation
Both gates now require zero unequal bit patterns, skipping subtraction for identical bits. Unequal signed zeros still fail even with zero absolute residual; identical infinities and NaN payloads pass. Continuing from the validated Sol arithmetic.

#### Zero-tolerance gates achieved

- GIMPLE 2170-2175 and 2490-2520: UCS LUT angle is a single multiplication by 2.4543693871237338e-4 followed by subtraction of pi; hue bin uses the folded multiplier 81.3281707763671875. Both UCS profiles now commit exactly.
- GIMPLE 1590-1645, 1742-1747 and 11000-11112: Jz grid coordinates multiply by the reciprocal of 91; matrix dots sum red and blue first, then green; PQ input multiplies by 1e-4; box smoothing groups the five terms as emitted and multiplies by 0.2. The vectorized interior sum and circular edge sums are represented separately.
- GIMPLE 9950-10740: degree conversion uses the emitted multiplier; global and lift/gain coefficients add the precomputed offset before RGB, and midtones use the folded 1-RGB_norm offset. All committed grading lanes match.
- GIMPLE 7408-7413: inverse Jz XYZ uses the folded reciprocals of b and g. GIMPLE 6250-6320 and 6990-7000: saturation/brilliance dot sums shadow and highlight first, then midtone; add the global term before adding 1.
- Release/offline full test runs with LX_THREADS=1 and unset both report Gate 1 PASS (21/21 snapshots, zero unequal bits) and Gate 2 PASS (18/18 CPU fixtures, zero unequal bits). Logs: cref/continuation-single.log and cref/continuation-default.log. The retained legacy test fails on four c8/c9 image cases; investigating their reference provenance.

#### Retained legacy test resolved

Used the already validated shipped-TU driver with the legacy input buffers and reconstructed snapshots containing the port's committed data and the legacy profile. The original 18/18 validation of the traced DLL remains applicable because no C trace build changed. The traced DLL also reproduced the uninstrumented driver's legacy c8/c9 output byte-for-byte for the two probed Leica cases.

With the same committed input, the shipped C output matched both older c9 captures exactly, while the port had 4501 and 4048 differing lanes respectively. For the c8 captures, the C replay differed from the existing expected buffers by at most 5.990267e-6 (Leica) and 4.470348e-6 (Nikon); both residuals are within the older tolerance. This is evidence of a real port discrepancy, so the retained test was kept and the arithmetic fixed.

- Leica c9 pixel 7276: stages 0-10 matched exactly; stage 11 XYZ differed (C 40381419 4038e25b 402ad868; Rust 40381309 4038e42f 402ad80b). GIMPLE 7150-7180 and 7250-7260 add the Az and Bz terms before adding Iz in both inverse Jz matrix applications. Transcribed this association in the gamut test and the inverse conversion. Both legacy c9 cases now have zero absolute residual.
- Leica c8 pixel 15991: stages 0-8 and the stage-13 HCB input matched; adjusted chroma at stage 9 was C 3e24b4ab versus Rust 3e24b4aa. The earlier boost association was incomplete: GIMPLE 6277-6285 and 6318-6330 perform the sum-plus-global comparison to -1, but 6744-6765 explicitly produce the positive branch as (1 + global) + dot. The Jz brilliance expression follows the same latter association at 6967-6975. Restored that association with the emitted UCS branch condition. This fixes the remaining legacy failures while preserving both zero-tolerance gates.
- Added a comparator regression test for matching infinities and NaN payloads, opposite signed zeros, different NaN payloads, and opposite infinities. Both gates fail on any unequal bit pattern, including a zero absolute residual from opposite zeros.

#### Final verification (complete)

| Test | LX_THREADS=1 | LX_THREADS unset |
|---|---|---|
| Gate 1 | 21/21, zero unequal bits | 21/21, zero unequal bits |
| Gate 2 | 18/18, zero unequal bits | 18/18, zero unequal bits |
| Retained 1e-5 oracle test | PASS | PASS |
| Comparator regression | PASS | PASS |

Both full `cargo test --release --offline -- --nocapture` runs exited 0 with four tests passed, none failed. All 39 P4-62 gate rows have maximum absolute error 0 and differing lanes 0 in both modes. Final logs: `cref/continuation-single.log` and `cref/continuation-default.log`. The legacy c8 maxima are 5.990267e-6 and 4.470348e-6; both c9 maxima are zero. No fixture, original photo, existing test tolerance, or legacy test was changed. Temporary legacy probes and their generated buffers were removed after recording the measurements. No new undefined-behaviour decision arose. A read-only git status command was issued before reading the investigation's no-git rule; no subsequent Git commands or changes to history were made.

## Mechanical batch (Luna high)

- **T:** PASS (reported by the preceding batch step).
- **G:** PASS. Ran `cargo test -p lx-pipe --test gpu_twin --offline -- --test-threads=1 colorbalance` from `luminexis/`; 1 passed, 0 failed (14 filtered out). Approved gate and tolerance unchanged; no WGSL correction was needed.
- **S CPU:** Ran `cargo run --release --offline --example bench -- 5976 3984` from `ports/lx-op-colorbalancergb/`. At 5976x3984, pooled (32 threads) p50/min was **381.85/373.70 ms**; single-thread p50/min was **6553.85/6541.55 ms**. The existing darktable CPU single-threaded comparison is 6717.8 ms p50 in `docs/bench/BASELINE.md`.
- **S GPU:** Ran `cargo run -p lx-pipe --release --offline --example gpu_bench` from `luminexis/`, headless on the RTX 4090 (Vulkan, timestamps enabled). The stage colorbalancergb GPU p50s are:

| Corpus frame | Fit 1600 dimensions / p50 | Full dimensions / p50 |
|---|---:|---:|
| D750 | 1600x1069 / 0.063 ms | 6032x4032 / 0.832 ms |
| Z6 II | 1600x1065 / 0.063 ms | 6064x4040 / 0.836 ms |
| Leica M10 | 1600x1066 / 0.062 ms | 5976x3984 / 0.813 ms |
| Canon R6 | 1599x1068 / 0.047 ms | 5496x3670 / 0.690 ms |

The M10 comparison against darktable OpenCL at 18 ms is 290x faster at Fit 1600 and 22x faster at full resolution (GPU stage p50). The initial run using the benchmark's pre-existing system-temp scratch path failed at D750 import; rerunning with an isolated workspace scratch path completed all four frames. No source changes, tolerance changes, fixture changes, or Git commands were made.
