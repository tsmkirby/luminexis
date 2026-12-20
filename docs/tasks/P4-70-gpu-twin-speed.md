# P4-70: GPU-twin speed against darktable's best, Leica M10 full resolution

Measurement only. No source file was edited, no git command was run, no sidecar was written. Other agents were
active in this session and no load monitor was run, so treat differences under about 1 ms as noise.

## Versions and machine

- darktable: `darktable 5.6.2` (`darktable-cli --version`, binary `C:\Users\tsmki\AppData\Local\Programs\darktable\bin\darktable-cli.exe`)
- GPU: NVIDIA GeForce RTX 4090, Vulkan, timestamp queries on (lx-pipe), shader_f64 on
- LUMINEXIS: `main` on the wgpu 30 engine, release builds
- Corpus: M10 = `spikes/s3_oracle/fixtures/leica_m10.dng` (5976x3984), copy `bench/work/corpus/leica.dng`

## Read this first: the two clocks are different

- LUMINEXIS "gpu p50" is per-stage **device** time from wgpu timestamp queries.
- darktable "took X secs" is **host** wall time per module from `-d perf`, at 1 ms resolution. It includes
  submission and sync, so it is the less favourable clock for LUMINEXIS.
- The bench's own frame numbers show the gap. The M10 full exposure-slider frame is 162 ms wall against 95 ms GPU.
  The per-stage wall time is not reported by the bench.

## Result table (Leica M10 full, ms)

LUMINEXIS = p50 of the stated bench. darktable best = min over OpenCL on/off, p50 of 5 runs, from this session's
`-d perf` runs unless marked "Table B" (`docs/bench/BASELINE.md`, same machine, 2026-12-14).

| module | LUMINEXIS GPU p50 (min) | darktable best (device) | faster? | notes |
|---|---:|---|---|---|
| channelmixerrgb | 18.174 (single dispatch) | 35 GPU (Table B 35; here 35-36; CPU 85) | **yes, 1.9x** | `gpu_bench_p444` one dispatch at M10 full. The in-pipe GPU stage is not measured by `gpu_bench` (see below). |
| colorin | 11.250 (10.814) | 18 GPU (Table B 18; here 18; CPU 42) | **yes, 1.6x** | `gpu_bench_rawside` on RGBA of full size. Synthetic input. `gpu_bench` shows 0.001 ms, which is not a dispatch. |
| rawprepare | 0.575 (0.575) | 4 CPU (here 4; GPU 17) | **yes, 7x** | `gpu_bench_rawside`, synthetic one-float mosaic. No `gpu_bench` line. darktable's best is its CPU path. |
| temperature | 0.336 (0.336) | 3 GPU (here 3; CPU 4-5) | **yes, 9x** | `gpu_bench_rawside`, synthetic mosaic. No `gpu_bench` line. |
| AgX | 0.806 (0.805) | 17 GPU (here 17, min 16; CPU 304) | **yes, 21x** | `gpu_bench` agx row, sigmoid-slider run. darktable AgX added as an XMP entry, pixels verified. |
| exposure | 0.818 (0.815) | 16 CPU (Table B 16 best; here 16 CPU, 17 GPU) | **yes, 20x** | `gpu_bench` exposure row, full chain. |
| sharpen | 1.412 (1.410) | 50 GPU (Table B 50) | **yes, 35x** | `gpu_bench` sharpen row, full chain. Not re-measured here. |
| sigmoid | 0.813 (0.811) | 16 GPU (Table B 16; here 17 GPU, 79 CPU) | **yes, 20x** | `gpu_bench` sigmoid row, sigmoid-slider run. |
| display (sanity) | 0.532 (0.532) | no module of that name; nearest colorout 34-35 GPU | not like-for-like | LUMINEXIS display is the final display transform. darktable colorout is the export transform. |
| highlights | clip 0.337; opposed 4.557 (rawside); opposed in-pipe 14.786 (p444 real M10 full, includes reduce 0.308) | 9 GPU (Table B 9; here 9-10 GPU, CPU 35-49) | **unclear, possibly slower** | Mode of darktable's default highlights not verified. The 4.6 ms and 14.8 ms LUMINEXIS opposed numbers differ by 3x, so the in-pipe one is the one to trust. Flagged. |
| colorbalancergb (extra) | 0.850 (0.812) | 18 GPU (Table B 18) | yes, about 21x | `gpu_bench` colorbalancergb row, full chain. |
| colorequal (extra) | 87.580 (87.084) | 297 GPU (Table B 297) | yes, 3.4x | `gpu_bench` colorequal row, full chain. |

No module in the requested set is slower on the GPU than darktable's best, except possibly highlights (see flag).

### Implausible or unmeasured stage readings

1. **colorin 0.001 ms and channelmixerrgb 0.001 ms in `gpu_bench`.** Not real timings. `gpu_bench` calls
   `set_sharpen`, `set_colorbalance`, `set_rgbcurve`, `set_basecurve`, `set_agx`, `set_colorequal`, `set_exposure`,
   `set_sigmoid` and `set_toneequal`. It never calls `set_colorin`, `set_channelmixerrgb`, `set_rawprepare` or
   `set_temperature`, and it renders from the `pre:exposure` tap, so those stages encode nothing. The 1 us reading is
   the timestamp floor. The real colorin and channelmixer numbers come from `gpu_bench_rawside` and
   `gpu_bench_p444`. Recommend that `gpu_bench` engage those twins, or that its table mark them as not dispatched.
2. **rawprepare, temperature, highlights**: no `gpu_bench` line. They are timed by `gpu_bench_rawside` on synthetic
   inputs, so the numbers are plausible but not on real decoded data.
3. **toneequal 0.001 ms, filmicrgb 0.000 ms, lx-grade 0.000 ms** in the `gpu_bench` chain: disabled stages in that
   bench, not dispatches. Not compared.
4. Full-resolution passes of 0.3 to 1.4 ms (exposure, sharpen, sigmoid, AgX, display) are plausible for about 24 M
   pixels on a 4090 (memory bound at roughly 0.4 to 1 TB/s). Not flagged.

## Commands

```
. C:\Dev\LUMINEXIS\tools\agent\quiet-run.ps1; $env:CARGO_BUILD_JOBS="8"
cd C:\Dev\LUMINEXIS\luminexis
cargo run -p lx-pipe --release --offline --example gpu_bench              # M10 full and fit1600, all four raws
cargo run -p lx-pipe --release --offline --example gpu_bench_rawside      # rawprepare, temperature, highlights, colorin
cargo run -p lx-pipe --release --offline --example gpu_bench_p444 -- C:\Users\tsmki\AppData\Local\Temp\lx-p444   # channelmixerrgb (M10 PGM dump)
cd C:\Dev\LUMINEXIS
C:/msys64/ucrt64/bin/python.exe -B bench/p470_gpu_twin_speed.py           # darktable timing, AgX pixel check via venv --compare
C:/dev/Chromascope/.venv/Scripts/python.exe -B bench/p470_gpu_twin_speed.py --compare
```

Driver: `bench/p470_gpu_twin_speed.py` (reuses `bench/dt_bench.py` `run_once`, `bench/make_xmp.py` `make_xmp`).
Raw outputs: `bench/work/logs/p470-gpu_bench.txt` (gpu_bench, all four raws), `bench/work/logs/p470-run.txt`
(darktable driver stdout), `bench/work/logs/p470-summary.json`, per-run `bench/work/logs/dt-p470-*.log`. The
gpu_bench_rawside and gpu_bench_p444 outputs were not saved to a file; their numbers are reproduced in the
"Raw numbers" section below.

## Raw numbers

### gpu_bench, M10 full (5976x3984), GPU p50/min ms

```
exposure slider (full chain from exposure)  wall p50/min 162.287/160.367  gpu p50/min 95.309/94.152
  exposure 0.818/0.815   toneequal 0.001   colorin 0.001   channelmixerrgb 0.001   sharpen 1.412/1.410
  colorequal 87.580/87.084   colorbalancergb 0.850/0.812   rgbcurve 0.805/0.804   basecurve 0.807/0.807
  sigmoid 1.002/0.807   agx 1.049/0.806   filmicrgb 0.000   lx-grade 0.000   display 0.532/0.485
sigmoid slider (sigmoid+agx+display)        wall p50/min 9.600/9.478   gpu p50/min 2.150/2.150
  sigmoid 0.813/0.811   agx 0.806/0.805   filmicrgb 0.000   lx-grade 0.000   display 0.532/0.532
colour touch (colorequal through display)   wall p50/min 159.826/158.186  gpu p50/min 91.808/90.871
  colorequal 87.244/86.306   colorbalancergb 0.811/0.809   ...   display 0.532/0.531
toneequal (EIGF, details=4) p50 5.495 ms
filmic recon=0 p50 7.808 ms; recon=1 p50 156.458 ms (not compared)
basecurve fusion=2 p50 20.006 ms (not compared)
untimed max abs  exposure 0.000e0  sigmoid 8.941e-7
```

The bench also runs D750 (6032x4032), Z6 II (6064x4040) and R6 (5496x3670). Their full-resolution rows are close to M10 for the GPU stages (exposure 0.82 to 0.83, sharpen 1.2 to 1.5,
colorequal 77 to 90 ms; the canon R6 frame is the smallest at 5496x3670). The
fit1600 rows are in `bench/work/logs/p470-gpu_bench.txt`.

### gpu_bench_rawside, M10 full, p50/min ms (synthetic inputs)

```
rawprepare 0.575/0.575   temperature 0.336/0.336   highlights clip 0.337/0.337
highlights opposed 4.557/4.318   colorin 11.250/10.814
```

### gpu_bench_p444, M10 full

```
highlights opposed real m10-full 5976x3984 clipped 1248775 (5.25%)  pipeline p50 14.786 ms  reduce p50 0.308 ms
channelmixerrgb m10-full 5976x3984 p50 18.174 ms
toneequal EIGF m10-full 5976x3984 p50 5.491 ms
```

### darktable 5.6.2, M10 full, `-d perf`, p50 / min over 5 runs (ms, device)

| module | default OCL on | default OCL off | AgX entry OCL on | AgX entry OCL off |
|---|---|---|---|---|
| rawprepare | 17.000 / 17 GPU | 4.000 / 4 CPU | 18.000 / 18 GPU | 4.000 / 4 CPU |
| temperature | 3.000 / 3 GPU | 5.000 / 4 CPU | 3.000 / 3 GPU | 4.000 / 4 CPU |
| highlights | 10.000 / 9 GPU | 45.000 / 35 CPU | 10.000 / 9 GPU | 47.000 / 47 CPU |
| colorin | 18.000 / 18 GPU | 42.000 / 39 CPU | 18.000 / 18 GPU | 42.000 / 41 CPU |
| channelmixerrgb | 36.000 / 35 GPU | 85.000 / 73 CPU | 35.000 / 35 GPU | 84.000 / 83 CPU |
| exposure | 17.000 / 17 GPU | 17.000 / 16 CPU | 17.000 / 17 GPU | 16.000 / 16 CPU |
| sigmoid | 17.000 / 17 GPU | 79.000 / 74 CPU | 17.000 / 16 GPU | 83.000 / 80 CPU |
| agx | not in history | not in history | 17.000 / 16 GPU | 304.000 / 296 CPU |
| colorout | 35.000 / 34 GPU | 55.000 / 52 CPU | 34.000 / 33 GPU | 55.000 / 54 CPU |

Wall per run: 6.2 to 6.6 s OCL on, 6.3 to 8.6 s OCL off. All 30 timed runs returned rc 0 and the module lines were
present in every run.

## darktable version line

`darktable 5.6.2`, Copyright (C) 2012-2026 Johannes Hanika and other contributors.

## Verification

- **Module ran (AgX):** `processed 'agx'` appeared in all 10 AgX timed runs (5 OCL on, 5 OCL off, plus warm-ups)
  and in none of the default-history runs (`agx_check=True` for all four configurations in the driver output).
- **Pixels (AgX changes output):** rep 0 outputs compared with `C:\dev\Chromascope\.venv\Scripts\python.exe` (tifffile, numpy):

  | comparison | pixels | differing pixels | differing values | max abs |
  |---|---:|---:|---:|---:|
  | AgX entry vs default, OpenCL | 23,808,384 | 23,808,384 | 71,425,139 | 0.262383 |
  | AgX entry vs default, CPU | 23,808,384 | 23,808,384 | 71,425,136 | 0.262383 |

  Every pixel differs, so AgX is not an identity for these settings.
- **Device check:** OpenCL-on runs report `GPU` for rawprepare, temperature, highlights, colorin, channelmixerrgb,
  exposure, sigmoid and AgX. OpenCL-off runs report `CPU` for all of them.
- **gpu_bench stages checked in code:** see the implausible-readings section above (no `set_colorin`,
  `set_channelmixerrgb`, `set_rawprepare` or `set_temperature` call in `gpu_bench`).

## Hash check (SHA-256, before and after, identical; no sidecar appeared)

| file | hash |
|---|---|
| `spikes/s3_oracle/fixtures/leica_m10.dng` (M10 original) | `26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e` |
| `bench/work/corpus/leica.dng` (M10 copy) | `26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e` |
| `C:/Dev/LUMINEXIS_data/corpus/nikon/Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF` | `f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665` |
| `C:/Dev/LUMINEXIS_data/corpus/nikon/Nikon_-_Z_6_2_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF` | `1b67d15817dbd4143a1f1089e2f09e319a2a2327c124e2643284509dd7621030` |
| `spikes/s3_oracle/fixtures/canon_r6.cr3` | `4775df76433b1e5844bc7a42b95d93efc8438c0a4cd9681e120e23fe3e3007e8` |
| `bench/work/corpus/d750.nef`, `z62.nef`, `canon.cr3` | match the originals above |

Hashed before the first run and again after the last run (driver for M10, `sha256sum` for the others). All values
match. The gpu_bench runs read only the `bench/work/corpus` copies. darktable runs used per-run copies under
`bench/work/tmp`, which were deleted after each run.

## Files

- `bench/p470_gpu_twin_speed.py` (new driver)
- `bench/work/xmp/p470_agx.xmp` (AgX entry, version 7, 144-byte default params)
- `bench/work/logs/p470-summary.json`, `bench/work/logs/p470-run.txt`, `bench/work/logs/p470-gpu_bench.txt`
- `bench/work/logs/dt-p470-*.log` (per-run darktable logs)
