# P8-102 · Defringe at 100 % while a slider moves

On the GPU a step now corrects only the visible part: 63 ms instead of 657 on a D850 photo, 60 instead of 1,334 with Dehaze. The picture after the slider is released is unchanged. Without a graphics card the frame stays exact and is 16 to 21 % faster, far from the 120 and 140 ms targets.

## Method

Defringe needs one number from the whole photo: the mean squared Oklab chroma deviation M. It sets the threshold and every neighbour weight. Everything else is local.

- **GPU, while a slider moves.** The device renders the whole photo in its normal graph. A new compute stage (`chroma_mean.wgsl`) measures M in small tiles and only the sums are read back. The visible part and the reach of the correction are read back too, and the CPU corrects that part with the measured M. The frame is marked as estimated.
- **After release.** The route from before, unchanged. Nothing estimated is kept.
- **CPU.** The whole picture is still rendered. M is computed in one pass without picture-sized scratch planes, with AVX2 rows and the same bits as before. Detection runs only around the view. With Dehaze, Texture or Clarity the CPU also corrects only the visible part.

Why a live frame is not bit-exact: the device's picture differs from the CPU picture by up to 1e-5. That can move single pixels across the threshold.

Sampling M from small blocks was tried first and rejected. With about 10 MP of input on the D850 the RMS error reached 0.64 % at Shadows −100 and 2.0 % at Dehaze +100, above the 0.5 % limit.

The live route is not used for photos above 50 MP, with masks, in the Loupe, with a sharpening preview, or when the card cannot hold the photo. Those keep the exact route and its old speed. Moving Defringe's own sliders without Dehaze, Texture or Clarity keeps using the stored exact picture.

## Accuracy of live frames

1920×1080 window, in the middle and in a corner, against the whole photo from a freshly opened CPU document. Unrounded ΔE2000. 25 settings per full row: Exposure ±0.5 to ±3 EV and both ends of Highlights, Shadows, Contrast, Saturation, Vibrance, Temp, Tint (±50) and Dehaze. Short rows: Exposure within 1 EV and Shadows −100. Columns are maxima.

| Photo and edit | Frames | M error within 1 EV | M error, all | >0.5 within 1 EV | >0.5, other | >2 |
|---|---:|---:|---:|---:|---:|---:|
| Limit | | 0.1 % | 0.5 % | 200 | 1,000 | |
| D850 | 50 | 0.00001 % | 0.00004 % | 12 | 17 | 10 |
| X100T | 50 | 0.00001 % | 0.00007 % | 13 | 17 | 12 |
| Leica | 50 | 0.00001 % | 0.00004 % | 10 | 24 | 19 |
| OnePlus One | 50 | 0.00001 % | 0.00005 % | 16 | 16 | 13 |
| D850 crop + Dehaze | 50 | 0.00001 % | 0.00011 % | 14 | 12 | 8 |
| D850 turned, short | 12 | 0.00001 % | 0.00002 % | 9 | 5 | 5 |
| D850 straightened, short | 12 | 0.00002 % | 0.00002 % | 10 | 1 | 6 |
| D850 Noise, short | 12 | 0.00001 % | 0.00001 % | 12 | 5 | 5 |
| D850 Texture, short | 12 | 0.00002 % | 0.00002 % | 12 | 9 | 7 |
| D850 Mixer, short | 12 | 0.00002 % | 0.00002 % | 20 | 7 | 3 |
| D850 Clarity, short | 12 | 0.00010 % | <0.00001 % | 7 | 3 | 5 |
| D850 Effects, short | 12 | 0.00001 % | 0.00002 % | 14 | 4 | 4 |
| D850 crop + Effects + Dehaze, short | 12 | 0.00001 % | 0.00003 % | 15 | 6 | 3 |
| D850 crop + Noise + Clarity, short | 12 | 0.00005 % | 0.00001 % | 9 | 8 | 5 |

Every frame was estimated. **One exception to the M limit:** at Saturation −100 the picture is grey, M is rounding noise (4.5e-15 on the D850) and its relative error is 36 to 44 %. No pixel changes by 0.5. The test therefore checks M only above 1e-9, and the pixel limit always. The M column leaves this setting out.

Changed views on an open photo (`defringe_drags_follow_changed_views`): Exposure, crop, turn, radius, threshold, Dehaze, Noise, lens, straightening, Mixer, repair, moved repair, lens profile and camera profile, each before and after a release, then a second photo (X100T) on the same device. At most 64 pixels above 0.5, in a repair, and 4 above 2. It also passes with every reused GPU buffer filled with NaN.

Release: the same bits as a freshly opened photo in every drag row. `zoomed_defringe_drag_ends_on_the_exact_picture` checks the same through the controller, alone and with Dehaze, on D850 and X100T.

## Speed

Median ms per Exposure step, 1920×1080, RTX 4090, 32 threads, main and branch in turn, the slower of two runs. GPU 31 steps, CPU 11.

| D850 edit | GPU 100 % before | after | target | CPU 100 % before | after | target |
|---|---:|---:|---:|---:|---:|---:|
| Defringe | 658.9 | **63.6** | 60 | 651.3 | 545.4 | 120 |
| Defringe + Dehaze | 1334.2 | **60.3** | 70 | 2078.1 | 1651.7 | 140 |
| Crop + Defringe + Dehaze | 1323.7 | **46.8** | 70 | 1592.6 | 1306.7 | 140 |

| Other rows, GPU | before | after |
|---|---:|---:|
| X100T Defringe | 323.6 | 38.5 |
| X100T Defringe + Dehaze | 503.2 | 38.0 |
| Leica Defringe + Dehaze | 717.9 | 40.8 |
| D850 Defringe, Dehaze slider | 1441.1 | 238.2 |
| D850 Defringe, Fit | 34.8 | 33.6 |
| D850 Defringe, 2× Fit | 120.1 | 121.1 |
| D850 Clarity / Mixer / plain, no Defringe | 44.4 / 36.0 / 7.3 | 44.7 / 35.5 / 7.6 |

Dehaze, Noise and straightening without Defringe stay at 5 to 7 ms.

What limits the GPU: about 35 ms for rendering and measuring all 46 MP, 5 to 7 ms for the readback, 8 to 11 ms for the correction on the CPU. Moving the Dehaze slider itself also repeats the whole-photo Dehaze.

What limits the CPU: the whole picture with sharpening alone takes 222 to 229 ms, and no sampling that avoids it was accurate enough.

Memory on the D850 with Defringe + Dehaze: GPU pool peak 4.86 GB (4.70 before), allocator 5.80 GB (5.19 before), because the finished picture stays on the device. Constant from the third step, and steps 4 to 31 create no GPU buffer. The 732 MB host picture per step is gone during the drag.

## Tests

| Suite | Passed | Failed |
|---|---:|---:|
| lx-app | 302 | 0 |
| lx-pipe | 243 | 0 |
| lx-library, lx-semantic, lx-chroma, lx-vibrance, lx-history, lx-profiles | 196 | 0 |
| lx-gc-defringe at 1, 8 and 32 threads | 22 each | 0 |

- `crop_moves_under_every_edit` unchanged with `defringe changes` passes on D850, X100T and OnePlus One (96 comparisons each), on the D850 also with NaN in reused buffers. `repair_moves_under_every_edit` with `defringe` passes on D850 and OnePlus One.
- `additions_camera_routes` with Defringe passes on D850, X100T, Leica and OnePlus One, and on the D850 with a lens profile and Dehaze.
- `superseded_renders_return_every_plane` now also covers the new step: M against the CPU for five radii, and a cancellation at each of its 7 checks returns every buffer.
- 30 exports (D750, D850, X-T5, full and half size; Texture, Clarity, Dehaze, local, Defringe) have the same decoded pixels as main. File bytes were not compared.
- SHA-256 of the four camera files is the same before and after.

Failing, and failing the same way on main:

- `crop_moves_under_every_edit`, not live, at its first crop. These combinations were not in the matrix before. On main and on the branch the differences are the same to the last digit:

| Photo and case | View | Pixels above 0.5 / 1 / 2 | Peak ΔE2000 |
|---|---|---:|---:|
| D850 `defringe dehaze changes` | 100 % | 219 / 29 / 4 | 3.06 |
| D850 `defringe dehaze` | 100 % | 87 / 71 / 30 | 4.83 |
| D850 `defringe clarity texture` | Fit | 2 / 1 / 0 | 1.74 |
| X100T `defringe dehaze` | 100 % | 47 / 44 / 29 | 11.65 |
| Leica `defringe dehaze` | 100 % | 35 / 29 / 24 | 5.48 |
| OnePlus One `defringe texture dehaze` | 100 % | 32 / 32 / 29 | 7.51 |

  So the exact GPU picture with Defringe and Dehaze already differs from the CPU picture in some pixels. Probably the same threshold effect as above. It deserves its own task.
- `repair_moves_under_every_edit` with `defringe dehaze` on the D850 stops at its route assertion on both.
- `zoomed_mixer_drag_ends_on_the_exact_picture` on the D850: 3 of 3 failures on main and on the branch in the same session, at the first read of the zoomed frame. It passed earlier the same day. Probably a race in the test. Not changed.

## Open and untested

- Defringe alone on the GPU misses its target by 3 ms. The CPU targets are missed by a wide margin.
- Masks with Defringe and photos above 50 MP keep the old speed.
- Only an RTX 4090 was measured. Cards without 28.5 KB of workgroup storage, or with too little memory, use the exact route. That path was not run on such a card.
- No comparison with darktable: its Defringe is a different algorithm.

## Checklist (PERFORMANCE.md section 9)

- [x] Parity suite green with the same tolerances, 1, 8 and 32 workers. The suite was not repeated on main first.
- [x] CPU kernels on `lx-vmath` lanes, compared with the plain loops bit by bit.
- [x] Assembly: 0 calls to `__mm256_`.
- [ ] No large allocation per frame: yes on the GPU route. The CPU route still allocates the whole picture per step.
- [ ] No serial part over the whole picture: none added. Frame times at 1 thread were not measured.
- [x] Neutral settings skip the module.
- [x] Neighbourhood operation: halo computed from the radius, window against whole tested at edges.
- [x] Changed parameters, crop, lens, profiles and repairs show in the next frame.
- [x] Fit, 100 %, export, resized export, crop and turn on Bayer and X-Trans. Loupe keeps the exact route.
- [ ] GPU twin: M is measured on the device, f32, pooled buffers, prewarmed. The correction stays on the CPU, so the visible part is read back.
- [ ] darktable comparison: not applicable, see above.

## Integration checks

Repeated independently, old and new version in turn, fresh process per edit. The figures in STATUS are from these runs.

- Other edits are level with the version before (Clarity, Mixer, both, Dehaze, Noise, straightening, radial mask, plain Exposure), and so are Fit, 1.2x and 2x Fit with Defringe.
- `defringe_drags`: 16 runs, 382 frames, all estimated, all within the limits. New against the table above: Structure, Blacks and Whites, Remaining fringes, AgX, all edits together on a straightened photo, a Samsung phone, and lens profiles on the D850 and a Canon R5. Worst: 44 pixels above 0.5 and 16 above 2 (Canon R5 with lens profile and Dehaze).
- `defringe_drags_follow_changed_views` passes on D850 then X100T with a lens profile, and on Leica then D850 with NaN in reused buffers.
- `crop_moves_under_every_edit`: 10 runs of 96 comparisons, `repair_moves_under_every_edit`: 3 runs of 52. All pass.
- `zoomed_defringe_drag_ends_on_the_exact_picture` passes on D850 and X100T with `LX_TEST_RENDER_ENGINE=native-vulkan`. On the CPU engine no frame is estimated, so it now asks for that setting.
- `zoomed_mixer_drag_ends_on_the_exact_picture` fails because a whole photo prepared in advance is shown first, and the test expects a part. That picture is exact.
- Suites: lx-pipe 242, lx-app 301 and the one deliberate failure, smaller parts 196, lx-gc-defringe 22 at 1, 8 and 32 threads, both gates. 24 of 24 exports identical to the version before.
