# P5-35 result — Effects comparison

## Done

Compared darktable 5.6.2 and GreyCard for [post-crop vignette](../design/overlap/vignette.md), [grain](../design/overlap/grain.md), and [glow](../design/overlap/glow.md). Added the three recommendations to the [owner summary](../design/overlap/SUMMARY.md) and proposed the Develop [Effects panel and control mappings](../design/EFFECTS.md). Candidate selection remains with the owner. The bench scripts generate the review material offscreen.

Review root: `D:\Dev-temp\luminexis\P5-35\review`. Each sheet has a baseline and low, medium and high rows, with darktable at left. The Halation sheet has an empty darktable effect column because darktable has no corresponding operator. The 100% sheets use unresized crops from corresponding normalized locations. RAW active rectangles, color rendering and output depth differ by engine, so compare changes within each column first.

| Review | Full frames | 100% crops |
|---|---|---|
| Vignette, centered still life | [Full](<D:/Dev-temp/luminexis/P5-35/review/sheets/vignette-center-full.jpg>) | [Corner](<D:/Dev-temp/luminexis/P5-35/review/sheets/vignette-center-corner.png>) |
| Vignette, landscape | [Full](<D:/Dev-temp/luminexis/P5-35/review/sheets/vignette-landscape-full.jpg>), [80% crop](<D:/Dev-temp/luminexis/P5-35/review/sheets/vignette-landscape-crop-full.jpg>) | [Sky](<D:/Dev-temp/luminexis/P5-35/review/sheets/vignette-landscape-sky.png>), [crop sky](<D:/Dev-temp/luminexis/P5-35/review/sheets/vignette-landscape-crop-sky.png>) |
| Grain, native | [Full](<D:/Dev-temp/luminexis/P5-35/review/sheets/grain-chart-full.jpg>) | [Gray wedge](<D:/Dev-temp/luminexis/P5-35/review/sheets/grain-chart-flat.png>), [skin](<D:/Dev-temp/luminexis/P5-35/review/sheets/grain-chart-skin.png>) |
| Grain, 80% crop | [Full](<D:/Dev-temp/luminexis/P5-35/review/sheets/grain-chart-crop-full.jpg>) | [Gray wedge](<D:/Dev-temp/luminexis/P5-35/review/sheets/grain-chart-crop-flat.png>), [skin](<D:/Dev-temp/luminexis/P5-35/review/sheets/grain-chart-crop-skin.png>) |
| Grain, 1500 px export | [Full](<D:/Dev-temp/luminexis/P5-35/review/sheets/grain-chart-1500-full.jpg>) | [Gray wedge](<D:/Dev-temp/luminexis/P5-35/review/sheets/grain-chart-1500-flat.png>), [skin](<D:/Dev-temp/luminexis/P5-35/review/sheets/grain-chart-1500-skin.png>) |
| Glow, Bloom | [Full](<D:/Dev-temp/luminexis/P5-35/review/sheets/glow-bloom-full.jpg>) | [Sky and building edge](<D:/Dev-temp/luminexis/P5-35/review/sheets/glow-bloom-halo.png>) |
| Glow, Diffusion / Soften | [Full](<D:/Dev-temp/luminexis/P5-35/review/sheets/glow-diffusion-full.jpg>) | [Sky and building edge](<D:/Dev-temp/luminexis/P5-35/review/sheets/glow-diffusion-halo.png>) |
| Glow, Halation | [Full](<D:/Dev-temp/luminexis/P5-35/review/sheets/glow-halation-full.jpg>) | [Sky and building edge](<D:/Dev-temp/luminexis/P5-35/review/sheets/glow-halation-halo.png>) |

## Fixtures and matching

- **Vignette:** Nikon 1 J2 centered fruit/target against a neutral background, and Sony A7S city landscape with smooth sky. Darkening of 0.45, 1.0 and 1.8 EV at full weight. GreyCard Display at midpoint/feather 0.5; DT uses the corresponding linear corner gain, auto ratio, inner/width 70.71 in its units, neutral saturation and no dither. The falloff laws and pipeline stages differ. The landscape repeat applies an actual crop cutting 10% off each edge in both engines.
- **Grain:** Nikon D810 sRAW test chart with a gray wedge and a printed portrait. The native full frame, actual 80% crop, and 1500 px export each use DT Strength 7/16/26, Coarseness 1600, Midtones Bias 100, and GreyCard Amount 0.25/0.55/0.90, Size 0.5, default Roughness and cubic crystals. The native gray-wedge response anchored the strength calibration. The engines use their default size coordinate conventions.
- **Glow:** iPhone 6s Plus sun and clouds against a dark city facade and shadowed street. DT Bloom uses Size 20, Threshold 90, Strength 40 and uniform blend opacity 12/25/42. GreyCard uses Amount 0.20/0.45/0.80, Radius 0.008 and Threshold -1.5 EV. DT Soften uses Mix 6/14/25, Size 75, Saturation 100 and Brightness +0.33. GreyCard Diffusion uses Amount 0.12/0.25/0.45 and Radius 0.015. GreyCard Halation uses Amount 0.20/0.45/0.80, Radius 0.005, Threshold -1.5 EV and Hue 39°. The Bloom calibration used the sky/building edge and the Diffusion calibration used the street shadow. These are near matches at selected patches, with engine-specific differences in color, radius, shape, and high-strength response.

All four RAW originals were hashed before copying and after rendering. SHA-256 matched for 4/4 originals. Scouting read 87 originals with 87/87 hashes unchanged and obtained usable embedded previews from 62. [Selected source SHA-256](<D:/Dev-temp/luminexis/P5-35/review/original-sha256.json>), [Scout SHA-256](<D:/Dev-temp/luminexis/P5-35/review/scout/index.json>)

## Verification and replay

1. `C:/msys64/ucrt64/bin/python.exe bench/p535_scout.py` inventories the corpus previews. Input originals stay read-only. The renderer creates only task-local copies for headless export.
2. Staged sibling `darktable-cli.exe` reported `5.6.2+dirty`. Its SHA-256 was `533aa0f8391a25e6b5fbf6633a099160d3bdda58e97a39807bb4f5ff1e7f5a4a`. Every render used `--core --configdir D:/Dev-temp/luminexis/P5-35/dt-config --cachedir D:/Dev-temp/luminexis/P5-35/dt-cache --disable-opencl` with histories under the task's `xmp` directory. For Glow the working route was `-t 1`, `OMP_NUM_THREADS=1`, `OMP_STACKSIZE=64M`, `GOMP_STACKSIZE=64M` and a 16-bit TIFF export, converted to PNG for review. Vignette/grain were generally PNG16 with 8 requested workers, plus recorded one-worker retries. Forward slashes were required in the DT output path. Several preliminary DT PNG/parallel Glow attempts exited with access violations or a heap error. All final DT rows exited zero.
3. GreyCard's staged CLI supported `export --preset` for vignette and grain. It rejected both new style and aggregate effects preset names. Built the newer local checkout offline into the task target with `CARGO_BUILD_JOBS=4`: `cargo build --offline --locked --release --manifest-path C:/Dev/LUMINEXIS/spikes/s5_greycard/src/Cargo.toml -p greycard-cli`. It finished in 7 min 52 sec. The rebuilt executable SHA-256 is `9970cb8ac3d5970768c06d5e192ce4506474157018aebc0ebbf918d034606bfb`. All final GreyCard rows used this executable with `export --cpu`, eight requested Rayon workers, and per-run presets. Non-crop rows used `--no-sidecars`. Crop rows used task-local `.gcd` files beside the copies. No GUI window opened.
4. With `PYTHONDONTWRITEBYTECODE=1`, run `C:/msys64/ucrt64/bin/python.exe bench/p535_effects.py` for the uncropped exports, then repeat with `P535_MODE=crop`. Run the same Python with `bench/p535_sheets.py` to generate sheets and decoded patch measurements. Verified 65 final exports with exit zero (51 effect frames and 14 baselines), 21 review sheets (9 fitted frames and 12 unresized crops), a changed decoded 64×64 patch for every effect frame (69 patches total), and 26 well-formed final XMP histories. Command arguments, elapsed times, exit codes and dimensions are recorded in the final CSV; preliminary attempts remain in the JSONL. [Final timings](<D:/Dev-temp/luminexis/P5-35/review/final-timings.csv>), [All render attempts](<D:/Dev-temp/luminexis/P5-35/review/timings.jsonl>), [Patch checks](<D:/Dev-temp/luminexis/P5-35/review/pixel-checks.json>)
5. Scoped `cargo clean --offline --manifest-path C:/Dev/LUMINEXIS/spikes/s5_greycard/src/Cargo.toml --target-dir D:/Dev-temp/luminexis/P5-35/target` removed 3277 generated files and 1.5 GiB. The preserved replay executable is the only remaining target file (56,037,888 bytes, 53.44 MiB). The review directory is approximately 1.41 GiB. Interim TIFFs, initial exports and task-local RAW copies were removed. No test files, app crates, shared bridge, README, or STATUS were edited. No git commands ran. No command had to be killed for hanging. A recursive PowerShell cleanup command was rejected by the execution policy; the scoped Cargo clean and individual task-file cleanup completed.

## Speed

Single wall-clock exports in seconds, including RAW decode, develop, and file encoding. DT Glow used one CPU worker and wrote TIFF16; GreyCard used its CPU export path and wrote PNG8. Other DT rows mix requested 8-worker runs with retry configurations as recorded in the CSV. These timings also include machine load from the offline build and other worktrees where it overlapped. Compare within a workflow for broad context. The optimized-operator performance gate requires a dedicated benchmark.

| Render set | DT baseline | DT low / medium / high | GreyCard baseline | GreyCard low / medium / high |
|---|---:|---|---:|---|
| Vignette, centered | 7.058 | 3.782 / 5.822 / 10.459 | 2.723 | 2.789 / 2.859 / 2.803 |
| Vignette, landscape | 5.044 | 6.898 / 3.732 / 5.027 | 1.714 | 2.353 / 2.134 / 1.841 |
| Vignette, landscape cropped | 4.305 | 3.479 / 4.209 / 3.372 | 1.566 | 1.679 / 1.605 / 1.608 |
| Grain, native | 5.565 | 4.980 / 4.283 / 5.056 | 1.733 | 2.603 / 2.573 / 2.546 |
| Grain, cropped | 3.836 | 4.240 / 3.636 / 3.918 | 1.475 | 1.881 / 2.003 / 1.970 |
| Grain, 1500 px | 2.084 | 2.261 / 2.303 / 2.342 | 0.990 | 1.029 / 1.028 / 1.046 |
| Glow, Bloom | 5.530 | 8.990 / 9.732 / 10.734 | 3.364 | 3.085 / 2.993 / 3.009 |
| Glow, Diffusion / Soften | 5.530 | 10.478 / 10.339 / 10.049 | 3.364 | 2.975 / 2.893 / 2.991 |
| Glow, Halation | 5.530 | — | 3.364 | 2.964 / 3.079 / 3.047 |

## Remaining items

- **Approve or change the candidate for each effect.** The blocker is the owner's selection. The light-spread semantics and vignette style composites are proposals.
- **Calibrate Adobe-like controls across subjects.** Lightroom control behavior is documented, but the visual comparisons use DT and GreyCard exports only. An Adobe reference sweep, positive vignette and highlight test, actual night-light halation sample, skin portrait at native detail, and extreme-size/roughness grain exports are needed for product calibration.
- **Close the exact port and speed gates after selection.** This comparison provides file-level evidence. The needed implementation, fixtures and dedicated benchmarks do not exist for these proposed operators. Use the shipped DT object/DLL as oracle for DT compatibility, compare native bit patterns at 1 and 8 workers, require a GPU twin to match bit-for-bit or within 1e-5, and benchmark against DT's fastest backend including OpenCL where present. [Porting method](../PORTING.md), [Bridge-free architecture](../BRIDGE-FREE.md)

## Proposed STATUS row

| Effects (vignette, grain, Glow) | Candidate comparison and Develop panel proposal ready for owner review. Three-strength CPU renders with native crops and multiple grain export sizes. | Pending candidate selection | [P5-35 timings and evidence](tasks/P5-35-result.md) |

## Proposed README text

- The Develop Effects proposal covers post-crop vignette, grain, and Glow with Bloom, Diffusion and Halation. The comparison includes three-strength headless renders, 100% crops, and grain at native, cropped and reduced export sizes. [Effects proposal](docs/design/EFFECTS.md), [Comparison evidence](docs/tasks/P5-35-result.md)
