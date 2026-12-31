# P8-91: Structure and larger grading wheels

**Complete, with the gaps listed below.** Unedited exports are identical and unedited drags are level with the build before.
The algorithm, its order and its guide are described in [Structure](../ports/structure.md).

## Structure

- Light → Presence: Texture, Clarity, Structure, Dehaze. −100 to 100, default 0, double-click resets. Copy and Sync have their own entry.
- GreyCard's method, 12 of 12 pictures identical to it bit for bit at 1 and 8 workers. It has no darktable counterpart.
- It works on the whole photo only. A mask has no Structure slider: that needs a new route for local adjustments.

## Grading wheels

- A click on an empty part of a wheel enlarges it, up to 464 pixels. Another click, a click outside or Esc closes it. Masks use the same wheel.
- Shift changes only the strength, Ctrl only the hue. Changing keys during a drag does not make the handle jump.

## Speed

D850 45 MP, 2880×1620, RTX 4090, 32 threads, median ms of 100 steps.

| Slider | GPU Fit | GPU 100 % | CPU Fit | CPU 100 % |
| --- | ---: | ---: | ---: | ---: |
| Structure | 4 | 9 | 56 | 91 |
| Exposure with Structure | 4 | 9 | 55 | 91 |
| Exposure alone | 4 | 9 | 37 | 57 |
| Clarity with Structure | 4 | 47 | 89 | 524 |
| Clarity alone | 6 | 55 | 70 | 284 |
| Dehaze with Structure | 23 | 425 | – | – |

Switching Structure on at 100 % takes 0.35 s on the GPU and 0.72 s on the CPU, because the guide needs the whole photo once.

## Checks

- `additions_camera_routes` with `LX_ADDITION=structure` on OnePlus One, Samsung SM-G950U, X100T, Leica M10 and D850: Fit, 100 %, Loupe and exports on the
  GPU and the CPU, six settings for each of the edits crop, turn, straighten, perspective, mask, Clarity, Dehaze, Texture, Mixer, Noise, Effects, Blacks and
  Whites, and all together. With a lens profile on the D850. Colour difference below 0.5 in every comparison, limits unchanged.
- `structure_starts_from_zero`: Structure 0.01 against 0 with Exposure, Blacks, Whites and a mask with Blacks, on three cameras.
- Suites: pipe 235, smaller crates 195, app 289 (plus the deliberate crash test), timing gates 2, panel tests 6. 24 unedited exports identical.

## Found by the checks and fixed

- **Exposure jumped when Structure left zero** with Blacks or Whites set, also in a mask.
- **Fit and 100 % threw out each other's guide** on the graphics card.
- **The enlarged wheel** was blocky and a little off centre.
- **Dehaze with Structure at 100 %** used the guide from the wrong place of the photo on the GPU.
- **Dehaze with Vignette or Glow at 100 %** put the effect in the wrong place, on the GPU and the CPU, with Structure off as well. This was there before this
  task. The case is now part of the test.

## Performance guide, section 9

- [x] Port identical at 1 and 8 workers; app routes at 32.
- [x] `each3!` lanes; no closure calls in the kernel's assembly.
- [x] Off costs nothing: no buffers, no passes.
- [x] Windows, crops, turns and exports compared with the whole picture on noisy camera files.
- [x] GPU twin in the app, no readback.
- [ ] The CPU version allocates its planes for every step.
- [ ] Exports in bands. Smaller cards and Metal.

## Open

- CPU Exposure with Structure on: 17 ms more in Fit, 34 at 100 % (allowed 15).
- CPU Clarity with Structure on: 20 ms more in Fit, 240 at 100 %.
- Dehaze with Structure on, GPU at 100 %: 425 ms, because Dehaze changes the guide and the whole photo is filtered for each step.
- Exposure with Structure and Blacks or Whites builds the guide again at each step. Not timed.
- Exports with Structure render the whole photo at once, which takes more memory. Photos above 134 MP are not tested.
- No Structure in masks.
