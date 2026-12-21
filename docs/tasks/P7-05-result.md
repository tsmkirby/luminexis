# P7-05 Native pipeline, preview and full render

**Partial.** The offscreen native RAW import and semantic history route is
available. The production app still uses the bridge. The native frame and
export gates are open.

## Delivered

- [Native pipeline checklist](../ports/native-pipeline.md) maps the bridge audit
  and the Export additions to phases for import and settings, Develop and
  analysis, thumbnails and Export, and the final WP6 handoff.
- `lx_pipe::raw_input::open` reads a RAW source once, retains its packed input,
  and supplies native camera, standard EXIF, sensor, WB and matrix inputs to
  `lx-history`. It selects RawSpeed or the existing CR3 LibRaw path. The existing
  packed-input decoder entry points retain their interfaces. The X3F renderer
  input follows the pinned loader's no-Bayer-buffer outcome.
- `lx-app --pipeline-probe` selects `LX_PIPELINE=native` or `bridge`, with bridge
  as the default. Both backends use the same app edit applier for semantic
  baseline, add/enable operations, field writes and resets. The switch is
  scoped to this offscreen probe during the import phase.
- The native GPU graph exposes a packed working-profile checkpoint after
  sharpening and immediately before Color Equalizer. The checkpoint carries
  its ROI scale before output resizing. The Mixer Auto release API can request
  this checkpoint and replay Sigmoid on a committed linear Rec.2020 graph.
  The GUI release event still needs the native worker session.

## Verification

The staged `libdarktable.dll` SHA-256 is
`CA14AA1FB650C9123F463485D9F0F7A482BAB2E81EFE39A68DCF13C2861EA456`,
matching the pinned S4 install. The staged and shared bridge DLL hashes are
both `64027131A7195C32577FBD98E676FA54F66A4C0ED915A15A40016F47354C5B4D`.
The probes used the existing binaries in offscreen mode with isolated
configuration and cache directories.

| Gate | 1 worker | 8 workers |
|---|---:|---:|
| Corpus photos hashed before and after, per backend | 106, zero changes | 106, zero changes |
| Bridge chronological history snapshots | 530 | 530 |
| Native history snapshots matching the bridge | 475/475 | 475/475 |
| Native rejected inputs with corresponding bridge Fit and full errors on retest | 11/11 | 11/11 |
| Fallback history snapshots missing from native on those rejects | 55 | 55 |
| Stock bridge frames captured on the four-photo smoke set | 8/8 | 8/8 |
| Bridge frames captured on the four-photo stock and edit matrix | 40/40 | 40/40 |

The corpus consists of four local photos, 88 RawSpeed corpus photos, and
14 LibRaw corpus photos. The stock, tone, mixer, AgX and reset snapshots
compare chronological module names and enabled flags and selected numerical
field words, including the fields written by the app applier. Both history
streams and the native errors are individually invariant between worker
counts. All 20 history snapshots also match in the four-photo smoke run.
Repeating the 106-input run after the final EXIF field changes reproduced
the same 475 matches and 11 rejects at each worker count. The 11 native
rejections comprise the two X3Fs and nine RawSpeed rejects
already described by P7-03. The separate reject run confirmed 22 bridge
frame errors at each worker count. The probe exits 1 for the missing native
history rows.

Two of eight stock bridge frame hashes matched at one and eight workers,
both for `canon.cr3`. Fit and full hashes differed for `d750.nef`,
`leica.dng` and `z62.nef` with the same dimensions at both counts.
The smoke probe exits 1 for these six differences. The stock and edit matrix
reproduced all eight stock hashes within each worker setting across the two
runs. Thirty of forty frame hashes differed between worker counts, again
for the same three files at both sizes in all five cases. Dimensions matched
everywhere. This run uses the shipped CPU bridge without process swaps.
The first differing module remains open.

The native no-runtime probe replayed all five `canon.cr3` snapshots with
`LX_RUNTIME` pointing to a nonexistent directory, with an unchanged input
SHA-256. The synthetic GPU checkpoint regression passed on the RTX 4090.
It verifies that changing Color Equalizer changes the display while the
checkpoint remains bit-identical, and that a one-EV exposure change doubles
its upstream RGB lanes exactly. The first version of the fixture used a
neutral patch and produced no observable colour adjustment. The final
fixture uses a chromatic Bayer pattern and retains all assertions.
The focused app Mixer Auto suite passed both tests, including release against
the committed native graph and rejection of an older release ticket.

The geometry suite passed 13 tests, with two existing ignored cases. The
history, camera-data and semantic suites passed 6, 5 and 30 tests respectively.
The final app library suite passed 49 tests, with six existing ignored cases,
and the offscreen Export workflow passed. Both preserved the SHA-256 of their
Nikon source.
The initial semantic suite used its test-local source guards. The repeated
semantic suite also preserved an explicit before/after SHA-256. The first
Cargo launch of the Export workflow built the test, then reported Windows
access denied while replacing
`C:/Dev/LUMINEXIS-bf5/target/p705/build/debug/lx-app.exe` during the edited-frame
capture. Running the new test executable directly succeeded. The combined
Cargo app and Export run then passed after the capture exited.
Generated captures and before/after hashes are under `target/p705`.
No command reached the ten-minute timeout.

### Commands

Run from the worktree. The build commands used a workspace-local compiler
temporary directory and four Cargo jobs.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$py = 'C:/msys64/ucrt64/bin/python.exe'
$manifest = 'luminexis/Cargo.toml'
$build = 'target/p705/build'
$env:TMP = (New-Item -ItemType Directory -Force target/p705/tmp).FullName
$env:TEMP = $env:TMP
$env:TMPDIR = $env:TMP
$app = "$build/debug/lx-app.exe"
$runtime = 'luminexis/runtime/darktable'
cargo build --offline --manifest-path $manifest --target-dir $build -p lx-app
cargo test --offline --locked --manifest-path $manifest --target-dir $build -p lx-pipe --test geometry_twin -- --test-threads=1
cargo test --offline --locked --manifest-path $manifest --target-dir $build -p lx-history -p lx-camdata -p lx-semantic
cargo test --offline --locked --manifest-path $manifest --target-dir $build -p lx-app --lib --test export_workflow -- --test-threads=1
cargo test --offline --locked --manifest-path $manifest --target-dir $build -p lx-app --lib mixer_auto::tests
cargo test --offline --locked --manifest-path $manifest --target-dir $build -p lx-app --test export_workflow -- --test-threads=1
# Run the already-built test if the probe has lx-app.exe open.
$exportTest = Get-ChildItem "$build/debug/build/lx-app" -Recurse -File -Filter 'export_workflow*.exe' |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1
& $exportTest.FullName --test-threads=1

& $py -B tools/p705_probe.py $app $runtime target/p705/smoke bench/work/corpus --frames
& $py -B tools/p705_probe.py $app $runtime target/p705/edited-smoke bench/work/corpus --edited-frames
& $py -B tools/p705_probe.py $app $runtime target/p705/corpus-final bench/work/corpus C:/Dev/LUMINEXIS_data/corpus/rawspeed C:/Dev/LUMINEXIS_data/corpus/libraw
$rejects = Select-String '^error\t' target/p705/corpus-final/native-1/capture.tsv |
    ForEach-Object { ($_.Line -split "`t", 3)[1] }
& $py -B tools/p705_probe.py $app $runtime target/p705/rejects @rejects --frames
```

The initial locked check found a stale workspace lock entry for the existing
`lx-chroma` CMS dependency. The offline resolver added that entry and the
native dependency edges. Later locked tests accepted the updated lockfile.

## Speed

Bridge frame values are medians over one stock render per smoke photo.
Timing begins after `Engine::load` and includes the corresponding bridge
render call and float-buffer return. The corpus values are wall times for a
debug worker process opening 106 inputs and taking up to five history
snapshots per input. Those workloads differ: native decodes the complete
RAW before building history, while the bridge measurements exercise its
import and history path. The frame data hash is outside the timing.

| Measurement | Workers | Bridge CPU | Native |
|---|---:|---:|---:|
| Fit, 1600 × 1600 bounds | 1 | 2,136.751 ms | Pending |
| Fit, 1600 × 1600 bounds | 8 | 439.743 ms | Pending |
| Full resolution | 1 | 5,504.319 ms | Pending |
| Full resolution | 8 | 1,259.740 ms | Pending |
| Corpus import and history probe | 1 | 18.847 s | 84.939 s |
| Corpus import and history probe | 8 | 10.641 s | 47.497 s |

## Remaining items and blockers

- **Native source coverage.** Return the fallback history alongside classified
  decoder errors. Native currently returns an error for those 11 inputs.
  Raster decode, embedded ICC, GainMap inputs, maker-note fields, and populated
  Lensfun defaults still need a metadata handoff and oracle fixtures.
- **Develop Fit and full render.** The fixed GPU graph takes typed committed
  settings and has limited RAW input and pre-scaled ROI paths. It needs a graph
  compiler from effective history in `IopOrder`, matching CPU dispatch,
  per-stage ROI/scale propagation, linear output, and profile/geometry cache
  keys before it can produce app oracle frames. The stock bridge captures also
  differ across thread counts on three smoke photos. Locate the first
  differing reference stage and establish the canonical reference behavior
  before accepting final-frame thread invariance.
- **Analysis and thumbnails.** Switch the worker's Develop, analysis,
  calibration, Library fallback and edited thumbnail entry points after they
  can request equivalent native Fit and checkpoint frames. Mixer Auto's
  Rec.2020/Sigmoid release path exists at the engine API. The app controller
  needs a committed native session and document-revision routing to call it.
  The remaining mappers need qualified replay.
- **Export.** Apply native Pentax/Ricoh and Fujifilm highlight-bias compatibility
  before exposure commit, and add the export-specific finalscale/colorout
  order to the native graph. There is no native Export frame to compare with
  `C:/Dev/LUMINEXIS_data/export-oracle-p607` in this phase. Cold/warm native
  preview and full-render speed, including darktable OpenCL, also remain open.
- **Promotion and WP6.** Keep bridge as the production default until these
  gates pass. WP6 removes bridge selection, process swaps, runtime staging
  and production dependencies across app, semantic, library, pipe, grade and
  chroma. Retain the shipped reference in tests and oracle tooling.

## Proposed STATUS row

| P7-05 | Native pipeline, preview and full render | Partial | Offscreen native RAW import and semantic history replay matched 475 snapshots across 95 decodable inputs at one and eight workers. A native pre-mixer checkpoint feeds the Mixer Auto release API. Develop and Export still use the bridge while the frame gates are open. |

## Proposed README text

LUMINEXIS can open supported RAW files and replay semantic edits through its
native history model in an offscreen diagnostic. The editor and Export use
the darktable bridge while native frame parity and performance are being
verified.
