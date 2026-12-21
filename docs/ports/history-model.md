# P7-01 Native settings and history

The reference is the shipped darktable 5.6.2 build. Paths below are relative to its source `src/` unless otherwise stated. The app integration belongs to WP5.

## Phased checklist

- [x] Capture the installed module registry, default parameter bytes, numeric introspection fields and preset DB rows from an isolated offscreen oracle. The bridge interface in `luminexis/crates/lx-dtbridge/c/dtbridge.c:203–429` selects the last enabled row (or the last disabled row), writes its field to the live module, toggles all matching active rows, and adds a base instance only if absent.
- [x] Port operation identity, all five built-in orders, text custom orders and the binary order-preset format. `common/iop_order.c:80–669,1095–1126,1156–1248,2416–2445,2579–2780` defines the tables, reconstruction, insertion and order numbering. History chronology, instance priority and pipeline order are separate values.
- [ ] Complete image-dependent defaults and presets. `develop/develop.c:993–1021,1821–2139,2301–2791` loads defaults, prepends always-on modules and then auto-enabled modules in pipeline order, applies presets, and resolves merged rows. `data.presets` uses SQLite LIKE, inclusive ranges on clamped EXIF floats, format exclusion bits and user priority. Empty parameter payloads can refer to image defaults. The pinned tree ships `data/wb_presets.json` and `data/noiseprofiles.json`. Module registration populates `data.presets`. The source tree has no general `data/presets.json`.
- [x] Port the bridge-style history edits and add an instance and cursor API. `develop/develop.c:1343–1415,1614–1663,1766–1807` and `develop/imageop.c` define append, undo-tail truncation, replay, live instance mirrors and serialization. WP5 can supply `ImageMetadata` and obtain chronological rows or resolve effective module settings in pipeline order.
- [ ] Complete read-only XMP import for all sidecar generations, masks and versions. `common/exif.cc:4097–4638` specifies order, defaults, masks, payloads and cursor handling. Version 4/5 RDF sequences, hex and zlib/base64 blobs, and five modules' migrations are implemented. Remaining callbacks need byte-exact coverage.
- [ ] Gate exact values at one and eight workers using every requested corpus file, JPEG/TIFF and generated XMP in ignored paths. Hash photographs before and after oracle reads. Compare initial load, each edit, order, instance priority, preset choice, blend and operation bytes. Time equivalent work only after parity. History state is CPU-side and has no pixel or OpenCL kernel.

## Image-dependent source paths

- Sensor flags, crop and gain-map decisions feed `rawprepare.c:753–779`, `demosaic.c:1471–1498`, `demosaicing/capture.c:49–74`, `highlights.c:1203–1257` and `rotatepixels.c:343` (reload defaults). Demosaic uses the RAW white point and EXIF ISO in addition to the filter layout.
- `temperature.c:1382–1650` uses camera coefficients, D65-derived multipliers or the first matching `data/wb_presets.json` entry. `channelmixerrgb.c:593–644,1216–1285,3862–3905` also classifies the adapted camera chromaticity. `ImageMetadata` carries the resolved profile and WB inputs and can carry the classifier's typed result. `needs_camera_adaptation()` identifies missing classifier input.
- `colorin.c:1686–1914` selects a profile using embedded metadata, sensor flags and matrix availability. `exposure.c:346–372` uses workflow, sensor flags and instance state. `filmicrgb.c:2569–2581,3151–3177` uses exposure bias and matrix support.
- `basecurve.c:435–532` uses anchored case-insensitive regexes over camera names for defaults while `develop.c` uses SQLite LIKE over the preset DB for auto-apply. `denoiseprofile.c:2620–2717` estimates defaults from the shipped noise profile and whole-EV highlight-preservation shift. The Rust model reuses the profiled denoise port's database and serializer.
- `crop.c:882–894`, `clipping.c:1643–1654`, `ashift.c:5659–5692` and `lens.cc:3405–3566` use crop bounds, focal length, lens name, focus distance, known Lensfun camera geometry and embedded correction availability. `LensMatch` carries Lensfun's selected camera and lens results when available.

The fixture coverage and open dependencies are recorded in [P7-01 results](../tasks/P7-01-result.md).
