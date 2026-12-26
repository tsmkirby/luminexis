# P8-65: graphics memory of a Fit and an export, and damaged XMP files

## Graphics memory

Every Develop frame kept all its intermediate pictures (12 full-size planes at the end of a Fit), although an edit resumes only from the
colour-in prefix or the pre-tail checkpoint. Changes in `lx-pipe/src/gpu/pipe`:

- Colour-in, colour calibration, the camera picture and the base curve and tone outputs go back to the pool as soon as the next stage has read
  them, as in an export band. Later stages take the same planes.
- A later-stage edit no longer copies the sharpened picture again. It is already in the exposure buffer.
- Packed pictures may use an idle plane that is a few pixels wider (`pooled_at_least`). Buffers go back by their own size.
- The first picture drops the full-sensor highlight and demosaic scratch before the next large allocation.

D750, whole process, dedicated graphics memory (MiB) and time, same pictures as darktable's CPU render within the unchanged limit:

| | darktable memory | Before (P8-61) | Now | darktable time | Time now |
|---|---:|---:|---:|---:|---:|
| First Fit 1080p | 1,190 | 1.0 GB | 952 | 102.7 ms | 59.7 ms |
| First Fit 4K | 1,190 | 1.8 GB | 1,035 | 140.0 ms | 86.3 ms |
| Full-size export | 1,190 | 1.3 GB | 1,035 | 298.9 ms | 191.0 ms |

4K edits keep their time: Exposure 82.4 → 24.5 ms, Contrast 63.7 → 23.3 ms (darktable → LUMINEXIS). An intermediate build without
`pooled_at_least` for the copies needed 29.7 ms for Exposure: the first edits created four planes that differed from idle ones by 0.03 % in size.

Two tests compared the memory of an export band with that of a Develop band. Develop now holds as little, so they check both against a fixed
limit one plane below the old export figure (D750 band: export 676 → 491 MB, Develop 954 → 491 MB). The bit comparisons are unchanged.

## Damaged XMP

A new photo whose sidecar or embedded XMP cannot be read ended the whole scan or import. It is now added without its ratings and named in the
message. The file is not touched. Test: `a_damaged_sidecar_does_not_stop_its_folder`.

## Not changed

Masked exports on the GPU, listed as open in STATUS, were finished in P8-27 and P8-37. Their speed is not compared with darktable yet.

Suites: `lx-pipe` 173 passed, `lx-library` 40, `lx-app` 190 of 191. `edit_storage_timings_and_full_state` missed its 20 ms reopen limit once (33 ms)
while other work ran on the PC, and passed five times in a row alone. Its code is not part of this change.
