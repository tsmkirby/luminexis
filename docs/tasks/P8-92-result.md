# P8-92: speed of the tone mappers, Defringe, and portrait or cropped photos at 100 %

**Complete, with three gaps listed below.** No picture was meant to change, and unedited exports are identical.

## Speed

D850 45 MP, 2880×1620, RTX 4090, 32 threads, median ms of 100 steps, before → after. "–" was not measured before.

| Slider | GPU Fit | GPU 100 % | CPU 100 % |
| --- | ---: | ---: | ---: |
| AgX | 3.6 → 3.7 | 289 → 7.2 | 688 → 87 |
| Exposure under AgX | 3.7 → 3.8 | 352 → 8.6 | 866 → 106 |
| Filmic | 220 → 8.7 | 498 → 6.8 | 714 → 87 |
| Exposure under Filmic | 293 → 4.7 | 573 → 9.4 | 873 → 106 |
| Filmic, highlight reconstruction | – → 3.3 | – → 282 | – → 740 |
| Exposure under it | – → 19 | – → 549 | – |
| Base curve | – → 3.3 | – → 6.7 | – → 39 |
| Base curve, fusion | 6.1 → 6.2 | 307 → 23 | 4,992 → 1,639 |
| Exposure under it | 6.7 → 6.7 | 379 → 28 | 5,153 → – |
| Defringe Amount | 198 → 30 | 1,503 → 33 | 627 → 33 |
| Defringe Radius | 204 → 44 | 1,508 → 94 | 648 → 94 |
| Defringe Threshold | 201 → 30 | 1,486 → 27 | 602 → 28 |
| Portrait photo, Exposure | – | – → 7.2 | – → 58 |

Defringe on, Fit on the GPU: dragging Dehaze 123 to 132 → 129, Exposure with Dehaze on 124 → 69, Clarity 94 → 99 to 138. CPU figures are from one run each.

## Causes and changes

- **Filmic at Fit** rebuilt a lookup table of 46 million values on the CPU for each step (156 ms). The table is now kept while its range fits.
- **Tone mappers at 100 %** were missing from the list of stages that a window accepts. AgX, plain Filmic and plain Base curve work pixel by pixel.
  Fusion gets a window with 512 pixels more on each side, aligned to its pyramid.
- **Defringe** measured the whole photo for every step. Its input, blurs and average are now kept, one set for Fit and one for 100 %. The
  correction runs on the CPU on the visible part only.
- **Portrait and cropped photos** now have the window too, in all eight orientations, on both devices.
- **Highlight reconstruction** keeps its result while only later settings change.

## Checks

- `additions_camera_routes` on Leica M10, D850 and X100T, and on two photos taken upright (OnePlus One, Samsung SM-G950U): each tone mapper, fusion,
  reconstruction, Defringe and Hot pixels, alone and with every other edit. GPU, CPU, window and whole picture agree within the limits of P8-90.
- **The case left open by P8-90 passes** with its limit unchanged: Defringe with Dehaze alone is fed from the CPU picture at Fit.
- `turned_detail_in_every_orientation`: eight orientations with a crop, grain and vignette, three cameras.
- `fringe_input_dependencies`: the kept input is renewed when the tone mapper, a slider or the camera profile changes, and used again by Defringe's
  own sliders.
- Suites: pipe 235, smaller crates 195, app 286 (plus the deliberate crash test), timing gates 2, Defringe port at 1 and 8 workers. 24 unedited
  exports identical, unedited drags level with the build before.

- **Crops at every position** (centre, near the edge, two corners, Loupe) on Leica M10, D850, X100T and the two phones, and with a lens profile on
  D850 and R5: Hot pixels, AgX, Filmic, fusion and chromatic aberration, GPU and CPU against the whole picture.

## Found by the full check and fixed

- A cropped photo is demosaiced from its own sensor rectangle, but its 100 % window put the tiles on the grid of the whole sensor when Hot pixels, raw
  chromatic aberration or a look was on (GPU: chromatic aberration only). Wrong detail in up to 40 % of the view.
- A cropped window could reuse the sensor picture kept by the uncropped Fit view.
- The padding of the fringe correction read past the crop's border.

CPU and GPU now take the rectangle from one function, `cropped_mosaic`. None of this was on `main`, where cropped photos rendered whole.

## Differences that were there before

Both give the same numbers on `main` (`ae80cb4`). Their limits were not changed.

- X100T, Base curve fusion with Dehaze: 2 of 16 million pixels of the full-size export differ by up to 0.84 between GPU and CPU (limit 0.5).
- Samsung SM-G950U, Defringe with Texture at Fit: 6 of 360,000 pixels over 0.5, where the test allows 5.

## Memory

| Kept picture | Fit | 24 MP | 45 MP |
| --- | ---: | ---: | ---: |
| Filmic table (graphics) | 188 MB | 188 MB | 188 MB |
| Reconstruction (graphics) | 63 MB | 384 MB | 732 MB |
| Defringe input and planes (main memory) | 142 MB | 864 MB | 1,647 MB |

They are released when the app is idle or graphics memory runs short. The peak of the graphics memory pool at 100 % fell from 7.0 to 1.7 GB for AgX and Filmic.

## Performance guide, section 9

- [x] Same picture before and after; Defringe port at 1 and 8 workers.
- [x] No closure calls in the changed Defringe kernel (0 found in the assembly).
- [x] Unused stages keep nothing.
- [x] Windows, crops, turns and exports compared with the whole picture on noisy camera files.
- [ ] The Defringe correction has no resident GPU route: it reaches the display through the CPU.
- [ ] Smaller cards and Metal.

## Open

- Filmic highlight reconstruction at 100 % renders the whole photo: 282 ms on the GPU, 740 on the CPU.
- Base curve fusion on the CPU at 100 %: 1.6 s. On portrait and cropped photos it renders whole, 306 ms on the GPU.
- Targets missed by a little: Exposure under AgX and Filmic on the CPU (106 ms, target 90), Defringe at Fit (30 to 44, target 16), Defringe Radius on the
  GPU at 100 % (94, target 40), fusion on the GPU (23, target 16).
- AgX: single steps of 70 to 150 ms when its table is made again.
- Portrait and cropped photos with a mask, Clarity, Texture, Dehaze or Noise, and Defringe with any of these, still render whole at 100 %.
- Photos above 50 MP render whole with Defringe.
- With the graphics card overloaded by a second program, a wait of more than 5 s ended one test run with a wgpu error instead of a clean retry.
