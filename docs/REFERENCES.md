# Lightroom reference renders: export instructions for the owner (v1, 2026-12-14)

**Status: DEFERRED (owner, 2026-12-14).** Lightroom/Capture One benchmarking happens after everything is built. Nothing
needs exporting now; during the build we evaluate against darktable and GreyCard (ADR-002 amendment).

**Purpose.** ADR-002 makes Lightroom the quality and look standard. These exports are the references that every module's
"image quality" and "artistic output" evaluation is judged against. Only the owner can make them, in Lightroom Classic.
Automated agents never drive it.

## 0. Protect the originals
1. Copy the RAWs below into a new folder, `C:\Dev\LUMINEXIS_data\references\lightroom\src\`. The originals in `corpus\`
   are immutable fixtures; Lightroom must never see them, because it can write XMP or DNG files beside a RAW.
2. Import that folder with **Add** (not Copy as DNG).
3. Leave "Automatically write changes into XMP" **off** (Catalog Settings › Metadata).
4. Check that the raw defaults are **Adobe Default** (Preferences › Presets › Raw Defaults).

**Files** (10). Use the `Z_8` file too: darktable can't decode it, so the Lightroom render is the only reference we'll
have for it.

| Source | Files |
|---|---|
| `C:\Dev\LUMINEXIS_data\corpus\nikon\` | the 8 NEFs: D750, D780, D850, Z 5, Z 6 II, Z 8, Z 9, Z f |
| `C:\Dev\LUMINEXIS\spikes\s3_oracle\fixtures\` | `canon_r6.cr3`, `leica_m10.dng` |

## 1. Export settings (the same for every set)
- TIFF, **16-bit**, **ProPhoto RGB**, compression none.
- No resize, no output sharpening, no watermark.
- Metadata: All.
- Destination: `C:\Dev\LUMINEXIS_data\references\lightroom\<set>\`.
- File name: `{original file name}__<set>.tif`.

## 2. The sets
| Set | Which photos | Settings |
|---|---|---|
| `A_adobe_color` | all 10 | Profile **Adobe Color**, everything else at the defaults; this is Lightroom's default look, including its default sharpening and noise reduction |
| `B_camera_matching` | all 10 | Profile › Camera Matching › the brand's **standard** profile (Nikon "Camera Standard", Canon "Camera Standard"; for the Leica use whatever Camera Matching offers, or skip it). Everything else at the defaults |
| `C_edits` | D750, Z 6 II, Leica M10 | Adobe Color plus **one** slider per virtual copy: Exposure +1.00, Contrast +50, Highlights −100, Shadows +100, Whites +50, Blacks −50, Vibrance +50, Saturation +50. Suffix each file name with the slider, e.g. `__C_shadows+100` |

That makes 10 + 10 + 24 = 44 exports. Virtual copies plus one batch export is the quickest way.

**Finally:** write `C:\Dev\LUMINEXIS_data\references\lightroom\VERSION.txt` with the Lightroom Classic version and the
Process Version shown in Calibration.

## 3. Camera Matching looks for LUMINEXIS: how we get them legitimately
We **will not decompile Lightroom, or extract and ship Adobe's camera profiles**:
- Adobe's licence forbids reverse engineering.
- The profile data (the DCP files under `C:\ProgramData\Adobe\CameraRaw\CameraProfiles`) is Adobe's copyrighted work,
  licensed for Adobe software; it cannot go into a GPL app.
- Anything derived from it would contaminate the codebase.

The same result can be reached cleanly in two ways.
1. **Learn the manufacturer's look from the camera itself.** Camera Matching profiles are Adobe's approximation of the
   camera's own JPEG rendering. That target is in every RAW (the embedded full-size JPEG) and in RAW+JPEG pairs.
   GreyCard's `greycard-match` (GPL, SOURCING tier 2 BORROW) already fits a camera's JPEG look from RAW/JPEG pairs. We
   adopt that approach and build our own "Camera look" profiles from manufacturer JPEGs. They are ours, shippable, and
   aimed at the same target Adobe aims at.
2. **Users may load DCP profiles they already own.** Once the DCP parser is borrowed from GreyCard, LUMINEXIS can read
   DCPs from a folder the user chooses, as RawTherapee does. We ship none.

The `B_camera_matching` exports are used **only as an evaluation reference**: is our learned camera look as close to the
manufacturer's intent as Adobe's is? No Adobe data enters the product.
