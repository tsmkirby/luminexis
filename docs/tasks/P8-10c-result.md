# P8-10c Camera profile contrast

Choosing a different camera profile enables its curve. Clearing the selection or
resetting removes it. A saved false survives reopen, undo, redo and camera-profile
Sync, including a Sync that changes only the checkbox. Older saved selections
without the field default to on. Missing or incompatible profiles leave the
normal renderer active. No UI change.

The native render view of history uses the Sigmoid slot for this operation and
disables Sigmoid processing, Filmic, AgX and Base Curve while it runs. The editor
retains the original rows, parameters and enabled flags. Basic controls, camera
colour, masks and grading keep their existing positions. Native Mixer Auto uses
the same GPU table for its candidate previews. The bench accepts
`LX_BENCH_EXPORT_EDIT=profile-curve=<path>`. The earlier `profile=<path>`
continues to measure camera colour alone.

## Curve and brightness

The reference is [DNG 1.7.1, page 51, tag 50940](https://helpx.adobe.com/content/dam/help/en/camera-raw/digital-negative/jcr_content/root/content/flex/items/position/position-par/download_section_733958301/download-1/DNG_Spec_1_7_1_0.pdf)
and GreyCard's `greycard-core/src/tone_curve.rs`, lines 99–112 and 194–260.
The approved six points are the only bundled default. Credits are in
`raw_prefix/camera_look/tone.rs` and `docs/THIRD_PARTY.md`. An absent tag
selects that default. An empty tag or a single zero pair represents explicit
none here, using a straight line. A supplied straight line stays linear up to
the highlight shoulder. This implements the linear SDR profile path.

The natural cubic is solved in f64, clamped and sampled at 4,097 points.
One cached table per most recent profile hash feeds both implementations.
The working linear Rec.2020 image passes through a white-normalized transform
to linear ProPhoto and its inverse. Map the two channel extrema, then interpolate
the middle channel in the same proportion. Alpha passes through.

The knee is the last rising table chord ending at or below 90% input and
95% output. For the default and the line it is 3686/4096 = 0.89990234375.
The shoulder changes **zero** samples or interpolations below the knee.
With room r = 1 − y at the knee and incoming table slope m, the continuation
at distance d is `1 - r / (1 + m*d/r)`. Its initial value is y and its
derivative is m. It approaches white from below. No extra exposure gain,
baseline offset or negative-exposure ramp is applied here.

| Neutral input | After normal +0.7 EV, black −1/4096 | Default curve |
| ---: | ---: | ---: |
| 0.18 | 0.2926914 | 0.3470238 |
| 1.00 | 1.6242572 | 0.99234027 |

These use zero camera bias, zero profile offset and no highlight compensation.
The synthetic history test checks the committed exposure and resulting RGB.

## Verification

74 distinct focused tests passed. Commands ran in `luminexis` with
`cargo test --offline`, synthetic inputs only, no source photos or corpus reads.

| Arguments | Passed |
| --- | ---: |
| `-p lx-semantic --lib -p lx-history --test model` | 42 + 8 |
| `-p lx-profiles --lib --test discover` | 5 + 8 |
| `-p lx-app --lib -- camera_profile mixer_release_uses_the_native_graph` | 3 |
| `-p lx-pipe --lib -- profile_curve camera_look_gpu_matches_cpu lanes_and_strips --nocapture` | 8 at each of 1 and 8 workers |

The expanded `profile_curve_routes::profile_curve_routes` also passed at
1 and 8 workers. Full Fit CPU vs RTX 4090 Vulkan max absolute error was
1.252e-6 Bayer and 1.371e-6 X-Trans. The isolated shader max was 2.385e-7.
The independent three-knot f64 polynomial and sorted RGB reference gave
1.784e-6 over 100,001 scalar inputs and 2.146e-6 over RGB. Eight lanes vs
scalar, window vs full, CPU strips vs stages and GPU bands vs full all gave 0.
All four mapper selections produced the same picture with the curve on and
restored their own original bits with it off, on each backend.

## Speed

Release CPU kernel, 1,048,576 synthetic pixels, nine samples, preallocated
input and output. Run `cargo test --offline --release -p lx-pipe --lib
profile_curve_reference -- --nocapture` with `LX_DCP_KERNEL_MS=1` and
`LX_THREADS` as below. All three output hashes were
`df70acec766720e06afb99752fbfdc9ee4ce9508ef323405b15359a423be0e9c`.

| Workers | Median ms | Range ms |
| ---: | ---: | ---: |
| 1 | 2.433 | 2.426–2.492 |
| 8 | 0.509 | 0.450–0.678 |
| 32 | 0.455 | 0.404–0.632 |

## Performance checklist

- [x] Same tolerances at 1 and 8 workers. New module, no earlier optimized baseline.
- [x] lx-vmath lanes vs individual pixels including NaN, infinity and negative zero, max 0.
- [x] Isolated `rustc -O --emit=asm` with release lx-vmath, 0 calls to `__mm256_`, four gathers.
- [x] No new frame, tile or band image allocation. One 16,472-byte GPU table including matrices and shoulder parameters.
- [x] Parallel lx-par chunks or existing strips. 1 and 32 worker timings above.
- [x] Off or unresolved skips table preparation, upload and curve processing. No extra image pass.
- [x] Point operation in export, Fit and resumed grade strips. No halo.
- [x] Hash test changes the tone key with the camera colour key unchanged. Fit/full keys and resident stage invalidate.
- [x] Synthetic Bayer and X-Trans Fit, 1:1 region, Loupe detail path, full and half exports, bands, masks, rotated crop with exposure and contrast. No desktop windows.
- [x] Resident f32 shader prewarmed, existing pooled planes and dimensions, no additional readback.
- [ ] Equal-work darktable CPU/GPU and peak memory comparison unavailable. The shipped darktable pipeline has no equivalent DCP replacement with this shoulder. GPU timing is excluded in the sandbox.

## Remaining verification

The synthetic-only constraint excludes the real-photo app timing gate and a
matched installed-profile bench run. The bench selector compiled but was not
run against an original. The route checks exercise native renderer entry points
offscreen. Metal requires a macOS host. No platform-specific dependency or
bridge code was added. No measured correction to the performance guide.
Scratch builds were cleaned. Final redirected target contains 0 bytes of files.

## Proposed STATUS row

| P8-10c | Camera profile contrast | Optional CPU and GPU curve with smooth highlights. 74 focused tests passed. Real-app timings and Metal verification pending. |

## Proposed README text

Choosing a camera profile applies its contrast curve by default. Profiles without
a curve use the default render curve. Turning profile contrast off restores the
previous tone mapper and its settings. The choice is saved and syncs with the profile.
