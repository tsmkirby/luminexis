# P8-89: chromatic aberration

**Complete.** The Optics panel has the switch "Remove chromatic aberration" (Bayer RAW) and the slider "Remaining fringes" (every photo) with
Radius, Guide and Mode under More. Both start off. An unedited photo is unchanged.

## What was built

- `ports/lx-op-cacorrect`: darktable 5.6.2 `cacorrect` (two passes, no colour restoration) and `cacorrectrgb`.
- The Bayer correction runs on the sensor data after highlight recovery and before demosaic. Its result is kept per photo and fed to the CPU
  and the GPU. Turning the switch off goes back to the original upload.
- Remaining fringes runs after the lens correction and before Dehaze and Exposure, as darktable's order has it. CPU and GPU each keep the
  prepared planes, so a drag of the amount only runs the last step.
- `gpu/fringes.wgsl` is the GPU twin: reduction, split into two manifolds, recursive blurs, correction and artifact weights.
- 100 % views render a padded part and cut it back inside the stage. The margin is 16 plus 24 times the radius up to 5, and 16 plus 48
  times the radius up to 10. A crop keeps the averaging grid of the whole photo.
- AI denoise uses its own stored result when the switch is on.

## Checks

- Bayer kernel against darktable's library: no differing value, four sensor layouts, 947×719 and 8257×5505, 1, 8 and 32 workers.
- RGB kernel: at most 5.5e-6 over three modes and refinement. A window against the whole picture: at most 8.3e-6 at radius 10.
- `ca_fringe_gpu_routes`, `ca_bayer_gpu_routes` and `ca_camera_routes` on Leica M10, D850 and X100T (the Bayer test on the first two): Fit at two
  sizes, 100 % at two places, Loupe, whole and resized exports, with crop, turn, straighten, perspective, mask, Clarity, Dehaze, Texture,
  Mixer, Noise, Effects and all at once. A lens profile alone and with Noise on D850 and R5.
- Differences between CPU and GPU: rounding, plus single pixels at the split between the two manifolds. `ca_fringe_conditioning` shows the same
  jumps on the CPU when its input moves by one rounding step (up to 3.1e-3 on the Leica). With Dehaze one such pixel can change the light
  that Dehaze picks; the CPU jumps between the same kind of values.
- Suites: pipe 233, smaller crates 193, app 285 (plus the deliberate crash test), timing gates 2, port 7 at 1 and at 8 workers. 24 unedited
  exports identical and unedited drags level with the build before.

## Found and fixed on the way

1. The whole GPU picture of a cropped photo started its averaging grid at the crop.
2. A cache hit returned before Dehaze, so Dehaze vanished on the second view.
3. Already in the previous build: the uploaded sensor data was used on a second graphics device. An export after losing the display's device
   could come out black. `noise_export_after_views_and_device_change` covers it.

## Speed

D850 45 MP, 2880×1620, RTX 4090, 32 threads, Fit / 100 %, ms per step.

| | GPU off | GPU both on | CPU off | CPU both on |
| --- | ---: | ---: | ---: | ---: |
| Remaining fringes | - | 2 to 4 / 9 | - | 42 / 69 |
| Exposure | 3.7 / 8.9 | 3.9 / 9.0 | 36 / 57 | 38 / 57 |
| Clarity | 4 / 53 | 4 to 14 / 59 | 69 / 274 | 73 / 277 |
| Mixer | 36 / 60 | 38 / 60 | 95 / 377 | 95 / 370 |

Eight-step drags after a pause show 10 to 14 ms in Fit with the switch on. That is the clock of the graphics card rising: over 250 steps the
median is 3.8 to 3.9 ms, against 3.7 with the switch off. The Fit values for Remaining fringes and Clarity come from such short drags, so they
are given as a range.

Turning the switch on: GPU 0.30 s in Fit and 0.26 at 100 %; CPU 0.41 and 0.30. Kernels at 45 MP and 32 workers: Bayer 148 to 202 ms against
165 to 178 in darktable's library; fringes 841 against 617 at radius 5, 571 against 613 (darken, radius 3), 1440 against 1369 (brighten,
radius 1), 621 against 707 (refined). darktable has no GPU version of either module.

Graphics memory pool: 1.19 to 2.38 GB in Fit, 1.69 to 3.17 at 100 %, with Clarity 4.21 to 5.68.

## Performance guide, section 9

- [x] Same picture before and after, at 1 and 8 workers.
- [x] No closure calls in the AVX2 kernel (0 found in the assembly). The manifold and Bayer arithmetic is still scalar.
- [x] Buffers come from the pool. Off costs nothing.
- [x] Regions, bands, crops, turns and exports compared with the whole picture on noisy camera files.
- [x] GPU twin wired in for the fringes. **Not** for the Bayer step, which is uploaded once per photo.
- [x] Other sliders measured with the corrections on.
- [ ] Smaller cards and Metal.

## Open

- The switch needs 0.3 s on the GPU: a twin of the sensor statistics would remove the CPU step and the upload.
- Remaining fringes on the CPU at 100 %: 69 ms, target 60. Cold kernel at radius 5 slower than darktable's.
- Graphics memory with both on.
- Radii above 10 (only from imported data) and refined preparation render the whole photo on the CPU.
- Fujifilm's automatic dynamic range tag is not read, so an X100T file with DR200 opens one stop darker than in darktable. Unrelated to this work.
