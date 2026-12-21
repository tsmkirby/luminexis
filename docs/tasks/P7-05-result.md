# P7-05 Native pipeline, part 6

**Partial. The Settings switch remains disabled and the default remains unchanged.**

## Merge and implementation

- Resolved both merge conflicts. The controller resets both Mixer Auto and the Sharpening preview on photo load. It uses `same_frame` for render deduplication and recomputes Mixer Auto when a full release reuses either the displayed frame or a pending frame. A change confined to the sharpening preview keeps the current Mixer Auto result available.
- Lab conversion now accepts both the direction and shader choice. Mapped sharpening keeps its neutral-L* preview and the native history graph keeps reference arithmetic. No conflict markers remain in the merged crates.
- The Vulkan colorin-to-working handoff now uses the reference reciprocal for the linear branch of Lab inversion. WGSL abstract arithmetic folded `1 / (24389 / 27)` to `0x3a911aa7`. The CPU reference rounds `24389 / 27` to `f32` before division, producing `0x3a911aa6`. Native reference colorout uses the same word. The existing GPU ceiling remains `1e-5`.
- The offline Highlights and Color Input shader test now supplies the same shared UCRT helpers as the runtime before parsing and validating the shaders. The full run had failed while parsing the body alone because `hmul` was undefined.
- The native GPU probe now holds a one-entry Fit cache for each loaded photo. It keys the returned float image by Fit bounds, effective module settings in history order and active mask forms. An identical request copies the saved pixels without a fresh RAW upload, GPU dispatch or readback. Complete renders and diagnostic stage captures still execute the graph. Changed Fit requests currently rebuild the graph and upload the RAW input again.

## Verification

Commands ran with `CARGO_BUILD_JOBS=4`, offline Cargo and the offscreen test harnesses. The shared darktable bridge was used as supplied.

```powershell
cargo build --offline --locked --manifest-path luminexis/Cargo.toml --target-dir target/p705/build -p lx-app -p lx-pipe -p lx-history --bin lx-app --example export_fixture --example export_compare
cargo test --offline --locked --manifest-path luminexis/Cargo.toml --target-dir target/p705/build --no-fail-fast -p lx-app -p lx-pipe -p lx-history -- --test-threads=1
cargo build --offline --locked --manifest-path luminexis/Cargo.toml --target-dir target/p705/build -p lx-app --bin lx-app
cargo rustc --offline --locked --manifest-path luminexis/Cargo.toml --target-dir target/p705/build -p lx-app --bin lx-app -- -C debuginfo=0 -C link-arg=/DEBUG:NONE
cargo test --offline --locked --manifest-path luminexis/Cargo.toml --target-dir target/p705/build -p lx-pipe --test highlights_modes_twin -- --test-threads=1
```

The merged and final builds passed. All enabled tests passed across the full run and targeted reruns. The initial command exited 101 after running the three full suites and their doc-tests. Its five failing targets passed on rerun.

| Crate | Initial passes | Initial failures | Pre-existing ignores | Passes including recovered tests |
| --- | ---: | ---: | ---: | ---: |
| `lx-app` | 79 | 4 | 17 | 83 |
| `lx-pipe` | 111 | 1 | 22 | 112 |
| `lx-history` | 7 | 0 | 0 | 7 |

The full log is `target/p705/p6-suites.log`. The SHA-256 manifests for 7,615 protected files matched before and after. The shared bridge retained hash `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d`.

- Map initially failed to load the generated Natural Earth fixture. The same offscreen binary passed after supplying the existing asset with verified SHA-256 `8509A9C4000BC4A404974551906D8B8FC75DD6FCE31092D35FAD68737F347B1B`.
- Sharpening's export child and Strength's engine startup hit Windows error 112. Both passed their offscreen retries. The targeted Mixer Auto release test passed with the new assertions for showing and dismissing the sharpening preview.
- Slideshow measured 28.550 ms p95 initially and 47.775 ms on the concurrent retry. The final offscreen rerun passed the existing 60 fps limit after the Vulkan corpus and export diagnostics stopped. Its log is `target/p705/p6-slideshow-quiet.log`.
- The complete Highlights twin test binary passed **5/5** with its one pre-existing ignore after fixing shader composition in the validation test. See `target/p705/p6-highlights-retry.log`.
- MSVC `link.exe` failed a debug relink with LNK1201 and LNK1318 under disk pressure. Individual `cargo rustc` builds using `--test TEST -- -C debuginfo=0 -C link-arg=/DEBUG:NONE` produced the targeted retry binaries. Automatic approval review rejected removal of intermediate caches, so the retries reused the existing target directory without that cleanup.

The native diagnostics ran with `C:/msys64/ucrt64/bin/python.exe -B`. The dev probe overflowed the default main-thread stack (`0xc00000fd`). For the diagnostic rerun, MSVC `editbin /STACK:16777216` set the reserve on copies of the probe and export fixture under `target/p705/p6-tools`. The application build and shared runtime were unaffected.

## Vulkan parity

The comparison reads the saved one-worker packed darktable 5.6.2 reference frames from `target/p705/oracle/smoke-1` and `part4-mask-oracle-saved`. `p6_qualify_gpu.py qualify` compares each returned image at its original dimensions and tolerance, and checks packed returned hashes at one and eight native workers. Source and reference SHA-256 guards surround capture and comparison. The saved log is `target/p705/p6-gpu-qualification.log`.

Vulkan passes **36/48** at each worker count, including **8/8** drawn-mask frames. The 48 returned hashes are invariant between one and eight workers. The clean Leica retry replaced six missing or truncated captures from the initial disk-full attempt. The same 12 Mixer and AgX cases still exceed the returned-frame ceiling. Leica Mixer full peaks at `2.3305416e-5`.

On Leica Mixer Fit, 1,705,600 packed pixels matched bit-for-bit after Tone Equalizer, the Lab-to-working conversion and Color Calibration. Color Equalizer was the first divergent output, peaking at `2.9087067e-5` on identical input. Disabling contraction across its kernels and Gaussian filters reduced the mean error but increased the peak to `3.361702e-5`. That experiment was reverted. The packed comparisons are in `target/p705/p6-color-boundary.log` and `p6-color-boundary-ce.log`.

## Export corpus

`C:/msys64/ucrt64/bin/python.exe -B target/p705/p6_export.py` walks all 100 P6-07 manifest entries using `export_fixture SOURCE XMP NAME --native` and the existing decoded `export_compare`. It regenerates the P6-07 sharpen edit and omits the malformed blend blob, matching the shipped XMP decoder's fallback. It hashes each source, adjacent sidecar, supplied XMP and compared reference before and after use. The archive contains 368 reference files for the 700 requested format and size cases, including zero 2048 px TIFF32 references. The per-case verification is written to `target/p705/p6-export-audit/compare.csv`.

The audit reached **6/100** sources before it was stopped to preserve disk space for the regression suites. **14 of 15** decoded comparison pairs matched exactly. The Hasselblad X2D matched three encodings before a disk-full write, the D750 matched five, the D780 matched four, and the interrupted D850 run matched JPEG and TIFF16. The D750 and D780 each completed all seven exports.

The GFX100S rendered at 11648 × 8736. Its decoded JPEG peak error was 232 codes, above the P6-07 JPEG corpus maximum of 14. Full-format output then hit Windows error 112. A separate `tools/p705_oracle.py --runtime-name runtime-part4 native-prefix p6-gfx-bias 8 SOURCE --bias-only` matched the shipped export highlight-bias word `3f400000`. All five history snapshots also matched in `tools/p705_probe.py` at one worker, with no render requested. The X-T5 stopped at the native Bayer-only camera-RGB checkpoint. The full export gate remains open.

## Speed

Median milliseconds at Fit 1600 × 1600 bounds and full resolution. Timing begins after load and ends before frame hashing. Native first Fit includes lazy shader compilation. Warm Fit on Native includes the returned pixel copy. Part 6 used the dev build without Part 5's per-package optimization overrides. The paired probes ran while the offscreen suites were active.

| Path | Photos | Workers | First Fit | First full | Repeated Fit | Repeated full |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Part 5 native Vulkan | 4 | 8 | 506.149 | 697.460 | 406.254 | 612.892 |
| Part 4 shipped darktable OpenCL | 4 | 8 | 482.771 | 674.986 | 16.028 | 655.262 |
| Part 6 native Vulkan | 4 | 8 | 4,160.686 | 968.695 | 5.620 | 873.737 |
| Part 6 shipped darktable OpenCL | 4 | 8 | 776.517 | 1,251.938 | 23.730 | 1,294.382 |

`p6_qualify_gpu.py timing` compared the first and repeated Fit hashes for all four photos. They were identical. The OpenCL timing used `tools/p705_oracle.py --runtime-name runtime-part4 capture p6-opencl-warm 8 bench/work/corpus --warm --opencl`. The first Z6 II run reached disk exhaustion during initialization. A separate `p6-opencl-z62-retry` completed, and all four logs confirm use of the RTX 4090. The repeated Fit result also beats the faster Part 4 OpenCL reference. Cold Fit and full throughput and reuse across changed histories still need work.

## Remaining gates

- GPU parity still has Mixer and AgX failures. Color Equalizer differs on identical input in the Leica replay. The UCS conversions and guided-filter intermediates need separate comparisons to locate the remaining arithmetic differences. The final returned frame must pass `1e-5` on all original cases.
- Native export needs X-Trans support at the camera-RGB handoff and stage attribution for the GFX100S output. The missing archival references prevent a full format and size comparison against the existing archive. Disk pressure also interrupted this run. The production export route still uses the bridge.
- The Settings switch and full application suite under Native remain gated on pixel parity and the export corpus.

## Proposed STATUS row

| P7-05 | Native pipeline, preview and full render | Partial | Mixer Auto and Sharpening coexist in Develop. The native Vulkan probe meets the frame ceiling on 36/48 cases and reuses identical Fit frames at 5.620 ms median. Mixer and AgX frame parity and full native export qualification remain open. |

## Proposed README text

The offscreen Bayer pipeline probe supports native CPU and Vulkan rendering, including Lensfun correction with a supplied database. Vulkan reuses the most recent Fit frame for an unchanged photo, render size and edit. The native export fixture exercises high-quality sizing, profile conversion and image encoders. Mixer Auto uses a native pre-mixer checkpoint for supported Rec.2020/Sigmoid edits. Develop and Export use the darktable render engine by default.
