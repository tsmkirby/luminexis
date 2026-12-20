# P4-68: darktable 5.6.2 highlights per-module timing, full resolution

Module: `highlights` (highlight reconstruction), full resolution (`--hq true`, no `--width/--height`). Corpus raw
`leica` (M10 DNG). Each configuration is one `highlights` history entry (modversion 4, 48-byte params) in an XMP
sidecar on a copy of the raw. Timed from the `took X secs ... processed 'highlights' on <dev>` line of `-d perf`,
one line per run. 1 warmup + 5 timed runs per configuration. The `-d perf` clock is 1 ms resolution; values are ms.
p50 is the median of the 5 timed runs.

## Version

```
darktable 5.6.2 [windows]
```

Binary: `C:\Users\tsmki\AppData\Local\Programs\darktable\bin\darktable-cli.exe`.

## Params

Layout: `dt_iop_highlights_params_t`, 12 four-byte fields, 48 bytes, module version 4
(`spikes/s4_dt_build/src/src/iop/highlights.c:104-122`, `DT_MODULE_INTROSPECTION(4, ...)`;
`ports/lx-op-highlights/src/lib.rs` `Params`). Field order: mode, blendL, blendC, strength, clip, noise_level,
iterations, scales, candidating, combine, recovery, solid_color.

Common to all configurations: blendL 1.0, blendC 0.0, clip 0.5 (the default 1.0 clips almost nothing on this raw),
candidating 0.4, combine 2.0, solid_color 0.0.

| configuration | mode | strength | noise_level | iterations | scales | recovery |
|---|---:|---:|---:|---:|---:|---:|
| clip | 0 | 0.0 | 0.0 | 30 | 6 | 0 |
| LCh | 1 | 0.0 | 0.0 | 30 | 6 | 0 |
| inpaint colour | 2 | 0.0 | 0.0 | 30 | 6 | 0 |
| guided Laplacian | 3 | 0.0 | 0.0 | 30 | 6 | 0 |
| segmentation | 4 | 0.5 | 0.0 | 30 | 6 | 1 (small segments) |
| inpaint opposed | 5 | 0.0 | 0.0 | 30 | 6 | 0 |

Iterations 30 and scales 6 (WAVELETS_7_SCALE) are the darktable defaults, and the guided Laplacian uses them.
The params blob is passed hex-encoded (`.hex()`) via `make_xmp` (`bench/make_xmp.py`).

## Default history and make_xmp

`make_xmp` writes a complete XMP history with only the entry it is given. It does not read or merge darktable's
default history. The XMP is written with `auto_presets_applied="0"`, so darktable applies its raw defaults first
(including highlights = inpaint opposed, clip 1.0). Our entry has the same instance identity as that default
(multi_priority 0, empty multi_name) and replaces it. This was checked, not assumed: every timed run logged exactly
one `processed 'highlights'` line, and the opposed clip 1.0 entry matches the no-XMP default history at 0 differing
pixels on both devices (see Verification). The driver did not add a duplicate entry, and nothing was edited in
`make_xmp`.

## Commands

```
C:/msys64/ucrt64/bin/python.exe -B bench/p468_highlights.py          # timing + checks
C:/dev/Chromascope/.venv/Scripts/python.exe -B bench/p468_highlights.py --compare   (invoked by the driver)
```

Driver: `bench/p468_highlights.py`, which reuses `bench/dt_bench.py` `run_once`. XMPs are written to
`bench/work/xmp/p468_hl_*.xmp`. Log: `bench/work/logs/p468-run.txt`. Per-run logs `bench/work/logs/dt-p468-*.log`.
Samples appended to `bench/work/logs/dt-samples.jsonl`.

## Results (ms, highlights module only)

| configuration | OpenCL | p50 | min | runs (ms) | device in `-d perf` |
|---|---|---:|---:|---|---|
| clip (0) | on | 3 | 3 | 3, 3, 3, 3, 3 | GPU |
| clip (0) | off | 94 | 92 | 96, 97, 92, 94, 92 | CPU |
| LCh (1) | on | 3 | 3 | 3, 3, 3, 3, 3 | GPU |
| LCh (1) | off | 12 | 10 | 10, 14, 12, 12, 12 | CPU |
| inpaint colour (2) | on | 70 | 65 | 81, 69, 72, 70, 65 | CPU |
| inpaint colour (2) | off | 40 | 37 | 39, 37, 41, 41, 40 | CPU |
| guided Laplacian (3) | on | 1085 | 1067 | 1089, 1082, 1067, 1085, 1095 | CPU |
| guided Laplacian (3) | off | 1304 | 1111 | 1111, 1321, 1304, 1311, 1156 | CPU |
| segmentation (4) | on | 430 | 419 | 437, 424, 447, 419, 430 | CPU |
| segmentation (4) | off | 426 | 424 | 426, 426, 424, 428, 437 | CPU |
| inpaint opposed (5) | on | 15 | 14 | 16, 16, 15, 14, 14 | GPU |
| inpaint opposed (5) | off | 85 | 83 | 83, 85, 85, 87, 86 | CPU |

Device notes:
- OpenCL on: clip, LCh and inpaint opposed ran on the GPU. Inpaint colour, guided Laplacian and segmentation ran
  on the CPU (no GPU path reported in `-d perf`).
- `--disable-opencl`: every run was on the CPU.
- Every timed run logged exactly one `processed 'highlights'` line and returned rc 0.

## Verification

Modes ran and differ. Clip 1.0 runs are one run per mode and device (rep 0 only), as the default-threshold
comparison. The clip 1.0 timings were not part of the table (ms for reference): OpenCL on: clip 4, LCh 3, inpaint 77,
laplacian 1055, segments 200, opposed 11; CPU: clip 87, LCh 12, inpaint 38, laplacian 1069, segments 178, opposed 47.
The no-XMP default history (opposed clip 1.0, implicit) ran at OpenCL on 11 ms and CPU 51 ms.

Pixel checks on the rep 0 TIFFs (float32, 3984 x 5976 x 3 = 23,808,384 pixels), decoded with
`C:\dev\Chromascope\.venv\Scripts\python.exe` (tifffile, numpy). Each mode is compared against clip mode
at clip 0.5, and against the same mode at clip 1.0 (default threshold), each on the same device.

| comparison | device | differing pixels | differing values | max abs |
|---|---|---:|---:|---:|
| clip 0.5 vs clip 1.0 | OpenCL | 6,455,323 | 19,336,786 | 0.572849 |
| clip 0.5 vs clip 1.0 | CPU | 6,452,617 | 19,328,363 | 0.572848 |
| LCh 0.5 vs clip mode 0.5 | OpenCL | 6,528,142 | 19,557,076 | 0.662465 |
| LCh 0.5 vs clip mode 0.5 | CPU | 6,525,488 | 19,548,444 | 0.662464 |
| LCh 0.5 vs LCh 1.0 | OpenCL | 5,009,747 | 14,990,419 | 0.756575 |
| LCh 0.5 vs LCh 1.0 | CPU | 5,006,088 | 14,978,775 | 0.756575 |
| inpaint 0.5 vs clip mode 0.5 | OpenCL | 6,461,917 | 19,357,757 | 0.446298 |
| inpaint 0.5 vs clip mode 0.5 | CPU | 6,459,189 | 19,349,233 | 0.446298 |
| inpaint 0.5 vs inpaint 1.0 | OpenCL | 5,982,719 | 17,916,972 | 0.592082 |
| inpaint 0.5 vs inpaint 1.0 | CPU | 5,979,755 | 17,907,811 | 0.592082 |
| laplacian 0.5 vs clip mode 0.5 | OpenCL | 23,594,563 | 66,836,109 | 0.527328 |
| laplacian 0.5 vs clip mode 0.5 | CPU | 9,102,711 | 26,543,288 | 0.527328 |
| laplacian 0.5 vs laplacian 1.0 | OpenCL | 9,960,942 | 28,800,998 | 0.677185 |
| laplacian 0.5 vs laplacian 1.0 | CPU | 9,960,942 | 28,800,998 | 0.677185 |
| segments 0.5 vs clip mode 0.5 | OpenCL | 6,455,882 | 19,338,632 | 0.697706 |
| segments 0.5 vs clip mode 0.5 | CPU | 6,453,183 | 19,330,148 | 0.697706 |
| segments 0.5 vs segments 1.0 | OpenCL | 3,999,743 | 11,921,036 | 0.60465 |
| segments 0.5 vs segments 1.0 | CPU | 3,991,266 | 11,896,024 | 0.604649 |
| opposed 0.5 vs clip mode 0.5 | OpenCL | 6,455,470 | 19,337,381 | 0.564968 |
| opposed 0.5 vs clip mode 0.5 | CPU | 6,452,809 | 19,329,010 | 0.564969 |
| opposed 0.5 vs opposed 1.0 | OpenCL | 3,585,237 | 10,694,719 | 0.445123 |
| opposed 0.5 vs opposed 1.0 | CPU | 3,578,845 | 10,676,370 | 0.44512 |
| opposed 1.0 vs no-XMP default history | OpenCL | 0 | 0 | 0 |
| opposed 1.0 vs no-XMP default history | CPU | 0 | 0 | 0 |

Clip-mode vs clip-mode is the reference and has no row. The clip 0.5 vs clip 1.0 row for clip mode is in the first
row. The opposed 1.0 vs no-XMP check shows that the XMP entry with the default params is byte-identical in output
to darktable's default history.

Each mode differs from the clip mode and from its own clip 1.0 run, so every mode does real work at clip 0.5.
The pixel checks are same-device only, as in P4-66 and P4-67. The OpenCL-on and CPU outputs were not compared to
each other.

## Hash check

Original raw: `spikes/s3_oracle/fixtures/leica_m10.dng`

```
before: 26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e
after:  26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e
```

The working copy `bench/work/corpus/leica.dng` has the same hash before and after. Runs used fresh copies in
`bench/work/tmp/`, deleted after each run. No sidecar was written next to the original. The kept TIFFs
(`bench/work/keep-p468-*_0.tif`) were deleted after the comparison (`kept TIFFs deleted: True`).

No source file was edited. `bench/dt_bench.py`, `bench/make_xmp.py` and `docs/` (other than this file) were not changed.
