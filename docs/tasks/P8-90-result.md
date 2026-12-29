# P8-90: tone mapper controls, Defringe, Hot pixels, Fujifilm dynamic range

**Complete.** All new controls start neutral. An unedited photo is unchanged, except the Fujifilm files below.

## What was built

- **Rendering panel.** The controls of the active tone mapper in two folds: Basic (AgX 6, Filmic 6, Sigmoid 4, Base curve all 4) and Advanced,
  with headings. Each tone mapper keeps its own values. A control that does nothing with the present settings is hidden, as in darktable. One
  command resets the tone mapper. A camera profile's own contrast curve replaces both folds.
- **Defringe.** A switch, Radius (0.5 to 5) and Threshold (0 to 100). Switching on with both amounts at 0 sets both to 100. The hue ranges are
  under More. Defringe in masks is unchanged.
- **Hot pixels.** Off, Normal (darktable's defaults: threshold 0.05, four neighbours) and Aggressive (0.02, three neighbours), on Bayer and
  X-Trans, after highlight recovery and chromatic aberration and before demosaic. Port in `ports/lx-op-hotpixels`, GPU twin in
  `gpu/hotpixels.wgsl`. Aggressive uses 0.02 because it is the highest threshold that still repaired pairs placed in real photos. See
  [hotpixels.md](../ports/hotpixels.md).
- **Fujifilm.** The automatic dynamic range tag (0x140b) is read when the manual one (0x1403) is absent. 2 of 19 RAF test files change, both by
  +1 EV, as in darktable: one X100T and one X-T30 III.

## Found and fixed on the way

All four were already in the previous build.

1. The GPU fitted an upright photo to the window before turning it. It rendered up to 2.25 times the pixels shown.
2. "Remove chromatic aberration" copied to a RAW without a sensor mosaic (Canon sRAW and mRAW, one reduced Nikon file) made the CPU render fail.
3. At some window sizes a turned photo was shifted by one pixel on the GPU.
4. With Defringe on, the GPU preview added film grain twice. Exports were right.

## Checks

- Hot pixels against darktable's library: no differing value in 20 comparisons at 1 and 8 workers. GPU = CPU bit for bit.
- `additions_camera_routes` on Leica M10, D850 and X100T with each tone mapper, Filmic reconstruction, Defringe and both Hot pixels modes: Fit at
  two sizes, 100 % at two places, Loupe, whole and resized exports, each view twice, alone and with crop, turn, straighten, perspective, mask,
  Clarity, Dehaze, Texture, Mixer, Noise, Effects and all at once. Colour difference below 0.5.
- Exceptions: Defringe together with Clarity, Texture or Dehaze (up to 225 of 46 million pixels) and Filmic reconstruction (5 of 24 million). They
  compare each pixel with a threshold. `additions_conditioning` moves the CPU's input by one rounding step: the CPU then jumps by the same amounts
  (28 to 58 pixels, up to 6.6). The test allows 1 pixel in 100,000 plus 2 for these two stages only.
- **One case fails that limit:** Defringe with Dehaze on the D850 at 1201×800, 12 pixels where 11 are allowed. Feeding Defringe from the CPU picture
  there removes the difference, but takes 167 to 248 ms per step instead of 103 to 125, so it was not kept. Left open for P8-92.
- `turned_fit_in_every_orientation`: eight orientations, four sizes, three cameras.
- `sensor_corrections_on_every_kind_of_file`: 41 camera files and a JPEG.
- Panels with pointer input, saved edits, undo, copy; screenshots at 100 and 150 %.
- Suites: pipe 234, smaller crates 195, app 286 (plus the deliberate crash test), timing gates 2, port at 1 and 8 workers. 24 unedited exports
  identical, unedited drags level with the build before.

## Speed

D850 45 MP, 2880×1620, RTX 4090, 32 threads, median ms of 100 steps. Exposure under Sigmoid is the reference.

| Slider | GPU Fit | GPU 100 % | CPU Fit | CPU 100 % |
| --- | ---: | ---: | ---: | ---: |
| Exposure (Sigmoid) | 3.7 | 8.5 | 36 | 56 |
| Sigmoid | 2.9 | 6.4 | 39 | 55 |
| AgX | 3.6 | 289 | 72 | 688 |
| Exposure (AgX) | 3.7 | 352 | 88 | 866 |
| Filmic | 220 | 498 | 74 | 714 |
| Exposure (Filmic) | 293 | 573 | 87 | 873 |
| Base curve with fusion | 6.1 | 307 | 449 | 4,992 |
| Defringe, three sliders | 198 to 204 | 1,486 to 1,508 | 66 to 68 | 602 to 648 |
| Hot pixels, change of mode | 21 | 12 | 219 | 120 |

The first Off to Normal takes 250 ms on the CPU. Peak graphics memory pool: 2.0 GB with Hot pixels, 7.0 GB where 100 % renders the whole photo.

## Performance guide, section 9

- [x] Same picture before and after, at 1 and 8 workers.
- [x] No closure calls in AVX2 code (the hot pixel kernel is scalar).
- [x] Buffers come from the pool. Off costs nothing.
- [x] Windows, crops, turns and exports compared with the whole picture on noisy camera files.
- [x] GPU twin for Hot pixels.
- [ ] **Not** at speed: AgX, Filmic and Base curve at 100 %, Filmic at Fit and Defringe on the GPU. They rendered this way before they had sliders.
- [ ] Smaller cards and Metal.

## Open

- Defringe with Dehaze on the D850, see Checks.
- P8-92, before the next module: the slow rows above, and portrait or cropped photos at 100 %, which render whole.
- AI denoise together with Hot pixels, a real star photo and Metal are untested.
- Test repair: `effects_output_grid` compared the creation time inside two colour profiles and failed when a second passed between them. It now
  leaves out that date field only.
- FinePix S5000 (diagonal sensor) differs between CPU and GPU at Fit by up to 0.027 without any edit.
