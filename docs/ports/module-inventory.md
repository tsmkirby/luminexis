# darktable 5.6.2 native module inventory (P7-04)

## Evidence and scope

The reference is the shipped darktable 5.6.2 runtime staged at `luminexis/runtime/darktable`; the source used for
parameter versions and source paths is the pinned read-only checkout at
`C:/Dev/LUMINEXIS/spikes/s4_dt_build/src`. The bridge probe used the existing
`luminexis/runtime/darktable/bin/dtbridge.dll` through `lx-dtbridge::Engine::load` and `Engine::history`. The shared
DLL was not rebuilt. Files were not written or renamed. SHA-256 snapshots before and after the complete read match for
all 109 inputs (see `bench/work/p704/hash-before.csv` and `hash-after.csv`).

The set is 4 files in `bench/work/corpus`, 88 files under `C:/Dev/LUMINEXIS_data/corpus/rawspeed`, 14 files under
`C:/Dev/LUMINEXIS_data/corpus/libraw`, and three generated small raster fixtures (`sample.jpg`, `sample.png`,
`sample.tiff`) in ignored `bench/work/p704`. All 109 loaded successfully. Each history item is enabled (flag `1`).
There are four distinct ordered stacks, listed with per-file membership below.

`dtb_history` returns only sequence, enabled flag and operation name. Parameter versions are not carried in that
response; the version column below is read from `DT_MODULE_INTROSPECTION(version, params_type)` in the pinned 5.6.2
source. It is the module parameter/legacy version, not an inferred version from the loaded history record. The loader
does not expose each live instance's converted blob version. Per-file enabled flags are all 1; version numbers are
identical for each module across rows.

## Modules required

Corpus count means number of the 109 auto-history lists containing the module. `0` means it is still required by the
semantic UI or an owner-approved upcoming feature, not that the default importer adds it.

| Module | 5.6.2 params version | Corpus files | Native exact port and CPU/GPU state (STATUS) | Defaults and legacy params | Camera data dependencies | Darktable source / native dossier |
|---|---:|---:|---|---|---|---|
| `rawprepare` | 2 | 106 | Yes; CPU bit-exact, GPU bit-exact | P7-01 default/history crosswalk pending; source dossier covers v1â†’v2 conversion | Decoder black/white levels, crop and sensor metadata; exact per-image values pending P7-03 | `src/iop/rawprepare.c`; [rawprepare](rawprepare.md) |
| `demosaic` | 6 | 101 | Yes, partial mode surface: RCD/X-Trans and listed Bayer modes have CPU/GPU evidence; AMaZE, AMaZE dual and LMMSE CPU port pending | P7-01 crosswalk pending; dossier documents module version and conversions | CFA, raw pixels, black/white levels, camera matrices/WB; per-image resolution pending P7-03 | `src/iop/demosaic.c`; [Bayer](demosaic-bayer.md), [RCD](demosaic-rcd.md), [X-Trans](demosaic-xtrans.md) |
| `colorin` | 7 | 109 | Yes; CPU bit-exact matrix and ICC paths; GPU matrix path only | P7-01 crosswalk pending; [colorin](colorin.md) contains current/legacy schema | Camera matrices and/or input ICC profile, depending on image/profile selection; P7-03 mapping pending | `src/iop/colorin.c`; [colorin](colorin.md) |
| `colorout` | 5 | 109 | Yes; CPU bit-exact including ICC/soft proof; GPU display encode, not universal ICC/soft-proof parity | P7-01 crosswalk pending; [colorout](colorout.md) documents versions | Output/work profile and ICC profile data; no camera-specific table dependency established | `src/iop/colorout.c`; [colorout](colorout.md) |
| `gamma` | 1 | 109 | Yes; CPU/GPU bit-exact | P7-01 crosswalk pending; no multi-version conversion evidenced in dossier | None identified | `src/iop/gamma.c`; [gamma](gamma.md) |
| `temperature` | 4 | 106 | Yes; CPU/GPU bit-exact | P7-01 crosswalk pending; [temperature](temperature.md) records current schema | As-shot WB and camera WB presets; per-image selection pending P7-03 | `src/iop/temperature.c`; [temperature](temperature.md) |
| `highlights` | 4 | 106 | Yes; CPU bit-exact all seven modes; GPU port listed in STATUS | P7-01 crosswalk pending; [highlights](highlights.md) | Some modes consult raw/CFA and camera-derived data; exact selection pending P7-03 | `src/iop/highlights.c`; [highlights](highlights.md) |
| `channelmixerrgb` | 3 | 106 | Yes; CPU/GPU bit-exact | P7-01 crosswalk pending; [channelmixerrgb](channelmixerrgb.md) | Camera matrices and WB/preset values can feed adaptation; per-image resolution pending P7-03 | `src/iop/channelmixerrgb.c`; [channelmixerrgb](channelmixerrgb.md) |
| `rotatepixels` | 1 | 2 | **No native exact port found**; CPU/GPU unavailable | No LUMINEXIS dossier or history-model coverage found; must model v1 params and legacy behavior | Orientation/rotation metadata; P7-03 confirmation pending | `src/iop/rotatepixels.c` (358 LOC); missing port, estimate **M (1â€“3 weeks)** |
| `exposure` | 7 | 106 | Yes; CPU/GPU bit-exact | P7-01 crosswalk pending; [exposure](exposure.md) | None; raw default exposure value is input/history state | `src/iop/exposure.c`; [exposure](exposure.md) |
| `flip` | 2 | 109 | Yes; CPU/GPU bit-exact | P7-01 crosswalk pending; v1â†’v2 is documented in [flip](flip.md) | EXIF orientation (and explicit user orientation) | `src/iop/flip.c`; [flip](flip.md) |
| `sigmoid` | 3 | 106 | Yes; CPU/GPU bit-exact | P7-01 crosswalk pending; dossier documents v1/v2â†’v3 | None | `src/iop/sigmoid.c`; [sigmoid](sigmoid.md) |
| `toneequal` | 2 | 0 | Yes; CPU bit-exact (native Rust), GPU bit-exact | P7-01 crosswalk pending; module dossier and fixture set exist | None identified | `src/iop/toneequal.c`; [toneequal](toneequal.md) |
| `colorbalancergb` | 5 | 0 | Yes; CPU/GPU bit-exact | P7-01 crosswalk pending; [colorbalancergb](colorbalancergb.md) | Color/work-profile matrices; no camera DB dependency established | `src/iop/colorbalancergb.c`; [colorbalancergb](colorbalancergb.md) |
| `colorequal` | 4 | 0 | Yes; CPU/GPU bit-exact | P7-01 crosswalk pending; [colorequal](colorequal.md) | Work-profile matrices/colour space, no camera DB dependency established | `src/iop/colorequal.c`; [colorequal](colorequal.md) |
| `shadhi` | 5 | 0 | Yes; CPU/GPU bit-exact (Gaussian/bilateral paths) | P7-01 crosswalk pending; [shadhi](shadhi.md) | Noise profile or other camera-derived data can affect module behavior; applicability pending P7-03 | `src/iop/shadhi.c`; [shadhi](shadhi.md) |
| `agx` | 7 | 0 | Yes; CPU bit-exact except documented undefined case; GPU available | P7-01 crosswalk pending; legacy conversion exists in source dossier/port | None identified | `src/iop/agx.c`; [AgX](agx.md) |
| `filmicrgb` | 6 | 0 | Yes; CPU bit-exact incl. highlight reconstruction; GPU available | P7-01 crosswalk pending; legacy mapping requires module dossier | None identified | `src/iop/filmicrgb.c`; [Filmic rgb](filmicrgb.md) |
| `basecurve` | 6 | 0 | Yes; CPU bit-exact except documented undefined case; GPU available | P7-01 crosswalk pending; defaults can be camera/preset-specific | Camera-specific auto preset/default selection; P7-03 history/preset resolution pending | `src/iop/basecurve.c`; [Base curve](basecurve.md) |
| `denoiseprofile` | 12 | 0 | Yes; synthetic and supported Leica wavelet cases CPU bit-exact; GPU stage complete; RAW-backed wavelet precision remains open | P7-01 crosswalk pending; source has incremental legacy conversions through v12 | Noise profile selected by camera and effective ISO; P7-03 resolution pending | `src/iop/denoiseprofile.c`; [denoiseprofile](denoiseprofile.md) |
| `lens` | 10 | 0 | Yes; CPU bit-exact, GPU embedded/vignette exact and lensfun within 1e-5 | P7-01 crosswalk pending; dossier covers schema/legacy handling | Lensfun camera/lens database plus embedded correction metadata; P7-03 resolution pending | `src/iop/lens.cc`; [lens](lens.md), [lensfun](lensfun.md) |
| `sharpen` | 1 | 0 | Partial product operator: exact darktable USM base plus the documented capture-driven detail extension; GPU stage exists | P7-01 crosswalk pending; [sharpen](sharpen.md) | None identified | `src/iop/sharpen.c`; [sharpen](sharpen.md), [capture sharpening](capture-sharpen.md) |
| `defringe` | 1 | 0 | No exact native port/dossier found | P7-01 model coverage pending | None identified | `src/iop/defringe.c`; missing port |
| Masks and blending (not one history `op_name`) | n/a | 0 | Partial: RAW blend modes, opacity and inversion CPU exact; RAW/RAW4 WGSL within 2.4e-7 of OpenCL. Lab/RGB, drawn/parametric masks, refinement and raster reuse open | History-model work must include blend state/mask serialization; P7-01 result unavailable for this mapping | Camera/profile-derived channels can participate in parametric masks; P7-03 applicability pending | `src/develop/blend.c`, `blend.h`, `masks/*`; [blend/masks](blend-masks.md) |

The zero-count rendering modules are required because rendering-character selection in
`luminexis/crates/lx-semantic/src/rendering.rs` offers `sigmoid`, `agx`, `filmicrgb`, and `basecurve`. The three
semantic adjustment modules `toneequal`, `colorbalancergb`, and `colorequal`, plus `shadhi`, are added/used by
`luminexis/crates/lx-app/src/worker.rs` (semantic controls and shadows/highlights).

## Default-history coverage

The enabled flag is 1 for every listed item. Stack IDs are ordered; each file's row membership gives its complete
ordered module list and parameter versions by cross-reference to the table above.

| Stack | Files | Ordered modules |
|---|---:|---|
| H1 | 99 | `rawprepare(2) â†’ demosaic(6) â†’ colorin(7) â†’ colorout(5) â†’ gamma(1) â†’ temperature(4) â†’ highlights(4) â†’ channelmixerrgb(3) â†’ exposure(7) â†’ flip(2) â†’ sigmoid(3)` |
| H2 | 5 | `rawprepare(2) â†’ colorin(7) â†’ colorout(5) â†’ gamma(1) â†’ temperature(4) â†’ highlights(4) â†’ channelmixerrgb(3) â†’ exposure(7) â†’ flip(2) â†’ sigmoid(3)` |
| H3 | 2 | `rawprepare(2) â†’ demosaic(6) â†’ colorin(7) â†’ colorout(5) â†’ gamma(1) â†’ temperature(4) â†’ highlights(4) â†’ rotatepixels(1) â†’ channelmixerrgb(3) â†’ exposure(7) â†’ flip(2) â†’ sigmoid(3)` |
| H4 | 3 | `colorin(7) â†’ colorout(5) â†’ gamma(1) â†’ flip(2)` |

Per-file membership is expanded below. The module order and version tuple for each stack are in the preceding table; every history item in every row is enabled (1).

| Stack | File basename | Flags |
|---|---|---|
| H1 | `Canon_-_EOS_250D_-_C-RAW_(1_1).CR3` | all enabled (1) |
| H1 | `Canon_-_EOS_R5_-_RAW__1.6_crop__dual-pixel_(3_2).CR3` | all enabled (1) |
| H1 | `Canon_-_EOS_R6_Mark_III_-_CRAW_(3_2).CR3` | all enabled (1) |
| H1 | `Canon_-_EOS_R6_Mark_III_-_RAW_(3_2).CR3` | all enabled (1) |
| H1 | `Canon_-_PowerShot_SX70_HS_-_C-RAW__1_1_(1_1).CR3` | all enabled (1) |
| H1 | `Canon_-_PowerShot_SX70_HS_-_C-RAW__16_9_(16_9).CR3` | all enabled (1) |
| H1 | `Canon_-_PowerShot_SX70_HS_-_C-RAW__3_2_(3_2).CR3` | all enabled (1) |
| H1 | `Canon_-_PowerShot_SX70_HS_-_C-RAW__4_3_(4_3).CR3` | all enabled (1) |
| H1 | `Canon_-_PowerShot_SX70_HS_-_RAW__1_1_(1_1).CR3` | all enabled (1) |
| H1 | `Canon_-_PowerShot_SX70_HS_-_RAW__16_9_(16_9).CR3` | all enabled (1) |
| H1 | `Canon_-_PowerShot_SX70_HS_-_RAW__3_2_(3_2).CR3` | all enabled (1) |
| H1 | `Canon_-_PowerShot_SX70_HS_-_RAW__4_3_(4_3).CR3` | all enabled (1) |
| H1 | `Sigma_-_DP0_Quattro.X3F` | all enabled (1) |
| H1 | `Sigma_-_DP1_-_3_2.X3F` | all enabled (1) |
| H1 | `Canon_-_Canon_PowerShot_A610_-_10bit_10bit_CHDK_ver._1.5.1_(4_3).CRW` | all enabled (1) |
| H1 | `Canon_-_Canon_PowerShot_ELPH_180_-_CHDK_ver._1.5.0.CRW` | all enabled (1) |
| H1 | `Canon_-_EOS_6D_-_RAW.CR2` | all enabled (1) |
| H1 | `Canon_-_EOS_D30_-_RAW_(3_2).CRW` | all enabled (1) |
| H1 | `Canon_-_Powershot_A640_-_10bit_10bit_CHDK_raw_dump_(4_3).CRW` | all enabled (1) |
| H1 | `Canon_-_PowerShot_S2_IS_-_10bit_10bit_DNG__CHDK_ver._1.0.0-1504_(4_3).CR2` | all enabled (1) |
| H1 | `Canon_-_PowerShot_SX220_HS_-_CRW.CRW` | all enabled (1) |
| H1 | `Adobe_DNG_Converter_-_Canon_EOS_5D_Mark_III_-_16bit_16bit_uncompressed_(3_2).DNG` | all enabled (1) |
| H1 | `Apple_-_iPhone_6s_Plus_-_16bit_(4_3).DNG` | all enabled (1) |
| H1 | `Canon_-_PowerShot_SX40_HS_-_12bit_12bit_CHDK_ver._1.0.0-1925_(4_3).DNG` | all enabled (1) |
| H1 | `Leica_-_M10-R_-_16bit_compressed_(3_2).DNG` | all enabled (1) |
| H1 | `Leica_-_SL2_-_14bit_uncompressed_(3_2).DNG` | all enabled (1) |
| H1 | `LG_-_H815_-_10bit_(16_9).dng` | all enabled (1) |
| H1 | `OnePlus_-_One_-_10bit_(4_3).dng` | all enabled (1) |
| H1 | `Pentax_-_K-r_-_12bit_(3_2).DNG` | all enabled (1) |
| H1 | `Ricoh_-_GR_-_12bit_(4_3).DNG` | all enabled (1) |
| H1 | `Samsung_-_SM-G950U_-_16bit_(16_9).dng` | all enabled (1) |
| H1 | `Fujifilm_-_FinePix_X100_-_12bit_12bit_uncompressed_(3_2).RAF` | all enabled (1) |
| H1 | `Fujifilm_-_X100T_-_14bit_14bit_uncompressed_(3_2).RAF` | all enabled (1) |
| H1 | `Fujifilm_-_X30_-_12bit_12bit_uncompressed_(4_3).RAF` | all enabled (1) |
| H1 | `Fujifilm_-_X-E5_-_14bit_lossless_compressed_(3_2).RAF` | all enabled (1) |
| H1 | `Fujifilm_-_X-S10_-_14bit_14bit_compressed_(3_2).RAF` | all enabled (1) |
| H1 | `Fujifilm_-_X-T30_III_-_14bit_compressed_(3_2).RAF` | all enabled (1) |
| H1 | `Fujifilm_-_X-T30_III_-_14bit_uncompressed_(3_2).RAF` | all enabled (1) |
| H1 | `Fujifilm_-_X-T4_-_14bit_14bit_lossless_compressed_(3_2).RAF` | all enabled (1) |
| H1 | `Nikon_-_1_J2_-_12bit_12bit_compressed_(Lossy_(type_2))_(3_2).NEF` | all enabled (1) |
| H1 | `Nikon_-_Coolpix_P7800_-_12bit_12bit_compressed_((7))_(4_3).NRW` | all enabled (1) |
| H1 | `Nikon_-_D100_-_12bit_12bit_compressed_(Uncompressed)_(3_2).NEF` | all enabled (1) |
| H1 | `Nikon_-_D1X_-_12bit_12bit_compressed_(3.0422960725076).NEF` | all enabled (1) |
| H1 | `Nikon_-_D1X_-_12bit_12bit_uncompressed_(3.0422960725076).NEF` | all enabled (1) |
| H1 | `Nikon_-_D2X_-_12bit_uncompressed_(3_2).NEF` | all enabled (1) |
| H1 | `Nikon_-_Z_fc_-_12bit_compressed_(Lossless)_(3_2).NEF` | all enabled (1) |
| H1 | `Nikon_-_Z_fc_-_14bit_compressed_(Lossless)_(3_2).NEF` | all enabled (1) |
| H1 | `Olympus_-_C5060WZ_-_12bit_(4_3).ORF` | all enabled (1) |
| H1 | `Olympus_-_E-10_-_16bit_(4_3).ORF` | all enabled (1) |
| H1 | `Olympus_-_E-M5_Mark_II_-_16bit_16bit__high-res__(4_3).ORF` | all enabled (1) |
| H1 | `OLYMPUS_-_STYLUS1_1s_-_16bit_(4_3).ORF` | all enabled (1) |
| H1 | `OM_System_-_TG-7_-_16bit_(4_3).ORF` | all enabled (1) |
| H1 | `Epson_-_R-D1_-_12bit_(3_2).ERF` | all enabled (1) |
| H1 | `Hasselblad_-_H3D_-_16bit_(4_3).3FR` | all enabled (1) |
| H1 | `Kodak_-_DCS760C_-_12bit_(3_2).DCR` | all enabled (1) |
| H1 | `Kodak_-_EasyShare_Z981.KDC` | all enabled (1) |
| H1 | `Kodak_-_KODAK_P712_ZOOM_DIGITAL_CAMERA_-_NAN.KDC` | all enabled (1) |
| H1 | `Sinarback_-_Sinarback_eVolution_75__Sinar_p3___f3_-_16bit_(4_3).sti` | all enabled (1) |
| H1 | `Leica_-_D-LUX_4_-_3_2.RWL` | all enabled (1) |
| H1 | `Leica_-_D-LUX_5_-_1_1.RWL` | all enabled (1) |
| H1 | `Leica_-_D-LUX_5_-_16_9.RWL` | all enabled (1) |
| H1 | `Leica_-_D-LUX_5_-_4_3.RWL` | all enabled (1) |
| H1 | `Leica_-_V-Lux_4_-_RWL_(4_3).RWL` | all enabled (1) |
| H1 | `Panasonic_-_DC-S1RM2_-_2.00.RW2` | all enabled (1) |
| H1 | `Panasonic_-_DC-S1RM2_-_2.71.RW2` | all enabled (1) |
| H1 | `Panasonic_-_DC-S5M2_-_12bit_(3_2).RW2` | all enabled (1) |
| H1 | `Panasonic_-_DC-S5M2_-_14bit_(3_2).RW2` | all enabled (1) |
| H1 | `Panasonic_-_DMC-LX7_-_16_9.RW2` | all enabled (1) |
| H1 | `Pentax_-__ist_DL_-_12bit_(3_2).PEF` | all enabled (1) |
| H1 | `Pentax_-__ist_DS_-_12bit_12bit_uncompressed_(3_2).pef` | all enabled (1) |
| H1 | `Pentax_-_645D_-_14bit_14bit_compressed_(4_3).PEF` | all enabled (1) |
| H1 | `Pentax_-_K10D_-_12bit_12bit_compressed_(3_2).PEF` | all enabled (1) |
| H1 | `Pentax_-_K-5_II_s_-_14bit_(3_2).PEF` | all enabled (1) |
| H1 | `Pentax_-_K-r_-_12bit_compressed_(3_2).PEF` | all enabled (1) |
| H1 | `Samsung_-_GX-1L_-_12bit_(3_2).PEF` | all enabled (1) |
| H1 | `Leaf_-_Aptus_22_-_16bit_(4_3).mos` | all enabled (1) |
| H1 | `Leaf_-_Credo_40_-_IIQ_L_(4_3).IIQ` | all enabled (1) |
| H1 | `Leaf_-_Credo_40_-_IIQ_Sv2_(4_3).IIQ` | all enabled (1) |
| H1 | `Phase_One_-_IQ180_-_IIQ_Sv2_(4_3).IIQ` | all enabled (1) |
| H1 | `Phase_One_-_P20+_-_IIQ_L_(1_1).IIQ` | all enabled (1) |
| H1 | `Phase_One_-_P40+_-_IIQ_S_(4_3).IIQ` | all enabled (1) |
| H1 | `Samsung_-_EX1_-_14bit_(4_3).SRW` | all enabled (1) |
| H1 | `Samsung_-_NX1_-_14bit_(3_2).srw` | all enabled (1) |
| H1 | `Samsung_-_NX500_-_12bit_12bit_lossless_compression_(3_2).SRW` | all enabled (1) |
| H1 | `Samsung_-_NX500_-_12bit_12bit_normal_compression_(3_2).SRW` | all enabled (1) |
| H1 | `Hasselblad_-_Lunar_-_12bit_(3_2).ARW` | all enabled (1) |
| H1 | `Minolta_-_DiMAGE_5_-_4_3.MRW` | all enabled (1) |
| H1 | `MINOLTA_-_DYNAX_5D_-_3_2.MRW` | all enabled (1) |
| H1 | `Minolta_-_Dynax_7D_-_3_2.MRW` | all enabled (1) |
| H1 | `Sony_-_DSLR-A200_-_12bit_12bit_compressed_(3_2).ARW` | all enabled (1) |
| H1 | `Sony_-_ILCE-7M5_-_14bit_(3_2).ARW` | all enabled (1) |
| H1 | `Sony_-_ILCE-7RM3_-_12bit_12bit_uncompressed_(3_2).ARW` | all enabled (1) |
| H1 | `Sony_-_ILCE-7S_-_14bit_14bit_compressed_(3_2).ARW` | all enabled (1) |
| H1 | `Sony_-_ILME-FX2_-_4_3.ARW` | all enabled (1) |
| H1 | `Sony_-_ZV-E10M2_-_12bit_(4_3).ARW` | all enabled (1) |
| H1 | `canon.cr3` | all enabled (1) |
| H1 | `d750.nef` | all enabled (1) |
| H1 | `leica.dng` | all enabled (1) |
| H1 | `z62.nef` | all enabled (1) |
| H2 | `Canon_-_EOS_50D_-_sRAW1_(mRAW)_(3_2).CR2` | all enabled (1) |
| H2 | `Canon_-_EOS_5D_Mark_III_-_sRAW1_(mRAW).CR2` | all enabled (1) |
| H2 | `Canon_-_EOS_6D_-_sRAW2_(sRAW).CR2` | all enabled (1) |
| H2 | `Nikon_-_D4S_-_12bit_12bit_compressed_((8))_(3_2).NEF` | all enabled (1) |
| H2 | `Nikon_-_D810_-_12bit_12bit_compressed_((8))__small_raw_(3_2).NEF` | all enabled (1) |
| H4 | `sample.jpg` | all enabled (1) |
| H4 | `sample.png` | all enabled (1) |
| H4 | `sample.tiff` | all enabled (1) |
| H3 | `Fujifilm_-_FinePix_S2Pro_-_3_2.RAF` | all enabled (1) |
| H3 | `Fujifilm_-_FinePix_S5000_-_4_3.RAF` | all enabled (1) |

## Prioritised missing native modules

Corpus need is the count of auto-history files requiring the missing module. Semantic or planned modules at count 0
remain product requirements and are ranked after history dependencies.

| Priority | Missing module/scope | Corpus files | Darktable source files | Size estimate | Concrete blocker |
|---:|---|---:|---|---|---|
| 1 | `rotatepixels` | 2 | `src/iop/rotatepixels.c` (358 LOC); likely shared geometry helpers in `src/imageio/imageio.c` | M (1â€“3 weeks) | No `ports/lx-op-rotatepixels` crate or dossier. Must capture its orientation/rotation params, ROI and pixel permutation against shipped 5.6.2. |
| 2 | Defringe for owner-approved local/global control | 0 history defaults; required by design | `src/iop/defringe.c` (429 LOC), `src/develop/blend.c` (2201 LOC) | M (1â€“3 weeks) for standalone op; local blend integration additional L | `docs/design/MASKS.md` requires local defringe; `DARKTABLE-FEATURES.md` calls for the darktable/GreyCard comparison. There is no exact native defringe port/dossier. |
| 3 | Drawn/parametric masks and blending | 0 history rows; owner-approved | `src/develop/blend.c` (2201), `src/develop/blend.h` (532), `src/develop/masks/masks.c` (2865), plus `brush.c`, `circle.c`, `ellipse.c`, `gradient.c`, `path.c` | XL (>8 weeks) | Current STATUS calls this partial; RAW blend, opacity and inversion are evidenced, while Lab/RGB, drawn/parametric masks, refinement and raster reuse remain open. |

Additional owner-approved work with a native foundation: profiled denoise is present as `ports/lx-op-denoiseprofile`,
but STATUS leaves RAW-backed wavelet precision open; lens correction is present and exact (GPU lensfun within 1e-5);
sharpening has an exact darktable USM base and GPU stage, with the additional capture-driven detail behavior documented
in `docs/design/SHARPENING.md`. They have zero auto-history hits in this corpus and are not ranked as missing native
ports.

## Cross-package hand-offs and limitations

- P7-01: the only visible result in this worktree is `docs/tasks/P7-01-wgpu30-result.md`, a wgpu migration report;
  it contains no native history/default/legacy-parameter model. Therefore every module's defaults/legacy crosswalk is
  **pending P7-01**, even where an individual port dossier documents its source defaults and `legacy_params` logic.
- P7-03: no `P7-03` result file is present in this worktree. Camera data assignments above use the bridge-free audit
  and source-level dependencies; corpus-resolved matrices, WB presets, noise profiles and lens metadata remain
  **pending P7-03**.
- The staged runtime logged that it could not load a Lensfun database from its `share/lensfun` search paths. This did
  not prevent history loading, but it means no default history item here demonstrates active lens correction.
- The source checkout is read-only and outside this worktree. No source or corpus file was changed.


