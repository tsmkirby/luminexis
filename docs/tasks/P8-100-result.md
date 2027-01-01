# P8-100 - Clarity with the Mixer during a zoomed drag

**Done.** All four speed targets are met.

## Problem

Clarity reads the whole photo, so the Mixer before it ran on all 45 megapixels for every step of a slider at 100 %.

## Method

`lx_pipe::near_mixer`, GPU twin `gpu/pipe/near_mixer.rs` with `near_mixer.wgsl`.

1. The view plus 256 pixels on each side goes through the ordinary Mixer at full size, with 64 more pixels for its own filters.
2. The whole photo is averaged 4 x 4 and goes through the Mixer at a quarter of the scale.
3. Outside the near part, the change of the small picture is enlarged and added to the full-size input.

Clarity, the tone mapper and everything after them run as before.

`History::near_mixer` carries the near part. It is transient and part of the stage hash and the display key, so an estimate can never stand in for an exact result. Only a zoomed view whose slider is moving sets it. Fit, exports, print, the Loupe and `render_stock` never do. `DetailRegion::estimated` marks the picture, and the app asks for the exact one as soon as the slider is released. The last picture stays on screen until it arrives.

A Clarity drag keeps using the exact Mixer result of the view before it. On the GPU, photos up to 16.8 megapixels stay exact, as their Clarity does not use a window.

## Speed

One Exposure step at 100 %, D850, 8288 x 5520, 1920 x 1080 window, RTX 4090 and i9-13900K with 32 workers. Medians of three rounds (GPU) or two (CPU), old and new version in turn, fresh process per edit.

| ms | before | now | target |
|---|---:|---:|---:|
| GPU, Clarity and Mixer | 211 | 88 | 95 |
| GPU, cropped | 157 | 74 | 80 |
| GPU, with Texture, Dehaze and Noise | 297 | 112 | 140 |
| CPU, Clarity and Mixer | 1,870 | 484 | 500 |

Single edits, the Mixer alone, the Mixer with a mask and all Fit sizes are level with the version before.

## Accuracy

Colour difference (dE 2000) of the finished view from the same part of a whole exact render. A difference is visible from about 0.5.

| Camera | cases | largest |
|---|---|---:|
| Nikon D850 | 8, GPU and CPU | 0.34 |
| Leica | 8, GPU and CPU | 0.15 |
| Fujifilm X100T | 8, estimate on the CPU only | 0.31 |
| OnePlus One | 8, estimate on the CPU only | 0.36 |

The cases are a normal Mixer edit, then Clarity at 100 with every Mixer slider at +100 or -100, alone and with Dehaze, Texture, Noise, a crop, a turn, a radial mask and AgX. The normal edit stays at 0.003 on the D850. Each case drags Exposure, a Mixer slider and Clarity, pans during the drag, releases and drags again.

- After release the picture has the same bits as before the drag, in the engine and in the complete app.
- The near part has the same bits as the whole Mixer on the CPU, for odd sizes and at the photo's corners, with 1 and 32 workers.
- A cancelled GPU drag returns every buffer, and the next exact picture is unchanged.
- The drag test passes with NaN in reused buffers.
- An artificial checkerboard over a whole frame with extreme settings reached 9 in the first experiment. This is why the estimate is never kept.

## Found on the way

- The first CPU version skipped the last rows of its small picture, because `par_bands_mut` leaves out an incomplete last group. The direct test against the whole Mixer found it. No other code in the repository uses a fixed block size that way.
- The new cancellation test overloaded the card for the tests beside it, which then hit the 100 ms batch limit. It now runs after the existing cancellation test. The limit is unchanged.

## Checks

- 47 camera runs on five cameras and lens profiles: moves, crops, turns, tone mappers, repairs, and four with NaN in reused buffers.
- Suites: engine 242, smaller parts 196, app 300 plus the one deliberate crash test, both timing gates.
- 24 of 24 exports identical to the version before.

## Checklist

- [x] Parity suite green, same tolerances, 1 and 32 workers for the new walk.
- [x] CPU kernel: the Mixer's own. The new loops are plain averages and additions.
- [x] No large allocation per step. Working memory stays with the drag, GPU planes come from the pool.
- [x] No serial part over the whole picture.
- [x] Neutral settings skip it: without the Mixer or Clarity nothing changes.
- [x] Part of the stage hash and the display key, with tests.
- [x] Crop, turn, lens profile, Bayer and X-Trans. Fit, exports and the Loupe stay exact.
- [x] GPU twin in the app, f32, pool buffers, prewarmed, no readback.
- [ ] Not compared with darktable: it has no such drag mode, and the exact render is unchanged.

Open: one exact render after release (0.2 s, CPU 1.9 s).
