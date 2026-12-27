# P8-78: photos above 134 MP on the GPU (Opus)

A photo above about 134 MP was refused by one check before any GPU work, because its camera RGB (16 bytes per pixel) does not fit one
2 GB buffer. Even plain exports, which already run in bands, went to the CPU. Views and most exports now run on the GPU.

## Changes

- **The first check** asks only for what is stored there: one sample per pixel and the highlight mask.
- **Views smaller than the sensor** demosaic and resample in bands when the camera RGB does not fit. Bands start on the RCD tile grid
  (92 rows), only rows inside a halo of 160 are sampled, and the resampling uses the plan of the whole picture. Bands take up to 1 GB.
- **Full-size exports with Mixer and Texture** go through sensor bands with the halo the zoomed view already uses (64 and 510 rows). This
  route is used only when the picture does not fit. Smaller photos take the route they had.

## Test photo and results

No RAW of this size is in the test set. The test tiles the D850 mosaic to 14204x10652 (151 MP, the size of a Phase One IQ4 150) in
memory. It is therefore not compared with darktable. RTX 4090, i9-13900K, one run each, whole export call in ms, default sharpening.

| Edit | Full size, GPU | Full size, CPU | 50 %, GPU | 50 %, CPU |
| --- | ---: | ---: | ---: | ---: |
| none (first render of the process) | 3,272 | 2,441 | 945 | 1,824 |
| Exposure | 1,887 | 2,425 | 924 | 1,816 |
| Mixer | 3,871 | 13,164 | 3,417 | 8,755 |
| Texture | 3,850 | 3,638 | 2,420 | 3,101 |
| Mixer and Texture | 4,499 | 10,285 | 3,875 | 9,511 |

The full-size render without the export's host work took 770 ms. A view at 3840x2160 took 116 ms and a 100 % region 73 ms, the first ones
after opening. The pool peaked at 3.5 GB. The largest difference between the GPU and CPU export was 9.4e-6 linear.

## Tests

- `views_demosaiced_in_bands_keep_every_bit`: D750, plain and cropped, four view sizes, three band heights: identical to the whole plane.
- `oversized_photos_render_mixer_and_texture_in_bands`: D750 with a lowered limit: identical to the whole picture.

## Still on the CPU above 134 MP

- Clarity and Dehaze at 100 % and in full-size exports. Both need the whole picture (3.8 and 5.6 s, CPU alone 3.8 and 4.9).
- The last step of local adjustments in an export. The picture itself is rendered on the GPU (3.8 s, CPU alone 3.4).
- Full-size pictures that are turned, lens corrected or demosaiced by another method than RCD, and X-Trans photos of that size.
- 50 % exports with Mixer or Texture are resized on the CPU.
