# GreyCard defringe port

P5-33 follows the 2026-12-21 owner decision. The reference is GreyCard 0.14.1 in
`spikes/s5_greycard/src`. References below are under its `crates/` directory.

- `greycard-core/src/develop/defringe.rs:51–278` defines the windows and
  parameters. Purple defaults to 310°, green to 130°, both span 120° at full
  strength. Distance wraps around the circle. Each window has a plateau
  and smoothstep shoulders. Overlap uses the greater amount. The radius is
  2 photosites by default and the threshold is 13. Radius is scaled into
  image pixels before computing the Gaussian and averaging neighborhoods.
- `greycard-core/src/develop/defringe.rs:304–520` takes interleaved linear
  Rec.2020 RGB. Oklab chroma is Gaussian-blurred and subtracted from the
  original. Squared deviation is averaged with fixed 65,536-element
  chunks and an ordered f64 reduction (`develop/sum.rs:22–48`).
  Selection uses strict greater-than against the f32 threshold and
  the hue of the signed deviation. Chromatic neighbors are weighted
  by the reciprocal of their deviation plus the mean. The clipped square
  neighborhood is accumulated in row order in f32. Lightness is carried
  through the correction and untouched RGB is preserved bit for bit.
- `greycard-core/src/develop/dual.rs:678–758` defines normalized symmetric
  Gaussian taps, horizontal and vertical sums, and clamped edges.
  `greycard-core/src/color.rs:402–465,516–553` defines the signed-cube-root
  Rec.2020/Oklab transforms. The fixed matrices can be captured directly
  as f32 bit patterns from the reference.
- `greycard-ui/src/panel/viewport.rs:2770–2810` uses the direction of
  Oklab chroma difference between an inner sample and a wider box on the
  image entering defringe. The nearer center receives that hue, with ties
  assigned to purple. Deviations at or below the sampling floor are ignored.
- `greycard-gpu/src/defringe.{rs,wgsl}` uses banded deviation and apply
  passes. CPU computes the global mean in double precision. Precision
  near the strict threshold and hue-window edges must be checked before
  treating a GPU path as interchangeable.

The oracle gate compares RGB bit patterns from the original CPU function
with the port on both worker counts. Cases cover empty and small images,
disabled and overlapping windows, partial amounts, hue wrap, different
radius scales, signed scene values and real image crops. The GPU acceptance
tolerance is 1e-5 absolute per channel.

## Develop integration

Develop stores the two hue windows in the semantic edit record. The stored
amounts default to zero and the centers and widths retain GreyCard's defaults.
The dropper takes two square means using the Fit image entering defringe and
updates the nearer center. The two amounts, centers and widths each support
the same live, commit, reset and typed edit hooks as the other controls.

At the packed linear Rec.2020 checkpoint, global correction runs before the
local defringe instances. Each local layer publishes its already-combined
coverage to the native `MaskRender` transport. Its defringe instance consumes
that raster and blends in scene RGB, preserving input alpha. This keeps
geometry, brush, range, AI, refine, layer inversion and opacity in the
existing coverage evaluator. A negative value sets the correction amount
for both hue windows. A positive value restores up to the full RGB difference
from the pre-defringe checkpoint where earlier defringe removed chroma.

The WGSL twin accepts the CPU's exact chroma, gate amounts and reciprocal
neighbor weights. It computes the ordered weighted replacement over
the same clipped neighborhood. The CPU writes the inverse transform using
exact input lightness. This division of work avoids GPU approximation of
the strict detection decisions and limits the transferable state to packed
chroma and weights.
