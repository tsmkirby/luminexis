# P8-07 result

**Closed for the two visible CR3 bugs.** Canon EOS R6 Mark III CR3 files now Fit-render as photographs, and Canon PowerShot V1 C-RAW loads with a camera matrix. Native mosaics still match the shipped LibRaw archives. Shipped darktable 5.6.2 does not render either camera correctly, so Fit parity against that 5.6.2 oracle is not available for those two bodies.

Worktree `C:\Dev\LUMINEXIS-cr3fix`, branch `p807-cr3-fix`, from main `7e49fdf`. Cargo used `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P8-07\target`, `--offline`, `CARGO_BUILD_JOBS=3`, and `LX_THREADS=6`. Rendering was offscreen. The shared `dtbridge.dll` was not rebuilt.

## Root causes

Native CR3 decode goes through `lx-libraw`, not RawSpeed. `ports/lx-rawspeed/data/cameras.xml` already marks both cameras `supported="no"`.

1. **EOS R6 Mark III almost white.** ColorData records of length 3778/3973 were always read with ColorData 11 offsets. R6 Mark III writes SubVer 66. Later LibRaw `src/metadata/canon.cpp` uses the ColorData 12 black/white offsets for SubVer 65/66 (`black 0x290`, `white` at `black+4`) and a 2-byte Flash WB skip (word offset 25). The old reader produced `linear_max` 170, so `decode_cr3` treated white as 170 and the frame clipped. After the fix: SubVer 66, black 512, white 13995.
2. **PowerShot V1 `missing camera input profile matrix`.** V1 writes SubVer 65 on the same 3778 record, so white was 144 and the frame crushed. The shipped LibRaw tables also have no V1 calibration, so `cam_xyz` stayed zero and `raw_prefix/color.rs` rejected the file. After the fix: SubVer 65, black 512, white 13036, and the LibRaw 202611 V1 matrix.
3. **R6 Mark III identity.** Prefix `"EOS R6 Mark III"` previously matched `"EOS R6 Mark II"`. The Mark III calibration is now listed first, with Canon ID `0x80000518`.

The task text said shipped darktable 5.6.2 renders both files correctly. Measured 5.6.2 Fit (`--hq false`, LIN_REC2020, 1600) is degenerate: R6 Mark III RAW mean 0.99814, CRAW mean 0.99813, V1 mean 0.00015. The 5.6.2 LibRaw in that build still uses the old 3778 offsets and has no R6 Mark III / V1 matrices.

## Fix

- `ports/lx-libraw/src/decoders/cr3/metadata/color.rs`: SubVer 65/66 on counts 3778/3973 use ColorData 12 black/white offsets and Flash WB index 25. Other 3778/3973 files keep the old offsets.
- `ports/lx-libraw/src/decoders/cr3/metadata/tables.rs`: IDs and matrices for PowerShot V1, EOS R50 V, and EOS R6 Mark III.
- `luminexis/crates/lx-camdata/src/tables.rs`: the same aliases, Adobe/LibRaw matrices, and Canon IDs.
- `docs/THIRD_PARTY.md`: later LibRaw ColorData and camera rows, same LGPL/CDDL.
- `luminexis/crates/lx-pipe/tests/cr3_p807.rs`: load + Fit for R6 Mark III RAW, R6 Mark III CRAW, and V1 CRAW, plus Fit of the other corpus CR3 files against darktable 5.6.2.
- `luminexis/crates/lx-pipe/tests/rawspeed_inputs.rs`: R6 Mark III still matches shipped mosaic, crop, and white balance. Black/white are checked against the corrected ColorData values 512/13995, because the 5.6.2 loader still reports the old wrong levels.

No Windows-only code or dependency was added.

## Verification

```powershell
$env:CARGO_TARGET_DIR = 'D:\Dev-temp\luminexis\P8-07\target'
$env:CARGO_BUILD_JOBS = '3'
$env:LX_THREADS = '6'
$env:P534_ORACLE_DIR = 'D:\Dev-temp\luminexis\P5-34\target\oracle'
cargo test --offline --release --manifest-path ports/lx-libraw/Cargo.toml
# 5 passed
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test cr3_p807 -- --nocapture --test-threads=1
# 4 passed
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --no-fail-fast -- --test-threads=1
# 124 passed, 0 failed, 22 ignored
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --tests --lib --no-fail-fast -- --test-threads=1
# 133 passed, 0 failed, 17 ignored
C:/msys64/ucrt64/bin/python.exe C:/Dev/LUMINEXIS-cr3fix/ports/lx-libraw/oracle/compare_corpus.py sensor libraw/cr3 fujifilm hasselblad nikon sony rawspeed/canon rawspeed/dng rawspeed/fujifilm rawspeed/nikon rawspeed/olympus rawspeed/other rawspeed/panasonic rawspeed/pentax rawspeed/samsung-phaseone rawspeed/sony --archive-dir D:/Dev-temp/luminexis/P8-07/libraw-oracle --native D:/Dev-temp/luminexis/P8-07/target/release/examples/sensor.exe --work-directory D:/Dev-temp/luminexis/P8-07/libraw-112 --discard-failed-dumps --expect-sensor-open-unsupported "Sony_-_ILCE-7M5_-_14bit_(3_2).ARW" --expect-sensor-unpack-unsupported "Nikon_-_Z_8_-_8bit_8bit_compressed_(3x2).NEF"
# 112/112 matched (native, sensor)
```

`panic_writes_a_local_crash_report` re-enters a child that panics on purpose. That child exits non-zero after writing the report; the parent then passes. The suite total counts the parent.

Native Fit, 1600-wide, linear:

| File | Native min / max / mean | darktable 5.6.2 Fit mean |
| --- | --- | --- |
| EOS R6 Mark III RAW | 0.00010 / 0.86715 / 0.13569 | 0.99814 |
| EOS R6 Mark III CRAW | 0.00006 / 0.86978 / 0.13689 | 0.99813 |
| PowerShot V1 CRAW | 0.00015 / 0.55815 / 0.30322 | 0.00015 |

Other corpus CR3 Fit against darktable 5.6.2 `--hq false`:

| File | Full-frame max abs | Interior 8 px max abs |
| --- | ---: | ---: |
| EOS 250D C-RAW | 0 | 0 |
| EOS R5 RAW 1.6 crop | 0 | 0 |
| PowerShot SX70 HS C-RAW 1:1 | 8.344650e-7 | 8.344650e-7 |
| PowerShot SX70 HS C-RAW 16:9 | 9.536743e-7 | 9.536743e-7 |
| PowerShot SX70 HS C-RAW 3:2 | 1.072884e-6 | 1.072884e-6 |
| PowerShot SX70 HS C-RAW 4:3 | 1.013279e-6 | 7.152557e-7 |
| PowerShot SX70 HS RAW 1:1 / 16:9 / 3:2 / 4:3 | 0 | 0 |
| EOS-1D X Mark III | 0 | 0 |
| EOS R | 0 | 0 |
| EOS R5 | 0 | 0 |
| EOS R5 Mark II CRAW | 5.825877e-3 | 0 |
| EOS R6 | 0 | 0 |
| EOS R6 Mark II | 7.748604e-7 | 7.748604e-7 |
| EOS RP | 1.965605e-1 | 0 |

R5 Mark II and RP differences sit on the right edge. Interiors are inside the 1e-5 perceptual gate. Those two bodies were not part of this ColorData change.

Original SHA-256 values matched before and after every run that read the corpus:

| File | SHA-256 |
| --- | --- |
| EOS R6 Mark III RAW | `1f533686b2230817dac98266a6cc8ffd960413c109965768b7efc05cc1ca96eb` |
| EOS R6 Mark III CRAW | `7e1a5d84297a52853b0bbe5a5c03a5d4f5b93e00b7020271523240f9cabfe50e` |
| PowerShot V1 CRAW | `0a0abfd81b3a34fa513ac8ed24c809275160d65b07e892c2eb4353b77c535a31` |
| EOS 250D C-RAW | `7ece52df8b7ed868e6c6096e6a28f807694768cc045383c541e9707f1a669a5d` |
| EOS R5 Mark II CRAW | `6a597497776a6abbfab8fcf12d0086ac7a3f8afea2879d61accf6bbf48d357d7` |

The 112-file gate median process wall was 0.134 s native and 0.153 s raw at 1 worker, and 0.092 s native and 0.103 s raw at 8 workers.

## Speed

Native times are `raw_input::open` plus `render_stock` Fit at 1600, `LX_THREADS=6`, median of 5 after one warmup. Darktable times are `darktable-cli` Fit `--hq false` process wall, median of 3 after one warmup, OpenCL off. Sensor unpack is native `sensor.exe` at 8 workers, median of 3.

| File | Native open + Fit | darktable-cli Fit | Native sensor unpack 8 workers |
| --- | ---: | ---: | ---: |
| EOS R6 Mark III RAW | 345.5 ms | 1628.7 ms | 62.5 ms |
| EOS R6 Mark III CRAW | 358.3 ms | 1591.2 ms | 57.5 ms |
| PowerShot V1 CRAW | 556.3 ms | 1689.4 ms | 99.5 ms |

Native Fit is faster than the 5.6.2 CLI on all three files. The CLI times include process start. 5.6.2 Fit of these three files is not a usable picture, so the CLI time is a process-cost comparison only.

From the 112-file run, R6 Mark III CRAW unpack was 28.9 ms native vs 28.0 ms archive at 8 workers; R6 Mark III RAW was 32.0 ms vs 25.9 ms.

## Remaining items

- **Fit parity against shipped darktable 5.6.2 is unavailable for R6 Mark III and PowerShot V1.** Blocker: that oracle still misreads ColorData SubVer 65/66 and has no matrices for these cameras, so its Fit is almost white or almost black. Native Fit is photographic. A later darktable/LibRaw that already carries the SubVer 65/66 offsets would be the first usable Fit oracle.
- **EOS R5 Mark II CRAW and EOS RP Fit differ from 5.6.2 on the right edge.** Full-frame max abs 5.825877e-3 and 1.965605e-1; interior 0. Blocker: pre-existing edge behaviour on those files; this task did not change their ColorData path.
- **R6 Mark III RAW 8-worker unpack is 32.0 ms native vs 25.9 ms archive on this run.** Blocker: single-tile C-RAW/RAW scaling already recorded in P7-16; 16-worker and best-of-8-and-16 gates were closed there. This task did not change unpack.

## Disk

Generated outputs stayed under `D:\Dev-temp\luminexis\P8-07`. Scratch Fit copies, test temp, and the copied rotatepixels captures under the worktree `target/` were deleted. Final sizes: `D:\Dev-temp\luminexis\P8-07\target` **8,278,462,187 bytes (7.71 GB)**; task directory **8,366,055,407 bytes (7.79 GB)**.

## Proposed STATUS row

| P8-07 | CR3 EOS R6 Mark III and PowerShot V1 | ColorData SubVer 65/66 now uses the later LibRaw black/white offsets, and both cameras have identity and matrices. R6 Mark III Fit is photographic (mean 0.136); V1 C-RAW loads and Fit-renders (mean 0.303). Other corpus CR3 interiors match darktable 5.6.2 within 1e-5. LibRaw 112/112 exact. `lx-pipe` 124 passed; `lx-app` 133 passed. Shipped 5.6.2 still misreads these two cameras. [P8-07](tasks/P8-07-result.md) |

## Proposed README text

Canon EOS R6 Mark III CR3 files now open and develop as photographs instead of an almost white frame. Canon PowerShot V1 C-RAW files load with the camera colour matrix and render. Other Canon CR3 files in the test set still match darktable.
