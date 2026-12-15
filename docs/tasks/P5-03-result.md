# P5-03 · Develop v2 shell

## Implementation

The accepted Develop prototype drives the 48 px header, 344 px inspector, stage pills, and instrument deck. At widths of at least 2200 logical pixels and an aspect ratio above 1.9, the deck moves to a 320 px left rail, the river flows vertically, and the pills move into the header. Focus mode retracts the inspector and river. Instrument Sans and Geist Mono are embedded in the app with their OFL notices and verified hashes in [THIRD_PARTY.md](../THIRD_PARTY.md).

Light and Colour keep the Basic controls, changed dots, numeric entry, WB presets, Alt fine adjustments, and double-click reset. Rendering has the existing character settings and a canvas-filling 2×2 Compare grid. R, Escape, and the Compare button close it without changing the edit. Variation tiles, the inspector, and the deterministic command bar use the existing semantic controls and worker.

The tone strip plots the current frame's luminance histogram over the same five zones the photo probe uses. The colour strip plots native Mixer hue density, and its eight bands edit the same H/S/L state as photo touch and the precise fields. Ctrl selects hue, Shift selects luminance, and Alt gives quarter steps in the strips and on the photo. The drag readout follows the pointer. Q enables the affected-range overlay on strip hover, and a press clears it.

The river keeps each edit as a node in a tree. S toggles a pin, scrubbing requests a revision-tagged full-Fit preview, and clicking restores the selected node. The selected branch lights up and alternate paths stay available. The photo roll accepts the RAW paths supplied on the command line and keeps each photo's history for the session.

The Live wheel derives its cloud from `lx-chroma` and the current frame. S/M/H own their respective `colorbalancergb` luminance, chroma, and hue fields. The outer ring reaches chroma 1.0, and reset restores the loaded native baseline. The app uses the hard limits in darktable's `src/iop/colorbalancergb.c:63–74`, the conventional hue conversion at lines 48–50 and 1144–1160, and the UI soft-range distinction at line 1914. The six relationship chips and Auto are visible. The exported `lx-chroma` API provides colour analysis and wheel histograms, so relationship scores, targets, and advice preview remain pending an exposed fitter. The workspace labels and the Detail and Optics cards reflect this stage's available editor surfaces.

Viewport changes send full-Fit dimensions through the existing worker and revision gate. The P4-16 prefix cache keys on those dimensions. Compare, variation, and river previews use the current full-Fit bounds. The smaller presentation of tiles and thumbnails happens after rendering.

## Offscreen evidence

- [1920×1080](../ui/shots/p5-03-1920x1080.png) · photo 1217×814, **47.77%** of the window, compared with **41%** in the prototype review.
- [2560×1080](../ui/shots/p5-03-2560x1080.png) · photo 1502×1004, **54.54%**, compared with **49%** at 1360×909.
- [3440×1440](../ui/shots/p5-03-3440x1440.png) · photo 2040×1364, **56.17%**, compared with **52%** at 1899×1269.
- [Compare](../ui/shots/p5-03-compare.png) · four full-Fit D750 renders presented in a 2×2 grid.
- [Colour touch](../ui/shots/p5-03-colourtouch.png) · a live edit with the pointer readout.

The shares use the displayed frame rectangle divided by the whole Slint window area. The comparison values come from the accepted [V2 design review](../ui/V2-DESIGN.md). The evidence uses the staged darktable runtime and the 3:2 Nikon D750 RAW. Its SHA-256 before and after the reads was `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665`. The screenshot runner and app tests use Slint's in-memory renderer. The initial discovery command included a read-only `git status` before the task's no-Git rule was read. It was the only Git command.

## Verification

The Slint compiler and release dependency artifacts from P4-16 were available locally. The app was compiled directly with `rustc`. The staged runtime used the bridge because the existing P4-16 qualification rejected assembly of the live GPU preview for this RAW.

## Commands for DeepSeek

Use PowerShell from the local workspace. The latency comparison uses the same 1600×1069 D750 Fit render as P4-16. Clear the override for the viewport and screenshot checks.

```powershell
Set-Location C:\Dev\LUMINEXIS\luminexis
$raw = 'C:\Dev\LUMINEXIS_data\corpus\nikon\Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF'
$env:LX_RUNTIME = (Resolve-Path .\runtime\darktable).Path
$env:LX_DATA = Join-Path (Get-Location) 'target\p5-03-cargo'
Remove-Item Env:LX_GPU, Env:LX_FIT_PX -ErrorAction SilentlyContinue
$before = (Get-FileHash -LiteralPath $raw -Algorithm SHA256).Hash

cargo test -p lx-semantic --release --offline --locked --lib
cargo test -p lx-semantic --release --offline --locked --test semantic
cargo test -p lx-app --release --offline --locked --test v2_shell -- --nocapture --test-threads=1
cargo run -p lx-app --release --offline --locked -- --screenshot-v2 ..\docs\ui\shots $raw

$env:LX_FIT_PX = '1600'
cargo run -p lx-app --release --offline --locked -- --bench-latency $raw
$env:LX_GPU = 'off'
$env:LX_DATA = Join-Path (Get-Location) 'target\p5-03-cargo-bridge'
cargo run -p lx-app --release --offline --locked -- --bench-latency $raw
Remove-Item Env:LX_GPU, Env:LX_FIT_PX

$after = (Get-FileHash -LiteralPath $raw -Algorithm SHA256).Hash
if ($before -ne $after) { throw 'Original RAW changed' }
```

