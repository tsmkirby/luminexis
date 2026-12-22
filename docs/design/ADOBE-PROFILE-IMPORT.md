# Import Lightroom profiles

Planned for the first Windows test build after the [native and core gates](../ROADMAP-TEST-BUILD.md).
A photographer can bring locally installed camera profiles, lens corrections, and colour looks into
LUMINEXIS and keep using them in saved edits. The first build qualifies a subset for rendering and
reports which other files it found and why they cannot be applied.

## Integration points

| Concern | Existing boundary | Planned extension |
| --- | --- | --- |
| Camera colour | `lx-camdata/src/profiles.rs` resolves camera matrices and ICC; `lx-pipe/src/raw_prefix/color.rs` and the native GPU colour path apply input colour. | Resolve a matching DCP and prepare its input transform, calibration tables, and rendering components. Keep the ICC path in `lx-cms`. |
| Optics | `lx-pipe/src/raw_prefix/lens.rs`, `lx-pipe/src/gpu/pipe/native_lens.rs`, and `lx-op-lens` apply embedded and Lensfun corrections, including ROI and mask geometry. | Add an LCP source that prepares its own optical model for the existing resampling and geometry interfaces. |
| Looks | `lx-pipe` owns the native render graph. The [rendering profiles design](RENDERING-PROFILES.md) proposes GreyCard's `.cube` support for a later camera-match look. | Build or reuse a GPL-compatible RGB LUT sampler with a GPU implementation. Use it for both `.cube` and the RGB table in compatible XMP looks. |
| Edit state | `lx-semantic` composes settings over a baseline; `lx-library/src/edit_history.rs` persists revisions; `lx-app` owns Develop and Export. | Record immutable profile revisions and amount in history. Resolve the same assets and parameters for each rendering entry point. |

## Implementation sequence

1. **Local discovery and storage.** Add **Import Lightroom Profiles** and file or folder selection. On
   Windows scan the shared `%ProgramData%\Adobe\CameraRaw` and per-user `%APPDATA%\Adobe\CameraRaw`
   roots for `CameraProfiles`, `LensProfiles`, and `Settings`. For macOS use the corresponding system and
   user `Library/Application Support/Adobe/CameraRaw` roots when that build is tested. Scan recursively to
   discover installed and third-party groups, including Premium looks. Recognise XMP looks by their
   Camera Raw namespace and `PresetType=Look`. Use UUID, camera and lens identifiers, display name, group,
   and content hash where available. Deduplicate byte-identical files and retain distinct revisions.
   Keep imported originals in an app-owned local store with catalogue references and backup coverage.
   Report ready, missing dependency, unsupported, and invalid entries. Parse XML without external
   entities and bound table and file sizes. Originals, Adobe installations and sidecars stay read-only.
2. **Camera DCP.** Implement the TIFF-like profile format from the DNG specification, or evaluate
   the GPL donor paths in [SOURCING.md](../SOURCING.md). Match the RAW camera identity through
   `lx-camdata`; an XMP base-profile name must resolve for that camera and revision. Start with RGB
   single- and dual-illuminant profiles. Apply the input matrices and calibration at the native
   input-colour boundary, with white-balance-dependent interpolation where specified. Support
   HueSatMap, LookTable, baseline exposure offset and tone curve when present, keeping their evaluation
   domains and pipeline stages explicit. Show compatible selections in Develop and keep automatic
   input colour as the default.
3. **Lens LCP.** Match EXIF lens identity, mount or camera compatibility, crop factor and RAW/rendered
   kind as available. Treat the calibration body as sample provenance and check compatibility before
   reusing a model calibrated on another body. Select or interpolate the applicable coefficients by
   focal length, aperture and focus distance. Start with rectilinear RAW profiles and distortion,
   vignetting, and lateral chromatic aberration when the profile supplies a supported model. Keep
   Adobe coefficients in their model's own coordinates. Reuse the native lens path's sampling,
   ROI and mask-geometry interfaces where the model fits. Expose **Auto** and an explicit profile
   choice in Optics. Select only one correction source per aberration across embedded correction,
   Lensfun, and LCP, and check interaction with the general CA controls.
4. **XMP looks and `.cube`.** Give both formats one Look picker. Decode supported XMP `LookTable`
   (HSV), `RGBTable`, and `Table_*` payloads. Retain RGB primaries and transfer function, tone curves,
   profile amount and table amount, and any camera-profile reference. Route RGB LUTs through the same
   sampler as `.cube` with the required colour-space conversions. Evaluate HSV tables and curves in
   their own domains. Compose the result with the resolved camera profile so that supplied replacement
   tables or curves are applied once. Establish placement relative to the tone mapper with reference
   renders before enabling each profile family. Preserve user slider values. Qualify Adobe Color and
   representative Vintage, Artistic, Modern, B&W, and Film-Inspired profiles, including monochrome
   treatment where required. Named Film-Inspired develop presets can also set sliders and are tracked
   separately from the look files.

Use the DNG specification, public format documentation, and GPL-compatible donor code reviewed against
[THIRD_PARTY.md](../THIRD_PARTY.md). The app and public tests ship only independently created or
redistributable assets. Imported profiles come from the photographer's local installation.

## First-build verification

- Use synthetic DCPs and XMPs with known matrices, curves and RGB/HSV tables. Check a shared RGB
  LUT via XMP and `.cube` with identical primaries and encoding. Test low/high amount, missing base
  DCPs, duplicate imports, separate revisions, and invalid table dimensions.
- Use synthetic optical grids and flat fields for distortion and vignetting, plus channel offsets for
  lateral CA. Test zoom endpoints, missing focus distance, ambiguous lens IDs, masks and cropped
  render tiles. Check that built-in and imported corrections do not apply the same operation twice.
- Compare representative local profiles with Lightroom reference exports using the same RAW, white
  balance, and output space. Use those comparisons to qualify supported combinations and describe
  visible differences. Keep the stock darktable parity suites green and apply the existing CPU/GPU
  and interactive performance gates to the added stages.
- Import and apply all three Adobe file types to a single supported RAW. Undo, redo, reopen the
  catalogue, and export using the saved asset versions. Check that Fit, Loupe, and Export resolve
  the same edit and that source files remain unchanged.

Adaptive looks, profiles requiring unavailable Adobe or embedded tables, unsupported optical
models, and broad Lightroom catalogue or develop-preset migration are follow-up candidates.
Discovered files with those requirements remain visible with a specific compatibility reason.

## References

- [Adobe DNG specification and Profiles SDK](https://www.adobe.com/support/downloads/dng/dng_sdk.html)
- [Adobe Lens Profile Creator guide](https://www.adobe.com/special/photoshop/camera_raw/lensprofile_creator/lensprofile_creator_userguide.pdf)
- [RawTherapee camera profiles](https://rawpedia.pixls.us/color_management/)
- [RawTherapee lens profiles](https://rawpedia.pixls.us/lens--geometry/)
