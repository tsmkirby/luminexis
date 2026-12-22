# P8-03 — Package the portable trial build

The trial folder is assembled and runs on its own: `D:\LUMINEXIS-trial\LUMINEXIS-0.1.0-trial.1\`,
**145.9 MiB in 106 files**. It starts, imports, culls, develops, masks and exports with **no darktable and no
MSYS2 on `PATH`** — including a run whose `PATH` was the folder itself and nothing else.

The smoke test found two real, visible defects, both in Canon CR3 import and both confirmed against the shipped
darktable 5.6.2 oracle: **the EOS R6 Mark III comes out almost white, and the PowerShot V1 C-RAW stops with
"missing camera input profile matrix"**. They are recorded in `README-TEST.txt` as known issues and are the one
remaining blocker for this build. The other 18 CR3 files and all Nikon, Fujifilm and Sony files tested are fine.

## 1. Build

```powershell
$env:CARGO_TARGET_DIR = 'D:\Dev-temp\luminexis\P8-03\target'
$env:CARGO_BUILD_JOBS = '4'; $env:LX_THREADS = '8'
$env:TMP = $env:TEMP = $env:TMPDIR = 'D:\Dev-temp\luminexis\P8-03\tmp'
cargo build --offline --release --manifest-path luminexis/Cargo.toml -p lx-app
```

Clean build **5 min 55 s**; the packaging rebuilds after the runtime changes were 76–98 s each. Default engine is
Native: `lx-app` logs `render engine Native`, and `cargo tree -e normal -p lx-app` contains no `lx-dtbridge` and no
darktable. The PE import table is Windows system DLLs only (kernel32, ole32, shell32, gdi32, dwrite, dxgi,
opengl32, comctl32, uxtheme, `api-ms-win-crt-*`, `VCRUNTIME140.dll`) — **no darktable, no `dtbridge.dll`**.

## 2. What is in the folder, and why

The runtime locations were read out of the code, not guessed:

| Path in the folder | Size | Why it is there | Where the app looks |
|---|---:|---|---|
| `LUMINEXIS.exe` | 65.0 MiB | The app (renamed from `lx-app.exe`). | — |
| `data\` | — | Made on first start: settings, catalogue, caches, crash reports. | `lx_app::portable_root` (new, see below) |
| `bin\` (26 files) | 21.4 MiB | `exiv2.exe` and its full DLL closure, for Library metadata and previews. | `controller::library::exiv2` — beside the exe or `bin\` (new) |
| `lensfun\version_1\` (56 files) | 4.1 MiB | The Lensfun lens database. | `LxLensfun::DatabaseSources::installed` |
| `onnxruntime.dll` | 17.3 MiB | ONNX Runtime (pyke 1.28.0 WebGPU build, P5-31 hashes). | `lx_ai::runtime::dylib::candidates` — beside the exe |
| `webgpu_dawn.dll` | 5.4 MiB | Dawn, the WebGPU backend that runtime uses. | beside the exe |
| `dxcompiler.dll`, `dxil.dll` | 17.3 MiB | DirectX shader compiler and DXIL validator, loaded by Dawn. | beside the exe |
| `onnxruntime\onnxruntime-cpu.dll` | 15.1 MiB | Microsoft's CPU-only runtime, for a processor without AVX2. | `registry::ONNXRUNTIME_CPU_WINDOWS_X64` (sha256 `18370c37…`) |
| `licences\` (16 files) | 0.5 MiB | GPL-3.0, LGPL-3.0 (Lensfun), ONNX Runtime MIT + third-party notices, exiv2 COPYING, OFL for both fonts, curl/OpenSSL/zlib/libiconv/gettext/expat. | — |
| `README-TEST.txt` | 4.5 KiB | The owner's instructions. | — |
| `LUMINEXIS-portable.txt` | 1.2 KiB | The portable marker plus a short map of the folder. | read by `portable_root` |

`bin\` is exiv2's own DLL closure, resolved from the PE import tables rather than by hand: `libexiv2-28`,
`libstdc++-6`, `libgcc_s_seh-1`, `libwinpthread-1`, `libintl-8`, `libiconv-2`, `libcurl-4`, `libssh2-1`,
`libssl-4-x64`, `libcrypto-4-x64`, `libnghttp2-14`, `libnghttp3-9`, `libngtcp2-16`, `libngtcp2_crypto_ossl-0`,
`libpsl-5`, `libidn2-0`, `libunistring-5`, `libbrotlidec`, `libbrotlicommon`, `libexpat-1`, `libINIReader-0`,
`libinih-0`, `libzstd`, `libz-1`, `zlib1`.

**No darktable runtime and no `dtbridge.dll`.** WP6 has landed: `lx-dtbridge` is a dev-dependency only, and the
release exe imports nothing of darktable's. The smoke run below was made with darktable absent from `PATH` to
prove it.

**No test data and no RAWs.** Photos are read where the owner keeps them.

Everything else the app needs is compiled in and needs no file: `cameras.xml` (RawSpeed), `noiseprofiles.json`,
`wb_presets.json`, `registry.tsv`, the base curves and the wheel profile are all `include_str!`/`include_bytes!`;
all WGSL shaders are `include_str!`; both fonts and every brand image are embedded by `slint-build` with
`EmbedFiles`. There is no `.wgsl`, `.ttf` or `.png` in the folder because there is none to ship.

### The four code changes this needed

The folder could not have been self-contained without them. All are additive and behind the existing seams:

1. `lx_app::portable_root()` — a folder carrying `LUMINEXIS-portable.txt` beside the exe keeps `data\` inside
   itself. `LX_DATA` still wins over it, so every existing test and tool is unaffected.
2. `data_dir()`, `crash::crashes_dir()`, `controller::settings::user_path()` and the Library store all consult
   `portable_root()` before falling back to `%LOCALAPPDATA%`. Verified: after a GUI start and a full smoke run,
   nothing was created in `%LOCALAPPDATA%\LUMINEXIS`.
3. `controller::library::exiv2()` looks for `exiv2.exe` beside the exe and in `bin\` before the hard-coded
   `C:\msys64` path. `LX_EXIV2` still wins.
4. `lx_app::smoke` — an offscreen self-test (`--self-test PHOTO-FOLDER OUTPUT-FOLDER`) that drives the real
   controller: import, Library culling, Library → Develop, a mask with its own exposure, a global exposure
   change, and a JPEG export of each photo. It hashes the originals before and after and fails if any changed or
   if a sidecar appeared beside them. This is the harness the owner's test can be repeated with.

Nothing was added to the app's dependencies. No tolerance was changed, no test deleted or skipped, and the
shared `luminexis/runtime/dtbridge.dll` was neither rebuilt nor restaged.

## 3. Smoke test

Clean profile: no `LX_*` variables at all, the folder's own `data\` removed first, and `PATH` cut to
`C:\Windows\System32;C:\Windows;C:\Windows\System32\Wbem` — **no darktable, no MSYS2**. Nothing was opened on
screen; the harness is the offscreen Slint software renderer.

```powershell
$dest = 'D:\LUMINEXIS-trial\LUMINEXIS-0.1.0-trial.1'
Remove-Item -Recurse -Force "$dest\data"
foreach ($n in 'LX_DATA','LX_LIBRARY_STORE','LX_RUNTIME','LX_EXIV2','LX_MASK_MODELS','LX_CRASH_DIR','LX_GPU','LX_FIT_PX') { Remove-Item "env:$n" -ErrorAction SilentlyContinue }
$env:LX_THREADS = '8'
$env:PATH = 'C:\Windows\System32;C:\Windows;C:\Windows\System32\Wbem'
& "$dest\LUMINEXIS.exe" --self-test 'D:\Dev-temp\luminexis\P8-03\smoke\corpus' 'D:\Dev-temp\luminexis\P8-03\smoke\run-final'
```

Five corpus RAWs, one of each family the task named, copied into a scratch folder so the corpus itself is never
touched: Nikon D750 NEF, Canon EOS R6 Mark III CR3, Fujifilm X-T5 X-Trans RAF, Sony A7R V ARW, Nikon E5700 NEF.

| Step | Result |
|---|---|
| Import 5 files | **958 ms** — `Imported 5 · 0 unchanged` |
| Library | `5 / 5 shown`; search `Nikon` → `2 / 5 shown` |
| Originals unchanged | **5/5**, blake3 before and after |
| Sidecars beside sources | **0** |

| Photo | Load (ms) | Mask (ms) | Export (ms) | JPEG | Luma mean / spread |
|---|---:|---:|---:|---|---|
| fuji-xt5.raf (X-Trans) | 1259 | 1507 | 12417 | 7728×5152 · 12112 KiB | 120.3 / 72.2 |
| nikon-d750.nef | 793 | 820 | 5535 | 6032×4032 · 5017 KiB | 40.5 / 37.8 |
| nikon-e5700.nef | 1324 | 363 | 1326 | 2576×1924 · 2914 KiB | 128.9 / 59.3 |
| sony-a7rm5.arw | 2946 | 2808 | 20240 | 9568×6376 · 26894 KiB | 129.1 / 61.3 |
| **canon-r6.cr3** | 637 | 679 | 3024 | 4319×2879 · 259 KiB | **255.0 / 0.1 — FAILED** |

`4 of 5 photos exported; 39517 ms of export total`. Exit 1 on the one failure. "Mask (ms)" is the mask creation,
its exposure change, the global exposure commit and the settle together.

The exported JPEGs were decoded and measured, not just counted: a mean and spread of luminance over a sampled
grid, so a black or flat frame fails rather than passing on file size alone. The four good exports carry real
pictures (means 40–129, spreads 38–72) at the cameras' full resolutions.

### Proof that darktable is not needed

Two independent runs, both green:

- The run above, with `PATH` cut to three Windows system directories — `C:\Windows\System32;C:\Windows;C:\Windows\System32\Wbem`.
  `4 of 5` exported (the Canon defect, not a runtime one).
- A second run whose `PATH` was **the trial folder and nothing else** (`$env:PATH=$dest`), Nikon E5700:
  `import 1 files: 141 ms`, `1 of 1 photos exported`, `originals unchanged: 1/1`. With no `C:\msys64` on `PATH`
  the packaged `bin\exiv2.exe` is what read the metadata, and with no darktable anywhere the Native renderer
  exported the JPEG.

A timed GUI start was also made and closed: the process came up with the window title
`LUMINEXIS - Develop`, `Responding: True`, and wrote `data\library\catalogue.sqlite3` inside the folder and
nothing into `%LOCALAPPDATA%`. It was closed with `Stop-Process`; no window was left open.

## 4. The two Canon CR3 defects found

Both reproduce from the packaged exe and are **not** caused by packaging — they are in the native CR3 import
path, which P8-03 did not otherwise touch. Both were confirmed by rendering the same file through the shipped
darktable 5.6.2 bridge, which renders both correctly.

| File | darktable oracle | Native |
|---|---|---|
| `Canon_-_EOS_R6_Mark_III_-_RAW_(3_2).CR3` | Fit mean **0.7500**, Full mean 0.3373, max 1.0 | Fit mean 0.748, **Full 255/255 white** |
| `Canon_-_EOS_R6_Mark_III_-_CRAW_(3_2).CR3` | — | same, 255/255 |
| `Canon_-_PowerShot_V1_-_CRAW_(3_2).CR3` | Fit mean 0.0001 | **`missing camera input profile matrix`**, export never runs |

What the traces showed, for the record:

- The R6 Mark III's ColorData tag is `count = 3778`, so it takes LibRaw's version 11 branch, with
  `offsetWhiteLevels = 0x0069 + 0x0217` — the branch the port implements. The decoded
  `linear_max` comes out as **170** while `maximum` is 16383, so `white` is 170 and the rawprepare divisor
  `white - black` is far too small: the Fit render is at the right mean (0.748) but the Full render saturates.
  The 20-file CR3 sweep showed this affects exactly the two R6 Mark III files; every other CR3 renders correctly.
- The PowerShot V1 has no camera matrix in the shipped `cameras.xml`/`ColorData` tables, so `colorin` refuses.
  darktable's own render of the same file is near-black (mean 0.0001), so this file is an edge case even for the
  oracle.

These are the concrete next task, and they are recorded as such below. Both are **outside** P8-03's packaging
scope, and the alternative — holding the trial back — would deny the owner a build for one camera body.

## 5. README-TEST.txt

Written to the folder and checked against the code, not from memory: every shortcut and every menu path in it was
grep-verified. That caught three errors in the first draft — Masks is **Shift+W** (not M, which makes a new mask),
Import has **no** keyboard shortcut, and Print/Colour/Slideshow open from the **tabs in the top bar**, not the
File menu. It covers starting the app, what to try (Import, Library culling, Develop sliders, masks and AI masks,
crop/rotate/flip, sharpening, denoise, Presence, copy/paste/sync, Export, Colour, Slideshow, Print), what is not
in the build (straighten/perspective, heal/clone, Effects, chromatic aberration, the Print redesign, Map hidden),
the known issues above, where the catalogue and crash reports live, and how to report a problem.

## 6. Suites

`lx-app` release, `--offline`, one harness thread, `CARGO_TARGET_DIR` under `D:\Dev-temp\luminexis\P8-03\target`:

| Suite | Result |
|---|---|
| `lx-app --lib` | **64 passed, 0 failed, 6 ignored** |
| `lx-app --tests` | **64 passed, 0 failed, 6 ignored** (lib, re-run) and every integration binary green |

`robustness::panic_writes_a_local_crash_report` prints a deliberate child-process panic and a `FAILED` line for
that child, then passes in the parent — the P8-02 design, unchanged by this task.

## 7. Portability notes for the macOS build

The three Windows-specific pieces this task touched, and their macOS counterparts:

- `portable_root()` reads `current_exe()` and a marker file — **already cross-platform**, no `cfg` needed. The
  macOS counterpart is a `.app` bundle: `current_exe()` returns `Contents/MacOS/luminexis`, so the marker belongs
  in `Contents/MacOS/` and `data\` becomes `data/`. Nothing in the code assumes a backslash.
- `exiv2()` looks for `exiv2` (no `.exe`) beside the exe and in `bin/`; the name is already chosen by `cfg!(windows)`.
  The macOS package needs an `exiv2` binary or a Homebrew `libexiv2` beside it.
- `bin\` holds Windows DLLs. On macOS those become `.dylib` in `Contents/Frameworks/`; `onnxruntime.dylib` is
  what `lx_ai::runtime::dylib::LIBRARY` already names there.

No new dependency was added, so there is no new Windows-only dependency to note.

## 8. Remaining items, each with its blocker

- **Canon EOS R6 Mark III renders white at full resolution.** Blocker: the ColorData version 11 white level
  (specular 170) is taken as the sensor white point where the Full render needs 16383; needs a faithful pass
  over LibRaw `canon.cpp:1341-1365` and `open.cpp:1191-1206` against the shipped oracle.
- **Canon PowerShot V1 C-RAW refuses with "missing camera input profile matrix".** Blocker: no matrix in the
  shipped tables for that body; needs the camera added, or a readable error that names the camera rather than
  the module.
- **AI masks need a one-time download.** Blocker: model files are never bundled (`docs/THIRD_PARTY.md`); the
  panel says so and the drawn and parametric masks work without it.
- **Map is hidden** and **Print is the older layout**, both per the owner's 2026-12-22 decision.

## Disk

`D:\Dev-temp\luminexis\P8-03\target` is **6.11 GiB** (6,209 files) after deleting the scratch oracle build, the
`oracle-check` crate and the suites' `test-tmp`. The smoke scratch under `D:\Dev-temp\luminexis\P8-03\smoke` is
**203 MiB**: the 5-photo corpus and four evidence logs, with all stage dumps and per-camera corpus copies
deleted (they had reached ~17 GiB). The trial folder itself is 145.9 MiB and lives on `D:`, outside the repo.

## Proposed STATUS row

| P8-03 | Portable trial build | Trial | `D:\LUMINEXIS-trial\LUMINEXIS-0.1.0-trial.1\` runs from its own folder with no darktable and no MSYS2 on PATH — proved with PATH cut to the folder alone. 145.9 MiB: exe, exiv2 + DLL closure, Lensfun database, ONNX Runtime (WebGPU and CPU) with Dawn and DXC, licences, README-TEST.txt. Portable `data\` keeps settings, catalogue and crash reports inside the folder. Offscreen self-test imports 5 corpus RAWs, culls, develops with an exposure change and a mask, and exports a JPEG of each: 4/5, originals unchanged 5/5, no sidecars. Canon R6 Mark III renders white and PowerShot V1 C-RAW refuses — both open. [P8-03](tasks/P8-03-result.md) |

## Proposed README text

The trial build is a folder you can run in place — no installer. It carries everything it needs, so it works
with no other software installed, and everything it saves stays in its own `data\` folder: move it, copy it to
another PC, or delete `data\` to start clean. `README-TEST.txt` beside the app lists what to try and what is
still missing.
