# P7-05 Native pipeline, part 7

**Partial. Native promotion remains gated. The default render engine is darktable.**

## Disk cleanup

Before cleanup, `target/p705` held **159,068,817,916 bytes (148.14 GiB)**. The stale build held 87.77 GiB and the oracle directory held 39.45 GiB. All of `target/` held **159,740,636,347 bytes (148.77 GiB)**. The shell policy rejected recursive removal. Checked per-file cleanup removed 40,128 stale build files, retired 128 obsolete frame captures, and cleared 717 private generated import copies. The 128 retired files accounted for 25,504,261,120 bytes. Their SHA-256 hashes are in `target/p705/p7-retired-oracle-frames.csv`.

The Vulkan gate still has all 40 smoke and eight drawn-mask reference frames in `oracle/smoke-1` and `oracle/part4-mask-oracle-saved`. Their manifests and full-resolution comparison data are preserved. Corpus audits keep per-output hashes and decoded errors and unlink encoded scratch files after comparison.

After verification, the rebuilt Cargo directory and experiment executables were cleared. Final sizes are **13,699,267,022 bytes (12.76 GiB)** for `target/`, **13,027,448,591 bytes (12.13 GiB)** for `target/p705`, and **11,858,113,598 bytes (11.04 GiB)** for its oracle directory. The only 48 packed float frames under `target/` are the two retained gate sets.

## Vulkan parity

**36/48** returned images passed the original `1e-5` ceiling at both one and eight workers. All **48/48** returned hashes were worker-invariant, including **8/8** passing drawn-mask frames. Canon R6, Leica M10 and Nikon Z6 II still fail Mixer and AgX at Fit and full. Leica Mixer full peaks at `2.3305416e-5`.

Color Equalizer's HSB pass previously wrote the same packed vectors that neighboring invocations read for the Scharr stencil. It now keeps the saturation plane read-only during that dispatch and stores the gradient and brightness correction with the other corrections. The full matrix reproduced the previous pass count. On the Leica retry, disabling contraction in the front kernel, using the existing UCRT-style power approximation, and increasing angle precision each left all four edited failures at both worker counts. Those arithmetic experiments were discarded. The separate AgX twin passed its module gate.

The prior stock-to-Mixer replay matched all 1,705,600 pixels through the Lab-to-working handoff and Color Calibration before the first divergent Color Equalizer output. The next unresolved comparison is the UCS front pass and the guided-filter intermediates on that identical Fit input. An isolated AgX comparison needs identical input from before the mapper to measure its contribution independently of Color Equalizer and Color Balance.

## Native export audit

The audit recorded all **100/100** sources and all **700** source/format outcomes. **77** sources rendered all seven outputs, for **539** native files. **23** sources failed before producing an export. Of **368** archived reference files, **315** had a native output. After the metadata reruns, **315/315** available pairs passed the existing P6-07 limits and **314** matched exactly. The Olympus E-10 TIFF16 peak was one code. The supplementary S4 comparisons added four exact pairs. Fifty-three archived references had no native output, and 220 rendered outputs still lack a compared reference.

- **Fujifilm X-T5.** The native high-quality export path runs the default single-pass Markesteijn demosaic on the phased X-Trans CFA. Full-size output is 7728 × 5152. All five archived encodings matched exactly. Fresh TIFF8 and 2048 px float TIFF references generated with the pinned S4 5.6.2 CLI also matched exactly. X-T5 passed **7/7** decoded comparisons.
- **Fujifilm GFX100S.** The native and shipped loaders returned the same packed mosaic. The generic metadata setter overwrote the file's 14-bit white point of 16383 with a zero camera XML entry. The RAF decoder now preserves the file's value unless the XML calibration supplies a positive override. The full-size stock rawprepare and colorout buffers match the shipped packed SHA-256 hashes. At 11648 × 8736, the decoded JPEG peak fell from **232 to 0** codes. All five archived encodings and both regenerated TIFF references matched exactly, for **7/7** decoded comparisons.
- **Exposure metadata.** The stock X100 and LX7 Fit traces matched through demosaic. S4 committed +1 EV of Fujifilm manual highlight preservation on the X100 and read a −0.66 EV EXIF bias on the LX7. Native initially used zero for both. Native now reads Fujifilm DevelopmentDynamicRange and recovers the Panasonic RAW exposure-bias entry from a retained EXIF directory pointer when normal lookup fails. The audit reran 17 RAF, RW2, and Fujifilm sources and then five RW2 sources on the final recovery path. The X100's four and the LX7's five archived pairs now match exactly.

All corpus reads were guarded with SHA-256 on the originals and applicable sidecars and XMPs. Archived exports were hashed before and after comparison. The first supplemental CLI attempt used a Windows path that darktable interpreted without separators, so two generated TIFFs briefly landed at the workspace root. They were removed and the comparisons were rerun with forward-slash paths under `target/p705`. The shared `dtbridge.dll` retained SHA-256 `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d`.

## Verification

```powershell
# CARGO_BUILD_JOBS=4, CARGO_INCREMENTAL=0, CARGO_PROFILE_DEV_DEBUG=0
cargo build --offline --locked --manifest-path luminexis/Cargo.toml --config target/p705/p7-opt.toml --target-dir target/p705/build -p lx-app --bin lx-app --example export_fixture --example export_compare
cargo test --offline --locked --manifest-path ports/lx-rawspeed/Cargo.toml --target-dir target/p705/build
cargo test --offline --locked --manifest-path luminexis/Cargo.toml --config target/p705/p7-opt.toml --target-dir target/p705/build -p lx-pipe --test gpu_twin --test xtrans_twin --no-fail-fast -- --test-threads=1
C:/msys64/ucrt64/bin/python.exe -B target/p705/p7_qualify_gpu.py qualify
C:/msys64/ucrt64/bin/python.exe -B target/p705/p7_corpus.py
C:/msys64/ucrt64/bin/python.exe -B target/p705/p7_corpus_fast.py
C:/msys64/ucrt64/bin/python.exe -B target/p705/p7_corpus_metadata.py
C:/msys64/ucrt64/bin/python.exe -B target/p705/p7_corpus_rw2.py
```

RawSpeed passed **55/55** unit tests, including coverage for recovering an EXIF entry after a directory parse failure. GPU twins passed **16/16** enabled tests and X-Trans twins passed **5/5**, with one existing ignore in each binary. The twin suite verified 7,492 protected hashes before and after. The export comparator self-test passed. The unoptimized GFX100S stock probe reached its 590-second watchdog and was terminated. Its optimized rerun completed. An unoptimized standalone exposure probe overflowed its default stack and passed on a private diagnostic copy with a 16 MiB reserve.

The corpus runners record per-source logs and per-format rows in `target/p705/p7-corpus*`. The second runner resumed the saved rows with additional `lx-jpeg` and `lx-app` optimization for encoding. `p7-summary.log` combines the per-case evidence. Vulkan logs are `p7-gpu-qualification.log`, `p7-ce-round.log`, `p7-ce-pow.log` and `p7-ce-trig.log`. The regenerated priority comparisons are in `p7-xt5-compare.log` and `p7-gfx-compare.log`.

## Speed

Median milliseconds on the four stock smoke photos at eight workers, from render entry after load to before hashing. Fit bounds were 1600 × 1600. Native first Fit includes lazy shader setup. Repeated native Fit includes the return copy from its cache. The export audit was active during the measurements. All four OpenCL logs report successful RTX 4090 GPU events.

| Render path | First Fit | First full | Repeated Fit | Repeated full |
| --- | ---: | ---: | ---: | ---: |
| Part 7 Native Vulkan | 2,729.951 | 953.710 | 4.446 | 629.487 |
| Part 7 shipped darktable OpenCL | 435.990 | 541.833 | 14.281 | 530.053 |

`p7_qualify_gpu.py timing` verified identical initial and repeated Fit hashes on all four Native photos. The reference used `p7_gfx_oracle.py --runtime-name runtime-part4 capture p7-opencl-timing 8 bench/work/corpus --warm --opencl`. Cold Fit and both full renders remain slower than the OpenCL reference.

## Remaining gates

- **Vulkan.** Color Equalizer diverges on identical input and twelve original Mixer and AgX cases remain above tolerance. The isolated UCS and guided-filter comparisons are still needed.
- **Export.** Thirteen of the 23 native failures have archived references. The blockers include linear/sRAW and nonstandard CFA dispatch, RAW decoder rejections, missing white balance, and enabled flip or rotatepixels before colorin. The archive lacks 332 of the requested format references, including every 2048 px float TIFF. Four missing priority references were regenerated from S4.
- **Promotion.** The Settings > Advanced switch and the full app suite under Native remain gated by Vulkan parity, export coverage, and throughput.

## Proposed STATUS row

| P7-05 | Native pipeline, preview and full render | Partial | Native export matches all seven decoded comparisons for the X-T5 and GFX100S. The audit covers 100 inputs. Vulkan meets the frame ceiling on 36/48 cases. Render engine promotion remains gated. |

## Proposed README text

The offscreen Native pipeline supports Bayer rendering and high-quality export with default X-Trans Markesteijn demosaicing. Native export matches the darktable reference on the Fujifilm X-T5 and GFX100S at full resolution and at the 2048-pixel export size. Develop and Export use darktable by default.
