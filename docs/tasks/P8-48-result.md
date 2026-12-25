# P8-48: skip a Mixer blur that does nothing (CPU)

The colour equalizer blurs its brightness correction with a tenth of the main blur's width. Up to 0.05 px the blur cannot change a value
(a neighbour weighs at most 7e-14) but runs on slow subnormal numbers. `gauss::narrow_blur` now keeps only its input limit (±1e9, NaN)
there and runs the full blur above it. Owner approved the 0.05 px limit on 2026-12-25; larger effect radii keep the blur.

- Unit tests: equal results from 0.02 to 0.05 px, bit-identical above the limit, extreme values limited as before.
- darktable reference tests of the module (bit-exact, 8 tests): pass.
- Real photos, CPU export route with strong brightness edits: D750, D850, Leica M10, Canon R6 and X-T5, effect radius 1, 2, 4, 8 and 32,
  1920 px and full size: 50 of 50 pictures bit-identical to `main` (`lx-pipe` example `mixer_radius`). That route runs the Mixer at full
  size; the Fit scale is covered by the unit and reference tests.
- Speed of the Mixer step on a real photo at Fit size (Leica M10, 1536x1023, 32 threads, three runs each in turn, 40 frames per run): median
  74 -> 69 ms, about 5 ms or 7 %. The 65 -> 53 ms of the first trial was not reproduced. No measurable gain on a generated picture of strong colours.
