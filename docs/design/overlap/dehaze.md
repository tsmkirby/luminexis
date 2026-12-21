# Dehaze: darktable and GreyCard

## Source and algorithm

darktable 5.6.2 implements `hazeremoval` as a scene-linear RGB dark-channel-prior method, following He, Sun and Tang. The source identifies both the dark-channel prior and guided image filter papers. `hazeremoval.c::_dark_channel` computes a local minimum channel; `_ambient_light` estimates atmospheric light from that map; `_transition_map` estimates transmission; and `process` applies the guided-filtered transmission and haze recovery. The OpenCL path has corresponding `_box_min_cl`, `_box_max_cl`, `_transition_map_cl` and `_dehaze_cl` kernels. Parameters are `strength` (-1..1, default 0.2), `distance` (0..1, default 0.2), `compatibility_mode` (off), and `adaptive` (on). See `spikes/s4_dt_build/src/src/iop/hazeremoval.c`.

GreyCard's `greycard-core/src/develop/dehaze.rs` exposes a reduced-resolution model and full-resolution apply. `Reduced::model` fits the model and `dehaze_with_model` applies it. `greycard-gpu/src/dehaze.rs` computes ordered block sums on GPU, reads them back for that CPU reduced model (dark channel, airlight quantiles and guided-filter line), then applies the transmission per full-resolution pixel in WGSL via the `Context::dehaze` path. The implementation intentionally keeps model decisions on the CPU and offloads the dominant per-pixel work; it records mean and minimum transmission. See `spikes/s5_greycard/src/crates/greycard-gpu/src/dehaze.rs` and `dehaze.wgsl`.

## Controls and UX

darktable offers Strength and Distance, plus an adaptive/compatibility behavior in parameters. It is a global module that supports darktable blending, so local use is through a drawn parametric/shape mask and opacity rather than an on-photo haze brush. GreyCard presents a simple Dehaze edit with a GPU twin; the edit model can be stored and rendered as part of the stack. This source path does not establish a dedicated per-layer on-photo dehaze widget; local use depends on the host's mask/layer pipeline.

## Quality strengths and failure cases

Both methods infer haze from a single image, so neither can know whether a pale distant subject is atmospheric or intentionally low contrast. Dark-channel estimation is effective on landscapes with textured foreground and colored airlight, but can darken/over-saturate bright sky, white buildings or snow when the local minimum is not a haze cue; strong transmission recovery can create halos around a dark tree against bright sky. Flat fog with little local texture can be under-corrected. GreyCard shares the dark-channel/guided-filter family but deliberately differs from darktable: it estimates on a reduced copy, uses Rec.2020 luminance as guide, derives a block-local dark channel, keeps airlight near neutral, and applies a constant transmission floor. Thus GreyCard is not darktable-bit-exact even though it credits darktable's module as its algorithm source. Its GPU apply can differ by rounding/fused operations, especially near transmission clamps.

The rendered corpus fixture is not a representative haze target, so a visual quality winner remains unproven. Compare a pale sky/tree boundary, snow/building, and uniformly fogged scene at matched strength and distance.

## Headless render evidence (P5-28 continuation)

On 2026-12-21, the CC0 Nikon D750 corpus fixture `bench/work/corpus/d750.nef` was rendered with darktable 5.6.2 and GreyCard. SHA-256 before and after all renders: `f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665` (unchanged). A stock darktable export was inspected; its embedded XMP held camera metadata but no darktable history. The XMP in `bench/work/overlap/xmp/d750-dehaze.xmp` uses the schema from an existing darktable sidecar fixture with one `hazeremoval` history record (strength 0.5, distance 0.2, compatibility off, adaptive on). GreyCard used `develop --preview --dehaze 50`. darktable used `--core --configdir ... --disable-opencl`; GreyCard used its headless CLI preview path.

| Render | Elapsed wall time | Output dimensions |
|---|---:|---:|
| darktable CPU (`dt-dehaze-valid_01.tif`) | 4.092 s | 6032×4032 |
| GreyCard preview (`gc-dehaze.png`) | 2.944 s | 6016×4016 |

Side-by-side: [dehaze full-frame comparison](../../../bench/work/overlap/dehaze-side-by-side.jpg); [dehaze 100% center crops](../../../bench/work/overlap/dehaze-100pct-crops.jpg). This corpus fixture shows small metallic components, not a hazy landscape. The render confirms both headless paths produce images and that the edit records are accepted, but it does not establish a quality winner. The GreyCard amount and darktable's strength/distance are not equivalent parameters, and output dimensions/color pipelines differ slightly. Confidence remains **medium**.

## Speed and GPU

darktable has CPU and OpenCL paths. GreyCard's GPU applies to every full-size pixel, while the reduced fit stays CPU and incurs readback of reduced sums; its source notes about 18 MB readback at 24 MP and per-run scratch allocations. This hybrid should be GPU-friendly for large images, but host/device synchronization and 16-bit storage can dominate smaller previews. No timings for these exact operators are available here, so speed ranking is open.

## Port effort and LUMINEXIS fit

An exact darktable port is medium/high effort: preserve reduced ROI/scale behavior, guided-filter precision/order, adaptive and compatibility branches, parameter defaults and shipped CPU/OpenCL behavior; compare to the shipped 5.6.2 binary. A faithful GreyCard port is medium effort if ported from its Rust core, plus a WGSL twin and its per-run reduce/readback/apply plumbing. Do not introduce the darktable bridge into the app; it remains a test oracle only.

Both can live behind Lightroom-style Dehaze strength and amount controls. Keep it global by default and apply through LUMINEXIS local layers when local use is requested. GreyCard's work split fits the wgpu pipeline; exact darktable CPU parity remains the baseline requirement for darktable-compatible edits.

## Recommendation for the owner

**Recommend darktable's algorithm as the canonical operator**, with a wgpu twin informed by GreyCard's reduced-model/full-apply split. It directly serves bit-exact darktable parity and its source is the product's oracle. Keep GreyCard's implementation as a speed and UX reference, not as the selected visual algorithm absent matched output evidence. Alternative: adopt GreyCard's faithful implementation as a standalone optional mode if its renders are materially better and the owner accepts a non-parity mode.

**Confidence: medium** (algorithm/source facts high; comparative image quality and throughput unmeasured).
