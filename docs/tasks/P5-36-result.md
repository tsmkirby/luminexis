# P5-36 result — Chromatic aberration on real RAW photos

**Recommend darktable's chromatic aberration implementation** with Bayer raw `cacorrect` and optional post-demosaic `cacorrectrgb`. On the Nikon D70s mast, RGB-only reduced the darktable baseline span from 0.85 to 0.15 px. GreyCard's measured raw correction increased its baseline span from 0.80 to 1.11 px at the same feature. Both engines reduced fringing on the Leica M10 roof. The X100T confirmed darktable's Bayer-only raw guard, its working RGB route and GreyCard's separate X-Trans fit. Both engines changed some intentional chart colour edges, and combining the darktable stages worsened one thin spar. Keep Bayer raw and RGB correction separately enabled and give profile TCA priority when a suitable calibration exists.

The [comparison report](../design/overlap/chromatic-aberration.md) has signed-offset interpretation, the colour-edge control and the defringe and TCA evidence. The [owner brief](../design/overlap/SUMMARY.md) records the single recommendation. No production code changed.

## Deliverables and verification

- **Source selection.** `C:/msys64/ucrt64/bin/python.exe -B bench/p536_ca_review.py` screened 165 files recursively across `C:/Dev/LUMINEXIS_data/corpus` and `bench/work/corpus` using `dcraw_emu -h -w`. It produced 153 thumbnails and 12 decode failures (ten Sigma X3F files, the Nikon Z 8 8-bit NEF and Sony ILCE-7M5 ARW). The review includes contact sheets and the full manifest. The M10 source is `bench/work/corpus/leica.dng`. The other four sources are identified by their full local paths and hashes in the render manifests. Local files supplied visible examples, so no RAWs were downloaded.
- **Headless capture.** `python -B bench/p536_ca_review.py --render <RAW> <label>` used `C:/Dev/LUMINEXIS/spikes/s4_dt_build/install/bin/darktable-cli.exe` (reported `5.6.2+dirty`) and the sibling GreyCard CLI. `--interactions` adds darktable's raw colour-shift guard and RGB strength 4 and GreyCard's defringe and profile tests. The specified worktree contained the spike metadata and logs, so the executables and sources were read from the sibling checkout. Darktable used private config/cache, an in-memory library, `--core --disable-opencl`, no adjacent sidecar writes and 8 workers for the main comparison. Written XMP histories are in `D:/Dev-temp/luminexis/P5-36/xmp/`.
- **Outputs.** Five photos have all six core variants (30 full frames). The review retains 56 full frames including stress, profiles, defringe and thread-check variants. `D:/Dev-temp/luminexis/P5-36/review/` contains the PNGs, 100% and 200% crop grids for seven regions, `timings.csv`, per-case `edges.csv` and the chart `chart-deltas.csv`. The measurement command is `python -B bench/p536_ca_measure.py leica d70s x100t-check d2h-chart leica-sl2`. The exported-frame interactions used the existing LUMINEXIS operators via `--rendered-optic defringe d70s d2h-chart` and `--rendered-optic native-tca x100t-check`. The bench harness built under the task target with `cargo --offline build --release` and four build jobs. It confirmed TCA-only flags in four frames and wrote measured operator times beside each output.
- **Source integrity.** `screen.jsonl` and each `renders.jsonl` record SHA-256 before and after each read invocation and track both possible adjacent XMP paths. All 223 recorded before/after pairs matched (165 screenings and 58 render invocations). The output check required successful exit and a nonempty frame. Four initial exports wrote mangled Windows paths and were rerun with forward slashes. Four optional GreyCard profile attempts on the M10 and D70s failed because GreyCard had no local Lensfun database. The X100T profile pair succeeded after staging the shipped Fujifilm XML in a private cache. All commands finished within 600 seconds.
- **Export invariance.** `python -B bench/p536_ca_review.py --render <D70s RAW> d70s-1worker --threads 1` produced four variants. The decoded RGB payloads match all four 8-worker counterparts by SHA-256. For the X100T, baseline/raw and RGB/both also match byte for byte after decoding. `pixel-checks.csv` holds the decoded PPM digests, including dimensions. These checks apply to the visible 8-bit outputs. The CA float-word and GPU gates require a port and operator fixtures.

## Speed

Times in seconds. Each cell is a single end-to-end wall-time sample, including decode, rendering and PNG output. The engines use different pipelines and outputs, so these times do not isolate the CA operators. Sessions overlapped with corpus screening or other captures. The darktable internal CPU module times are available in the logs and `timings.csv`.

| Photo | darktable base | Raw | RGB | Both | GreyCard base | GreyCard raw |
|---|---:|---:|---:|---:|---:|---:|
| Leica M10 | 10.90 | 10.03 | 11.30 | 11.51 | 4.65 | 5.68 |
| Nikon D70s | 6.07 | 5.37 | 5.51 | 5.91 | 1.50 | 2.25 |
| Fujifilm X100T | 9.83 | 9.67 | 10.29 | 9.59 | 2.75 | 3.08 |
| Nikon D2H | 4.95 | 4.80 | 5.67 | 5.20 | 0.97 | 1.02 |
| Leica SL2 | 16.58 | 21.31 | 20.06 | 22.06 | 9.93 | 10.31 |

The darktable standalone raw/RGB module times were 0.441/1.113 s on the M10, 0.064/0.292 s on the D70s and 0.604/2.182 s on the SL2. GreyCard did not expose raw-CA module time in these CLI traces.

## Remaining items and blockers

- **Active shipped Lensfun interaction.** The X100T TCA-only and TCA-plus-RGB darktable CLI histories ran the lens stage but output the same decoded pixels as their no-lens comparators. A verified nonidentity Lensfun binding is required before testing that shipped stage sequence. The native LUMINEXIS TCA-only export test and GreyCard profile test establish useful interaction evidence on the same calibration. Native TCA over the GreyCard baseline gave 0.20 px at the ridge, versus 0.55 px when forced after GreyCard raw CA. Native TCA after darktable’s RGB export gave 0.22 px versus 0.17 px before that second correction. It runs after the RGB export in this experiment, so it cannot establish the in-app result of RGB cleanup after TCA.
- **App pipeline validation.** The chosen GreyCard defringe port was tested over rendered full frames. A native scene-linear ordering check against the chosen CA stage needs the CA operators in LUMINEXIS.
- **Port acceptance.** The owner decision and production implementation are pending. Capture the shipped CA object outputs as float words, compare 1/8-worker port outputs, and validate the GPU twin against CPU parity within the specified tolerance and against the fastest shipped path. Darktable's two CA modules have no OpenCL processing entry point. This review used CPU CLI renders under the requested OpenCL-off configuration.
- **Broader image coverage.** These positive Bayer examples represent two lenses and the X100T ridge is a low-residual case. Further confidence in strong X-Trans CA and profile overlap requires an additional visibly affected X-Trans lens/photo pair.
- **Scratch cleanup.** Removed misnamed exports and duplicate review artifacts. The command policy rejected recursive PowerShell removal of `D:/Dev-temp/luminexis/P5-36/target` and individually deleting its enumerated files. Cargo's cleanup refused the target because its `CACHEDIR.TAG` was missing or invalid. The final target size is **464,659,990 bytes (443.13 MiB)**. The retained review is **1,211,250,239 bytes (1.13 GiB)**.

## Proposed STATUS row

| Chromatic aberration overlap | P5-36 completed real-RAW comparison, native-pixel crops, edge measurements and colour-edge controls. Darktable CA recommended for owner decision. | [P5-36](tasks/P5-36-result.md) |

## Proposed README text

The chromatic-aberration comparison recommends darktable's Bayer raw correction and its separate RGB cleanup. The review compares real roof and ship-rigging edges, X-Trans behavior and effects on intentional colour edges, alongside the selected GreyCard defringe control.
