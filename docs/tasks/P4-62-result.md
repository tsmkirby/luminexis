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
