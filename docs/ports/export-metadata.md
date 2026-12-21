# Export metadata source dossier

The Windows darktable 5.6.2 build is the reference. The stored exports are in `bench/work/export-oracle/dt`. The source tree is available under `C:/Dev/LUMINEXIS/spikes/s4_dt_build/src`.

## ICC

`src/common/colorspaces.c:285–335` builds the RGB profile, sets its version to 2.4, sets the embedded flag, replaces the description and copyright, and appends the model and manufacturer descriptions. The applicable callers are at lines 403, 472, 677, 742 and 757. The sRGB entry registered at line 1484 has an output position. The v4 entry immediately above it is for input. The RGB chromaticities and curves are already ported in `lx-op-colorout/src/colorspaces.rs`.

LittleCMS `cmsvirt.c:101–211` writes the description, copyright, D50 white point, Bradford adaptation, red/blue/green colorants, linked red/green/blue curves and chromaticities in that order. `cmswtpnt.c:190–323` defines the f64 adaptation and matrix computation. `cmsplugin.c:370–386` rounds s15.16 with `floor(x * 65536 + 0.5)` and takes the upper bits for gamma's u8.8. `cmstypes.c:1219–1295` writes the ASCII and UTF-16BE description and null ScriptCode field, including the tag's own padding. `cmstypes.c:1404–1425` writes gamma as one u8.8 value and writes other v2 curves as a 4096-element u16 table (`cmsgamma.c:795–829`).

The JPEG, TIFF and PNG writers call `cmsSaveProfileToMem` directly (`jpeg.c:257–269`, `tiff.c:88–104`, `png.c:265–276`). The creation timestamp comes from `cmsCreateProfilePlaceholder` (`cmsio0.c:590–619`). The built-in code never calls `cmsMD5computeID`. The first JPEG and PNG exports show distinct timestamps and a zero ID. Compare the complete bytes with the same timestamp and platform, then count differences across the fixed corpus with both the exact and timestamp-controlled checks. Custom profiles have separate loading and saving semantics, including possible platform/header and tag-directory differences when LittleCMS reserializes them.

## EXIF and other metadata

`src/imageio/imageio.c:1495–1527` reads a blob from the original, invokes the encoder, and finally attaches export XMP. `src/common/exif.cc:2715–3114` removes raw-image storage and processing tags, drops the thumbnail, filters private and derived fields, sets orientation, dimensions, resolution, software and output color space, and merges the catalogue's date, rating, copyright and location. Its intermediate EXIF blob is big-endian. `exif.cc:2636–2687` merges the blob into the written JPEG or TIFF, sorts by numeric tag, and drops the pixel-dimension EXIF fields for uncompressed TIFF. The JPEG output starts with JFIF, then EXIF, XMP and ICC. PNG follows a different path, storing the EXIF blob in `Raw profile type exif` zTXt and attaching XMP in iTXt. Comparisons must account for export-time EXIF timestamps as well as ICC timestamps.

This path has no tiling, GPU twin or per-pixel numerics. Validate both worker settings on the same metadata input, with a shared clock value for byte comparisons. End-to-end rendering and encoding speed is a separate measurement.
