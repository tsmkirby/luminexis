# P4-73: darktable 5.6.2 per-module timing (highlights, flip, gamma, finalscale, crop), full resolution

Measurement only. No source file was edited; no git command was run. Driver: `bench/p473_dt_misc.py`.
Raws: `leica` (Leica M10 DNG, 5976 x 3984) and `sony` (Sony ILCE-7RM5 ARW, 9568 x 6376, 61 MP).
Timed from the `took X secs (Y CPU) ... processed '<module>' on <dev>` lines of `-d perf`. The clock is 1 ms.
Timed configurations: 1 warmup + 5 timed runs. Single runs are marked as such.

## Version

```
darktable 5.6.2
```

Binary: `C:\Users\tsmki\AppData\Local\Programs\darktable\bin\darktable-cli.exe`. OpenCL device in the GPU runs:
NVIDIA GeForce RTX 4090 (`NVIDIA CUDA`). `--disable-opencl` runs report `CPU` for every module.

## Command

```
cd C:\Dev\LUMINEXIS
C:/msys64/ucrt64/bin/python.exe -B bench/p473_dt_misc.py > bench/work/logs/p473-run.txt 2>&1
```

Per run: `darktable-cli <raw copy> <out.tif> --icc-type LIN_REC2020 --icc-intent RELATIVE_COLORIMETRIC --hq true
--apply-custom-presets false --core ... --conf write_sidecar_files=never --conf plugins/imageio/format/tiff/bpp=32
--conf plugins/imageio/format/tiff/compress=0 --conf opencl=TRUE|FALSE -d perf -d opencl [--disable-opencl]`.
The scaled runs add `--width 2048 --height 2048`.

Configurations:

| name | history | runs |
|---|---|---|
| default | no XMP: darktable's default history (highlights = inpaint opposed, clip 1.0) | leica, sony; OpenCL on and off; warmup + 5 |
| crop | `bench/work/xmp/p473_crop10.xmp`: one crop entry (modversion 3, 24-byte params cx 0.1, cy 0.1, cw 0.9, ch 0.9, ratio -1/-1), 10% off each edge. `auto_presets_applied=0`, so the raw defaults still apply. | leica, sony; OpenCL on and off; warmup + 5 |
| scaled | default, `--width 2048 --height 2048` | leica, sony; OpenCL on and off; **single run each, no warmup** |
| probe flip180 | `p473_flip180.xmp`: flip modversion 2, orientation 3 (180 degrees, dimensions unchanged) | leica, OpenCL on; **single run** |
| probe gamma | `p473_gamma.xmp`: gamma modversion 1, params gamma 1.0, linear 0.0 | leica, OpenCL on; **single run** |

## Results: ms per module, full resolution (p50 over 5 runs, min in brackets)

"not processed" means no `processed` line for that module in any of the 5 runs.

| raw | device | config | output px | highlights | flip | gamma | finalscale | crop |
|---|---|---|---|---:|---|---|---:|---:|
| leica | GPU (OpenCL) | default | 5976 x 3984 | 9 (9) | not processed | not processed | 16 (16) | - |
| leica | GPU (OpenCL) | crop 10% | 4780 x 3187 | 8 (8) | not processed | not processed | 10 (10) | 11 (11) |
| leica | CPU | default | 5976 x 3984 | 40 (35) | not processed | not processed | 16 (14) | - |
| leica | CPU | crop 10% | 4780 x 3187 | 31 (28) | not processed | not processed | 10 (9) | 11 (9) |
| sony | GPU (OpenCL) | default | 9568 x 6376 | 12 (12) | not processed | not processed | 39 (39) | - |
| sony | GPU (OpenCL) | crop 10% | 7654 x 5100 | 10 (10) | not processed | not processed | 25 (25) | 27 (25) |
| sony | CPU | default | 9568 x 6376 | 45 (40) | not processed | not processed | 37 (36) | - |
| sony | CPU | crop 10% | 7654 x 5100 | 38 (37) | not processed | not processed | 23 (23) | 28 (20) |

Per-run values (ms) are in `bench/work/logs/p473-summary.json`. The sony GPU default highlights run 0 was 30 ms; runs 1 to 4 were 12 ms, so the p50 is 12.

### Scaled export (`--width 2048 --height 2048`), single run each

| raw | device | output px | highlights | finalscale |
|---|---|---|---:|---:|
| leica | GPU | 2048 x 1365 | 9 | 5 |
| leica | CPU | 2048 x 1365 | 35 | 24 |
| sony | GPU | 2048 x 1364 | 12 | 9 |
| sony | CPU | 2048 x 1364 | 44 | 80 |

Only these four runs have a scaled finalscale line. The 1 ms clock and a single run make these less reliable than the
5-run numbers above. The sony CPU finalscale value of 80 ms is one sample and is well above its 5-run value (36 to 39 ms)
for the same module at full size.

### Probes (single run each, Leica, OpenCL on)

| probe | output px | modules logged | flip ms |
|---|---|---|---:|
| flip 180 (orientation 3) | 5976 x 3984 | highlights 9, flip 17 (GPU), finalscale 16 | 17 |
| gamma entry (gamma 1.0, linear 0.0) | 5976 x 3984 | highlights 9, finalscale 16 | - |

## Findings

1. **highlights (default).** Runs in every export at full size on both raws and both devices. The default entry was
   not changed; `-d perf` shows one `processed 'highlights'` line per run.
   The default-history highlights line is the same instance the no-XMP run uses (no extra XMP entry).
2. **Clipped pixels: not available.** The `-d perf` log does not report a clipped-pixel count, and the driver does not
   count them. This is not measured.
3. **flip.** Not processed in any default-history run (leica or sony, GPU or CPU). The log does not say why; the
   likely cause is that the default orientation is the identity for these files and the module is skipped, but this
   was not checked in the source. It is processed when a non-identity orientation is in the history (probe: 17 ms,
   GPU, 1 run). The default-run flip time is therefore "not processed", not 0 ms.
4. **gamma.** Not processed in any run, including the probe with an explicit gamma entry. The darktable source
   `spikes/s4_dt_build/src/src/iop/gamma.c:51` sets `IOP_FLAGS_HIDDEN` on the module, which is consistent with it
   never appearing in the export pipe. The task's premise (gamma runs in every export) does not hold for darktable
   5.6.2 export as logged here.
5. **finalscale.** Runs in every export, scaled or not. At full size it is a 1:1 copy/crop (`resample_cl ... 1:1
   copy/crop`), which costs 16 ms (leica) and 39 ms (sony) on GPU. The task asked for a scaled export to get a
   finalscale line; the full-size runs already have one, and the scaled export adds the resample cost.
6. **crop.** Runs when its entry is present and changes the output: 5976 x 3984 becomes 4780 x 3187 (leica), and
   9568 x 6376 becomes 7654 x 5100 (sony), i.e. 0.8 x in each dimension as set. The crop module logs one line per
   run (5 of 5), so the crop timing is the crop line. Crop does not add cost to the rest of the pipe in these
   numbers: highlights and finalscale are lower on the cropped runs because their input is smaller.

## Verification

- Each reported module appears in `-d perf` for the runs in the table: highlights 5/5 in every timed config;
  finalscale 5/5 in every timed config; crop 5/5 in every crop config. Flip and gamma: 0/5 in default and crop runs.
- Every timed and scaled run returned rc 0 and wrote one TIFF. Output dimensions are listed above and checked
  against the crop expectation (0.8 x each dimension) and the scaled bounding box (2048 on the long edge).
- Device: GPU runs logged `GPU` for each module; `--disable-opencl` runs logged `CPU` for each module.
- The driver checks the log for each run: `processed` lines are parsed from the same log file as the table.

## Hash check

| file | before | after |
|---|---|---|
| `spikes/s3_oracle/fixtures/leica_m10.dng` (original, Leica) | 26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e | 26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e |
| `C:\Dev\LUMINEXIS_data\corpus\sony\Sony_-_ILCE-7RM5_-_14bit_14bit_compressed_(3_2).ARW` (original, Sony, read-only) | 92d962578abe59f686ae57016e87d5f81e03f17404bd1959aa9628bd5a52ca91 | 92d962578abe59f686ae57016e87d5f81e03f17404bd1959aa9628bd5a52ca91 |

- The Leica working copy `bench/work/corpus/leica.dng` hashed to the original's value before the run (26be5e...). It was
  not re-hashed after the run; it was copied from, not written to.
- The Sony raw was copied to `bench/work/tmp/p473-sony/corpus/sony.arw`, its hash matched the original before any run,
  and the copy was deleted at the end of the driver (`sony copy deleted: True`). Each run used its own temporary copy
  of the raw, which `dt_bench.run_once` deleted.
- No sidecar was written next to either original: the directory listings of `spikes/s3_oracle/fixtures/` and
  `C:\Dev\LUMINEXIS_data\corpus\sony\` were the same before and after the run.

## Files

- Driver: `C:\Dev\LUMINEXIS\bench\p473_dt_misc.py`
- Log: `C:\Dev\LUMINEXIS\bench\work\logs\p473-run.txt`
- Summary JSON (per run ms, per module, dims, hashes): `C:\Dev\LUMINEXIS\bench\work\logs\p473-summary.json`
- Per-run darktable logs: `C:\Dev\LUMINEXIS\bench\work\logs\dt-p473-*.log`
- XMPs: `C:\Dev\LUMINEXIS\bench\work\xmp\p473_crop10.xmp`, `p473_flip180.xmp`, `p473_gamma.xmp`
