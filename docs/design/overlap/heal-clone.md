# Heal and clone: darktable and GreyCard

## Source and algorithm

darktable's `retouch.c` is a large mask-based retouch module. Its operation enum covers clone, heal, blur and fill, and it also supports wavelet decomposition: split into scales, edit selected scale(s), then merge. Clone copies source pixels; heal uses an iterative patch/gradient-domain repair; blur and fill have their own methods. `process` dispatches retouch operations and `process_cl` hosts GPU-compatible copy/fill/blend work; the source has multiple legacy parameter structs and migration logic. Spot geometry and source/target positions are stored as mask forms and localized processing parameters. See `spikes/s4_dt_build/src/src/iop/retouch.c` and its `retouch.cl` kernels.

GreyCard separates repair state in `greycard-edit/src/retouch.rs`: each `Patch` stores method, normalized stroke points, radius, feather, opacity, optional source offset and seed. `Method` includes Heal, Clone and Fill; Fill can combine strokes and select patch or learned removal variants. `greycard-core/src/develop/retouch.rs::apply` performs heal/clone replacement for a local region; learned/fill integration sits in the editor's Fill path. GreyCard records edits as reversible independent patches. See those two source files and notes 036, 847, 871 and 916.

## Controls and UX

darktable exposes brush/source and target handles, algorithm, opacity, feathering and scale decomposition controls. Its power is high but the operation is presented as a dense module with scale management. GreyCard emphasizes on-image brush strokes, source relocation, radius/feather/opacity, method selection and per-patch undo; it also offers content-aware removal/fill variants. For local use both are inherently local. LUMINEXIS's already-decided local-layer direction should host these repairs as independent editable layers, preserving stroke, source and blend state.

## Quality strengths and weaknesses

darktable wavelet decomposition can isolate blemishes by frequency: useful for skin texture or dust where a one-pass repair would smear detail. Its iterative heal can blend tone, but a source patch with different texture or illumination can create visible seams; overlapping patches and large masks can be difficult to reason about. Clone preserves exact source texture but repeats patterns and copies source illumination. Fill can leave a flat patch or a hard tonal boundary.

GreyCard's separate stroke patches and explicit source offset make revisions inspectable and reversible; heal's destination color/light adaptation is a strong portrait workflow. Its patch/model fill can fail on large structured removals: removing a fence across repeated lines, a person over a horizon, or a shadowed subject against texture can synthesize broken geometry or mismatched texture. Clone repeats texture; heal can blur pores/grass if the source region's structure differs. Learned remove introduces model/weight provenance and nondeterminism/quality variance, and should remain an explicit optional method.

No matched retouch renders were produced. Compare skin blemish near hair, sensor dust over sky, wire over foliage, and object crossing a straight architectural edge. Preserve equivalent source coordinates and strokes.

## Headless render status (P5-28 continuation)

No heal/clone comparison is claimed. The available D750 fixture is not a documented dust/blemish target, and GreyCard's direct `develop` CLI has no repair-stroke arguments. Its `export` path requires a prepared saved patch state; equivalent darktable source/target strokes were not available. A useful next run needs the same source/target coordinates, brush extent, feather and method in both edit states. No retouch timing is recorded.

## Speed and GPU-friendliness

darktable's clone/fill/copy/blend path has OpenCL kernels, while iterative heal and wavelet decomposition involve multi-pass work and host coordination. GreyCard's patch render is local and parallel by patch/region; learned removal may invoke a separate inference runtime and allocate large model buffers. Small repairs are likely interactive; large overlapping fills, repeated full-resolution patches and wavelet stacks can be costly. No measured per-operation speed data is present.

## Port effort and LUMINEXIS fit

An exact darktable port is high/very high: reproduce form geometry, patch ordering, wavelet decomposition, all legacy conversions, blend and tile semantics, CPU/OpenCL outcomes. A faithful GreyCard port is medium/high for Heal/Clone/Fill and high if learned remove is included. Its edit schema maps naturally to LUMINEXIS local layers. Keep Lightroom-style Heal/Clone/Remove surface simple while preserving precise source, brush size, feather and opacity; put darktable wavelet scales in an advanced/detail workflow. Bit-exact darktable parity remains a separate compatibility constraint, and the bridge stays test-only.

## Recommendation for the owner

**Recommend GreyCard's stroke/patch data model and heal/clone user workflow, with darktable wavelet decomposition as a later advanced compatibility feature.** The GreyCard model aligns with reversible local layers and direct manipulation. Keep AI remove opt-in and provenance-cleared. Alternative: exact-port darktable retouch first if edit compatibility and old darktable histories are the priority, then simplify its UI to this layer model.

**Confidence: medium** (source and UX distinctions are clear; quality and speed require equivalent repair trials).
