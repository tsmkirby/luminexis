# P4-65: darktable 5.6.2 filmicrgb per-module timing, full resolution

Module: `filmicrgb`, full resolution (`--hq true`, no `--width/--height`), default history plus one `filmicrgb` entry
(modversion 6). Timed from the `[dev_pixelpipe] ... processed 'filmicrgb' on CPU|GPU` line of `-d perf`, one line per run.
Each configuration: 1 warmup + 5 timed runs. Numbers in ms (the `-d perf` clock is 1 ms resolution).

## Version

```
darktable 5.6.2  (darktable-cli.exe, C:\Users\tsmki\AppData\Local\Programs\darktable\bin\darktable-cli.exe)
```

## Results (ms, filmicrgb module only)

| highlight reconstruction | OpenCL | p50 | min | runs (ms) |
|---|---|---:|---:|---|
| OFF (default) | on (GPU) | 22 | 21 | 21, 22, 24, 22, 24 |
| OFF (default) | off (`--disable-opencl`, CPU) | 170 | 170 | 170, 173, 172, 170, 170 |
| ON (`enable_highlight_reconstruction=1`) | on (GPU) | 22 | 22 | 23, 22, 22, 22, 22 |
| ON (`enable_highlight_reconstruction=1`) | off (`--disable-opencl`, CPU) | 188 | 187 | 199, 200, 187, 188, 187 |

Whole-export wall time for the same runs was about 7.5 to 8.0 s in every configuration (`-d perf` `pipeline_s`
0.31 to 0.33 s on GPU, 0.55 to 0.61 s on CPU). The module line is the number that is reported above.

Each run logged exactly one `filmicrgb` line, on the expected device: GPU for the OpenCL rows (`opencl_init` says
`opencl PREFERENCE=YES is AVAILABLE and ENABLED`), CPU for the `--disable-opencl` rows (`opencl disabled due to explicit
user request`). All 20 runs returned rc 0 and wrote a 5976x3984 TIFF.

## Commands

Driver, in the agent scratch directory, run with the agent Python in isolated bytecode mode:

```
C:/msys64/ucrt64/bin/python.exe -B <scratchpad>/p465_filmic.py
```

`p465_filmic.py` does three things, and changes nothing else in the repo:

1. Writes two XMPs into `bench/work/xmp/` with `bench/make_xmp.py:make_xmp`, one `filmicrgb` history entry each
   (`modversion` 6, `blendop_version` 14 and the same blend blob as the existing helper):
   - `p465_filmic_recon_off.xmp`: params = 116-byte blob, `enable_highlight_reconstruction` = 0
   - `p465_filmic_recon_on.xmp`: same blob, `enable_highlight_reconstruction` = 1
2. Calls `bench/dt_bench.py:sweep(tag_of, configs, reps=5, warmups=1, hq=True)` for the four configurations
   (`leica`, XMP, full size, OpenCL on/off). `sweep` calls `run_once`, which runs:
   ```
   darktable-cli <copy>.dng <out>.tif --icc-type LIN_REC2020 --icc-intent RELATIVE_COLORIMETRIC --hq true
     --apply-custom-presets false --core --configdir bench/work/cfg --cachedir bench/work/cache
     --library :memory: --conf write_sidecar_files=never --conf plugins/imageio/format/tiff/bpp=32
     --conf plugins/imageio/format/tiff/compress=0 --conf opencl=TRUE|FALSE -d perf -d opencl
     [--disable-opencl]
   ```
   with the XMP copied beside the copy as `<copy>.dng.xmp`. The copy is `bench/work/tmp/<tag>_<rep>.dng`, made from
   `bench/work/corpus/leica.dng`. Per-run logs: `bench/work/logs/dt-p465-{recon-off,recon-on}-{ocl,cpu}-{warm,0..4}.log`.
   Samples are also appended to `bench/work/logs/dt-samples.jsonl` with tags `p465-*`.
3. The per-run numbers in the table were read from those logs (`-d perf` `filmicrgb` line in each `dt-p465-*-N.log`),
   not from `dt-samples.jsonl`: a quick parse of the jsonl returned only 4 of the 5 `recon-off-ocl` records, and the
   cause was not investigated. p50 and min are over the 5 timed runs.

Filmic params blob (`enable_highlight_reconstruction` at byte 112): built with `struct.pack` from the 29-field
layout in `ports/lx-op-filmicrgb/cref/trace_filmicrgb.c:167-198` (116 bytes, floats `f`, enums and gbooleans `i`).
Defaults are the `$DEFAULT` values in that struct, which match `ports/lx-op-filmicrgb/src/lib.rs` `Params::default()`
(the `version` default is `COLORSCIENCE_V5` = 4, "v7 (2023)"; `spline_version` = 2, V3). The only change between the
two XMPs is the 32-bit little-endian word at byte 112: `00000000` (off) vs `01000000` (on). Check: both blobs are 116
bytes, with byte 112 equal to 0 and 1 respectively. The offset comes from `docs/ports/filmicrgb.md` (table row 112),
which agrees with the struct.

No edits were made to any source file. The `make_xmp.py`, `dt_bench.py` and `docs/` files were not touched.

## Hash check

Original raw: `spikes/s3_oracle/fixtures/leica_m10.dng`

```
before: 26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e
after:  26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e
```

Identical. The working copy `bench/work/corpus/leica.dng` has the same hash. Every run used a fresh copy in
`bench/work/tmp/`, which was deleted after each run, and no `.xmp` or sidecar was written next to the original.

## Correction (Opus, 2026-12-19): the "ON" rows above did not run reconstruction

With the default `reconstruct_threshold` (0 EV) darktable's own `mask_clipped_pixels` found ≤ 9 clipped pixels in
this pipeline, so `recover_highlights` was false: the recon-ON export is **pixel-identical** to recon-OFF (0 of
23,808,384 pixels differ, decoded float TIFFs; two OFF runs are also identical). The rows above time the pointwise path
only. (The LUMINEXIS fixture `leica_m10__enable_highlight_reconstruction-1_full` was captured with an input where
2,069,307 pixels clip, `examples/clipcount.rs`.)

Forced run: same params with `reconstruct_threshold = -3` (`bench/p465_recon_force.py -3`; 4 runs each, p50 of the
last 3). Reconstruction now changes all 23,808,384 pixels on both CPU and OpenCL.

| filmicrgb, M10 full res | darktable CPU | darktable OpenCL | LUMINEXIS CPU pooled (P4-65 C) |
|---|---:|---:|---:|
| reconstruction off | 174 ms | **22 ms** | 177 ms |
| reconstruction on (running) | 1,933 ms | **365 ms** | 2,320 ms |

Speed parity therefore needs the GPU twin to cover reconstruction (target ≤ 365 ms, pointwise ≤ 22 ms); the CPU path is
at darktable's CPU pointwise speed and 1.2× its CPU reconstruction.
