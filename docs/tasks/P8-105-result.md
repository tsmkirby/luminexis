# P8-105: Mixer in cache-sized strips on the CPU

The CPU Mixer no longer recomputes wide tile margins with full planes. One Exposure step with a Mixer edit on the 45 MP D850 photo meets seven of the eight targets. 100 % in the 5760x3240 window is 452 to 458 ms against a target of 450.

## Why strips

The P8-104 tiles cost 174 to 192 ns per pixel on one thread and 524 to 702 ns of thread time at 32 threads. Most of that was margin work and second-level cache misses.

`ports/lx-op-colorequal/src/stream.rs` walks strips 192 pixels wide plus a margin of ceil(24 x max(0.5, scale)). Every plane is a ring of 8-row bands, so rows leave the working memory once the last stage has read them. Downward blur recursions run on through a strip. Upward recursions start again 20 sigma below each band. A 256-pixel strip needed 1.9 MB instead of 1.5 and was slower (220 against 168 ms at 24.8 MP).

- `lx-vmath` has exact vector `atan2`, `sin` and `cos` with the bits of the Windows runtime, and `powf_both`, which takes x^y and x^-y from one logarithm. If the runtime gives other bits, the vector angles are not used and the P8-104 tiles run.
- A piece with 8 or more equal rows in a column (clipped sky, black border, grey picture) goes to the P8-104 tiles. A recursion can stop at either of two neighbouring floats there, so a restart is not safe.
- NaN, infinity and colour values of 4096 or more send the whole picture to the original walk.
- The Mixer slider uses the strips above 1.25 MP, where they beat the kept planes. Below that the kept path is unchanged.
- `render_stock`, `render_stages` and export without a drag cache still call the whole walk.

## Accuracy

Compared with the whole walk, bit by bit.

| Input | Result |
|---|---|
| 78 comparisons on Mixer inputs captured in the app, 5 cameras, view scales up to 1 | 77 identical. One had 3 of 74.8 M values different, at most 7.5e-8 |
| Synthetic patches with flat columns, 127.7 M values, 8 scales | 93 different, at most 5.4e-7, all at scale 0.875. The P8-104 tiles gave the same count and maximum |

So it is not identical everywhere. The places are the restart of an upward recursion (the 3 values, none of them in a flat piece) and the tile seams in flat areas (the 93). Nothing measured exceeds 1e-6 linear.

`sin` and `cos` matched the runtime for all 2^32 inputs, `atan2` for about 8 billion pairs.

## Speed

Release `lx-app.exe --bench-zoom-drag`, D850, CPU only, 32 threads. Main and this branch ran in turn from folders `m/` and `b/` under one file name, each with a fresh data folder. Three pairs, unless noted. Range of the run medians in ms, before -> after.

| Exposure step with | Window | Fit | 1.2x | 2x | 100 % |
|---|---|---|---|---|---|
| Mixer | 5760x3240 | 347-362 -> 214-223 | 537-548 -> 312-332 | 700-703 -> 383-390 | 833-845 -> 452-458 |
| target | | 250 | 350 | 400 | 450 |
| Mixer | 1920x1080 | 38 -> 29-30 | 50-51 -> 38-39 | 109-110 -> 74-77 | 113 -> 69-73 |
| target | | 30 | 40 | 85 | 75 |
| Clarity + Mixer (2 pairs) | 5760x3240 | 441-481 -> 307-310 | 653-662 -> 431-434 | 1468-1490 -> 774-784 | 1520-1546 -> 812-824 |
| Mixer + radial (2 pairs) | 5760x3240 | 422-431 -> 279-284 | 634-651 -> 403-417 | 721-739 -> 402-406 | 845-853 -> 465-472 |
| Exposure only (2 pairs) | 5760x3240 | 105-107 -> 103-104 | 143-148 -> 145 | 210-215 -> 196-202 | 235-246 -> 242-245 |
| Clarity + Mixer | 1920x1080 | 47-48 -> 39-40 | 59-61 -> 47-49 | 134-137 -> 103-105 | 439-443 -> 346-348 |
| Mixer + radial | 1920x1080 | 43-44 -> 35-36 | 57-61 -> 45-46 | 127-130 -> 94-96 | 116-118 -> 71-74 |
| Exposure only | 1920x1080 | 19 -> 18-19 | 20-21 -> 20-22 | 37 -> 37-40 | 41-42 -> 42-43 |

Mixer slider drag, three pairs:

| Window | Fit | 1.2x | 2x | 100 % |
|---|---|---|---|---|
| 5760x3240 | 338-347 -> 201-207 | 514-526 -> 294-300 | 657-665 -> 351-370 | 784-797 -> 407-420 |
| 1920x1080 | 28 -> 26-27 | 39-40 -> 36-37 | 94-97 -> 69-70 | 72-73 -> 63-65 |

Mixer at 1920x1080 on four other photos, one pair each:

| Photo | Fit | 1.2x | 2x | 100 % |
|---|---|---|---|---|
| X100T | 38.7 -> 29.7 | 49.5 -> 38.1 | 109.9 -> 78.2 | 102.3 -> 64.0 |
| Leica | 38.4 -> 29.4 | 49.3 -> 39.4 | 112.3 -> 76.3 | 115.2 -> 69.2 |
| phone 1 | 23.9 -> 20.0 | 36.4 -> 28.2 | 69.4 -> 50.8 | 103.8 -> 70.3 |
| phone 2 | 23.1 -> 18.8 | 28.2 -> 23.2 | 54.9 -> 39.2 | 106.5 -> 74.6 |

Peak working set of a 9-step Mixer run, two pairs: 7.56-7.58 -> 7.39-7.40 GB at 5760x3240, 3.49 -> 3.35-3.36 GB at 1920x1080. GPU Mixer times did not change (two pairs).

The module alone, `examples/mixer_speed.rs`:

| Size, scale | Threads | P8-104 | Now |
|---|---:|---:|---:|
| 1536x1024, 0.19 | 32 | 25.8 ms | 11.5-11.9 ms |
| 5376x2942, 0.65 | 32 | 277.9 ms | 93-95 ms |
| 6608x3756, 1 | 32 | 544.3 ms | 169-172 ms |
| 1536x1024, 0.19 | 1 | 174 ns/px | 79-82 ns/px |

What limits 100 % in the large window: the Mixer is about 170 of the 455 ms, and an Exposure step without it already takes 242 to 245. Thread time per pixel rises from about 93 ns at 1 thread to 220 at 32 at scale 1. Streaming stores gave no gain. Restarting the recursions on the exact row instead of a whole band gave about 2 % and more differing bits, so it is not in.

## Tests

- `lx-op-colorequal`: 19 passed at 1, 8 and 32 threads. New: a strip over a whole small picture with dirty working memory, values and equal rows that a strip must refuse, strips and the kept entry against the whole walk over several pieces at 7 scales, clipped skies, borders, grey and out-of-range values.
- `lx-pipe` 242 passed, the timing gate run alone 1 passed. `lx-app` 301 passed, its timing gate 1 passed. The single FAILED line in the `lx-app` log is the child of the crash report test, which must panic. Its parent passed. Library, semantic, chroma, vibrance, history and profiles: 196 passed.
- Camera tests on D850, X100T, Leica and a phone: `near_mixer_drags` and `zoom_drag_refreshes` on three photos, `crop_moves_under` 8 cases with 96 comparisons each, `repair_moves_under` 3 cases with 52 each. All passed.
- All 17 port crates that use `lx-vmath` pass. Three of them (`atrous`, `hazeremoval`, `colorout`) failed first because their captures were not in this worktree, and passed once given them. The exhaustive `lx-vmath` tests pass too.
- SHA-256 of the five photos unchanged.

## Performance guide, section 9

- [x] Parity suite at 1, 8 and 32 threads, same tolerances.
- [x] `lx-vmath` lanes. Angles and `powf_both` are tested against the runtime. The strip is tested against the scalar-checked whole walk, not row function by row function.
- [x] 0 calls to `__mm256_` in the assembly of the crate.
- [x] Strip memory is kept per worker between steps.
- [x] No serial part over the whole picture. Times for 1 and 32 threads above.
- [x] Neutral settings: bypass unchanged.
- [x] Neighbourhood operation: strips, margins and seams tested.
- [x] Parameters and keys unchanged.
- [ ] Fit, 100 %, crop and turn on Bayer and X-Trans tested. Export was covered by the suites only, with no separate Mixer export comparison.
- [x] GPU twin not touched.
- [ ] No darktable comparison run.

## Open

- 100 % at 5760x3240 is 2 to 8 ms over its target.
- Pieces with flat columns run at the old tile speed. With the upper half of the picture one colour, 6608x3756 at scale 1 takes 413 ms instead of 170. None of the 10,346 strips of the captured photo inputs did. Those five photos have no large clipped area.
- Without AVX2, or with another Windows runtime, the P8-104 tiles run at their old speed. That route was not timed here.
- The first instrument refresh on the GPU at 1.2x Fit (p95 8 to 13 ms against 5) was not looked into.

## Integration checks

Repeated independently, old and new version in turn, fresh process and empty data folder per run. The figures in STATUS are medians of these runs: three pairs at 1920x1080, two in the large window.

- CPU, Mixer: 30 / 38 / 77 / 71 ms at 1920x1080 and 221 / 323 / 393 / 442 in the large window. The two runs at 100 % there gave 423 and 462. X100T and Leica gain as much as the D850. The Mixer slider itself is faster too, by 2 to 28 %. Plain Exposure and every GPU row are level.
- `near_mixer_drags` and `zoom_drag_refreshes_and_restores_instruments` pass on the D850, X100T and Leica.
- `crop_moves_under_every_edit`: 11 runs of 96 comparisons on four cameras, one with NaN in reused buffers. `repair_moves_under_every_edit`: 3 runs of 52. All pass.
- Suites: lx-op-colorequal 19 at 1, 8 and 32 threads, lx-vmath, lx-pipe 242, lx-app 301 and the one deliberate failure, smaller parts 196, both gates. 24 of 24 exports identical to the version before. None of them has a Mixer edit.
- Origin of the maths tables checked: AMD published the functions under the MIT licence, and the angle table is the arctangent of k/256. Credited in THIRD_PARTY.
