# P4-18 result

Created both source dossiers and fixture plans: `docs/ports/toneequal.md`, `toneequal-fixtures.json`, `channelmixerrgb.md`, and `channelmixerrgb-fixtures.json`. Fixture ordering puts the CONTROLS.md bindings first and covers toneequal filter modes, WB selectors, five adaptations, gamut/clip, grey/normalization, migration and ROI/backend edge cases.

Open questions for Sol's review:
- Confirm exact serialized sizes/offsets and all introspection defaults from the s4 DLL, especially compiler ABI sizes/alignment and channelmixerrgb scene-referred preset defaults. Toneequal luminance enum values/default were verified from `common/luminance_mask.h`.
- Confirm channelmixerrgb `legacy_params` v1/v2 blob interpretation and selector/value enums against exact defining headers.
- Specify the harness image generators and fixture directives (`$profile`, `$tile`, `$backends`); these plans describe required captures but no C oracle was run.
- Review CPU/OpenCL parity scope and tolerance policy for filter seams, f32 matrix/CAT operations, NaNs, and device fast math.
- Dossiers record likely numeric lowering hazards; assembly/relocation evidence from the s4 DLL remains for Sol's later verification.

