# P3-08 result — sigmoid Rust port

Implemented the parameter and committed-data structures for sigmoid v3, the source-order finite-difference `commit_params` equations, and CPU RGB-ratio processing. The per-channel path includes negative-value desaturation, curve evaluation and the hue/energy correction. Alpha is copied in both paths. The integration oracle reads the fixture `{v,bits}` values, checks every `commit_data_sweep.json` row bit for bit first, then runs every pixel fixture and reports max absolute error, max ULP and the worst pixel/channel. Pixel comparisons require exact bits; no tolerance was widened.

## Fixture coverage

Fixtures exercise both modes: per-channel (`0`) and RGB ratio (`1`). Hue preservation fixtures cover 0%, 50% and 100%; the ordinary/default cases also cover the 100% setting. The checked-in fixtures include WORK/Rec.2020 and alternate base-primary settings, inset/rotation and nonzero purity. The implementation currently does **not** implement ICC profile lookup and the adjusted-primary matrix path: per-channel processing presently applies the curve directly in working RGB. Thus alternate base primaries, nonzero inset/rotation and purity are represented by the parameter/data port but are not faithfully applied to pixels. The test suite exposes this as pixel-oracle failures rather than treating those cases as supported.

Modes not covered by fixtures: none of the two defined CPU modes; enum values outside 0/1 are not specified as a supported mode, though C dispatches any nonzero value to RGB ratio.

## Run status and risk points

Cargo was not run, per the task environment. No parity result is claimed. The first test gate is the commit-data sweep. Sol's review explains why a literal Rust `powf` translation may diverge: the oracle's optimized C build lowers constant-base powers to `expf` and schedules finite-difference expressions differently. If commit bits fail, inspect `film_power`, the two temporary slopes and `film_fog` before evaluating pixel output; do not relax the equality requirement. Rust libm `powf` and C `expf` may also differ at the final bit.

After the commit gate passes, the pixel test is expected to expose the currently missing profile/matrix behavior, especially for the sRGB/P3 cases and `smooth` parameters. Other sensitive areas are FMA/contraction and exact float evaluation order, the strict double-precision luma threshold in RGB-ratio mode, f32 `powf`, min/max NaN behavior, and discontinuities in channel-order tie-breaking and the hue-energy branch. Named-profile ICC matrices and singular matrix behavior remain to be ported before claiming faithful per-channel parity.
