<p align="center"><img src="docs/brand/png/logo-horizontal-colour-on-dark.png" alt="LUMINEXIS" width="420"></p>

# LUMINEXIS

**A RAW photo editor with darktable's proven image processing and a fast, intuitive interface that lets you edit by
touching the photo.**

![LUMINEXIS Develop: touching the photo to adjust colour, with the Live wheel and the tone and colour strips](docs/readme/app-v3-colour-touch.png)

LUMINEXIS is a free, open-source (GPL-3.0) RAW editor written in Rust. It is built on one idea:

> darktable's processing is among the best there is, but its interface is not where most photographers want to spend
> their time.

So LUMINEXIS keeps darktable's processing exactly, re-implemented in fast, native, GPU-accelerated Rust and checked
against darktable bit for bit. On top of it sits a new editing experience: you work with the photo rather than with a
wall of technical modules.

> **Status:** early development. The processing engine and much of the interface work, but there are no packaged
> releases yet. See [Project status](#project-status).

## What makes it different

### Edit the photo, not a list of modules
darktable exposes about 90 modules, each with its own vocabulary. LUMINEXIS gives you the controls photographers
already know: Temp, Tint, Exposure, Highlights, Shadows, Whites, Blacks, Vibrance, a colour mixer and grading.
It maps them onto darktable's modules underneath. You never need to know that "Shadows" is a tone-equalizer band.
Vibrance and Saturation are our own: Vibrance lifts pale colours and goes easy on skin, Saturation changes every colour alike.

- **Touch the photo.**
  - Drag up or down on any part of the image to adjust its tone.
  - Drag sideways to adjust the saturation of the colours under your pointer.
  - Hold Ctrl for hue, or Shift for luminance.
- **Tone and colour strips** under the photo show the image's histogram and colour make-up. You can drag them directly:
  - each tone zone moves on its own;
  - each colour band's dot moves up or down for luminance, sideways for hue, and with the mouse wheel for saturation.
- **The Live wheel** shows the photo's colours as a cloud on a colour wheel.
  - You grade shadows, midtones and highlights by dragging three handles.
  - Click an empty part of a grading wheel to enlarge it. Hold Shift while dragging to change only the strength, or Ctrl to
    change only the hue. Click outside the wheel or press Esc to close it.
  - A **skin line** marks where well-balanced skin of any tone falls, as a guide when setting white balance.
  - It also suggests colour relationships (complementary, analogous, triadic and more).
  - Each suggestion is previewed on hover and only applied when you choose it.
  - An **Amount** slider (0–200%) sets how strongly a suggestion is applied. The fit is measured from the real render,
    and a marker shows the Amount that fits best.
  - **Blending** and **Balance** control how the shadow, midtone and highlight zones overlap and where they split.
- **Rendering characters:** darktable's tone mappers (AgX, Sigmoid, Filmic, Base curve) appear as looks you compare
  side by side, not as parameter sheets.
- **Your layout:** reorder the editing panels however you like, and they stay that way.
- **Masks:** local adjustment layers built from brushes, gradients, shapes, colour and tone ranges, and AI selections
  (subject, sky, background, people, objects, depth), combined with add, subtract and intersect. AI models run on your
  computer and are downloaded only after you accept their licence.
- **Sharpening, Lightroom-style:** Amount, Radius, Detail and Masking. Hold Alt while dragging to see what each slider
  affects, on the photo and in the Loupe. Detail blends darktable's sharpening with deconvolution sharpening for fine
  texture.
- **Loupe:** hold Z (or press Shift+Z to keep it on) for a circular 100% view under the pointer, large enough to judge
  noise and sharpening. It is rendered from the full-resolution image and never covers the surrounding panels.
- **Zoom and pan:** the mouse wheel zooms smoothly toward the pointer, up to 1600%. Pan with the Hand tool (H),
  Space + drag, a trackpad or the Navigator mini-map. Every zoom level is a real render, never a stretched preview.
- **System menu and command bar:** every catalogue, editing and export command is in the menu bar, with its shortcut.
  Unavailable commands stay visible and dimmed. Press and release Alt on its own to open the menus from the keyboard, or
  use Ctrl+K to run any command by name.

| Edits shown on both strips | Adjusting a colour's saturation |
|---|---|
| ![Tone and colour edits shown on the strips](docs/readme/app-v3-strip-edits.png) | ![The saturation ring while adjusting blue](docs/readme/app-v3-sat-adjust.png) |

| Tone touch on the photo | Panels arranged your way |
|---|---|
| ![Dragging on the photo to adjust shadows](docs/readme/app-v3-tone-touch.png) | ![Inspector cards reordered by the user](docs/readme/panels-restarted.png) |

### A library you move through, not just a grid
- **Time River:** your shoots flow left to right along a timeline you can scrub and zoom.
  - Days and sessions form branches.
  - Ratings lift photos and rejects sink, so a whole trip reads at a glance.
- **Burst decks:** bursts and exposure brackets stack into decks that open for side-by-side comparison.
- **Keyboard-first culling:** rate, pick, reject and label with single keys, and jump to the next unrated photo.
- **Color Constellation:** your catalogue arranged by colour, to find harmonious sets and outliers.
- **Built for large libraries:** filtering and navigation stay instant at 50,000 photos.
- **Filters:** a filter strip with live counts by rating, flag, label, camera, lens, date, ISO, aperture, shutter, focal
  length, file kind and more.
  - Combine and exclude filters, or type them (`iso>=3200`). Matching updates in a few milliseconds even at 50,000
    photos.
  - Save filters, and reopen recent ones.
- **Batch culling:** select many photos, then remove them from the library (undoable) or move them to the Recycle Bin.
  A confirmation dialog lists the count, size, folders and any RAW+JPEG companions.
- **Existing ratings kept:** ratings, labels and keywords already in XMP files are read at import, and the XMP files
  are never changed.

![The Library's Time River with burst decks and the culling keys](docs/readme/library-river.png)

### Export
Export JPEG, TIFF (8-bit, 16-bit, 32-bit float) or PNG with a built-in or custom RGB profile, size, output sharpening, metadata and
privacy options, file-name templates and presets, from a background queue that renders your saved edits. Exports
match darktable's own exports pixel for pixel on nearly every test photo; JPEG image data is byte-identical to
darktable's, written by a native Rust port of libjpeg-turbo that encodes and decodes faster than the original library. The five built-in colour profiles embed the same ICC
tags as darktable, and custom RGB profiles are carried over. The All metadata option carries standard camera EXIF
and IPTC records from supported originals. Copyright and Contact limits the export to identity fields, and None
omits camera and catalogue metadata.

### Map, Print and Slideshow
- **Map (later):** a map view built on darktable's map module is planned after the first test build. An early globe
  prototype exists but is hidden.
- **Print:** colour-managed printing with page layouts, margins, borders and presets, a soft proof of how the print
  will look, and output to your printer or to a TIFF or PDF at printer resolution. RAWs and edited photos print the same
  picture as Export writes.
- **Slideshow:** play a selection or collection full screen with your edits, in order or shuffled, with smooth
  cross-fades, captions and keyboard control.

### Colour intelligence
LUMINEXIS includes **ChromaScope**, a colour-analysis engine ported to Rust. It measures the photo's colour make-up and
fits it to six classic colour relationships. It powers the Live wheel's cloud and suggestions and the colour strip, and
it will power the Library's Color Constellation.

The **Color** workspace puts this analysis on a full screen: a large colour-cloud wheel and palette, the six
relationships compared side by side with their fit scores, comparison against a reference image or an earlier version,
and colour consistency across a shoot.

### Fast, and exact
Every darktable module is first ported **exactly**: its output matches the shipped darktable build bit for bit. Only
then is it multithreaded and given a GPU version, without changing the result. The goal is to be at least as fast as
darktable at its best. Per module, on the GPU (Demosaic, Texture, Dehaze and Highlights measured with the same matched method as
the whole-render figures below, the other three earlier):

| Full-resolution 24 MP photo, on the GPU | LUMINEXIS | darktable |
|---|---:|---:|
| Filmic rgb | 7 ms | 22 ms |
| Tone equalizer | 5 ms | 78 ms |
| Demosaic (RCD) | 8 ms | 64 ms |
| Texture | 18 ms | 144 ms |
| Dehaze | 168 ms | 238 ms |
| Highlights | 2 ms | 3 ms |
| Colour equalizer | 88 ms | 297 ms |

And in Develop, a whole render including all steps, on a 45 MP photo in a 1080p window (darktable → LUMINEXIS): opening
view 161 → 103 ms, Exposure 21 → 6 ms, first 100% view 58 → 18 ms, full-size export 529 → 391 ms on the graphics card;
265 → 160, 35 → 16, 43 → 23 and 1565 → 634 ms on the processor alone (RTX 4090, i9-13900K). Every view is a real render at the resolution it is
shown at (the Fit view at screen size, zoom from the full-resolution image), never a stretched or lower-quality proxy. Detailed numbers for every module are in [`docs/STATUS.md`](docs/STATUS.md).

### Your photos are safe
LUMINEXIS never modifies your original files and never writes sidecar files next to them. Edits, versions and the
catalogue live in the app's own store. The only time it removes a file is when you explicitly delete it from the
Library, and that goes to the Recycle Bin.

## How it works

- **darktable is the reference.**
  - Each module is ported from darktable 5.6.2's source and tested against the shipped darktable program on real and
    synthetic images.
  - Where darktable's compiler reorders arithmetic or uses special CPU instructions, the port reproduces that exactly
    ([`docs/PORTING.md`](docs/PORTING.md)).
- **Native and GPU-accelerated.**
  - The engine is Rust, multithreaded on the CPU, and runs on the GPU through wgpu. Development and testing are
    on Windows with Vulkan; wgpu also targets DirectX 12 and Metal.
  - The interface is built with Slint.
  - The engine and the interface share one GPU device, so frames reach the screen without a round trip through the
    CPU.
- **Only one C dependency:** Little CMS, for ICC colour management, kept behind a single wrapper. Everything else is
  Rust.
- **Borrowed with credit:** some features darktable lacks (masks and AI masks, AI denoise, camera matching) come from
  [GreyCard](https://github.com/jessolmstead/greycard), another GPL Rust editor. Each is an explicit, versioned option.
  With it switched off, output still matches darktable.

## Project status

LUMINEXIS is in **early development**. There are no packaged builds yet. The first public test build is planned in
[`docs/ROADMAP-TEST-BUILD.md`](docs/ROADMAP-TEST-BUILD.md), and decisions follow [`docs/PRIORITIES.md`](docs/PRIORITIES.md).

**Working today:**
- **No darktable at runtime:** the app renders with its own native engine. darktable is used only as the reference that
  tests compare against.
- **Processing:** darktable's processing modules, ported exactly, each with a GPU version:
  - every Bayer demosaic (RCD, RCD dual, PPG, VNG4, LMMSE, AMaZE and AMaZE dual, photosite passthrough), four-colour
    sensors, and every X-Trans mode for Fujifilm. Fujifilm photos are edited and exported on the graphics card;
  - highlight reconstruction, white balance, and colour input and output;
  - exposure and the four tone mappers;
  - colour balance, colour equalizer and curves;
  - the tone equalizer, local contrast, and shadows and highlights;
  - lens correction, including the correction data cameras store in their RAW files;
  - crop, 90-degree rotation, flip, and output scaling.
- **Detail:**
  - profiled denoise;
  - AI denoise for Bayer and X-Trans;
  - Lightroom-style sharpening (Amount 40 by default);
  - GreyCard defringe.
- **Presence:** Texture, Clarity and Dehaze, exact on darktable's wavelet and haze-removal modules, and GreyCard's Structure
  for the larger shapes in a photo.
- **Profiles and looks:** import the camera profiles (DCP), looks (XMP), lens profiles (LCP) of your own Lightroom installation, or
  `.cube` LUTs. Copies go to the Library, the originals stay untouched. Point at a profile to see it on the photo, set its Amount from
  0 to 200 %, and switch its contrast curve off if you prefer ours. Lens corrections are automatic or chosen by hand, with
  distortion, colour fringing and vignetting switched separately.
- **Masks:** brush, gradient, shape, colour, tone-range and AI masks (subject, sky, people, depth and more), in layers and
  nested groups, with a live thumbnail per mask. AI masks run on the GPU.
- **RAW decoding:** native rawspeed and LibRaw decoding, both matching their originals exactly and faster than them on
  every camera family, including Canon CR3.
- **Library:**
  - an Import window for folders, files and memory cards, with verified copying and in-process metadata reading;
  - culling and filters;
  - copy, paste and sync of edits across photos, as in Lightroom, including Texture, Clarity, Structure and Dehaze. The window
    opens with nothing ticked: you choose each setting to copy, masks and crop included, or use Check All.
- **Very large photos:** above about 134 MP, too, views and most exports are rendered on the graphics card.
- **Export:** JPEG, TIFF and PNG rendered on the GPU, carrying the camera's EXIF, maker notes and XMP. PNG and compressed
  TIFF files are smaller than darktable's and are written faster (PNG many times faster).
- **Workspaces:** Color, Print and Slideshow (the Map is hidden for now).
- **Saved edits:** every photo's full edit history is kept in the app's own catalogue. Undo, redo and branches
  survive restarts.
- **Safety:**
  - photos are opened read-only, and nothing is written next to them;
  - a local crash log (never uploaded);
  - catalogue backups before upgrades;
  - a fallback to the CPU if the graphics card fails while you are editing. If only its memory runs out, the app frees some and tries
    again, and keeps using the card for every picture that fits.

**In progress:**
- **Speed in Develop.** Measured with matched work and proven-equal pictures, LUMINEXIS renders faster than darktable 5.6.2 in all
  110 tests: Fit, edits (the colour mixer included), 100% zoom, pan and Loupe at 1080p and 4K, on three cameras (Nikon and Fujifilm), on the
  graphics card and on the processor alone, and full-size export rendering. From RAW file to finished JPEG (sharpening off) takes less than half the time. First renders and full-size exports also need less graphics memory
  than in darktable. A full-size export with a local exposure mask takes less than half the time on the processor and about 0.7 times as long on the graphics card.
  Dragging a slider while zoomed in is now smooth on the graphics card, also with a colour mixer edit, Clarity or a mask (drawn, path, AI or with a refined edge). At 100% on a 45 MP photo, Clarity takes about 0.05 seconds per step there, and without a graphics card about 0.25 seconds.
  Compressed TIFFs are written about 5 times faster than before and importing in place is about 6 times faster.
  Every remaining gap is listed with numbers in [`docs/STATUS.md`](docs/STATUS.md) and is worked on: the largest before new features, the rest alongside them.
- **One Auto button** in the Light panel sets Exposure, Contrast, Highlights, Shadows, Whites, Blacks, Vibrance and Saturation for the cropped
  photo in one undo step. Bright scenes stay bright, dark ones stay dark, and white balance is left alone. Shift + double-click a slider to set only that one.
- **Noise** panel for RAW photos with darktable's profiled denoiser: it knows how your camera's noise looks at each ISO. Luminance smooths grain,
  Color removes coloured speckles. Judge it at 100% zoom.
- **Colour Calibration** panel: shift the hue and saturation of the red, green and blue primaries without changing greys. A folded
  channel mixer sets how much of each input goes into red, green and blue, and can bring a mix back to neutral greys.
- **Effects** panel: a vignette that follows the crop, film grain that belongs to the photo (the same at every zoom level and in the export),
  and three kinds of glow: Diffusion, Bloom and Halation. They work on every photo and copy to others separately.
- **Rendering controls:** AgX, Sigmoid, Filmic and Base curve each have their own sliders, the important ones first and the rest under Advanced.
- **Hot pixels** (Off, Normal, Aggressive) in the Detail panel for RAW photos, and a **Defringe** switch with Radius and Threshold in Optics.
- **Faster at 100 %:** the tone mappers, Defringe, and upright or cropped photos now redraw only what is on screen while you drag most sliders.
  This includes Clarity, Texture, Dehaze, Noise and most masks, also combined and on cropped and upright photos. A fault that slowed down long editing sessions is fixed.
  Clarity together with the colour mixer takes about 0.09 seconds per step at 100 % on a 45 MP photo, and about 0.5 seconds without a graphics card. While the slider moves, colours far outside the view are estimated for Clarity; the picture after the drag is exact.
- Fujifilm photos taken with automatic dynamic range (DR200, DR400) open at the right brightness.
- **Remove chromatic aberration** in the Optics panel, for RAW photos from ordinary (Bayer) sensors: one switch removes the coloured edges a lens leaves
  along branches and buildings. **Remaining fringes** cleans up what is left and also works on X-Trans RAW and JPEG photos. Both are off by default.
- **Straighten and perspective** in the Crop tool: turn the photo with Angle, or draw a line along something that should be level or
  upright. Vertical, Horizontal and Shear correct perspective, and Keep inside photo leaves no empty corners. Masks stay on their subject
  when you crop, turn or straighten afterwards.
- **Auto level and Auto perspective:** Auto level finds the straight lines in the photo and levels it. Auto (under Perspective) also makes
  buildings upright. If there are no clear lines the photo stays as it is. Or draw the lines yourself: two or more uprights, two or more level
  lines, or two of each, and drag their ends until it fits. The lines are saved with the photo.
- **AI denoise** in the same panel, for Bayer and X-Trans RAWs: pick AI, then Fast, Balanced or Best. The first use of each needs a small download,
  after a licence question. Your photos stay on your computer. It runs in the background, so you can keep editing, and the result is kept for the
  next time you open the photo (up to 10 GB, changeable in Settings). Luminance starts stronger at high ISO.
- **White balance in one row:** As Shot, Auto, a preset menu and an eyedropper. Press W and click something that should be grey. As Shot is a
  switch: press it to see the camera's white balance, press it again to return to yours. The eyedropper does not work on JPEG and reduced-size RAW photos yet.
- **Heal and Clone:** press Shift+Q or the Heal button, then click a spot or drag over a flaw. The app finds a clean source itself. Drag the
  white pin to choose another, or press New source for the next suggestion. `[` and `]` change the size, with Shift the feather. Every repair
  stays editable. **Show spots** turns the view black and white so sensor dust stands out; it never changes the photo or an export.
- **AI Heal and AI Remove**, in the same tool, rebuild what you paint over instead of copying another spot. AI Heal is quick and suits small
  flaws. AI Remove is slower and better for larger objects; Try again gives another version. Both run on your own computer. The app asks before
  it downloads a model: 209 MB for AI Heal, about 5.5 GB for AI Remove, which also needs a graphics card with at least 7 GB of memory.
  Finished repairs are stored, so sliders stay quick and a reopened photo does not run the AI again.
- **Tone Curve** panel below Light. Adjust Shadows, Darks, Lights and Highlights, or edit points on the RGB, Red, Green, Blue, R/G and B/Y curves.
  Click to add a point, double-click to remove it. With the panel open, pointing at the photo shows that tone on the graph. Hold Shift and drag up or down
  on the photo to change the tone under the pointer.
- **Develop fixes from the first trial:** faster touch editing and strip drags, live previews when hovering colour
  relationships, and darktable's camera white balance presets (Daylight, Cloudy and so on). White balance **Auto** estimates
  the light from the photo. Cropping later does not change it; choose Auto again to estimate from the new crop.

**Next, for the first test build:**
- a redesigned Print workspace;
- first runs of the [profile import](docs/design/ADOBE-PROFILE-IMPORT.md) with complete Lightroom installations on other computers.

## Repository guide

- **Code:**
  - `luminexis/`: the application workspace.
    - `lx-app`: the interface.
    - `lx-pipe`: the GPU editing pipeline.
    - `lx-library`: the catalogue.
    - `lx-semantic`: controls mapped to processing.
    - `lx-chroma`: colour analysis.
    - `lx-grade`: the Live wheel grade.
    - `lx-cms`: colour management.
    - `lx-dtbridge`: the bridge to darktable, used only by tests as the reference. The app does not use it.
  - `ports/`: the exact Rust ports of darktable modules, with their tests. The test images are not included.
    - `lx-rawspeed`: native RAW decoding, faster than darktable's own decoder for every camera family, with a shared camera database, lossy JPEG DNG support, SIMD unpacking and parallel decoding of lossless JPEG tiles and Fujifilm strips. The 88-file decoder corpus matches darktable 5.6.2 at 1, 8 and 16 workers. [Decode timings by camera family](docs/tasks/P4-90-result.md) · [RAW input results](docs/tasks/P4-92-result.md)
  - `prototypes/`: interactive HTML prototypes of the Develop and Library designs.
- **Design:**
  - [`docs/ui/V2-DESIGN.md`](docs/ui/V2-DESIGN.md): the Develop interface design.
  - [`docs/design/LIBRARY-FEATURES.md`](docs/design/LIBRARY-FEATURES.md): the Library design.
  - [`docs/ui/CONTROLS.md`](docs/ui/CONTROLS.md): how each control maps to processing.
- **Engineering:**
  - [`docs/STATUS.md`](docs/STATUS.md): detailed module status and speed.
  - [`docs/PORTING.md`](docs/PORTING.md): how modules are ported and verified.
  - [`docs/PERFORMANCE.md`](docs/PERFORMANCE.md): how modules are made fast, with the measurements behind each rule.
  - [`docs/adr/`](docs/adr/): architecture decisions.
- **Credits:** [`docs/THIRD_PARTY.md`](docs/THIRD_PARTY.md) covers third-party code, fonts and licences.
- **Sample images:** the photos shown here come from the public-domain (CC0) collection at
  [raw.pixls.us](https://raw.pixls.us/).

## Licence

GPL-3.0-or-later. See [`LICENSE`](LICENSE). The straight-line detector (`ports/lx-op-ashift/src/lsd.rs`) is AGPL-3.0-or-later, as in darktable. LUMINEXIS builds on the work of the
[darktable](https://www.darktable.org/) project, with thanks.
