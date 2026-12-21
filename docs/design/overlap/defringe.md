# Defringe: darktable and GreyCard

## Source and algorithm

darktable's `defringe.c` is the deprecated legacy fringe module; its own feature inventory says it is superseded by chromatic aberration correction. It works in Lab, attenuating edge chroma where a threshold test identifies fringe. Its three operation modes are global-average (fast), local-average (slow), and static-threshold (fast); controls are radius (0.5–20, default 4), threshold (0.5–128, default 20), and mode. It does not expose GreyCard-style hue-window controls. `process` and `gui_init` are the relevant entry points. It is global as an operator but supports blending. See `spikes/s4_dt_build/src/src/iop/defringe.c` and deprecation note in `DARKTABLE-FEATURES.md`.

GreyCard's `greycard-core/src/develop/defringe.rs` is explicitly based on RawTherapee `PF_correct_RT`. `defringe` converts to OKLab, computes per-pixel squared chroma deviation from locally Gaussian-blurred chroma, calculates a frame-wide mean deviation, then `threshold_for` forms the threshold. Pixels whose deviation hue passes `HueWindow::weight` in the purple or green windows have a/b chroma replaced by a radius-based weighted local average. `greycard-gpu/src/defringe.rs` mirrors this with a GPU deviation/sum pass, CPU double-precision frame mean, then banded WGSL apply. Threshold and hue-window decisions are discontinuous, so near-threshold or hue-boundary pixels can diverge by a whole decision even where numeric residuals are small.

## Controls and UX

darktable exposes radius, threshold and the three threshold modes, plus blend/mask controls. GreyCard exposes purple and green hue windows (each center, width and amount), radius, threshold and edit opacity; the hue windows can be set with a dropper. For local use, darktable uses a module mask. GreyCard's defringe operator is a full-frame pass; local use requires applying it through the layer/mask host rather than an intrinsic brush scope. Keep sampled hue and local mask scope separate from automatic lens CA correction.

## Quality strengths and weaknesses

GreyCard's explicit purple/green windows and global mean-relative deviation can catch broad colored halos while avoiding some neutral edges; its source and feature survey report a stronger result, but that claim has not been independently verified on matched RAW renders here. A failure case is a real purple/green object edge that falls inside the hue window: the algorithm may neutralize it. A low-contrast fringe can sit below the frame-relative threshold, while a noisy high-ISO frame can raise the mean and make threshold behavior scene-dependent. A very wide radius may pull color across a nearby edge.

darktable's local vs static threshold modes offer a useful speed/sensitivity choice and the mask can isolate an edge. Its legacy status makes it a weaker base for new work; it may leave broad fringing or damage real saturated edges when threshold/radius are too aggressive. Neither algorithm is a substitute for geometrical lateral CA correction, which realigns channels rather than replacing chroma.

The available 100% crop is not a representative fringe target; edge damage and false positives remain to be judged on purple stage lighting, green foliage against sky, and fine red/blue lettering.

## Headless render evidence (P5-28 continuation)

On 2026-12-21, the CC0 Nikon D750 corpus fixture `bench/work/corpus/d750.nef` was rendered with darktable 5.6.2 and GreyCard. SHA-256 before and after all renders: `f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665` (unchanged). A stock darktable export was inspected; its embedded XMP held camera metadata but no darktable history. The XMP in `bench/work/overlap/xmp/d750-defringe.xmp` uses the schema from an existing darktable sidecar fixture and contains one enabled `defringe` history record (radius 4, threshold 20, global-average mode). GreyCard used `develop --preview --defringe --defringe-radius 2 --defringe-threshold 13`. darktable used `--core --configdir ... --disable-opencl`; GreyCard used its headless CLI preview path.

| Render | Elapsed wall time | Output dimensions |
|---|---:|---:|
| darktable CPU (`dt-defringe-valid.tif`) | 3.905 s | 6032×4032 |
| GreyCard preview (`gc-defringe.png`) | 3.194 s | 6016×4016 |

Side-by-side: [defringe full-frame comparison](../../../bench/work/overlap/defringe-side-by-side.jpg); [defringe 100% center crops](../../../bench/work/overlap/defringe-100pct-crops.jpg). The fixture depicts small metallic components, not a high-contrast purple/green fringe case, so the crop does not test the feature's defining failure modes. The controls and pipelines are not equivalent; timing is a single CLI wall-time sample, not a parity or throughput gate. Confidence remains **medium-low**.

## Speed and GPU-friendliness

darktable has CPU and OpenCL paths, but its module is deprecated and the source contains a comparatively direct neighborhood operation. GreyCard is a two-pass compute pipeline with a frame reduction/readback and banded apply; the documentation in its GPU source notes 12 bytes/pixel input residency plus scratch planes and readback, with duplicated deviation computation to constrain memory. It is parallel and GPU-friendly for high-resolution images, but synchronization and memory pressure are meaningful. No head-to-head timings are available.

## Port effort and LUMINEXIS fit

Exact darktable port effort is medium: preserve both threshold modes, channel space, hue boundaries, radius sampling, OpenCL/CPU parity and legacy parameter migration. A faithful GreyCard port is medium/high: its Rust core can be translated and its WGSL twin copied conceptually, but its global-mean reduction, threshold decisions, band boundaries and Oklab transforms need exact numerical gates. In LUMINEXIS, render it as a global Detail/Optics correction that can be scoped by editable local layers; expose sampled hue, intensity and radius as photographer controls. Avoid bridging darktable at runtime.

## Recommendation for the owner

**Recommend GreyCard's defringe for a distinct sampled-fringe feature**, with darktable's implementation retained only for imported-history compatibility if needed. The current darktable source is deprecated and GreyCard offers explicit hue-window and sampling concepts. Keep it separate from the already scoped CA port. Alternative: port darktable exactly first and defer GreyCard until matched comparisons show a quality gain; this is the lower-risk route for edits requiring darktable parity.

**Confidence: medium-low** (implementation distinctions are clear; quality superiority is reported in inventory but not tested in this worktree).
