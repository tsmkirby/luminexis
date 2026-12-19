# P4-66: darktable 5.6.2 basecurve per-module timing, full resolution

Module: `basecurve`, full resolution (`--hq true`, no `--width/--height`), default history plus one `basecurve`
entry (modversion 6, 520-byte params, blend as in `bench/make_xmp.py`). Corpus raw `leica` (M10 DNG).
Timed from the `took X secs ... processed 'basecurve' on CPU|GPU` line of `-d perf`, one line per run.
1 warmup + 5 timed runs per configuration. The `-d perf` clock is 1 ms resolution; values below are ms.

## Version

```
darktable 5.6.2 [windows]  (darktable-cli.exe, C:\Users\tsmki\AppData\Local\Programs\darktable\bin\darktable-cli.exe)
```

## Curve and params

Darktable's built-in `neutral` basecurve preset (`ports/lx-op-basecurve/cref/trace_basecurve.c`, `basecurve_presets`):
6 nodes `(0,0) (0.005,0.0025) (0.15,0.3) (0.4,0.7) (0.75,0.95) (1,1)`, MONOTONE_HERMITE, preserve_colors LUMINANCE.
Non-identity. `exposure_stops` 1.0 and `exposure_bias` 1.0 written explicitly (the preset stores 0, which darktable
replaces with 1.0 when fusion is 0). Layout: 480 bytes of curves, then `basecurve_nodes` @480, `basecurve_type` @492,
`exposure_fusion` @504, `exposure_stops` @508, `exposure_bias` @512, `preserve_colors` @516; 520 bytes total.
Module version 6 (`DT_MODULE_INTROSPECTION(6, ...)`). Params passed hex-encoded.

## Results (ms, basecurve module only)

| exposure_fusion | OpenCL | p50 | min | runs (ms) | device |
|---|---|---:|---:|---|---|
| 0 | on | 18 | 18 | 18, 18, 18, 18, 19 | GPU |
| 0 | off (`--disable-opencl`) | 20 | 19 | 22, 19, 20, 20, 20 | CPU |
| 2 (stops 1.0, bias 1.0) | on | 152 | 150 | 150, 156, 154, 152, 152 | GPU |
| 2 (stops 1.0, bias 1.0) | off (`--disable-opencl`) | 2470 | 2430 | 2449, 2526, 2430, 2470, 2496 | CPU |

Each timed run logged exactly one `basecurve` line, on the expected device (checked per run). All 24 timed
runs returned rc 0.

## Verification

Module ran: every timed run logged one `processed 'basecurve'` line on the expected device. The two no-basecurve
baseline runs logged zero `basecurve` lines.

Pixel checks on the rep 0 TIFFs (float32, 3984 x 5976 x 3 = 23,808,384 pixels), decoded with
`C:\dev\Chromascope\.venv\Scripts\python.exe` (tifffile, numpy):

| comparison | differing pixels | differing values | max abs |
|---|---:|---:|---:|
| fusion 0 vs no basecurve, OpenCL | 23,808,384 | 71,425,152 | 0.323 |
| fusion 2 vs no basecurve, OpenCL | 23,808,384 | 71,425,152 | 0.483 |
| fusion 2 vs fusion 0, OpenCL | 23,808,384 | 71,425,152 | 0.327 |
| fusion 0 vs no basecurve, CPU | 23,808,383 | 71,425,149 | 0.323 |
| fusion 2 vs no basecurve, CPU | 23,808,384 | 71,425,151 | 0.483 |
| fusion 2 vs fusion 0, CPU | 23,808,384 | 71,425,152 | 0.327 |

The basecurve-on output differs from the no-basecurve output, and fusion 2 differs from fusion 0. On CPU, one pixel
of the fusion 0 run is identical to the no-basecurve run; the other 23,808,383 differ.

## Hash check

Original raw: `spikes/s3_oracle/fixtures/leica_m10.dng`

```
before: 26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e
after:  26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e
```

The working copy `bench/work/corpus/leica.dng` has the same hash before and after. Runs used fresh copies in
`bench/work/tmp/`, deleted after each run. No sidecar was written next to the original. The kept TIFFs
(`bench/work/keep-p466-*_0.tif`) were deleted after the comparison.

## Commands

```
C:/msys64/ucrt64/bin/python.exe -B bench/p466_basecurve.py
C:/dev/Chromascope/.venv/Scripts/python.exe -B bench/p466_basecurve.py --compare   (invoked by the driver)
```

`bench/p466_basecurve.py` writes two XMPs into `bench/work/xmp/` (`p466_bc_f0.xmp`, `p466_bc_f2.xmp`), runs
`dt_bench.run_once` for the four timed configurations (warmup + 5 reps each) and two no-basecurve baselines (rep 0,
OpenCL on and off), then runs its `--compare` mode with the Chromascope venv. Logs: `bench/work/logs/dt-p466-*.log`,
driver output `bench/work/logs/p466-run.txt`. Samples appended to `bench/work/logs/dt-samples.jsonl`.

No source file was edited. `bench/dt_bench.py`, `bench/make_xmp.py` and `docs/` (other than this file) were not changed.
