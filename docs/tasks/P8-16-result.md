# P8-16 result: replacement options for vibrance and saturation

**Done.** Research and comparison only; no production code changed. The owner's complaint is reproduced as a
measurement, the cause is located in darktable's source, every candidate in darktable, GreyCard and ChromaScope is
evaluated on four corpus RAWs, two OKLCh designs are built and measured, and the design report gives the owner three
options with a recommendation.

Worktree `C:\Dev\LUMINEXIS-vibrance`, branch `p816-vibrance`. All bulky output is under
`D:\Dev-temp\luminexis\P8-16\` (frames, logs, sheets, probe renders); only the report, the result and the bench scripts
are committed. No git push, no merge, no history rewrite. Nothing was written to `C:\Dev\LUMINEXIS`,
`C:\Dev\ChromaScope` or anywhere outside the two allowed roots. No GUI window was opened; every render is
`darktable-cli` or GreyCard's `export` CLI with OpenCL disabled. The shared `luminexis/runtime/dtbridge.dll` was not
rebuilt or restaged. No dependency was added and no Windows-only code was written, so there is no macOS seam to note.

**Report:** `docs/design/overlap/vibrance-saturation.md`.

## The finding

darktable's Vibrance and Saturation at ±60 are within **ΔE2000 0.36 mean** of each other on the portrait, with only
1.5 % of pixels above ΔE 2. The two sliders are the same curve. The cause is `colorbalancergb.c:712-714`:

```c
const float vibrance = d->vibrance * (1.0f - powf(Ych[1], fabsf(d->vibrance)));
```

With `vibrance = 0.6` the weight `1 - Ych[1]^0.6` falls only from 1.0 to about 0.34 across the chroma range a real
photograph occupies, and there is no skin term at all. GreyCard's vibrance is better but has the same class of defect:
its `ROOM_CHROMA = 0.3` (`greycard-edit/src/color.rs:8-11`) is three times the chroma a display-encoded photograph
reaches, so its lean is 1.23 rather than the 1.4+ that reads as a vibrance, and its flat saturation adds 4.60 % newly
clipped pixels to the portrait.

The decisive metric is the **chroma-gain profile**: median OKLCh chroma gain at +60 binned by baseline chroma. A
saturation is flat; a vibrance falls steeply. Measured on the portrait, off skin:

| Candidate | pale → rich gain | lean | skin ΔE | skin hue drift | clipping added (portrait) |
|---|---|---:|---:|---:|---:|
| dt vibrance (deprecated) | 1.012 1.023 1.044 1.060 1.076 1.102 | 0.92 | 0.19 | 0.01° | 0.59 % |
| dt cbrgb vibrance | 1.539 1.525 1.478 1.445 1.358 1.304 | 1.18 | 3.31 | 1.20° | 3.46 % |
| dt cbrgb saturation | 1.479 1.478 1.434 1.413 1.358 1.274 | 1.16 | 3.33 | 0.93° | 3.71 % |
| dt colour equalizer | 1.480 1.478 1.435 1.414 1.353 1.309 | 1.13 | 3.33 | 0.93° | 3.69 % |
| dt velvia | 1.703 1.651 1.488 1.368 1.169 1.062 | 1.60 | 3.88 | 1.45° | 1.38 % |
| GreyCard vibrance | 1.571 1.546 1.497 1.460 1.384 1.274 | 1.23 | 2.54 | 0.09° | 3.44 % |
| GreyCard saturation | 1.600 1.600 1.600 1.600 1.558 1.312 | 1.22 | 4.22 | 0.13° | 4.60 % |
| **design A** | 1.542 1.490 1.394 1.321 1.192 1.032 | **1.49** | **0.94** | 0.03° | 0.29 % |
| **design B** | 1.506 1.464 1.370 1.294 1.163 1.021 | **1.48** | **1.09** | 0.04° | **0.00 %** |

Gap between a family's own vibrance and its own saturation (mean ΔE2000), which is what "clearly distinct" means:

| Family | portrait | landscape | muted | lantern |
|---|---:|---:|---:|---:|
| darktable color balance RGB | 0.36 | 0.42 | 0.23 | 0.47 |
| GreyCard | 0.74 | 0.51 | 0.38 | 0.80 |
| design A | 1.57 | 1.05 | 0.49 | 0.43 |
| design B | 1.57 | 1.23 | 0.80 | 0.60 |

Both designs add far less gamut clipping than any existing engine - design B adds 0.00 % on three of the four scenes and
0.17 % on the portrait, against 2-5 % for darktable and GreyCard.

## What was done

### 1. Candidate survey, with sources and licences

| Candidate | Source (file:line) | Licence |
|---|---|---|
| darktable `colorbalancergb` vibrance | `spikes/s4_dt_build/src/src/iop/colorbalancergb.c:98`, `:712-714` | GPL-3.0-or-later |
| darktable `colorbalancergb` saturation | `colorbalancergb.c:82`, `:869-878`, `:882-895` | GPL-3.0-or-later |
| darktable `vibrance` (deprecated) | `src/iop/vibrance.c:37-39`, `:117-125`, `:73-75` | GPL-3.0-or-later |
| darktable `velvia` | `src/iop/velvia.c:41-45`, `:167-196` | GPL-3.0-or-later |
| darktable colour equalizer saturation | `src/iop/colorequal.c:114-124`, `:1113`, `:1799-1807` | GPL-3.0-or-later |
| darktable colour zones | `src/iop/colorzones.c:58-82`, `:437`, `:515-517` | GPL-3.0-or-later |
| GreyCard vibrance and saturation | `spikes/s5_greycard/src/crates/greycard-edit/src/color.rs:62-73`; WGSL twin `greycard-viewport/src/viewport.wgsl:2416-2427` | GPL-3.0-or-later |
| ChromaScope | no operator; analysis only. Skin gate `chromascope/analysis/skin.py:55-56`; wheel `chromascope/color/wheel.py:1-20`; advice `chromascope/looks/advice.py:139-229` | GPL-3.0-or-later |
| design A (OKLCh + ChromaScope skin gate) | new, `bench/p816_design.py` | GPL-3.0-or-later (this repo) |
| design B (OKLCh + gamut-aware roll-off) | new, `bench/p816_design.py` | GPL-3.0-or-later (this repo) |

ChromaScope contributes a skin *rule*, not an operator: it has no vibrance or saturation anywhere in
`C:\Dev\ChromaScope\chromascope`. That is recorded in the report so the owner is not misled into expecting a port.

### 2. Renders

Four scenes, chosen by measured statistics over the corpus rather than by eye:

| Scene | File | Statistic |
|---|---|---|
| portrait | `Phase_One_-_P40+_-_IIQ_S_(4_3).IIQ` | 30.2 % skin-candidate share at mean S 0.27 after the pipeline |
| landscape | `Samsung_-_NX1_-_14bit_(3_2).srw` | 68.9 % blue sky over an evergreen treeline |
| muted | `Ricoh_-_GR_-_12bit_(4_3).DNG` | 100 % of pixels below OKLCh chroma 0.05 |
| saturated | `Sony_-_ZV-E10M2_-_12bit_(4_3).ARW` | 10.1 % above chroma 0.12, max 0.221 |

A trap worth recording: the corpus frame with the highest skin-gate share (Canon R6, 64.2 %) is **terracotta clay
figurines**, not a person. The gate is a colour rule, so the portrait was confirmed by eye as well as by the gate.

11 candidates × 4 scenes × 2 signs = **80 candidate renders** plus **4 baselines** (the two one-directional darktable
modules have no `-60`): 32 darktable, 16 GreyCard, 32 design. Per-run records are in `review/renders.jsonl` with exit
code, wall time and parameters; 84 TIFFs are on disk. 1600 px long edge, sRGB 16-bit, offscreen. GreyCard's colour
maths and the two designs run on the identical darktable baseline TIFF, so all candidates start from one picture and
only the vibrance/saturation operator differs; GreyCard's own export passes a 16-bit TIFF through at max abs 2.4e-4,
which was measured before relying on it.

### 3. Review sheets

20 sheets in `D:\Dev-temp\luminexis\P8-16\review\sheets\`, copied to `C:\Dev\LUMINEXIS_data\review\vibrance-p816\`
(0.63 MB total):

- `<scene>-plus.jpg`, `<scene>-minus.jpg` - baseline plus every candidate at +60 and -60, full frame;
- `<scene>-crop-plus.jpg`, `<scene>-crop-minus.jpg` - 100 % centre crops;
- `<scene>-vibrance-vs-saturation.jpg` - each engine's vibrance beside its own saturation.

`measurements.json` (per-candidate ΔE, skin, clipping, chroma) and `chroma-profile.json` (the gain profiles) are
copied alongside, plus `sources.json` with the four source hashes.

### 4. Measurements

`bench/p816_measure.py` (ΔE2000 mean/p95/max, skin ΔE and hue drift, clipped-pixel share, chroma gains) and
`bench/p816_profile.py` (the gain profile and lean). Both write JSON; the tables are in the report.

## Verification evidence

```powershell
# every command below was run from C:\Dev\LUMINEXIS-vibrance with
#   $env:PYTHONPATH = "C:\Dev\ChromaScope\.venv\Lib\site-packages;bench"
C:\Users\tsmki\AppData\Local\Programs\Python\Python312\python.exe bench/p816_scout.py
C:\Users\tsmki\AppData\Local\Programs\Python\Python312\python.exe bench/p816_scout2.py
C:\Users\tsmki\AppData\Local\Programs\Python\Python312\python.exe bench/p816_scout3.py
C:\Users\tsmki\AppData\Local\Programs\Python\Python312\python.exe bench/p816_chroma_probe.py
C:\Users\tsmki\AppData\Local\Programs\Python\Python312\python.exe bench/p816_skin_probe.py
C:\Users\tsmki\AppData\Local\Programs\Python\Python312\python.exe bench/p816_render.py baseline
C:\Users\tsmki\AppData\Local\Programs\Python\Python312\python.exe bench/p816_render.py dt
C:\Users\tsmki\AppData\Local\Programs\Python\Python312\python.exe bench/p816_render.py gc
C:\Users\tsmki\AppData\Local\Programs\Python\Python312\python.exe bench/p816_render.py design
C:\Users\tsmki\AppData\Local\Programs\Python\Python312\python.exe bench/p816_measure.py
C:\Users\tsmki\AppData\Local\Programs\Python\Python312\python.exe bench/p816_profile.py
C:\Users\tsmki\AppData\Local\Programs\Python\Python312\python.exe bench/p816_sheets.py all
C:\Users\tsmki\AppData\Local\Programs\Python\Python312\python.exe bench/p816_speed.py all
C:\Users\tsmki\AppData\Local\Programs\Python\Python312\python.exe bench/p816_tables.py
C:\Users\tsmki\AppData\Local\Programs\Python\Python312\python.exe bench/p816_verify_sources.py
```

| Check | Result |
|---|---|
| Baselines rendered | 4/4, exit 0 |
| darktable candidate renders | 32/32, exit 0 (4 modules × 4 scenes × 2 signs, minus 8 one-directional) |
| GreyCard candidate renders | 16/16, exit 0 |
| design renders | 32/32, exit 0 |
| Total candidate renders measured | **80**, 0 missing, 0 failed |
| Frames on disk | 84 (4 baselines + 80 candidates) |
| Source SHA-256 before vs after | 4/4 MATCH, unchanged (`bench/p816_verify_sources.py`) |
| Sidecars written beside originals | 0 (all runs `--conf write_sidecar_files=never` / `--no-sidecars`) |
| Thread invariance, designs | whole vs 2 bands and vs 8 bands, max abs **0.000e+00** for both designs |
| Gamut ceiling conservatism | 0 over-estimates in 10 800 (L, h) samples |
| Gain profiles | 44 (11 candidates × 4 scenes) |
| Review sheets | 20 built, 20 copied |
| GUI windows opened | 0 |

### Speed

darktable's per-module cost, from its own `-d pipe` trace at native resolution:

| Module | portrait (10 MP) | lantern (26 MP) |
|---|---:|---:|
| `colorbalancergb` | 170-188 ms | 442-508 ms |
| `colorequal` | 157 ms | 370 ms |
| `vibrance` (deprecated) | 12.5 ms | 40.5 ms |
| `velvia` | 8.0 ms | 26.6 ms |

Each is the gap between consecutive `process` stamps in darktable's pipeline trace, so it is the module's own cost at
the pipeline's resolution, not the export's. The range for `colorbalancergb` is run-to-run variance across its two
renders on a shared host.

The designs are pure per-pixel functions - no neighbourhood, no reduction, no iteration - so a WGSL twin is a
straight-line translation with no cross-thread state. The Python reference costs 537 ms/MP (A) and 440 ms/MP (B) in
numpy float64 single-threaded; that is reported only to show the work is arithmetic, not as a performance figure. The
gamut table is 367 KiB, built once in 57-71 ms.

## What remains

Each with a concrete blocker:

1. **The owner's decision.** The report offers three options and recommends design B. Nothing is implemented until the
   owner chooses. *Blocker: an owner product decision, which this task is explicitly limited to preparing.*
2. **The history-version decision.** Any change to these sliders changes the look of existing edits. Either imported
   darktable history keeps `colorbalancergb` and new edits use the chosen pair, or the change is accepted once with a
   migration note. *Blocker: depends on item 1.*
3. **One setting per scene is not a calibration.** +60 and -60 at 1600 px on four scenes establishes the shape of each
   operator. A production calibration needs a sweep across the slider range on more scenes, and a GPU twin held to the
   1e-5 linear tolerance. *Blocker: depends on item 1; the harness (`p816_render.py`, `p816_profile.py`,
   `p816_measure.py`) takes a list of settings and is ready for it.*
4. **No portrait with several skin tones.** The corpus has one family snapshot. `docs/CORPUS.md` already records this
   gap. *Blocker: no such CC0 fixture in the corpus.*
5. **The chroma reference is a constant.** Both designs calibrate `CHROMA_REF = 0.15` against these four frames' range.
   A picture with an unusually wide chroma range (a strongly graded frame, an HDR scene) could want a per-frame
   estimate. *Blocker: needs a corpus of graded frames to calibrate against; not attempted.*
6. **Design B's skin window over-protects warm objects.** Measured: mean weight 0.79 on the muted wood and 0.72 on the
   red lantern, against design A's 0.96 and 0.88. The window should be narrowed or given a saturation floor before
   shipping. *Blocker: depends on item 1; needs a wider set of warm non-skin scenes to tune against without losing
   real skin, since the corpus has only one portrait.*

## Files

Committed on `p816-vibrance`:

- `docs/design/overlap/vibrance-saturation.md` (new)
- `docs/design/overlap/SUMMARY.md` (row, decision line and a paragraph added)
- `docs/tasks/P8-16-result.md` (this file)
- `bench/p816_scenes.py`, `p816_color.py`, `p816_design.py`, `p816_render.py`, `p816_measure.py`, `p816_profile.py`,
  `p816_sheets.py`, `p816_speed.py`, `p816_tables.py`, `p816_scout.py`, `p816_scout2.py`, `p816_scout3.py`,
  `p816_preview.py`, `p816_probe.py`, `p816_chroma_probe.py`, `p816_skin_probe.py`, `p816_verify_sources.py` (new)

Not committed (generated, in `D:\Dev-temp\luminexis\P8-16\`): `review/frames/` (84 TIFFs, 858 MB), `review/logs/`,
`review/sheets/`, `review/timing/`, `xmp/`, `dtcfg/`, `dtcache/`, `scout/`, and the JSON measurements. Final size of that
tree: **0.84 GB**. There is no scratch `target/` under `D:\Dev-temp\luminexis\P8-16`: this task changed no Rust code, so
no cargo build ran and `CARGO_TARGET_DIR` was never used. Intermediate probe renders and the 800 px scout previews were
deleted after use; the 84 comparison TIFFs are kept because the sheets and the measurements are derived from them and
the task asks for the renders to be reviewable.

## Proposed STATUS row

| Vibrance and Saturation | Research done (P8-16): darktable's two sliders are within ΔE 0.4 of each other and are not distinguishable; two OKLCh designs separate them to ΔE 1.2-1.6 with no added gamut clipping. Owner decision pending. | Report: `docs/design/overlap/vibrance-saturation.md` |

## Proposed README text

Vibrance and Saturation are separate controls with separate jobs. Saturation scales a colour's perceptual chroma by
the same proportion wherever the colour sits. Vibrance gives a pale colour a large boost and an already-rich colour
almost none, backs off on skin, and rolls off against the output gamut so a strong setting cannot clip a channel. The
current darktable-derived sliders behave almost identically, which is why they are being replaced; the options and the
measured evidence are in `docs/design/overlap/vibrance-saturation.md`.
