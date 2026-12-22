# P7-14 result: four-colour Bayer Native path

## Done

Native Load, Library and edited thumbnails, Fit, Loupe and Export now succeed for four-colour Bayer files. The Native CPU prefix follows darktable 5.6.2:

- Highlights `commit_params` forces CLIP on `DT_IMAGE_4BAYER` (`highlights.c:1025–1029`). The Native mosaic recovery runs that CLIP path with four CFA planes.
- Demosaic defaults to VNG4 (`demosaic.c:1481–1482`). VNG keeps the original four-channel filter word and does not mix the two middle planes (`demosaicing/vng.c:184–199`). Native calls `vng_four_color_bayer`, which writes `[r, g1, b, g2]`.
- Demosaic then applies `dt_colorspaces_cygm_to_rgb` to the pixels and to `processed_maximum` (`demosaic.c:859–866`), using the four-plane camera matrix from `dt_colorspaces_conversion_matrices_rgb`. Native builds that matrix in `lx_camdata::four_color_camera_to_rgb`.
- Colorin defaults to linear Rec.2020 because demosaic already converted the four planes (`colorin.c:1894–1895`). Native colorin uses the built-in Rec.2020 profile for that case.
- Temperature keeps four white-balance coefficients (`temperature.c:1455`). Late D65 correction uses the same four-channel count.

`HEAD` `5a48b04` already contained this CPU path from P7-05 part 16. This task read the darktable sources, confirmed the Native wiring, scanned the corpus, proved Fit and full parity, exercised the worker routes, added `luminexis/crates/lx-pipe/tests/four_bayer.rs`, and ran the `lx-app` and `lx-pipe` suites.

The shared corpus at `C:\Dev\LUMINEXIS_data\corpus` holds 148 files. Native open succeeded on 140. Eight files returned the same decoder rejections as the shipped loader (Z 8, two compressed RAFs, two IIQ RawFormat 6, Lunar, ILCE-7M5, ILME-FX2). The only four-colour files are:

| File | Filters | CFA | Sensor |
| --- | --- | --- | --- |
| Nikon Coolpix E5700 NEF | `0xb4b4b4b4` | CYGM | 2576×1924 |
| Sony DSC-F828 SRF | `0x63636363` | RGBE | 3360×2460 |

Both worktree copies under `bench/work/fullcorpus` match those CFA words. Default history is Highlights CLIP (mode 0), demosaic VNG4 (method 2) and colorin linear Rec.2020 (type 4).

GPU: the Native Bayer graph requires a standard Bayer CFA, opposed Highlights and RCD. Four-colour defaults are CLIP and VNG4, so the graph returns `native GPU render requires standard Bayer CFA` and the Native CPU renderer produces the frame. Darktable itself sets `process_cl_ready = FALSE` for four-colour demosaic (`demosaic.c:1443–1446`) and temperature (`temperature.c:714–716`). The spec allows Native CPU fallback for this format. The GPU-request probe fell back to CPU and produced the same hashes as the CPU probe.

No Windows-only code or dependency was added.

## Verification

Commands ran from `C:\Dev\LUMINEXIS-bf5` with `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P7-14\target`, `CARGO_BUILD_JOBS=3`, `LX_THREADS=6`, `QT_QPA_PLATFORM=offscreen` and cargo `--offline`. GCC used `TMP`/`TEMP`/`TMPDIR` = `C:\Dev\LUMINEXIS-bf5\tmp-gcc` for those commands only. Native suites set `LX_TEST_RENDER_ENGINE=native`, `LX_DATA=D:\Dev-temp\luminexis\P7-14\lx-data` and `LX_TEST_SCRATCH=D:\Dev-temp\luminexis\P7-14\target\test-tmp`.

Pipeline probe hashes are BLAKE3 of the packed float frames. Native and the shipped Bridge produced identical hashes at Fit and full:

| File | Size | BLAKE3 |
| --- | --- | --- |
| E5700 Fit | 1599×1195 | `0de578ebad057cb5485b36efb6dd43ad957c0e55af10cae59a254377207ea4ba` |
| E5700 full | 2576×1924 | `b574f6eb83be613e14def4bc22c0e4bd2e55f129bdeb930544258acd26da5e98` |
| F828 Fit | 1600×1197 | `40807d3da60a17661bb5266511f2d6673b488464ee186fbb2c3818e4b3b62178` |
| F828 full | 3288×2460 | `d1df56b6685a7a27ae0dae2a011ec249211981f926f4d1d3a5656fc035e50d05` |

Max abs difference is 0. That is inside the perceptual rule (linear max abs ≤ 1e-5). One-worker and eight-worker Native prefix stage hashes matched. `four_colour_stock_renders_fit_and_full` opens both files, asserts `four_bayer`, renders Fit and full, checks those dimensions, and hashes the originals.

The Native worker route gate ran with `LX_TEST_FORBID_DTBRIDGE=1`, `LX_GPU=off`, `LX_FIT_PX=256` and `LX_NATIVE_ROUTE_MANIFEST_ONLY=1`. Load, Library thumbnail, edited Fit, edited thumbnail, Before, the four rendering-character tiles, Loupe and Export passed for both files.

```powershell
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test four_bayer -- --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --lib native_routes_never_call_bridge -- --nocapture --test-threads=1
$env:LX_TEST_RENDER_ENGINE = 'native'
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --tests --lib -- --test-threads=1
$env:P534_ORACLE_DIR = 'D:\Dev-temp\luminexis\P5-34\target\oracle'
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --tests --lib --no-fail-fast -- --test-threads=1
```

- `lx-app` Native: **120 passed**, 0 failed, 17 ignored, 52 targets.
- `lx-pipe`: **118 passed**, 0 failed, 22 ignored, 26 targets. `four_colour_stock_renders_fit_and_full` and `presence_twins_against_shipped_opencl` passed. The first combined suite stopped at `presence_twin` because `P534_ORACLE_DIR` was unset; the remaining `lx-pipe` tests then passed, and the full `lx-pipe` suite was rerun with the oracle directory set.

Original SHA-256 values matched before and after:

- E5700 `6EFEB5049CB4957F0586C47478CAED2C5CFDCE23EED6B65F5E65AB50AB7C1294` (worktree copy and `C:\Dev\LUMINEXIS_data\corpus`)
- F828 `07739F94BCAB0C7E198D418AC65172D0DCE04BB84A7683ECFFD0BFE4B32F6D79` (worktree copy and corpus)

The shared `luminexis/runtime/darktable/bin/dtbridge.dll` SHA-256 remained `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d` and was not rebuilt.

Logs: `D:\Dev-temp\luminexis\P7-14\lx-app-lx-pipe-suite-partial.log`, `D:\Dev-temp\luminexis\P7-14\lx-pipe-suite.log`, `D:\Dev-temp\luminexis\P7-14\out\scan-cfa.log`.

## Speed

Pipeline-probe times for the first Native and Bridge renders, in milliseconds. Darktable has no OpenCL path for four-colour demosaic, so the Bridge figures are the shipped CPU reference.

| File | Native | Bridge | Native vs Bridge |
| --- | ---: | ---: | --- |
| E5700 Fit 1599×1195 | 267.5 | 537.1 | 2.01× faster |
| E5700 full 2576×1924 | 307.0 | 698.6 | 2.28× faster |
| F828 Fit 1600×1197 | 343.7 | 639.8 | 1.86× faster |
| F828 full 3288×2460 | 502.3 | 708.6 | 1.41× faster |

A later Native GPU-request probe, which fell back to CPU, measured 328.2 / 437.6 ms on the E5700 and 493.1 / 673.6 ms on the F828. All Native times are below the Bridge times.

## Remaining

- **Four-colour GPU graph.** Native Fit and Loupe use the CPU renderer for these files. Blocker: the Native Bayer GPU graph requires standard Bayer, opposed Highlights and RCD; four-colour history is CLIP and VNG4; darktable has no OpenCL implementation for four-colour demosaic or temperature. The spec allows this CPU fallback.
- **Corpus decoder rejects.** Eight shared-corpus files still fail Native open with the shipped decoder errors listed above. Blocker: those files are outside the four-colour CFA set.

## Disk

Intermediate float dumps under `D:\Dev-temp\luminexis\P7-14\out\native` and `out\bridge` were deleted. Suite scratch and `tmp-gcc` were removed. The redirected `D:\Dev-temp\luminexis\P7-14\target` is **8,071,522,101 bytes (7.517 GiB)**. Scan and suite logs remain beside that directory.

## Proposed STATUS row

| Four-colour Bayer (CYGM / RGBE) | Native CPU matches the shipped darktable 5.6.2 frames bit for bit at Fit and full on the Nikon Coolpix E5700 and Sony DSC-F828, at 1 and 8 workers. Highlights CLIP, VNG4 with four independent CFA planes, and the CYGM/RGBE camera matrix follow `highlights.c`, `vng.c` and `demosaic.c`. Load, thumbnails, Fit, Loupe and Export succeed with the Bridge forbidden. | Native CPU fallback. Darktable has no OpenCL path for four-colour demosaic or temperature; the Native Bayer GPU graph requires standard Bayer, opposed Highlights and RCD. | Native first render 268 / 307 ms (E5700 Fit / full) and 344 / 502 ms (F828 Fit / full), against Bridge 537 / 699 ms and 640 / 709 ms. [P7-14](tasks/P7-14-result.md) |

## Proposed README text

Four-colour cameras such as the Nikon Coolpix E5700 and the Sony DSC-F828 open in Develop. Native rendering follows darktable's four-plane Highlights clipping, VNG4 demosaic and camera-to-RGB conversion, and the Fit and full frames match the shipped reference. These files use the Native CPU renderer.
