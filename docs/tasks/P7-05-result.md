# P7-05 Native pipeline, part 8

The CPU native graph accepts masked duplicate instances through a public history API. All 13 of the 23 residual export sources that the pinned darktable build could export also produce all seven native encodings. The pinned loader rejects the other 10. Native promotion remains gated by throughput and the remaining GPU qualification work.

## Per-instance masks

- `History::add_masked_instance` returns a stable operation and multi-priority key. It inserts immediately after the base, following darktable's interactive duplicate order. A mask snapshot and module parameters can be committed with the creation row. `set_instance_param` edits the selected key and preserves its blend. Cursor undo disables extras whose creation row is outside the active history.
- The CPU graph shares one mask transport across camera RGB and working-color stages. It blends each instance after processing and carries the blend color space forward. The public guide includes a drawn-mask example and explains local white balance through Color Calibration. The shipped Temperature module has the single-instance flag.
- The frame gate covers Exposure, Tone Equalizer, Color Equalizer, Color Calibration with both channel gains and custom CAT16 white balance, RGB Curve, Color Balance RGB, profiled denoise, and both local contrast modes. Generated XMP and packed-frame hashes stay under `target/p705/mask-instance-oracle`. The oracle reports a darktable worker count, OpenMP maximum and OpenMP limit of one for every reference.
- The first denoise Fit trace matched the entire packed demosaic input and diverged before blending. The shipped wavelet caller multiplies strength by ROI scale before the Y0U0V0 strength factor. At the Canon Fit scale, the prior order rounded to `3f68e58c` and the shipped order rounded to `3f68e58b`. The full-size comparison already matched. The corrected Fit trace, the packed returned Fit and full frames, and the frame dimensions match at one and eight workers.

## Residual export audit

The S4 5.6.2 CLI rendered a high-quality linear Rec.2020 TIFF bounded to 2048 pixels for each exportable source. All 23 results and hashes are in `target/p705/p8-export/oracle.csv`. Native encoded comparisons used the existing P6-07 limits on the archived files.

| Corpus ID | Source | Former native failure | Result |
| --- | --- | --- | --- |
| 009 | Nikon Z 8, 8-bit compressed NEF | Decoder rejection, ByteStream bounds | S4 rejects the same read. |
| 013 | Canon ELPH 180 CHDK CRW | No RAW decoder selected | S4 also finds no decoder. |
| 014 | Canon EOS 50D mRAW | Filterless RGB required a mosaic | Seven exports. All five archive pairs pass, including float TIFF at `5.9604645e-7`. |
| 015 | Canon EOS 5D Mark III mRAW | Filterless RGB required a mosaic | Seven exports. Four archive pairs are exact. |
| 017 | Canon EOS 6D sRAW | Filterless RGB required a mosaic | Seven exports. Four archive pairs are exact. |
| 019 | Canon PowerShot A640 CHDK | Missing as-shot white balance | Seven exports. Four archive pairs are exact. |
| 021 | Canon PowerShot SX220 HS CRW | Missing as-shot white balance | Seven exports. Four archive pairs are exact. |
| 028 | OnePlus One DNG | Flip before Color Input | Seven exports. Four archive pairs are exact. |
| 031 | Samsung SM-G950U DNG | Flip before Color Input | Seven exports. Four archive pairs are exact. |
| 032 | Fujifilm FinePix S2Pro RAF | Diagonal sensor rotation before Color Input | Seven exports at the corrected geometry. Four archive pairs are exact. |
| 033 | Fujifilm FinePix S5000 RAF | Diagonal sensor rotation before Color Input | Seven exports at the corrected geometry. Four archive pairs are exact. |
| 036 | Fujifilm X-S10, 14-bit compressed RAF | Compressed RAF header rejection | S4 rejects the same header. |
| 037 | Fujifilm X-T30 III, 14-bit compressed RAF | Compressed RAF header rejection | S4 rejects the same header. |
| 048 | Nikon D4S small RAW | Filterless RGB required a mosaic | Seven exports. Four archive pairs are exact. |
| 049 | Nikon D810 small RAW | Filterless RGB required a mosaic. Sized export also needed the exact unscaled input rectangle. | Seven exports. Four archive pairs are exact. |
| 059 | Kodak DCS760C DCR | Missing as-shot white balance | Seven exports. Four archive pairs are exact. |
| 062 | Sinarback eVolution 75 STI | Missing as-shot white balance and CFA IFD1 orientation | Seven exports. Four archive pairs are exact. |
| 080 | Leaf Aptus 22 MOS | Unsupported Leaf lossless JPEG | S4 reports Leaf lossless JPEG is unsupported. |
| 082 | Leaf Credo 40 IIQ Sv2 | Unsupported RawFormat 6 | S4 also rejects RawFormat 6. |
| 083 | Phase One IQ180 IIQ Sv2 | Unsupported RawFormat 6 | S4 also rejects RawFormat 6. |
| 090 | Hasselblad Lunar ARW | No RAW decoder selected | S4 also finds no decoder. |
| 095 | Sony ILCE-7M5 ARW | Unsupported compression 32766 | S4 also rejects compression 32766. |
| 098 | Sony ILME-FX2 ARW | Unsupported photometric interpretation 6 | S4 also rejects interpretation 6. |

The native reruns produced 91 files across the 13 sources. All 53 archived pairs pass, with 52 exact decoded RGB results. The 38 other encodings have native hashes and no archived counterpart in this comparison. Part 7 separately established 315 passing archive pairs across the original 77 renderable sources.

Native evidence is in `p8-export-native/compare.csv`, `p8-export-rerun/compare.csv`, and `p8-export-sinar/compare.csv` under `target/p705`. The last two runs supersede the initial rows for the two FinePix cameras, Nikon D810 and Sinarback. The FinePix dimensions were initially two pixels too large along one axis because Rotate Pixels needs the ordinary Lanczos3 interpolation preference. The Sinar trace matched through Fit demosaic. Reading the CFA-carrying second TIFF directory restores the shipped flip before exposure, which resolves the four archived differences.

## Speed

The Vulkan pipe uses a device pipeline cache for stock kernels and pre-warms the stock Bayer pipelines during source import when enabled. It uploads 16-bit RAW samples packed and expands them in Raw Prepare, reuses RCD parameter buffers, groups bounded RCD tile batches on timestamp-capable devices, batches Lab row dispatches, and omits redundant identity-geometry copies and display encoding for the linear return path.

Median render milliseconds on the four stock smoke photos, with eight workers, 1600 × 1600 Fit bounds and an RTX 4090. The probe times render entry through the returned frame before hashing. “Full after Fit” uses the same process and “Full first” uses a fresh process without a preceding Fit. For the pre-warmed rows the device startup and shader work overlap RAW import and complete before render entry. The startup and pre-warm interval was 1,079.822–1,577.850 ms in the four Fit processes.

| Renderer | First Fit | Repeated Fit | Full after Fit | Repeated full | Full first |
| --- | ---: | ---: | ---: | ---: | ---: |
| Part 7 Native Vulkan, paired rerun | 1,871.879 | 3.822 | 549.878 | 456.882 | — |
| Part 8 Native Vulkan, cold | 1,847.838 | 4.058 | 482.270 | 411.873 | 2,321.698 |
| Part 8 Native Vulkan, pre-warmed | 326.430 | 4.016 | 451.879 | 520.673 | 577.156 |
| Shipped darktable OpenCL | 272.455 | 15.363 | 559.215 | 596.999 | 857.320 |

Full after Fit and pre-warmed full-first beat OpenCL at the render boundary. Cold Fit and cold full-first remain above OpenCL, and even pre-warmed Fit is 53.975 ms above the OpenCL median in this series. The serial opposed highlight reduction on Leica and Z6 II was a major part of the pre-warmed Fit wall time in the grouped run. The final mixed-load timing series also has a wider spread in full-resolution readback. The packed upload halves the input transfer for integer RAW and removes CPU float expansion.

The packed-upload timing runner checked **40/40** Native stock frame hashes against the Part 7 binary, covering both Fit/full sequences and both isolated full-first modes. The final timings and native stage reports are under `target/p705/p8-timing-packed`. The pinned OpenCL measurements are under `target/p705/oracle/p8-opencl-timing` and `p8-opencl-full-first`. These timing runs shared the workstation with other jobs.

## Verification

All Cargo runs used offline mode, four build jobs, one target directory, no incremental builds and no dev debug information. Probes used offscreen processes. Originals, applicable XMPs and archived comparators were hashed before and after their runs. The shared oracle DLL retained SHA-256 `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d`.

The CPU mask matrix passes **40/40** packed frame comparisons across ten histories, two output sizes and two native worker counts. All **20/20** Fit or full cases are worker invariant and differ from the stock render. The original nine-history run passed 34/36. Custom CAT16 passes all four comparisons in `run-2u3l0mg2`. The corrected profiled denoise run in `run-xjv872b3` replaces the two prior Fit differences and repeats the two passes at full resolution. The unblended Fit SHA-256 is `4ceaf47841835f66e6aae44dd76d1fad2e4d34e92912826979e97762c8419bc9` in the shipped and both native traces. The combined per-case evidence is `target/p705/p8-mask-matrix.json`.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:CARGO_INCREMENTAL = '0'
$env:CARGO_PROFILE_DEV_DEBUG = '0'
$py = 'C:/msys64/ucrt64/bin/python.exe'
$app = 'target/p705/build/debug/lx-app.exe'
$oracle = 'target/p705/oracle/runtime-part4'
cargo build --offline --locked --manifest-path luminexis/Cargo.toml --config target/p705/p7-opt.toml --target-dir target/p705/build -p lx-app --bin lx-app --example export_fixture --example export_compare
& $py -B tools/p705_mask_instances.py $app $oracle bench/work/corpus/canon.cr3
& $py -B tools/p705_mask_instances.py $app $oracle bench/work/corpus/canon.cr3 --case denoiseprofile --trace
& $py -B target/p705/p8_export_audit.py
& $py -B target/p705/p8_export_native.py
& $py -B target/p705/p8_export_rerun.py
& $py -B target/p705/p8_export_sinar.py
& $py -B tools/p705_oracle.py --runtime-name runtime-part4 capture p8-opencl-timing 8 bench/work/corpus --warm --opencl
& $py -B tools/p705_oracle.py --runtime-name runtime-part4 capture p8-opencl-full-first 8 bench/work/corpus --full-first --opencl
& $py -B target/p705/p8_gpu_times_packed.py
& $py -B target/p705/p8_tests_final.py
```

The history suite passed **8/8** tests. The standalone local contrast suite passed **2/2** tests, including the 34 shipped pixel cases, with all 69 fixture hashes unchanged. The standalone profiled denoise suite passed **5/5** settings tests. The final native Vulkan suites passed **16/16** enabled GPU twin tests, **5/5** enabled X-Trans twin tests and **2/2** profiled-denoise integration tests. The GPU and X-Trans suites each retained one existing ignore. The test guard verified **7,492** protected input hashes. Logs are under `target/p705/p8-tests-final`. No run reached the 590-second watchdog.

## Disk cleanup

The Cargo build directory, copied test executable, private fixture copies and scratch import copies were cleared after verification. Histories, logs and hashes remain in ignored paths. The final size of `target/` was **13,829,436,134 bytes (12.88 GiB)**.

## Remaining gates

- Cold Fit and cold full-first still miss the throughput gate. The Vulkan cache is scoped to the device, so a fresh process still compiles the stock shaders. Pre-warmed Fit also needs lower host overhead and faster ordered highlights reduction on larger RAWs.
- GPU multi-instance masks beyond Exposure need a history-driven GPU scheduler. The CPU gate covers drawn masks. Raster chains, detail masks, and combinations with geometry need additional reference histories. Combined Rotate Pixels and lens geometry and scaled linear RAW at the camera RGB boundary still require ROI integration.
- Color Equalizer and AgX GPU parity belongs to P7-06. Native promotion also requires the production route and its app suite.

## Proposed STATUS row

| P7-05 | Native pipeline, preview and full render | Partial | Native CPU history supports local mask instances. All 13 remaining sources supported by the pinned darktable build now export in Native. Throughput and GPU qualification still gate promotion. |

## Proposed README text

The offscreen Native pipeline supports local masked module instances and exports from supported sRAW and mRAW cameras, oriented DNGs, and Fujifilm diagonal sensors. Develop and Export use darktable by default.
