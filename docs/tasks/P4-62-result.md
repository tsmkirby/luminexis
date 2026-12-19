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
