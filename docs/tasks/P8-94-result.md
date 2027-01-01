# P8-94: AI Heal and AI Remove

Two more buttons in Heal and Clone. Painting over a flaw runs a local AI model on the area around it; the result is stored and replayed like any
other repair. Works on GPU and CPU views, exports and reopened photos.

## Checks

- Real models on D850, D750 and X100T, results viewed in Fit and at screen size 1:1. Blends without a visible edge. AI Heal becomes soft with a few
  coloured specks on a large, detailed area (X100T mountain, radius 5 % of the width); AI Remove rebuilds it convincingly.
- Reopening from disk gives identical pixels without running the AI. A damaged store file is made again. Exposure and white balance do not run the AI.
- Photo files identical before and after (hash).
- Finished repairs under other edits, compared with a freshly opened photo: 14 combinations on D850, Range on X100T and a phone, lens correction,
  crop, and all edits at once on D850, X100T and Leica M10. This matrix uses a made-up repair picture, so that it does not depend on the card.
- Panel: download question, decline, undo, Escape, missing model, and a repair that finishes with the tool closed.
- Suites: engine 238 of 238, smaller parts 196 of 196, app 298 of 298 plus the one deliberate crash test.
- 24 of 24 exports without AI repairs identical to the version before.

## Speed (RTX 4090)

| | First | Next |
| --- | ---: | ---: |
| AI Heal, small / larger | 1.6 s | 0.09 / 0.24 s |
| AI Remove, small (512) | 13.9 s | 3.1 s |
| AI Remove, larger (1024) | 16.9 to 20.5 s | 9.8 s |
| Reopened photo, all repairs from disk | | 0.04 to 0.5 s |

Highest memory in use on the whole card, other programs included: 10.5 GB.

Sliders with 20 finished AI repairs on the D850, complete window, GPU: Exposure 3.0 ms in Fit and 9.1 at 100 %, Contrast 5.8 and 13.8. With 20
ordinary repairs: 2.9 to 3.2, 9.0 to 9.1, 4.8 to 5.1 and 13.8 to 14.1. The AI did not run during these drags. Without repairs, level with the version
before, GPU and CPU.

## Checklist (PERFORMANCE.md section 9)

- Parity at 1 and 8 workers: repair engine 8 of 8 each. Networks: same code as GreyCard, no numeric comparison of a complete repair.
- SIMD: adding the stored difference is plain code, only on a cache miss. Assembly not inspected.
- Memory: finished areas kept per scale, as in P8-93.
- Serial work: none over the whole picture.
- Neutral: no repairs, no work.
- Keys: the store key covers the pixels, mask, model, seed and colour matrices; the view key covers the stored result and white balance.
- Views: Fit, 100 %, crop, lens, exports. Not separately: Loupe, rotated sensors.
- GPU: same route as P8-93, no readback.
- darktable has no counterpart.

## Open

- First use of AI Remove costs about 10 s of checking and loading. A change between small and large spots loads the other size.
- Below 12 GB of free graphics memory, AI Remove loads again for every repair.
- Cancel waits for the current network run to end.
- An export started while a new repair is still being made does not contain it.
- Moving an AI repair shows the old result until the new one is ready.
- Not tested: live download, smaller cards, running out of graphics memory, Metal, a photo change during a run, print, slideshow and thumbnails.
