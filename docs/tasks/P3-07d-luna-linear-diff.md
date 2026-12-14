# P3-07d — Luna: GreyCard vs darktable at the linear working space (measurement)

**Purpose.** This is evidence for P3-07 (`docs/tasks/P3-07-greycard-sourcing.md`; read it). It measures how close
GreyCard's RAW-side pipeline (decode, prepare, highlights, demosaic, WB, camera matrix) comes to darktable 5.6.2 **before
any tone or look**, i.e. in linear Rec.2020.

**Tools that exist** (do not modify them):
- **GreyCard CLI**, built: `spikes/s5_greycard/target/release/greycard.exe`. `greycard develop <raw> ...` writes a linear
  TIFF (see `spikes/s5_greycard/src/crates/greycard-cli/src/develop.rs`, ~line 1372, and `--help`).
  - Run it with `--no-sidecars`, on **copies** of the RAWs in a scratch work dir under `spikes/s5_greycard/work/p307d/`.
  - Point `APPDATA`, `LOCALAPPDATA` and `XDG_CONFIG_HOME` into that work dir, as `docs/phase0/S5-greycard.md` §3 did.
  - Use `--cpu`.
- **darktable oracle:** `spikes/s3_oracle/oracle.py` `render(raw, xmp, out_profile="rec2020_linear")` returns linear
  Rec.2020 float32.
  - Use an XMP that **disables sigmoid** (and any other display-referred tone), so the output is the scene-referred
    linear image after rawprepare, demosaic, colorin, temperature, highlights, channelmixerrgb and exposure.
  - Exposure: compare with exposure at 0 EV, and also report the default scene-referred +0.7 EV variant. Check
    `make_xmp` and `exposure_params` in `oracle.py`.
- Python: `C:\Dev\ChromaScope\.venv\Scripts\python.exe` (numpy, tifffile).

**Corpus:** `C:\Dev\LUMINEXIS_data\corpus\nikon\` (D750, Z6 II, Zf, D850) plus the Phase 0 Leica M10 DNG and Canon R6 CR3
(paths are in `docs/CORPUS.md` and `docs/phase0/S5-greycard.md`). Originals are read-only: SHA-256 them before and
after, and work on copies.

## Method
1. **Align geometry:** sizes and crop offsets may differ; find the offset by cross-correlation of luminance on a
   downsampled image, and report it. Orientation: compare unrotated, or rotate both consistently.
2. **Align exposure:** report the raw ratio of mean luminance, then also compare after a single global scale factor
   (least squares on mid-tones, 0.05 < Y < 0.5), which isolates colour and demosaic differences from a brightness
   offset (e.g. a DNG baseline exposure).
3. **Metrics per file:**
   - mean Y ratio;
   - per-channel gain ratio (a WB difference shows up here);
   - after scaling: dE OKLab ×100 (median, p95, p99, max);
   - the dE map split into **mid-tones**, **highlights (Y > 0.8 × clip)** and **edges** (Sobel top 5%), to separate
     matrix/WB, highlight reconstruction and demosaic.
4. **Save, per file:** a dE heatmap PNG and a side-by-side crop PNG (gamma-encoded for viewing), under
   `docs/tasks/p307d/`.

**Deliverable.** `docs/tasks/P3-07d-result.md`:
- the metrics table;
- the likely cause of each large difference: which stage, with evidence such as channel ratios or where in the image;
- hashes before and after.

The harness script goes in `tools/greycard_diff/`.

**Rules:**
- No git.
- No GUI.
- Don't modify the spikes' source.
- Originals are read-only.
- If the sandbox can't run an executable, write the harness anyway and state the exact command for Opus to run.
