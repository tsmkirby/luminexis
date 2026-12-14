# temperature dossier (darktable 5.6.2)

Read-only source `spikes/s4_dt_build/src/src/iop/temperature.c`. Shared WB presets: `common/wb_presets.c`; conversion matrices: `common/colorspaces.c`. Struct sizes are x64 estimates from source map.

## Graph and modes

- `commit_params` (temperature.c:687) maps params into float `coeffs[4]` and preset ID; preview/full-pipe handling can invalidate CL readiness. WB solve/default selection is in `reload_defaults` (1513) → `_find_coeffs` (1448), `_calculate_bogus_daylight_wb` (1382), `_prepare_matrices` (1412), presets (`dt_wb_preset`), image metadata and RGB↔XYZ matrices.
- `process` (532): X-Trans (`filters==9`, `FCNxtrans` site lookup); Bayer mosaic (`filters` nonzero, `FC` site lookup); non-mosaic interleaved RGBA (four coefficients). Each multiplies float samples by WB gains, then `_publish_chroma` updates temperature metadata, processed maxima, chroma WB coefficients, and late-correction flag.
- `process_cl` (642): three kernels for 4f, Bayer 1f and X-Trans 1f. X-Trans uploads 6×6 site map; all upload four coefficients. Error path reports unavailable kernel/allocation. No ROI transform or tile callback; pointwise operation.

Preset states: unknown=-1, as-shot=0, spot=1, user=2, D65=3, late D65=4 (`temperature.c:59-64`); additionally reload/default logic chooses camera presets and bogus daylight when metadata lacks usable WB. Do not treat “preset” as a single numeric multiplier mode: `commit_params` consumes coefficients already solved from the selected state.

## Layout and versions

Introspection/version 4 (line 46). Params line 68: four floats red/green/blue/various and int preset, estimated 20 bytes. Gain fields introspection range 0..8, generally populated at runtime. Pipe data line 101: four float coeffs + int preset, 20 bytes. Global: three kernel IDs. GUI uses double precision for temperature/tint and camera matrices. `legacy_params` (121-183) upgrades v2→v3 and v3→v4; otherwise failure.

## Numerics and hazards

Pixel path is float multiply. Coefficient derivation and temperature/tint calculations use double, including CIE spectral integration, XYZ conversion, reciprocal coefficients and binary-search `_XYZ_to_temperature`; `_calculate_bogus_daylight_wb` is a key fallback. SIMD `scaled_copy_4wide` explicitly exists to encourage compiler vectorization; loop macros/OpenMP also vectorize. Check actual compiler lowering in the s4 DLL: vector multiply, reciprocal/denormal handling and potential FMA are not guaranteed by source. OpenCL uses direct kernels, potentially different multiply/rounding and X-Trans indexing; compare separately.

No spatial crop/ROI logic here. It consumes CFA filters/X-Trans phase established upstream, so odd rawprepare crops must be tested through WB, not by resetting phase. Ranked hazards: (1) fallback WB coefficients and preset selection on absent/bogus camera WB; (2) CFA site indexing after crop, particularly X-Trans; (3) four-coefficient versus three-visible-channel convention and `various`; (4) double-to-float conversion, reciprocal/normalization and s4 SIMD lowering; (5) `_publish_chroma` and processed-maximum side effects, including late D65.
