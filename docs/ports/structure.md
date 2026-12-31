# Structure

GreyCard 0.14.1 by Jess Olmstead and contributors, GPL-3.0-or-later.
The CPU reference is `greycard-core/src/develop/local_contrast.rs`. See also
`greycard-gpu/src/local_contrast.rs` and its WGSL kernels. The application uses
`ports/lx-gc-structure` and the f32 compute implementation in
`lx-pipe/src/gpu/structure.wgsl`. There is no bridge call.

## Order and units

GreyCard develops Detail before Finish applies the user exposure, tone
mapping and user crop. The native port reads scene-linear Rec.2020 at the
ColorIn output, just before the first RGB mixer. Camera baseline exposure
stays upstream. With Structure enabled, the user EV multiplier is applied
to the result in the same pass. This also makes the guide independent of
exposure drags. The later local Laplacian Clarity has a different base, so
Structure always derives its own top. Texture, Clarity and Dehaze retain
their existing positions. Zero uses the original exposure path.

Blacks and Whites, global or in a mask, run between Exposure and Structure and
depend on exposure. When one of them is set, Exposure stays upstream and
Structure divides it out of its input, so moving Structure off zero never
changes the picture by a jump. Each Exposure step then builds the guide again.

## Algorithm

Work in stops relative to 0.18 grey with a luminance floor of 1e-6.
Two box means at max(2, round(long / 2000)) remove fine detail. The first
guided filter makes the top at max(8, round(long / 40)), epsilon 0.25.
The second filters that top at max(24, round(long / 12)), epsilon 0.05.
Use step 1 below radius 64, otherwise 4, increasing to 16 for the second
filter at radius 256. Keep sums of first and second moments separate,
weight partial cells by coverage and interpolate vertically first.

Apply the shadow and highlight fades to the difference in stops before
the 0.3-stop tanh knee. Multiply by 1.5, signed amount divided by 100 and
the clip fade. Multiply RGB by two raised to that power. Preserve alpha.

## Windows and cost

A guide consists of two slope/intercept grids. A cold window obtains
them from a whole render. A warm window recomputes the two fine means
with twice the fine radius of overlap and evaluates the grids at the
window's photo coordinates. The guide key hashes the source, scale,
upstream history through the mixer and crop with Structure disabled.
The output stage also hashes amount and gain. GPU guides belong to a
single pipe and device. Only encoded grids are eligible for reuse. A pipe keeps
the two guides used last, so Fit and 100 % do not displace each other.

Dehaze filters the whole photo and hands on only the visible part. Structure
gets the position of that part and twice the fine radius around it. The guide
depends on Dehaze, so the first 100 % view after a Dehaze change is whole.

For a W by H picture let N(s) = ceil(W/s) × ceil(H/s). CPU coefficients
occupy 8 × (N(first step) + N(second step)) bytes. GPU storage uses 16
bytes per cell. Two f32 planes cover the current rectangle, with another
16 × N(first step) bytes of scratch on a miss. GPU work uses 19 dispatches
on a miss and 7 on a hit. The pool may retain released storage.

The radius uses the pre-crop long edge at render scale. A sensor crop
still limits the statistics to the available rectangle. Fit builds at
preview resolution. On synthetic waves a half-size guide changed the result by
at most 0.0021 linear, a colour difference of about 0.23. Clarity treats crops
the same way. Full-resolution windows
never substitute a Fit guide. Export uses whole frames when Structure
prevents banding.

## Reproduce

With CARGO_TARGET_DIR set to a writable scratch target, run
`cargo test --release --offline --manifest-path ports/lx-gc-structure/Cargo.toml -- --nocapture`.
Run `python ports/lx-gc-structure/oracle.py <path-to-greycard-core/src/develop/local_contrast.rs>`
using the original GreyCard checkout. The script imports that module
unchanged into a scratch crate and compares every RGB bit for three
amounts on four shapes, including incomplete grid cells. Run with both
LX_THREADS and RAYON_NUM_THREADS set to 1, then 8.
