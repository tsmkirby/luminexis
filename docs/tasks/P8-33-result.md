# P8-33: new Vibrance and Saturation

Status: done. The owner saw before/after pictures of four photos (portrait, landscape, muted, saturated) and approved the look as it is.

## What changed
- `luminexis/crates/lx-vibrance`: the operator on the processor, eight pixels at a time. Twin on the graphics card: `chroma_controls` in
  `lx-pipe/src/gpu/colorbalance.wgsl`. A change of formula must be made in `lib.rs`, `avx2.rs` and the shader.
- The sliders keep their place in Color Balance's `vibrance` and `saturation_global` fields. `edit_params::color_balance` takes them out,
  darktable's formulas for them no longer run, and our operator follows Color Balance, before the tone mapper. Masks, saved edits, Sync,
  caches and exports need no change. The darktable port itself is untouched and stays exact.
- Saturation is the approved law. Vibrance follows the approved shape, with two choices of our own:
  - brightness: in our pipeline scene white lies well above 1, so the boost fades with a long tail (about a third of its strength at 1, a
    twentieth at 4) instead of stopping at 1. Bright skies would otherwise get nothing;
  - it scales towards grey of the same luminance in linear light instead of OKLCh, which needs no gamut table. The boost bends before the
    edge of Rec.2020.
- `--bench-export` takes `LX_BENCH_EXPORT_EDIT=vibrance=60` or `saturation=-30`; `--bench-zoom-drag` takes `LX_ZOOM_DRAG=vibrance|saturation`. `LX_BENCH_EXPORT_TIFF=1`
  writes 16-bit TIFF, for comparisons.

## How the colours move (chroma gain, old to new)
| | old Vibrance | new Vibrance | old Saturation | new Saturation |
|---|---|---|---|---|
| skin, +60 | 1.43 | 1.14 | 1.46 | 1.56 |
| rich red, +60 | 1.11 | 1.01 | 1.13 | 1.27 |
| rich red, -100 | 0.43 | 0.10 | 0.10 | 0.00 |
| blue sky, +100 | 1.86 | 1.38 | | |

Known and accepted: Saturation at +60 and above flattens detail in colours that are already very strong (clipped pixels on a red lantern
at +100: 10.5 % against 7.8 % before).

## Checks
- `lx-pipe` 181, small crates (`lx-library`, `lx-semantic`, `lx-chroma`, `lx-vibrance`, `lx-history`) 137, `lx-app` 222 passed. No test that compares
  with darktable needed a change.
- 24 exports with both sliders at zero (three cameras, Texture, Clarity, Dehaze, local mask, 100 % and 50 %): identical to `main`.
- Exports at 50 % on the processor against the graphics card, 16-bit TIFF, Nikon D750 and Fujifilm X-T5, Vibrance +80, Saturation +80 and -60: within
  1 code of 65,535, except 20 pixels of 6 million (at most 5 codes, D750, Saturation +80). In JPEG files up to 11 of 255 codes differ in less than
  0.1 % of the pixels, because JPEG turns a rounding difference into a changed block; `main` shows the same.
- Drags with darktable's formulas against ours, Nikon D750, 1080p, median of 7 alternating pairs on the processor and 2 on the graphics card, ms:

| | Fit | 1.2x | 2x | 100 % |
|---|---|---|---|---|
| processor, Vibrance | 32.5 / 33.1 | 42.6 / 42.6 | 92.2 / 93.8 | 137.7 / 140.6 |
| processor, Saturation | 31.2 / 31.8 | 41.0 / 41.1 | 89.9 / 90.4 | 134.4 / 133.7 |
| graphics card, Vibrance | 4.6 / 4.8 | 6.0 / 4.7 | 9.4 / 9.1 | 9.9 / 9.5 |
| graphics card, Saturation | 4.5 / 4.4 | 4.8 / 4.7 | 9.4 / 9.1 | 9.8 / 9.4 |

  The computer was in its slow state for the processor rows; in the fast state both take about 20 ms at Fit and 60 at 100 %.

## Checklist (PERFORMANCE.md, section 9)
- [x] Parity suite: not a port. Serial and parallel results are equal (test).
- [x] CPU kernel on `lx-vmath` lanes, eight pixels match one by one, NaN and -0 included.
- [x] Assembly check: 0 calls to `__mm256_`.
- [x] No allocation per frame, tile or band.
- [x] No serial part. 2 MP: 2.9-8.3 ms on one thread, 1.0-1.5 ms on 32.
- [x] Neutral settings skip the operator.
- [x] Point operation, joins the strip walk.
- [x] Part of the stage hash on the graphics card and of the edit's history hash on the processor.
- [x] Fit, 100 % region, resized and full export timed or compared, on Bayer and X-Trans. Loupe, crop and rotation use the same Color Balance stage;
      not measured separately.
- [x] GPU twin wired into the app, f32, inside the existing Color Balance pass: no new buffer, pipeline or readback.
- [x] Compared with darktable's own formulas inside our pipeline (table above). darktable has no module that does the same work, so there is no
      direct timing against it.
