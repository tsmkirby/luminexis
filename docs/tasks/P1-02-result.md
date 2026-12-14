# P1-02 result: decode-support matrix

Status: DONE. Checked 2026-12-13, Windows 11. rawler `=0.8.0` (release build), darktable 5.6.2 `darktable-cli` (CPU, `--disable-opencl`, isolated cfg and cache, via `spikes/s3_oracle/oracle.py`, sRGB16 output).
Code and raw data: `tools/decode_matrix/` (`src/main.rs` rawler dump, `rawler.jsonl`, `dt_run.py`, `dt_results.json`, `compare.py`, `matrix.json`, `exif_bias.py`, `hilite_tags.py`, `nefcomp.py`, `subifd.py`, `extract.py`).

## Corpus defect (found and worked around)
The 8 Nikon "files" in `C:\Dev\LUMINEXIS_data\corpus\nikon\` are **0-byte stubs**. Their names contain `:` (from "(3:2)"), so NTFS stored the data in an **alternate data stream** (`...(3` with stream `2).NEF`). Ordinary tools see empty files. `extract.py` reads each stream with Python and writes it to `tools/decode_matrix/work/files/` (colon replaced by `x`); every copy's SHA-256 matches `manifest.json` (8 of 8). The corpus itself was never written (stream hashes re-verified after the run). Fix for the corpus: rename the files without `:` (owner decision, not done).
An earlier loop in this task reused the first file's bytes for every entry. That is fixed: each file is extracted and verified by its own SHA-256, and all results below use verified files.

## Matrix
WB = as-shot R and B coefficients with G = 1. "dt" = darktable 5.6.2. Black and white are rawler's values.

| File | rawler decodes | rawler dims | CFA | bits | black / white | WB (R, B) | colour matrix | crop x,y,w,h | active area | orient | decode s | dt renders | dt out dims | dt s |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Nikon D750 | yes | 6032x4032 | RGGB | 14 | 600 / 15520 | 2.0781, 1.2070 | yes (A, D65) | 8,8,6016x4016 | full | Normal | 0.14 | yes | 6032x4032 | 3.27 |
| Nikon D780 | yes | 6064x4040 | RGGB | 14 | 1008 / 15520 | 1.6250, 1.5508 | yes | 8,8,6048x4024 | full | Normal | 0.15 | yes | 6064x4040 | 3.28 |
| Nikon D850 | yes | 8288x5520 | RGGB | 14 | 400 / 15520 | 1.9004, 1.3755 | yes | 16,8,8256x5504 | full | Normal | 0.23 | yes | 8288x5520 | 6.96 |
| Nikon Z 5 | yes | 6040x4032 | RGGB | 14 | 1008 / 15520 | 1.6504, 1.6133 | yes | 12,8,6016x4016 | full | Normal | 0.14 | yes | 6040x4032 | 3.22 |
| Nikon Z 6II | yes | 6064x4040 | RGGB | 14 | 1008 / 15520 | 1.7266, 1.3359 | yes | 8,8,6048x4024 | full | Normal | 0.17 | yes | 6064x4040 | 3.32 |
| Nikon Z f | yes | 6064x4040 | RGGB | 14 | 1008 / 15892 | 1.8652, 1.2051 | yes | 8,4,6048x4032 | full | Normal | 0.13 | yes | 6064x4040 | 3.27 |
| **Nikon Z 8 ("8bit compressed")** | **NO** | - | - | - | - | - | - | - | - | - | - | **NO** | - | 1.27 (fails) |
| Nikon Z 9 ("8bit compressed") | yes | 8280x5520 | RGGB | 14 | 1008 / 15520 (dt: 15892) | 1.7109, 1.5430 | yes | 12,8,8256x5504 | full | Normal | 0.25 | yes | 8268x5520 | 6.37 |
| Leica M10 DNG (fixture) | yes | 5984x3992 | RGGB | 14-16 | 0 / 15000 | 2.0625, 1.2422 | yes (embedded) | 4,4,5976x3984 | none | Normal | 0.17 | yes | 5976x3984 | 3.28 |
| Canon R6 CR3 (fixture) | yes | 5568x3708 | RGGB | 14 | 512 / 14008 | 1.8027, 1.6406 | yes | 84,50,5472x3648 | 72,38,5494x3662 | Normal | 0.10 | yes | 5496x3670 | 2.78 |

rawler reports `bps` 16 (storage) for all; pixel maxima are at most 16383, so the data are 14-bit. Decode time is rawler `decode_file`, one thread, warm cache. dt time is wall time of the whole darktable-cli process (start, decode, default sigmoid pipeline, 16-bit TIFF write). No decoded file is blank (max pixel 3591 for the dark D850 up to 16383), but pixel-exact agreement with darktable was not tested here (S1 did Leica and Canon).

## Agreement, rawler vs darktable
Method: darktable embeds its full applied history as XMP in the output TIFF (tag 700). `compare.py` parses the `rawprepare` params (crop L,T,R,B, black x4, white), `temperature` params (WB) and `exposure` params from it; the output TIFF size gives the final dimensions. No sidecar is written; the oracle copies inputs to a temp dir.

- **WB coefficients: identical on all 9 decoded files** (max abs difference 0.0 at 5 decimals after G normalisation).
- **Black levels: identical on all 9.** White level identical on 8; **Z 9 differs** (rawler 15520, darktable 15892). A rawler camera-database difference to watch, since a wrong white level misplaces highlight clipping.
- **Dimensions and crop differ, by policy rather than error.** darktable crops only a small vendor margin: none on the Nikons (output equals the full sensor array), except the Z 9 where it drops 12 px on the right (8268 wide); Canon 72,38 (5496x3670); Leica 4,4 (equals rawler's crop). rawler's `crop_area` is the manufacturer's recommended crop and is smaller by 8-16 px per axis on every Nikon (e.g. D750 6016x4016 vs 6032x4032). On the Canon, rawler crop 5472x3648 vs darktable 5496x3670; rawler's own active area 5494x3662 is still 2 px off darktable. Only the Leica matches exactly. For oracle comparison use darktable's `rawprepare` crop; for the product choose the working rectangle deliberately and document it.
- **Exposure bias (the S1 open question).** The +0.5 EV darktable applied to the Canon R6 is **not** the EXIF `ExposureBiasValue`. It is the **highlight-preservation compensation** (`compensate_hilite_pres`, on by default) in darktable's exposure module, derived in `exif.cc` `_check_highlight_preservation` from maker-specific tags:
  - Canon: `Exif.Canon.LightingOpt` (makernote tag 0x4018, index [2]; `AutoLightingOptimizer` in CR3): 0 Standard = +0.50 EV, 1 Low = +0.33, 2 Strong = +0.66. The R6 file has `LightingOpt = (60,0,0,...)`, state 0, hence +0.5 EV. Confirmed directly from the CR3 makernote box `CMT3`.
  - Nikon: `Exif.Nikon3.ActiveDLighting` (makernote 0x22): 3 normal +0.33, 5 high +0.66, 7 +1.0, 8 +1.10, 9 +1.20; `ColorSpace` (0x1e) = 4 (HLG) +2.0. In this corpus the **Z 9 has ActiveDLighting = 3, so darktable adds +0.33 EV**; all other Nikons are 0 (the Z 6II holds 65535, no bias). Fujifilm DR200/DR400 give +1/+2 (not in the corpus).
  - The standard EXIF `ExposureBiasValue` (tag 0x9204) is separate; darktable also subtracts it (`compensate_exposure_bias`). It is 0/1 in the CR3, 0/6 in every Nikon, 0/10 in the Leica. **rawler reads it correctly** (`exif.exposure_bias`), but it does **not** expose the Canon LightingOpt or Nikon ActiveDLighting tags (no handling in rawler 0.8.0). Matching darktable's default brightness needs a makernote reader for them (an exiv2-class library, or a small own parse; `hilite_tags.py` is a 30-line proof using tifffile). darktable's strengths (0.33/0.5/0.66) are its own "estimated" heuristics, so we may copy or drop them.
- darktable's stock exposure for every file: +0.7 EV, black -0.000244, compensate-bias on, compensate-hilite on (scene-referred workflow default); WB preset as-shot.

## Nikon Z 8 and Z 9 "8bit compressed" NEFs
- **Z 8: rawler 0.8.0 fails** with `NEF compression Some(HighEfficency) is not supported` (enum 13; `HighEfficencyStar` 14 is rejected too, `decoders/nef.rs`). **darktable 5.6.2 fails too**: rawspeed reports `corrupt ... Out of bounds access in ByteStream`; LibRaw is whitelisted only for `cr3 x3f` in this build, so there is no fallback; then `could not export` (rc 1). The Z 8 raw strip is 17.1 MB for 45.7 MP, about 3 bits per pixel, consistent with high-efficiency coding.
- **Z 9: both decode.** The sample's raw strip is 49.7 MB for 45.7 MP (about 8.7 bits per pixel) with TIFF compression 34713 (Nikon), which looks like ordinary lossless-compressed 14-bit, not HE, despite the file name. So the corpus has **one** real HE file (Z 8); the Z 9 HE case is untested. We need one sample each of "HE" and "HE*" from both bodies.
- What support would take (from my background knowledge, not verified online in this task; check before committing): Nikon HE and HE* use the **TicoRAW** codec (intoPIX TICO, a proprietary, patent-encumbered low-latency wavelet codec, SMPTE RDD 35 family). To my knowledge there is no widely known permissively licensed open decoder; Adobe and Nikon software decode it. Options: (1) wait for, or contribute to, rawler or LibRaw support, checking licence and patents; (2) clean-room implementation from published material, if the licence permits; (3) workaround: the user converts HE NEFs to DNG with a licensed tool and we ingest the DNG; (4) report "unsupported compression" clearly. Recommended: (4) now, (3) documented, (1) tracked.

## Failures and causes
| File | Tool | Cause |
|---|---|---|
| Z 8 HE NEF | rawler 0.8.0 | HighEfficency (13) compression not implemented; explicit error, no panic |
| Z 8 HE NEF | darktable 5.6.2 | rawspeed cannot parse the HE strip; LibRaw fallback limited to cr3/x3f here |
| the 8 Nikon corpus files | any file-based tool | 0-byte stubs (data in alternate data streams because of `:` in names), not a decoder problem |

Minor: rawler `exif.iso_speed` was `None` for every file (not needed for decode).

## Recommendations (decoder strategy)
1. **rawler primary.** It decoded 9 of 10 files (all 14-bit Nikon, Leica DNG, Canon CR3), with WB and black levels identical to darktable's rawspeed, in 0.1-0.25 s each. Pure Rust, no FFI. Pin `=0.8.0`.
2. **Do not trust rawler's database for crop and white level blindly.** Keep an explicit per-camera working-area and white-level table or tests (the Z 9 white 15520 vs 15892 shows the risk).
3. **Metadata:** add a makernote-capable read for Canon LightingOpt and Nikon ActiveDLighting if matching darktable's default brightness matters. Standard `ExposureBiasValue` already works.
4. **HE and HE* NEFs:** unsupported by rawler and darktable today. Do not promise them in Phase 1; show a clear error, document DNG conversion, track upstream.
5. **Bridge fallback (darktable or LibRaw) is optional, not default.** darktable fails the same Z 8 here, so it adds no HE coverage. LibRaw was not tested for HE; re-test with a current build.
6. **Fix the corpus** (rename files without `:`) and add: a real Z 9 HE/HE* sample, Sony ARW, Fujifilm X-Trans, OM ORF, Panasonic RW2, Canon with Auto Lighting Optimizer off, sRAW/mRAW.

## Reproduce
In `tools/decode_matrix`: `cargo build --release`; `python extract.py`; `target/release/decode_matrix.exe work/files/* > rawler.jsonl`; `python dt_run.py work/files` (about 40 s); `python compare.py`. Not modified: ChromaScope, corpus, fixtures (copies' MD5 unchanged before/after). No git, no windows, `luminexis/` untouched.
