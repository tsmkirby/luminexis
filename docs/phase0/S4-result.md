# S4 result: darktable 5.6.2 from source (options A and B)

Status: A = SUCCESS (built and bit-identical to the release); B = SUCCESS (working headless C stub).
Machine: Windows 11, RTX 4090, MSYS2 fresh install, UCRT64, gcc (MSYS2 current), Ninja. Total wall clock for the spike about 25 minutes, far inside the 2 h box.

## Option A: official MSYS2 UCRT64 build (`packaging/windows/README.md` in the tag)
- Source: `git clone --depth 1 --branch release-5.6.2` (commit 20891f6c6fa7be995e5bf9dff9d1ee5062051773) into `spikes/s4_dt_build/src`, then `git submodule update --init --recursive --depth 1` (rawspeed, LibRaw, LuaAutoC, libxcf, whereami, lua-scripts, tests/integration; the integration-test submodule is the slow, large one; checkout dir 2.2 GB incl. .git/modules).
- Script: `spikes/s4_dt_build/build.sh` (run through `C:\msys64\usr\bin\bash.exe -l` with `MSYSTEM=UCRT64`). Commands, exactly the README's:
  - `pacman -Syu --noconfirm` (twice; see blocker 1)
  - `pacman -S --needed base-devel git intltool po4a`
  - `pacman -S --needed mingw-w64-ucrt-x86_64-{cc,cmake,gcc-libs,ninja,omp}`
  - `pacman -S --needed mingw-w64-ucrt-x86_64-{libxslt,python-jsonschema,curl,drmingw,exiv2,gettext,gmic,graphicsmagick,gtk3,icu,imath,iso-codes,lcms2,lensfun,libavif,libarchive,libgphoto2,libheif,libjpeg-turbo,libjxl,libpng,libraw,librsvg,libsecret,libtiff,libwebp,libxml2,lua54,openexr,openjpeg2,osm-gps-map,portmidi,potrace,pugixml,SDL2,sqlite3,webp-pixbuf-loader,zlib}`
  - `cmake -G Ninja -DCMAKE_BUILD_TYPE=Release -DBINARY_PACKAGE_BUILD=ON -DCMAKE_INSTALL_PREFIX=<spike>/install -S . -B ../build`, `cmake --build`, `cmake --install` (the README's manual steps; `-DBINARY_PACKAGE_BUILD=ON` = generic CPU target).
  - Skipped: nsis installer, lensfun-update-data, libgphoto2 tethering env.
- Timings (second run, after the self-update): dependency install about 50 s (pacman downloads), submodules about 120 s, configure 30 s, compile+link (961 ninja steps) about 230 s, install about 40 s; script total 587 s (about 10 min). Full cold path including the pacman self-update restart: about 13 min.
- Blockers/gotchas (none fatal):
  1. First `pacman -Syu` on a fresh MSYS2 upgrades msys2-runtime and kills every MSYS2 process including the calling shell ("close all processes" step), so the script died and had to be re-launched; the second pass finished the update. Scripts must run `pacman -Syu` twice as separate invocations.
  2. `git clone --depth 1` needs the submodules fetched with `--depth 1` too; tests/integration pulls a large repo.
  3. The resulting `darktable-cli.exe` needs `C:\msys64\ucrt64\bin` on PATH to find its DLLs (the plain install does not bundle runtime DLLs; the nsis `package` target would). Version string prints `darktable 5.6.2+dirty` (dirty = submodule checkout state).
  4. Only 2 compiler warnings in the whole build log.
- Output size: `install/` 405 MB, `build/` 667 MB (includes debug files); release installed copy is 670 MB. `libdarktable.dll` 7.8 MB, `darktable-cli.exe` 64 KB.
- Diff vs installed release (via `oracle.render`, `DT_CLI` pointing at the source build, CPU, linear Rec.2020 float32), both fixtures x {stock, exposure +1EV, color balance rgb sat +25%}: max abs diff 0, mean 0 in all 6 cases (bit-identical). Times about equal (Leica 6.4-7.8 s vs 6.0-6.4 s; Canon 4.6-5.0 s vs 4.8-5.1 s).
  Consequence: a source build reproduces the release bit-for-bit on CPU at default flags, so the oracle can be pinned to either; source build also allows instrumented/modified oracles.

## Option B: can the pixelpipe be driven headless from a small C program via libdarktable?
Answer: YES, working stub. No GUI, no GTK window, no darktable-cli.
- Evidence it is architecturally supported: `src/CMakeLists.txt:1020` builds `lib_darktable` as a SHARED library (`libdarktable.dll`, OUTPUT_NAME darktable, `WINDOWS_EXPORT_ALL_SYMBOLS` at line 1042); `src/cli/main.c:567` calls `dt_init(m_argc, m_arg, FALSE /*init_gui*/, custom_presets, NULL)` (prototype `src/common/darktable.h:511`); `darktable-cli` itself is just a ~64 KB program linked against that DLL.
- Stub: `spikes/s4_dt_build/stub/dt_stub.c` (build: `stub/build_stub.sh`, plain `cc` with darktable's include path from `ninja -t commands` plus pkg-config cflags, `-L build/bin -ldarktable`). It calls `dt_init(..., FALSE, FALSE, NULL)` with an isolated configdir/cachedir and `:memory:` library, `dt_film_new` + `dt_image_import`, optionally `dt_exif_xmp_read` to load an XMP history, then `dt_imageio_export_with_flags` (`src/imageio/imageio.c`, declared `imageio_common.h:107`) with a custom in-memory `dt_imageio_module_format_t` (32-bit float, RGB) whose `write_image` callback receives the pipeline output buffer directly (RGBA float stride, alpha 0), with `icc_type = DT_COLORSPACE_LIN_REC2020`. Storage module may be NULL.
- Result: stub run (about 2 s wall incl. init) on `leica_m10.dng` renders 5976x3984; output vs the S3 oracle (darktable-cli, CPU): max abs diff 0.0, mean 0.0 (also with the exposure +1EV XMP). No sidecar written.
- Constraints discovered (not blockers, but must be designed for):
  - The executable must live next to `libdarktable.dll` in the install tree (darktable derives datadir/plugin dir from the exe location via whereami); the stub is copied to `install/bin/`.
  - No stable public API: the stub compiles against darktable's *internal* headers (GTK, glib, lua, librsvg ... included via `common/darktable.h`), so it needs the whole dependency header set and darktable's compile definitions; the ABI is that of the exact commit. Everything is GPL-3 (fits LUMINEXIS's GPL decision).
  - `dt_init` is global-singleton (`darktable_t darktable`), one process one library instance, not thread-safe for concurrent renders; the in-process path still loads all IOP plugin DLLs from `lib/darktable/plugins`.
  - Not yet tried: OpenCL path in the stub (stub passes `--disable-opencl`), pipeline taps for intermediate modules, or embedding in Rust (would need a C shim exposing a minimal `render(path, xmp, out*)`).

## Files
`spikes/s4_dt_build/{build.sh,build.log,build2.log,stub/dt_stub.c,stub/build_stub.sh,install/,build/,src/}`. Fixture SHA256 unchanged (leica 26be5e06..., canon 4775df76...).
