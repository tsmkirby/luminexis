# P4-67: darktable 5.6.2 toneequal per-module timing, full resolution

Module: `toneequal` (tone equalizer), full resolution (`--hq true`, no `--width/--height`), default history plus one
`toneequal` entry (modversion 2, 72-byte params, blend as in `bench/make_xmp.py`). Corpus raw `leica` (M10 DNG).
Timed from the `took X secs ... processed 'toneequal' on <dev>` line of `-d perf`, one line per run.
1 warmup + 5 timed runs per configuration. The `-d perf` clock is 1 ms resolution; values below are ms.

## Version

```
darktable 5.6.2
```

Binary: `C:\Users\tsmki\AppData\Local\Programs\darktable\bin\darktable-cli.exe`.

## Params

Layout: `dt_iop_toneequalizer_params_t`, 18 four-byte fields, 72 bytes, history version 2
(`spikes/s4_dt_build/src/src/iop/toneequal.c:127,170-190`; `ports/lx-op-toneequal/src/lib.rs` `Params`).

Darktable defaults, with one visible edit: +1 EV on the -6, -5 and -4 EV bands (`deep_blacks`, `blacks`,
`shadows`); the other six gains are 0.

| field | value |
|---|---|
| noise, ultra_deep_blacks (-8, -7 EV) | 0.0 |
| deep_blacks (-6 EV) | 1.0 |
| blacks (-5 EV) | 1.0 |
| shadows (-4 EV) | 1.0 |
| midtones, highlights, whites, speculars | 0.0 |
| blending (smoothing diameter) | 5.0 |
| smoothing | sqrt(2) = 1.41421356 |
| feathering | 1.0 |
| quantization, contrast_boost, exposure_boost | 0.0 |
| details | 4 (EIGF, darktable default) or 2 (GUIDED) |
| method | 4 (DT_TONEEQ_NORM_2) |
| iterations | 1 |

The params blob is passed hex-encoded (`.hex()`), via `bench/p467_toneequal.py`. The GUIDED configuration sets
`details = 2` (`DT_TONEEQ_GUIDED`, "guided filter") and is otherwise identical. Setting it was reliable: the
pixel check below shows the two configurations produce different output.

## Results (ms, toneequal module only)

| details | OpenCL | p50 | min | runs (ms) | device in `-d perf` |
|---|---|---:|---:|---|---|
| EIGF (4) | on | 140 | 133 | 144, 133, 138, 140, 142 | CPU |
| EIGF (4) | off (`--disable-opencl`) | 78 | 74 | 78, 79, 76, 80, 74 | CPU |
| GUIDED (2) | on | 137 | 125 | 137, 145, 141, 136, 125 | CPU |
| GUIDED (2) | off (`--disable-opencl`) | 74 | 72 | 72, 76, 74, 76, 73 | CPU |

Notes:
- Every timed run logged exactly one `processed 'toneequal'` line, and every run returned rc 0.
- **The toneequal module ran on the CPU in every run, including the OpenCL-on runs.** The driver's expected-device
  check (GPU for OpenCL on) reports `device_ok=False` for both OpenCL-on configurations. This is a finding, not a
  driver fault: toneequal has no OpenCL path in this build. The OpenCL-on numbers are therefore CPU-path numbers.
- OpenCL-on is about 1.8x slower than OpenCL-off for the same CPU module. The cause was not investigated.

## Verification

Module ran: every timed run logged one `processed 'toneequal'` line. The two no-toneequal baseline runs (rep 0,
default history, OpenCL on and off) logged zero `toneequal` lines.

Pixel checks on the rep 0 TIFFs (float32, 3984 x 5976 x 3 = 23,808,384 pixels), decoded with
`C:\dev\Chromascope\.venv\Scripts\python.exe` (tifffile, numpy):

| comparison | differing pixels | differing values | max abs |
|---|---:|---:|---:|
| EIGF vs no toneequal, OpenCL | 23,808,384 | 71,425,152 | 0.054025 |
| GUIDED vs no toneequal, OpenCL | 23,808,384 | 71,425,152 | 0.056589 |
| GUIDED vs EIGF, OpenCL | 20,173,975 | 60,521,767 | 0.066303 |
| EIGF vs no toneequal, CPU | 23,808,384 | 71,425,152 | 0.054025 |
| GUIDED vs no toneequal, CPU | 23,808,384 | 71,425,152 | 0.056589 |
| GUIDED vs EIGF, CPU | 20,173,956 | 60,521,719 | 0.066303 |

The toneequal-on output differs from the no-toneequal output at every pixel, so the module is not an identity. The
two `details` settings differ at about 85% of pixels. The OpenCL-on and CPU-only outputs were not compared to each
other; the pixel checks are same-device only, as in P4-66.

## Hash check

Original raw: `spikes/s3_oracle/fixtures/leica_m10.dng`

```
before: 26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e
after:  26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e
```

The working copy `bench/work/corpus/leica.dng` has the same hash before and after. Runs used fresh copies in
`bench/work/tmp/`, deleted after each run. No sidecar was written next to the original. The kept TIFFs
(`bench/work/keep-p467-*_0.tif`) were deleted after the comparison.

## Commands

```
C:/msys64/ucrt64/bin/python.exe -B bench/p467_toneequal.py
C:/dev/Chromascope/.venv/Scripts/python.exe -B bench/p467_toneequal.py --compare   (invoked by the driver)
```

`bench/p467_toneequal.py` writes two XMPs into `bench/work/xmp/` (`p467_te_eigf.xmp`, `p467_te_guided.xmp`), runs
`dt_bench.run_once` for the four timed configurations (warmup + 5 reps each) and two no-toneequal baselines (rep 0,
OpenCL on and off), then runs its `--compare` mode with the Chromascope venv. Logs: `bench/work/logs/dt-p467-*.log`,
driver output `bench/work/logs/p467-run.txt`. Samples appended to `bench/work/logs/dt-samples.jsonl`.

No source file was edited. `bench/dt_bench.py`, `bench/make_xmp.py` and `docs/` (other than this file) were not changed.
