# P8-80: one Auto button for Light and Color

## What it does
The Auto button in the Light header sets Exposure, Contrast, Highlights, Shadows, Whites, Blacks, Vibrance and Saturation in one undo
step. Shift + double-click on one of these sliders sets only that one, to the value the full Auto gives it. White balance never changes.

It measures a render of the cropped photo with a long edge of 320 pixels, on the CPU for both presentation paths, so the numbers do not
depend on the graphics card, the window or the zoom. The render is the photo as edited, with only the eight sliders at their neutrals:
profile, look, lens, white balance, tone mapper and masks all count. A running profile preview is ended first.

- **Exposure:** the trimmed middle (10 to 90 %, geometric mean) has a quiet band from 0.15 to 0.32 linear. Outside it, Auto goes part of
  the way back. Bright areas and night scenes limit the lift. Only a picture pressed against white comes down noticeably.
- **Whites and Blacks:** one real render each measures what the slider does; a weak response fades to zero instead of running to the limit.
- **Highlights, Shadows, Contrast, Vibrance, Saturation:** smooth functions of what is left. No steps, so similar photos get similar numbers.
- Every change is rendered. If black or white clipping grows by more than 0.1 % of the pixels it is halved, twice, then dropped.
  Colours outside the gamut are counted separately and do not steer it.

GreyCard's Light Auto (GPL-3.0-or-later) gave the idea; none of its slider numbers are used. No AI.

## Check on 36 photos
Before/after pairs were inspected by eye, all 36. Exposure -0.45 to +1.40, Highlights -39 to 0, Shadows 0 to +38, Whites -6 to +23,
Blacks -28 to +2, Vibrance 0 to +16, Saturation 0 or 1, Contrast -2 to +7. No slider at its limit. Largest clipping growth 0.011 % of pixels.
The first version pulled 20 of 24 photos to the same middle grey and put Blacks at +100 on 13; that is gone.

Not covered: a real night photo and a human portrait (the test set has none; night has a synthetic test), free-angle straightening
(does not exist yet), switching photos in the middle of a measurement, macOS.

Seen on the way: the Fujifilm S5 Pro photo shows coloured speckles in blown areas before Auto as well. Listed for the RAW work.

## Speed
Nikon D850, 45 MP, already open, from the click to the settled picture: first press 372 to 386 ms (target 300), repeated presses about 40 ms.
An earlier build took 692 ms with 8 workers and 3.3 s with one. The first press needs one demosaic at the fixed size.
The 36 results are identical at 1, 8 and 32 workers.

## Tests
`light_auto` unit tests (11) and `tests/p880_auto.rs` (7): the button by real pointer clicks with and without a shared graphics device,
pixels before, after and after undo; crop, mask, lens, look, profile curve on and off, all four tone mappers; single slider equals full;
2 % brighter picture gives nearly the same numbers. Originals hashed before and after. Review pictures only with `LX_AUTO_REVIEW`.

## Performance checklist
- [x] Tolerances unchanged. [x] No new pixel kernel, no AVX code. [x] No work until the button is used.
- [x] The answer is stored per open photo and compared with the whole edit (`same_edit`), profiles included; never with masks.
- [x] The displayed Fit cache is kept: the analysis has its own short-lived cache.
- [ ] No darktable counterpart, so no comparison. Graphics memory not measured (nothing added on the graphics card).
