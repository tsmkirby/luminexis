# P4-69: darktable 5.6.2 colorin / colorout timing on the lcms2 paths, full resolution

Modules: `colorin` (input profile) and `colorout` (output profile), each on the **lcms2 transform path**
(instead of darktable's built-in matrix fast path), at full resolution (`--hq true`, no `--width/--height`).
Corpus raws: `leica` (Leica M10 DNG, 3984 x 5976) and `sony` (Sony ILCE-7RM5 ARW, 61 MP, 6376 x 9568).
1 warmup + 5 timed runs per configuration and device. The number reported is the
`took X secs ... processed 'colorin'|'colorout' on <dev>` line of `-d perf`; 1 ms resolution.

## Version

```
darktable 5.6.2 [windows]
```

Binary: `C:\Users\tsmki\AppData\Local\Programs\darktable\bin\darktable-cli.exe`. Source read for the
lcms2 paths: `spikes/s4_dt_build/src/src/iop/colorout.c` (`_transform_lcms`, `reload_defaults`-era
transform setup around lines 480-770), `spikes/s4_dt_build/src/src/iop/colorin.c` (`commit_params`,
lines 1245-1560), `spikes/s4_dt_build/src/src/cli/main.c` (`--icc-type` / `--icc-file`),
`spikes/s4_dt_build/src/src/common/colorspaces.c` (profile lists, `ui_last/color/*`).

## Configurations

| name | colorin | colorout | other | driver |
|---|---|---|---|---|
| base | default (camera matrix, `ENHANCED_MATRIX`) | `--icc-type LIN_REC2020` (built-in matrix) | none | reference |
| out-lut | default | `--icc-type FILE --icc-file .../color/out/v4.icc` | none | (a) |
| in-lut | XMP `colorin` v7: type `FILE`, `v2.icc` | matrix (as base) | none | (e) |
| in-out-lut | as in-lut | as out-lut | none | (a)+(e) |
| softproof | as base | as out-lut | `ui_last/color/mode=1`, proof `v2.icc` | (b) |
| gamutcheck | as base | as out-lut | `ui_last/color/mode=2` | (c) |

Every run sets `ui_last/color/mode`, `softproof_type` and `softproof_filename` explicitly, so the persisted
config in `bench/work/cfg/p469/darktablerc` cannot leak between configurations.

**BPC (d): not measured.** darktable 5.6.2 exposes no black-point-compensation control for colorout. The
only BPC flag is `cmsFLAGS_BLACKPOINTCOMPENSATION`, set inside the soft-proof branch (`colorout.c` line 691,
with a `TODO` that says it should be user-configurable). That branch is not reachable in export (see below),
so there is no BPC on/off to time.

## Profiles used

All three are the fixtures in `C:\Dev\LUMINEXIS-color\bench\p469_icc\lcms2-fixtures` (read-only originals;
copied into `bench/work/cfg/p469/color/in/` and `.../color/out/`). Inspected with a header/tag reader:

| file | class | colour space / PCS | tags | path it takes |
|---|---|---|---|---|
| `v4.icc` | prtr | RGB / Lab | A2B0 `mAB`, B2A0 `mBA` | output LUT (colorout) |
| `v2.icc` | prtr | RGB / Lab | A2B0 `mft2`, B2A0 `mft2` | input LUT (colorin); proof LUT (softproof) |
| `srgb.icc`, `adobe.icc`, `rec2020.icc`, `lifted.icc`, `proof.icc` | mntr | RGB / XYZ | rXYZ/gXYZ/bXYZ + TRC | matrix (not used here) |

These are test fixtures, not production profiles. Their LUT sizes drive the cost, so the ms figures are for
these profiles and not a general statement about "LUT profiles".

## Results (ms, p50 over 5 timed runs; min in brackets)

Device column is the `on <dev>` field of the module's `-d perf` line, which is what ran the module.

### leica (3984 x 5976)

| config | OpenCL | colorin ms | colorin device | colorout ms | colorout device |
|---|---|---:|---|---:|---|
| base | on | 20 (20) | GPU | 38 (37) | GPU |
| base | off | 46 (41) | CPU | 61 (56) | CPU |
| out-lut | on | 20 (19) | GPU | 249 (239) | CPU |
| out-lut | off | 41 (39) | CPU | 167 (155) | CPU |
| in-lut | on | 292 (288) | CPU | 38 (37) | GPU |
| in-lut | off | 220 (202) | CPU | 66 (55) | CPU |
| in-out-lut | on | 287 (284) | CPU | 228 (207) | CPU |
| in-out-lut | off | 245 (243) | CPU | 210 (203) | CPU |
| softproof | on | 20 (19) | GPU | 248 (234) | CPU |
| softproof | off | 53 (40) | CPU | 208 (166) | CPU |
| gamutcheck | on | 21 (20) | GPU | 256 (237) | CPU |
| gamutcheck | off | 45 (43) | CPU | 173 (161) | CPU |

### sony (6376 x 9568, 61 MP)

| config | OpenCL | colorin ms | colorin device | colorout ms | colorout device |
|---|---|---:|---|---:|---|
| base | on | 44 (42) | GPU | 82 (80) | GPU |
| base | off | 120 (94) | CPU | 162 (128) | CPU |
| out-lut | on | 44 (41) | GPU | 663 (589) | CPU |
| out-lut | off | 92 (91) | CPU | 398 (385) | CPU |
| in-lut | on | 667 (655) | CPU | 84 (82) | GPU |
| in-lut | off | 512 (459) | CPU | 140 (127) | CPU |
| in-out-lut | on | 666 (628) | CPU | 506 (488) | CPU |
| in-out-lut | off | 504 (437) | CPU | 421 (370) | CPU |
| softproof | on | 41 (41) | GPU | 583 (554) | CPU |
| softproof | off | 92 (86) | CPU | 402 (386) | CPU |
| gamutcheck | on | 41 (40) | GPU | 535 (524) | CPU |
| gamutcheck | off | 93 (88) | CPU | 384 (377) | CPU |

Reading the table:
- **The lcms2 LUT paths run on the CPU in both OpenCL states.** Colorout with the LUT output is CPU-only
  (`process_cl_ready = FALSE`, `colorout.c`), and so is colorin with the LUT input (`colorin.c` lines 1472, 1498, 1541).
  The OpenCL on/off columns for those are therefore two CPU timings, and the difference is run-to-run and
  thread-scheduling noise plus the GPU-side work of the other module.
- **Matrix colorout is the fast path**: 38 ms (Leica) and 82 ms (Sony) on the GPU, 61 / 162 ms on the CPU.
- The LUT output is about 6.5x (Leica, GPU base 38 ms vs CPU out-lut 249 ms) to 8x (Sony, 82 vs 663 ms)
  slower than the matrix output on the device the matrix path used. The LUT input is about 15x the default colorin
  with OpenCL on (colorin moves from GPU to CPU: Leica 20 to 292 ms, Sony 44 to 667 ms) and about 4.3x to 4.8x
  with OpenCL off (CPU to CPU: Leica 46 to 220 ms, Sony 120 to 512 ms).
- In-LUT with OpenCL on is slower than with OpenCL off (Sony 667 vs 512 ms). Not investigated; same direction
  as the toneequal finding in P4-67.

### Soft proof (b) and gamut check (c): not lcms2 paths in export

**The `softproof` and `gamutcheck` rows are not measurements of soft proofing or gamut checking.** Their pixel
output is bit-identical to `out-lut` at every pixel (table below), so darktable did not enable the proofing
transform. The rows time the same LUT output path as `out-lut`, with the proof and mode settings present in the
config and ignored.

Cause, from the source: `colorout.c` line 571 (in the transform setup, `commit_params`-side):

```
d->mode = dt_pipe_is_full(pipe) ? darktable.color_profiles->mode : DT_PROFILE_NORMAL;
```

`dt_pipe_is_full` tests `DT_DEV_PIXELPIPE_FULL`. The export pipe is created as `DT_DEV_PIXELPIPE_EXPORT`
only (`develop/pixelpipe_hb.c:205`), so `mode` is forced to `DT_PROFILE_NORMAL` and the soft-proof branch
(`cmsFLAGS_SOFTPROOFING`, BPC) and the gamut-check flag are never set. Consequently no configuration in
darktable-cli export can take the lcms2 proofing path. Verified by pixel comparison below, not only by reading
the source.

## Verification

### Module ran

Every timed run logged exactly one `processed 'colorout'` line and one `processed 'colorin'` line (the
`module lines ok` column of the sweep summary is True for all 24 leica/sony device rows). The device recorded
in each row is the one darktable reported. Samples: `bench/work/logs/p469-samples.jsonl` (includes the warmup
runs, which are excluded from the table).

### Pixel differences (rep 0 TIFFs, float32 RGB, decoded with `C:\dev\Chromascope\.venv\Scripts\python.exe`, tifffile + numpy)

Same device only, as in P4-67.

| raw | device | comparison | differing pixels | of | differing values | max abs |
|---|---|---|---:|---:|---:|---:|
| leica | OpenCL on | out-lut vs base | 23,808,384 | 23,808,384 | 71,425,146 | 0.556 |
| leica | OpenCL on | in-lut vs base | 23,808,384 | 23,808,384 | 71,425,152 | 0.827 |
| leica | OpenCL on | in-out-lut vs base | 23,808,384 | 23,808,384 | 71,425,149 | 0.643 |
| leica | OpenCL on | softproof vs base | 23,808,384 | 23,808,384 | 71,425,146 | 0.556 |
| leica | OpenCL on | gamutcheck vs base | 23,808,384 | 23,808,384 | 71,425,146 | 0.556 |
| leica | OpenCL on | **softproof vs out-lut** | **0** | 23,808,384 | **0** | **0** |
| leica | OpenCL on | **gamutcheck vs out-lut** | **0** | 23,808,384 | **0** | **0** |
| leica | OpenCL off | out-lut vs base | 23,808,384 | 23,808,384 | 71,425,150 | 0.556 |
| leica | OpenCL off | in-lut vs base | 23,808,384 | 23,808,384 | 71,425,152 | 0.827 |
| leica | OpenCL off | in-out-lut vs base | 23,808,384 | 23,808,384 | 71,425,149 | 0.643 |
| leica | OpenCL off | softproof vs base | 23,808,384 | 23,808,384 | 71,425,150 | 0.556 |
| leica | OpenCL off | gamutcheck vs base | 23,808,384 | 23,808,384 | 71,425,150 | 0.556 |
| leica | OpenCL off | **softproof vs out-lut** | **0** | 23,808,384 | **0** | **0** |
| leica | OpenCL off | **gamutcheck vs out-lut** | **0** | 23,808,384 | **0** | **0** |
| sony | OpenCL on | out-lut vs base | 61,005,568 | 61,005,568 | 183,016,690 | 0.558 |
| sony | OpenCL on | in-lut vs base | 61,005,568 | 61,005,568 | 183,016,704 | 0.738 |
| sony | OpenCL on | in-out-lut vs base | 61,005,568 | 61,005,568 | 183,016,700 | 0.631 |
| sony | OpenCL on | softproof vs base | 61,005,568 | 61,005,568 | 183,016,690 | 0.558 |
| sony | OpenCL on | gamutcheck vs base | 61,005,568 | 61,005,568 | 183,016,690 | 0.558 |
| sony | OpenCL on | **softproof vs out-lut** | **0** | 61,005,568 | **0** | **0** |
| sony | OpenCL on | **gamutcheck vs out-lut** | **0** | 61,005,568 | **0** | **0** |
| sony | OpenCL off | out-lut vs base | 61,005,568 | 61,005,568 | 183,016,696 | 0.558 |
| sony | OpenCL off | in-lut vs base | 61,005,568 | 61,005,568 | 183,016,704 | 0.738 |
| sony | OpenCL off | in-out-lut vs base | 61,005,568 | 61,005,568 | 183,016,700 | 0.631 |
| sony | OpenCL off | softproof vs base | 61,005,568 | 61,005,568 | 183,016,696 | 0.558 |
| sony | OpenCL off | gamutcheck vs base | 61,005,568 | 61,005,568 | 183,016,696 | 0.558 |
| sony | OpenCL off | **softproof vs out-lut** | **0** | 61,005,568 | **0** | **0** |
| sony | OpenCL off | **gamutcheck vs out-lut** | **0** | 61,005,568 | **0** | **0** |

What this shows:
- Each LUT configuration produces different pixels from the matrix default at every pixel. So lcms2 was used for
  colorout (out-lut) and colorin (in-lut) rather than the matrix fast path.
- Soft proof and gamut check do not change the output relative to out-lut, on either raw or device. Consistent
  with the export pipe not being a full pipe (see above).

Note that the `in-lut` difference from base is not only colorin: base uses the camera matrix for colorin, the LUT
input replaces it, so the in-lut vs base difference is the input profile's effect.

## Hash check

Originals (read-only, never opened for write):

| file | before | after |
|---|---|---|
| `spikes/s3_oracle/fixtures/leica_m10.dng` (corpus copy `bench/work/corpus/leica.dng`) | 26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e | 26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e |
| `C:\Dev\LUMINEXIS_data\corpus\sony\Sony_-_ILCE-7RM5_-_14bit_14bit_compressed_(3_2).ARW` (staged copy `bench/work/tmp/p469-sony-stage.ARW`) | 92d962578abe59f686ae57016e87d5f81e03f17404bd1959aa9628bd5a52ca91 | 92d962578abe59f686ae57016e87d5f81e03f17404bd1959aa9628bd5a52ca91 |

Both match the manifest / `bench/work/corpus` values. Runs used fresh per-run copies in `bench/work/tmp/`, deleted
after each run. The staged Sony copy was deleted at the end (`staged sony copy deleted: True`). Rep 0 TIFFs were
kept only for the pixel checks and deleted after each raw/device pair. No sidecar was written next to any original
(`write_sidecar_files=never`). Hash record: `bench/work/logs/p469-hashes.json`.

## Not measured, and why

- **(b) soft proof** and **(c) gamut check** cannot be made to use the lcms2 proofing path in darktable-cli export
  (see above). The rows labelled `softproof` and `gamutcheck` are identical to `out-lut` and are not soft-proof
  or gamut-check costs. Measuring them needs the display pipe (GUI), which is out of scope here (no GUI windows).
- **(d) BPC on/off**: not exposed by darktable 5.6.2 for colorout; only hard-coded inside the unreachable
  soft-proof branch.

## Caveats

- The `darktable-cli.exe` binary is the installed 5.6.2. The source read is `spikes/s4_dt_build/src`. The pixel
  results match what that source predicts, but binary-to-source identity was not checked separately.
- ms figures are from `-d perf` at 1 ms resolution. Sony module times are 0.4-0.7 s, so the 1 ms quantisation is
  under 0.2%.
- The profiles are fixtures; LUT size and interpolation dominate the LUT cost, and the numbers do not transfer to
  other LUT profiles without measuring them.

## Commands

```
C:/msys64/ucrt64/bin/python.exe -B bench/p469_dt_icc.py --raw leica --raw sony   # full sweep (background, ~1.5 h)
C:/msys64/ucrt64/bin/python.exe -B bench/p469_dt_icc.py --raw leica --reps 1 --warm 0   # smoke test (used before the sweep)
C:/dev/Chromascope/.venv/Scripts/python.exe -B bench/p469_dt_icc.py --compare A.tif B.tif   # invoked by the driver
```

Driver: `bench/p469_dt_icc.py`. It reuses `bench/dt_bench.py` (binary path, `-d perf` regexes, TIFF header reader)
and `bench/make_xmp.py` (XMP envelope). Config: `bench/work/cfg/p469/`. XMP for in-lut: `bench/work/xmp/p469_colorin_lut.xmp`.
Logs: `bench/work/logs/p469-run.txt` (driver output), `dt-p469-<raw>-<config>-<dev>-<rep>.log` (per run),
`p469-samples.jsonl`, `p469-compare.jsonl`, `p469-hashes.json`.

No source file was edited. `bench/dt_bench.py`, `bench/make_xmp.py` and `docs/` (other than this file) were not changed.
No git command was run.
