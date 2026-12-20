# Export: design (2026-12-20)

**Why:** until now nothing can leave LUMINEXIS. The "Export" tab is an inert placeholder. Export is the last major gap
before a personal test build.

**Principles:**
- The **pixels are exact**: an export renders the edit through the native pipeline at full resolution, exactly as
  darktable would export the same edit. That includes `finalscale` resampling (Lanczos3 by default) and `colorout` with
  the output profile through `lx-cms`.
- **Speed:** export is GPU-resident and must be at least as fast as darktable exporting the same edit.
- **Originals are never touched:**
  - exports are written as new files;
  - an export may never overwrite its own source;
  - LUMINEXIS writes no sidecars;
  - the default destination is a separate folder, never the source folder.

## 1. What you can set

| Area | Options |
|---|---|
| **Format** | **JPEG** (quality 0-100, chroma subsampling), **TIFF** (8/16-bit integer, 32-bit float; no compression, deflate or LZW), **PNG** (8/16-bit). Later: JPEG XL, AVIF, WebP, HEIF, EXR, chosen by quality of the available Rust encoders. |
| **Colour** | sRGB (default), Display P3, Adobe RGB (compatible), Rec.2020, ProPhoto RGB, or a custom ICC profile; rendering intent; profile always embedded. Uses `lx-cms` (the same engine as soft proofing). |
| **Size** | original, long edge, short edge, width×height (fit), megapixels or percentage; "don't enlarge"; resolution (ppi) for print. Resampling is darktable's `finalscale`, ported exactly. |
| **Output sharpening** | Lightroom-style: off, **Screen**, **Matte paper** or **Glossy paper**, each at Low/Standard/High, tied to the final size and using the LUMINEXIS sharpening engines (see `docs/ui/V2-DESIGN.md`, "Sharpening"). |
| **Metadata** | all; copyright and contact only; or none. Separate switches remove location (GPS) and person or face data. Writes ratings, labels and keywords from the catalogue, and copyright and creator from Settings. Written natively, with no exiv2. |
| **File naming** | templates from tokens (original name, date and time, sequence, rating, camera, custom text), live example, and safe conflict handling (auto-number; never overwrite a source). |
| **Destination** | a chosen folder (default: a "LUMINEXIS Export" folder in Pictures), an optional subfolder template (for example by date), and "open folder when done". |
| **Presets** | built-in (Web JPEG sRGB 2048 px, Full-size JPEG, 16-bit TIFF ProPhoto for further editing, Print TIFF) plus user presets; saved in the app's settings store. |

## 2. How you use it

- **From the Library:** export the multi-selection, or everything matching the current filter, as a batch.
- **From Develop:** export the current photo with **Ctrl+Shift+E**, or "Export with previous" (**Ctrl+Alt+Shift+E**).
- **The Export workspace tab:** all settings with a live summary (format, size, file size estimate, profile), presets,
  and the **queue**.
- **The queue:**
  - runs in the background, on the GPU and off the UI thread;
  - shows per-photo progress, can be cancelled per photo or for the whole batch, and survives switching workspaces;
  - lists any errors clearly, per photo.
- Exported files are never added back to the catalogue automatically. That's an option, off by default.

## 3. Verification

- **Pixels:**
  - exported pixel data before encoding matches **darktable-cli exporting the same edit** with the same output
    settings: bit-exact for 32-bit float TIFF, and identical after the same quantisation for 8 and 16 bit;
  - JPEG is compared after decoding;
  - checked on the full corpus (Bayer, X-Trans, high-resolution).
- **Format checks:** embedded ICC profiles and metadata are read back and checked; files open correctly in standard
  readers.
- **Safety:** every test hashes the originals before and after; overwriting a source and writing sidecars are both
  refused.
- **Speed:** full-resolution export time per format, against darktable-cli for the same edit.

## 4. Scope of the first job

All of sections 1 to 3, with JPEG, TIFF and PNG; the other formats follow. Print, Map and Slideshow are separate
workspaces (see `docs/ui/V2-DESIGN.md`, "Workspaces and the system menu").
