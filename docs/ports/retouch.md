# P8-93 GreyCard retouch source dossier

Reference checkout is GreyCard 0.14.1 under the main workspace's `spikes/s5_greycard/src`. The owner selected GreyCard as the retouch oracle. The darktable bridge has no role in this implementation's repair math.

- `greycard-edit/src/retouch.rs:61–216` defines the patch and defaults. Positions and both axes of a source vector use fractions of image width. Size defaults to 0.02, feather to 0.3, opacity to 1, source to absent and the variation seed to 0. Fill's extra strokes carry their own radii and share feather and opacity.
- `greycard-edit/src/retouch.rs:359–468, 496–595, 770–777` computes a clipped window, visits pixel centers at half-integer coordinates, uses a 0.5-pixel minimum radius and builds a smoothstep weight plus a ring out to 1.7 radii. The union is a maximum of coverages and excludes every stroke's interior from the ring. Segment and pixel traversal do not change floating-point reduction order within a distance expression.
- `greycard-core/src/develop/retouch.rs:31–116` finds sources on two rings (2.2 and 3.2 times the covered extent), 16 angles each. It rounds offsets to integer pixels and takes the first strictly lowest weighted RGB squared difference among whole windows that fit.
- `greycard-core/src/develop/retouch.rs:119–191, 232–352` snapshots the source window and clamps its reads at image edges. Heal subtracts the unweighted low frequencies of the source and adds destination low frequencies weighted by one minus coverage. Both use three separable box passes with ordered f32 prefix sums. The blend adds the replacement delta times clamped coverage times opacity. `greycard-edit/src/retouch.rs:837–899` applies ordered patches and converts a saved normalized source to pixels with f32 multiplication and round.

## Execution contract

The edit's ordered patch list defaults to enabled and empty (edit lines 799–834).
Heal is the default. Additional strokes use the same feather, with independent radii.
The first stroke must have points. Geometry uses f32 throughout. At zero feather the
edge itself has zero coverage but is still excluded from the ring. Each 64-row band
takes the least squared segment distance before the square root.

Core lines 31–48 derive the radius from the larger covered pixel span divided by two,
at least one. A missing candidate gives (0, 0). The search sums in row order without
a luminance conversion. Choose once on the full image and divide both components by
its width. A render skips an unresolved patch. The earlier layer prototype could
repeat the search at preview resolution and is unsuitable for replay.

Core lines 119–191 and 232–352 operate on linear RGB. Sigma is half that radius,
at least 1.5. The integer box radius is round((sqrt(4σ² + 1) − 1)/2), at least one.
Each pass divides by the actual clipped width then height. Destination normalization
uses a floor of 1e-6 after all three passes. Preserve the expression dst + (src − dst) × a
even at full opacity. Snapshot before writing when the source overlaps the destination.
A cropped blur cannot restart the prefix sums in the middle of a patch.

The intended stage is uncropped linear camera RGB after lens correction and Remaining
fringes, before Dehaze and Exposure. A fixed colour matrix commutes with the weighted
linear operations. The source score need not commute, so the stored offset is authoritative.
No darktable object implements this method. Use the two GreyCard Rust files directly
for exact region bounds, ring, coverage, chosen offsets and RGB bits at 1 and 8 workers.

## Port and replay

From `ports/lx-gc-retouch`, run `python oracle.py <GreyCard checkout>/crates` with
`CARGO_TARGET_DIR` set to an absolute scratch location. The harness compiles both files
by path. Only the RGB container and unused editor services are supplied locally.
GreyCard 0.14.1 is by Jess Olmstead and contributors, GPL-3.0-or-later.

`Patch::choose_source` leaves an existing source untouched. The separate
`next_source` action sorts finite candidates stably by score, removes duplicate
integer offsets and cycles to the next one. The first choice follows GreyCard.
Candidate scores run independently on lx-par. The final fold retains the first tie.
The RGBA port keeps lane four intact. The AVX2 kernel normalizes and combines
eight interleaved RGB triples at once, with a scalar tail and portable fallback.

`Replay::render` expects a fresh, unrepaired window and a reader for the same stage.
It walks patches backwards by bounding rectangle, adding both the full destination
and the clipped source to the list of dependencies. These are separate requests.
It then walks forward, compositing earlier tiles over both inputs before clamping
at the actual photo edges. A tile keeps the covered spans of its blended destination. Both complete input
rectangles participate in invalidation because Heal samples the surrounding ring.
The key includes the caller's input revision, full dimensions, patch value and
ordered revisions of intersecting predecessors. A failed read leaves the caller's
window unchanged. Each view owns its replay cache. Dropping it releases the tiles.

## P8-93b – application replay

The semantic edit stores the port's Retouch object, including disabled edits. The default
object is omitted. Both axes are fractions of the **prepared, uncorrected sensor width**.
The origin is the top left after rawprepare. A source is an offset from the bounding-box
centre of all strokes. To convert a normalized point from the original photo, undo camera
orientation and multiply its normalized y by height / width. The native mask route uses
LensGeometry::uncorrected for inverse placement. Replay uses the matching forward lens
transform for each vertex and the absolute source centre, then forms the new offset.
Radius stays in width units. A turn, mirror, crop or projective warp samples the repaired
camera plane. The later tool must map display input back through those operations.

Document::add_repair calls the controller helper on the render worker. Supply a Patch with
no source for automatic selection. The returned state can be committed in one undo step.
Selection reads the region plus the outer search radius on all sides, clipped to the photo,
and composites earlier repairs before scoring. An explicit source bypasses search.
AI denoise resolution continues to use noise and sensor corrections.

The CPU and GPU obtain tiles from raw_prefix/retouch.rs. A capture cache shares the RAW
prefix and highlight statistics and stops stock::render immediately after Remaining
fringes. Fit prepares the resampling taps in photo coordinates and translates their indices
into a local sensor read. Export sampling normally discards both origins. A Fit rectangle
that starts at a fractional sampling phase cannot use that shortcut.

Replay::prepare computes the dependency closure. Replay::runs emits only spans with
positive coverage in edit order. After consumption the least recently used tiles are
evicted down to 64 MiB of pixel and span storage per store. A separate 64 MiB
queue retains padded reader rectangles. Scratch, RAW checkpoints, one CPU output frame
and GPU upload storage are additional. A long diagonal stroke can have a large bounding box.
A cache miss can temporarily exceed the retention limit. When a move leaves the
upstream input unchanged, the CPU restores the previous covered spans from that input
before applying the next spans. A shared output still requires a separate buffer.

The GPU packs span headers and camera pixels in one storage buffer. The shader dispatches
one workgroup per span. Stable ordering within each row lets later intersecting repairs
own the final write. Pixels outside coverage keep their device values. A changed view or edit
repacks the visible spans. Unchanged input reuses the upload, including for Exposure.
The device pass runs before ambient estimation, including on a fringe cache hit.
See [verification and open cases](../tasks/P8-93-result.md).

## AI repairs (P8-94)

`lx-app/src/ai_repair.rs` ports the window, middle-grey gain, seed, level matching and grain of `greycard-engine/src/ai/fill.rs`, with its
picture noise in `ai_repair/noise.rs`. The networks are in `lx-ai`. Differences from GreyCard:

- Two buttons choose the network: AI Heal is LaMa, AI Remove is RORem with 25 steps. Where RORem cannot run, AI Heal is used and the panel says so.
- The network sees camera colours at As Shot, converted to sRGB. The answer is kept as a difference in camera colours, so white balance, exposure
  and every later edit apply without running it again.
- A crop does not change the repair. GreyCard hides cropped pixels from the network.
- Models stay on the card for 45 seconds after a repair when memory allows.
