# Sourcing hierarchy: port from darktable, borrow from GreyCard, or build (v1, 2026-12-14)

**Evidence:**
- `docs/tasks/P3-07a-greycard-inventory.md` (Haiku): the stages, sizes and provenance;
- `P3-07b-result.md` (Sol): the RAW side, checked line by line against darktable 5.6.2;
- `P3-07c-result.md` (Sol): the scene/display side and infrastructure;
- `P3-07d-result.md` plus `docs/tasks/p307d/` (Luna's harness, run by Opus): a linear measurement;
- `P3-07e-result.md` (Terra): UI.

Opus spot-checked the provenance and departure claims (AgX header, dehaze header, the mixer's OKLab bands); they hold.

## The rule
1. **Image science up to the display transform is the darktable parity zone.** "Compatible render" means numerically
   darktable's. Those stages are **ported from darktable** against the live oracle, bit-exact where achievable.
   GreyCard's ports of the same algorithms (RCD, AMaZE, opposed highlights, dehaze, AgX…) all carry documented
   departures, so they cannot pass our oracle unchanged. **For their GPU twins, read GreyCard's WGSL**; don't lift
   its CPU maths.
2. **What darktable doesn't do, or does worse, and GreyCard does well and self-contained, is borrowed**, with
   attribution in `docs/THIRD_PARTY.md`. Each borrowed piece is an **explicit, versioned option**. With it off, parity is
   unchanged, and it has its own quality evidence.
3. **Where LUMINEXIS differs, we build:**
   - semantics and UI;
   - ChromaScope colour intelligence;
   - the edit store (originals are immutable, and there are no sidecars beside them);
   - the library;
   - the pipeline infrastructure (`lx-pipe`).

## Tier 1: PORT-DT (darktable is source and oracle)
| Piece | darktable module | Notes | Est. days |
|---|---|---|---:|
| exposure | exposure | **bit-exact 42/42** | done |
| sharpen | sharpen | **bit-exact 36/36**; live swap P3-01 | done |
| sigmoid, colorequal | sigmoid, colorequal | dossiers approved with corrections (P3-03) | — |
| colorbalancergb, rgbcurve | same | ports exist; residuals open | — |
| tone equalizer | toneequal | Highlights, Shadows, Whites, Blacks and tone touch drive it | 8–13 |
| colour calibration / WB | temperature, channelmixerrgb | CAT16 | 3–5 + large |
| levels and crop | rawprepare | GreyCard clamps where darktable does not (`develop/mod.rs:1213`) | 3–5 |
| highlights | highlights (opposed first, then segmentation) | GreyCard neutralises clipped areas differently | 6–10 |
| demosaic | RCD first, then VNG4, AMaZE, dual, Markesteijn | GreyCard WGSL for the GPU twins | 6–9 each |
| input colour | colorin → linear Rec.2020 | tap camera RGB too | 5–9 |
| detail | denoiseprofile, CA (cacorrect) | GreyCard WGSL as reference | 10–16 / 6–10 |
| presence | bilat (local contrast), hazeremoval | GreyCard's local contrast is a different design | 7–12 each |
| geometry and optics | crop, flip, lens (lensfun) | | 5–13 |
| AgX | agx | GreyCard fixes it to Blender defaults; port the full module | 8–12 |

### Tone mappers: full support (owner, 2026-12-14)
LUMINEXIS fully supports darktable's **AgX, Sigmoid, Filmic rgb and Base curve**: every mode, option and legacy version
is ported faithfully (PORT-DT), with darktable as the oracle. The deprecated `globaltonemap` and `tonemap` are excluded.
**How we present them is BUILD:** our own innovative "Rendering" experience (Terra ideation P4-05), falling back to
Lightroom-like wherever that is more intuitive. GreyCard's AgX (fixed to Blender defaults) and its per-channel curve are
noted as differences, not sources.

| Mapper | darktable source | Status |
|---|---|---|
| Sigmoid | `sigmoid.c` (982) | dossier and Sol review; bit-exact work P3-08b (Grok) |
| AgX | `agx.c` (2844) | dossier P4-03 (Sol) |
| Filmic rgb | `filmicrgb.c` (4757) | dossier P4-03 (Sol) |
| Base curve | `basecurve.c` (2151) | dossier P4-03 (Sol) |

## Tier 2: BORROW-GC (lift with attribution, as explicit options)
| Piece | GreyCard source | Why borrow | Est. days |
|---|---|---|---:|
| DNG opcodes, gain-table maps, DNG warp | `core/opcodes.rs`, `gain_table.rs`, `develop/warp.rs` | broader than darktable; a file-native DNG mode | 6–10 |
| DCP profiles (HueSatMap, LookTable) | `core/dcp.rs`, `develop/profile.rs` | darktable has no DCP; camera-matching profiles | 6–10 |
| OKLab output gamut compression | `render/gamut.rs` | better gamut mapping at export | 6–10 |
| Export resize and output sharpening | `render/lanczos.rs`, `reduce.rs`, `output_sharpen.rs` | small and self-contained | 3–9 |
| Look tables (LUT loader) | `core/lut.rs` | Looks panel (only CC BY-SA LUTs, never FiveK) | 4–7 |
| Defringe | `develop/defringe.rs` (RawTherapee, OKLab) | darktable's defringe is weaker | 5–8 |
| Scopes | `viewport/scope.rs`, `scope.wgsl` | GPU binning, readback | 4–7 |
| Camera colour match | `greycard-match` | learns a camera's JPEG look; pairs with ChromaScope | 8–14 |
| Lightroom/XMP import | `greycard-edit-io` | migration path for users | 5–9 |
| Slider widget, keyboard map | `greycard-slint/ui/kit/slider.slint`, `greycard-ui/src/keys.rs` | mature interaction details (Terra) | 2–4 |

## Tier 3: REFERENCE-GC (read, don't lift)
- **Rendering on the GPU:**
  - the CPU-reference/WGSL-twin test pattern and GPU plumbing (`greycard-gpu`);
  - the WGSL for demosaic, CA, denoise, dehaze, sharpen and local contrast.
- **Pipeline structure:**
  - the resolved stage list per purpose;
  - the layering test;
  - kept-point caching (copy the pattern into `lx-pipe`).
- **Learned denoise:** now in port scope (owner, 2026-12-15). Port both darktable's and GreyCard's; see `PORT-FOCUS.md`.
- **Learned highlight fill, a per-frame noise estimator:** possible later "quality modes". Check `hl-1.bin` provenance
  first.
- **Retouch, X-Trans CA, the display curve:** as alternatives to study.
- **UI panels:** accordion, filmstrip, presets/history, masks, crop overlay, theme tokens.

## Tier 4: BUILD (LUMINEXIS's own Rust)
- The semantic layer and Develop UI (`lx-semantic`, `lx-app`): tone touch, inspector, variation strip, Live wheel, edit
  river, command bar.
- **`lx-chroma`:** ChromaScope analysis ported from Python (it stays the oracle), and a **ChromaScope-driven OKLab grading
  core** as a versioned native operator next to the parity render.
- The masks and scope system (shared semantic ownership; not GreyCard's finish weights).
- **The edit store and library:**
  - versioned edits and snapshots in the app store, never beside originals; GreyCard's sidecar model conflicts;
  - the Library Space time river.
- **`lx-pipe`:** stage graph, live swap (P3-01), taps, caching, GPU twins.
- **A decode adapter for upstream rawler**, promoted per format only after parity with darktable's decode
  (rawspeed/LibRaw stays the oracle). The Z8/Z9 high-efficiency NEFs are out of scope.
- Output ICC and soft proof on lcms2.

## The linear measurement (P3-07d)
GreyCard `develop` was run at darktable-matched settings (RCD, opposed highlights, no CA, no hot-pixel repair). Darktable
was run with sigmoid off. Both are linear Rec.2020, compared after a single exposure gain (dE OKLab ×100).

| File | Brightness ratio | Mid-tones median / p95 | Note |
|---|---:|---:|---|
| Nikon D750 | 0.98 | 0.05 / 0.14 | effectively identical |
| Nikon D850 | 0.96 | 0.24 / 0.29 | close |
| Nikon Z6 II | 0.87 | 0.11 / 0.38 | close after gain |
| Nikon Zf | 0.98 | 0.46 / 3.97 | texture-wide differences with a flat sky: most likely a sub-pixel crop-phase misregistration (the alignment is integer-only); unverified |
| Leica M10 | 0.86 | 0.20 / 0.43 | 14% darker (DNG baseline exposure handling) |
| Canon R6 | 0.66 | 0.95 / 4.44 | 34% darker, and colour differs; unexplained |

The highlights column is not comparable: GreyCard's linear TIFF is 16-bit, so it clips at 1.0.

**Reading:** on clean Nikon files GreyCard's RAW side lands within a fraction of a dE of darktable in the mid-tones. That
makes its WGSL a trustworthy guide for GPU twins. The Canon and Leica brightness offsets and the code-level departures
confirm that its CPU code is not a parity source.

## Order of work this implies
1. Finish the parity core in the order it is already running: exposure ✔, sharpen ✔ → **live swaps** (P3-01) → sigmoid
   → toneequal → colorbalancergb, colorequal, rgbcurve → channelmixerrgb/temperature.
2. `lx-chroma` (BUILD) in parallel, since it is independent of the pipe.
3. Then the RAW side: rawprepare → highlights → RCD → colorin, with GreyCard WGSL as the GPU reference. Meanwhile
   rawler decode sits behind a parity gate.
4. The Tier 2 borrows as options, once `lx-pipe` hosts native stages: gamut compression, export resize/sharpen, LUTs,
   DCP, DNG opcodes, camera match.

## Masks (owner decision, 2026-12-15): BORROW-GC
The owner prefers GreyCard's masking over darktable's per-module blend masks. **Borrow GreyCard's masking tools and its
AI masks** (subjects, objects, skies, people, down to eyes, lips, hair and clothing). This supersedes the P3-07c "Masks:
BUILD" recommendation.

**Conditions:**
- **Model licences:** every model GreyCard downloads (BiRefNet MIT; SAM, DA3, LaMa and RoRem each under their own
  licence) is checked against a public GPL-3.0 release and recorded in `THIRD_PARTY.md`.
  - Models are downloaded on first use, after a licence prompt, as GreyCard does; never bundled unless the licence
    allows it.
  - Non-commercial weights stay excluded.
- **Runtime:** ONNX Runtime (MIT) loaded as a dynamic library (`ort`). Verify that `hl-1.bin`-style blobs have stated
  provenance before reuse.
- **Architecture:**
  - masks produce per-pixel weight maps (on the GPU) that drive **local adjustment layers**: each mask carries its own
    semantic adjustments, blended through the native pipeline (the DEVELOP-UI scope header and Masks panel);
  - not darktable's per-module blendops;
  - global edits stay parity-checked; local layers are our own versioned stages.
- **Privacy:** AI masks run locally, never upload, and network access is used only to fetch a model (as in GreyCard,
  and as in ChromaScope's ADR-13).

**Inventory:** `docs/tasks/P5-07-greycard-masks-inventory.md`. **Plan:** `docs/design/MASKS.md`.

## Read-only reference sources fetched for research (not shipped)

Third-party source trees that are read as specifications or used as oracles, never modified and never committed. Each
is recorded with its exact release, download URL and SHA-256 so a later run can prove it read the same bytes.

| Source | Release | Licence | URL | SHA-256 | Local path |
|---|---|---|---|---|---|
| RawTherapee | 5.13 (2026-07-26) | GPL-3.0-or-later | `https://github.com/RawTherapee/RawTherapee/releases/download/5.13/rawtherapee-5.13.tar.xz` | `23bdff4b1817e1274c11a94b11d21cac59e9c1b1d209795d3194710ee73e77bf` | `spikes/rawtherapee-5.13/` |
| ART | 1.26.12 (2026-12-12) | GPL-3.0-or-later | `https://github.com/artraweditor/ART/releases/download/1.26.12/ART-1.26.12.tar.xz` | `4febeac71573f9d33ac49affec652d6c1359ad71fd1b88992867566fa3b86ca0` | `spikes/art-1.26.12/` |

RawTherapee's release also publishes `rawtherapee-5.13.tar.xz.sha256`; the hash above was checked against it.

### Measured data from P8-30 (the Lightroom reference)

The vibrance/saturation report's third edition is built on a directly measured table of Camera Raw 18.7's Vibrance,
published by the MIT-licensed [rawmakase](https://github.com/pch/rawmakase) project. It is *measurement data about a
commercial product's output*, not Adobe code, assets or profiles, and it is not shipped.

| Artefact | Licence | URL | SHA-256 | Local path |
|---|---|---|---|---|
| `raw_vibrance.bin` (Camera Raw 18.7 Vibrance, 36 x 12 x 11 grid, 152,064 bytes) | MIT | `https://raw.githubusercontent.com/pch/rawmakase/main/crates/rawmakase-engine/src/develop/raw_vibrance.bin` | `c5cbe0b72fd5b30c4eadce273ccd741f02b18e226de1d7327e76c7a8ad168804` | `bench/work/p830/` (gitignored) |
| rawmakase `LICENSE` | MIT | `https://raw.githubusercontent.com/pch/rawmakase/main/LICENSE` | `accaa7d72f35ed1c...` | `bench/work/p830/rawmakase-LICENSE` |

`bench/p830_fetch.py` downloads both and verifies the hash; `python bench/p830_fetch.py --check` re-checks without
downloading. Nothing from rawmakase's code is copied into LUMINEXIS: `bench/p830_lightroom.py` is a fresh
implementation of the formula and interpolation rule its documentation publishes.

Lightroom Classic 16.0.1 and Camera Raw 19.0 are installed on this machine. Neither was run or automated; no GUI window
was opened. The report asks the owner for the exports that would let the model be checked against real Lightroom output.

Both trees are in `.gitignore` and are read-only after download. The portable Windows builds used as render oracles in
P8-29 are not committed either: they live only under `D:\Dev-temp\luminexis\P8-29\`.

| Oracle build | Release asset | Purpose |
|---|---|---|
| RawTherapee 5.13 | `RawTherapee_5.13_win64_x86_64_release.zip` | `rawtherapee-cli.exe`, offscreen renders |
| ART 1.26.12 | `ART_1.26.12_Win64_portable.7z` | `ART-cli.exe`, offscreen renders |

`bench/p829_verify_sources.py` re-checks all four hashes.
