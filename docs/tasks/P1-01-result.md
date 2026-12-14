# P1-01 result — Cargo workspace and `lx-dtbridge`

The workspace is `luminexis/`. `cargo test -p lx-dtbridge` passed against the staged runtime. Stock full-frame renders of `leica_m10.dng` and a Nikon D750 NEF are bit-identical to `darktable-cli` (max abs 0). The release slider bench on the Leica at `Fit(1600, 1600)` is init 0.417 s, first render 0.254 s, p50 0.241 s, p95 0.251 s.

Machine: Windows 11 (build 26300), the same host as S6. Toolchain: rustc 1.100.1, cargo 1.100.1, gcc 16.2.0 (MSYS2 UCRT64). darktable 5.6.2 commit `20891f6c6fa7be995e5bf9dff9d1ee5062051773` (the read-only S4 tree). Oracle: installed `darktable-cli` through `spikes/s3_oracle/oracle.py` (CPU, `--disable-opencl`, linear Rec.2020). No GUI window was opened.

## Build

From an MSYS2 UCRT64 shell (`MSYSTEM=UCRT64`), in `luminexis/crates/lx-dtbridge`:

```
./build_shim.sh
```

The script compiles `c/dtbridge.c` with the S4 include set and links `spikes/s4_dt_build/install/bin/libdarktable.dll` plus glib. It does not write into the S4 tree. Headers are read from `spikes/s4_dt_build/src` and `spikes/s4_dt_build/build/bin` because the install prefix does not ship darktable's internal headers. `dtbridge.dll` is 38,134 bytes and exports `dtb_init`, `dtb_load`, `dtb_apply_xmp`, `dtb_set_param`, `dtb_get_param`, `dtb_set_enabled`, `dtb_render`, `dtb_render_filter`, `dtb_history`, `dtb_shutdown`, `dtb_last_error`.

Then, from PowerShell:

```
powershell -NoProfile -ExecutionPolicy Bypass -File luminexis/crates/lx-dtbridge/stage_runtime.ps1
```

Tests and the bench, from `luminexis/`:

```
cargo test -p lx-dtbridge
cargo run -p lx-dtbridge --release --example bench_slider
```

`lx-core` tests (buffer length checks) also passed: 2 passed.

## Runtime

`luminexis/runtime/darktable/` is git-ignored. It is the only tree the engine loads.

| | |
|---|---|
| Total size | 341,970,648 bytes (326.13 MiB) |
| Layout | `bin/` (`dtbridge.dll`, `libdarktable.dll`, runtime DLLs), `lib/darktable/` (modules), `share/darktable/` (data), `dll-manifest.txt`, darktable `LICENSE` and `AUTHORS` |
| DLL rows in the manifest | 354 |
| darktable modules | 162 DLLs under `lib/darktable` (`.debug` directories are not copied) |
| UCRT64 / dependency DLLs in `bin/` | 190 |
| Unresolved `ldd` lines | 0 |

`ldd` (MSYS `C:\msys64\usr\bin\ldd.exe`) walks `dtbridge.dll`, `libdarktable.dll`, and every module DLL, with `PATH` set to the S4 `install/bin` and then `C:\msys64\ucrt64\bin`. Each non-Windows dependency is copied into `runtime/darktable/bin`. When `ldd` prints an MSYS path (`/ucrt64/...`), that file is copied from `C:\msys64`. `SDL3.dll` is the one dependency that exists only under `C:\msys64\ucrt64\bin` and not in the S4 install prefix. Every other runtime DLL was resolved beside `libdarktable.dll` in the S4 prefix; the manifest flags each basename that also exists in `C:\msys64\ucrt64\bin`.

UCRT64 DLLs staged in `bin/`:

avcodec-63.dll, avdevice-63.dll, avfilter-12.dll, avformat-63.dll, avutil-61.dll, exchndl.dll, ggml-1.dll, ggml-base-1.dll, libaom.dll, libass-9.dll, libatk-1.0-0.dll, libavif-16.dll, libbluray-4.dll, libbrotlicommon.dll, libbrotlidec.dll, libbrotlienc.dll, libbz2-1.dll, libcaca-0.dll, libcairo-2.dll, libcairo-gobject-2.dll, libcrypto-4-x64.dll, libcryptopp.dll, libcurl-4.dll, libdatrie-1.dll, libdav1d-7.dll, libde265-0.dll, libdeflate.dll, libdovi.dll, libepoxy-0.dll, libexif-12.dll, libexiv2-28.dll, libexpat-1.dll, libffi-8.dll, libfftw3-3.dll, libfftw3_threads-3.dll, libfontconfig-1.dll, libfreetype-6.dll, libfribidi-0.dll, libgcc_s_seh-1.dll, libgcrypt-20.dll, libgdk-3-0.dll, libgdk_pixbuf-2.0-0.dll, libgio-2.0-0.dll, libglib-2.0-0.dll, libgme.dll, libgmic.dll, libgmodule-2.0-0.dll, libgmp-10.dll, libgnutls-30.dll, libgobject-2.0-0.dll, libgomp-1.dll, libgpg-error-0.dll, libgphoto2-6.dll, libgphoto2_port-12.dll, libGraphicsMagick-3.dll, libGraphicsMagick++-12.dll, libgraphite2.dll, libgsm.dll, libgstapp-1.0-0.dll, libgstaudio-1.0-0.dll, libgstbase-1.0-0.dll, libgstpbutils-1.0-0.dll, libgstreamer-1.0-0.dll, libgstriff-1.0-0.dll, libgsttag-1.0-0.dll, libgstvideo-1.0-0.dll, libgtk-3-0.dll, libharfbuzz-0.dll, libharfbuzz-raster-0.dll, libheif.dll, libhogweed-7.dll, libhwy.dll, libiconv-2.dll, libicudt78.dll, libicuin78.dll, libicuuc78.dll, libidn2-0.dll, libIex-3_5.dll, libIlmThread-3_5.dll, libImath-3_2.dll, libinih-0.dll, libINIReader-0.dll, libintl-8.dll, libjbig-0.dll, libjpeg-8.dll, libjson-glib-1.0-0.dll, libjxl.dll, libjxl_cms.dll, libjxl_threads.dll, libkvazaar-7.dll, liblc3-1.dll, liblcms2-2.dll, liblensfun.dll, libLerc.dll, libltdl-7.dll, liblzma-5.dll, libmodplug-1.dll, libmp3lame-0.dll, libmpg123-0.dll, libnettle-9.dll, libnghttp2-14.dll, libnghttp3-9.dll, libngtcp2-16.dll, libngtcp2_crypto_ossl-0.dll, libogg-0.dll, libopenal-1.dll, libopencore-amrnb-0.dll, libopencore-amrwb-0.dll, libopencv_core-501.dll, libopencv_flann-501.dll, libopencv_geometry-501.dll, libopencv_imgcodecs-501.dll, libopencv_imgproc-501.dll, libopencv_videoio-501.dll, libOpenEXR-3_5.dll, libOpenEXRCore-3_5.dll, libopenh264-8.dll, libopenjp2-7.dll, libopenjph-0.33.dll, libopus-0.dll, liborc-0.4-0.dll, libosmgpsmap-1.0-1.dll, libp11-kit-0.dll, libpango-1.0-0.dll, libpangocairo-1.0-0.dll, libpangoft2-1.0-0.dll, libpangowin32-1.0-0.dll, libpcre2-8-0.dll, libpixman-1-0.dll, libplacebo-387.dll, libpng16-16.dll, libportmidi.dll, libpotrace-0.dll, libpsl-5.dll, libpugixml.dll, librav1e.dll, librsvg-2-2.dll, librtmp-1.dll, libsecret-1-0.dll, libshaderc_shared.dll, libsharpyuv-0.dll, libsoup-3.0-0.dll, libsoxr.dll, libspeex-1.dll, libspirv-cross-c-shared.dll, libsqlite3-0.dll, libsrt.dll, libssh.dll, libssh2-1.dll, libssl-4-x64.dll, libstdc++-6.dll, libSvtAv1Enc-4.dll, libsystre-0.dll, libtasn1-6.dll, libtbb12.dll, libthai-0.dll, libtheoradec-2.dll, libtheoraenc-2.dll, libtiff-6.dll, libtre-5.dll, libunibreak-7.dll, libunistring-5.dll, libva.dll, libva_win32.dll, libvidstab.dll, libvorbis-0.dll, libvorbisenc-2.dll, libvpl-2.dll, libvpx-1.dll, libwebp-7.dll, libwebpdemux-2.dll, libwebpmux-3.dll, libwhisper-1.dll, libwinpthread-1.dll, libx264-165.dll, libx265-217.dll, libxml2-16.dll, libyuv.dll, libz-1.dll, libzimg-2.dll, libzstd.dll, libzvbi-0.dll, lua54.dll, mgwhelp.dll, SDL2.dll, SDL3.dll, swresample-7.dll, swscale-10.dll, xvidcore.dll, zlib1.dll.

`Engine::start` calls `SetErrorMode` (no missing-DLL dialog), `SetDllDirectory` / `AddDllDirectory` on `runtime/darktable/bin`, and prepends that directory to `PATH`. `dtb_init` gets `share/darktable`; the shim derives `lib/darktable` as the module directory.

## Tests

`cargo test -p lx-dtbridge`: 1 library test and 8 integration tests passed (27.27 s). Comparison is max absolute difference, required to be 0. Nothing was loosened.

| Test | Result |
|---|---|
| `oracle_leica_m10_stock_is_bit_identical` | 5976×3984, max abs 0, alpha max 0. `darktable-cli` 8.454 s. SHA-256 before and after `26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e`. |
| `oracle_nikon_d750_stock_is_bit_identical` | 6032×4032, max abs 0, alpha max 0. `darktable-cli` 7.670 s. Corpus SHA-256 before and after `f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665` (the `nikon/manifest.json` hash). |
| `exposure_set_param_round_trip` | `exposure` read back equal to 0, 1, −1, and 2.5. `black` 0 and `mode` 0 read back equal. History contains `exposure`. |
| `pipe_tap_exposure_doubles` | `pre:exposure` at `Fit(1600, 1600)` is 1600×1066. With exposure +1 EV, black 0, both compensations off, disabling exposure and multiplying every channel by 2^1 matches bit for bit (max abs 0). Before the multiply the max abs is 2.556. |
| `concurrent_calls_serialise` | 4 threads rendered `Fit(1600, 1600)` to identical buffers and the same history and exposure. A following storm of `set_param` from those 4 threads left exposure at 2.0, one of the values written, and a later render succeeded. |
| `fixture_hashes_unchanged_after_load` | Load plus a small render. Both fixture hashes and the fixture directory listings were unchanged. Copies exist only under the engine cache (`lx-imports`). |
| `engine_is_send_sync` | `Engine` and `ImageId` are `Send + Sync`. |
| `sha256_known_vectors` | Empty string and `"abc"`. |

The Leica file is the Phase 0 path from `docs/phase0/SPIKES.md`. The Nikon bytes are `Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3:2).NEF` in `C:\Dev\LUMINEXIS_data\corpus\nikon`. Windows stores that name as an NTFS alternate stream because of the colon. The test reads the stream with `CreateFileW` and never writes the corpus directory. The engine then copies a normal `.nef` into its cache and imports only that copy. `write_sidecar_files=never` is still set, and no `.xmp` appeared beside either original.

Debug-build init inside the test process was 0.809 s. Full-frame bridge times printed during the suite (1.157 s Leica, 1.845 s D750) overlap the `darktable-cli` processes, so they are not isolated. The bench below is the isolated timing.

## Bench

`cargo run -p lx-dtbridge --release --example bench_slider`, Leica M10, 50 exposure values from −2 EV to +2 EV, re-render at `Fit(1600, 1600)` (1600×1066). Percentiles are nearest rank, index `round(p * (n − 1))`, over all 50 samples including the cold one.

| | |
|---|---:|
| init | 0.417 s |
| first render | 0.254 s |
| render p50 | 0.241 s |
| render p95 | 0.251 s |
| render min / max | 0.227 / 0.254 s |
| `set_param` p50 / p95 | 0.74 / 0.86 ms |

The first `set_param` was 0.138 s (develop load). Later sets are under a millisecond. These preview times match the S6 band (S6 Leica p50 0.233 s, p95 0.241 s).

## Risks

- **Lensfun data is not in the runtime.** Init logs that `share/lensfun` is missing. The stock history does not run the lens module, and the oracle match does not depend on it. A lens panel needs that database staged next to `share/darktable`.
- **GTK is in the process.** The shim still does not call `gtk_init`, and no window opened. `libgtk-3-0.dll` and the rest of the GTK/glib set are loaded because `libdarktable.dll` imports them.
- **One darktable per process.** The engine thread serialises every call. Four threads can share an `Engine`. Two pipelines cannot.
- **About 326 MiB of DLLs and data**, most of it ffmpeg, OpenCV, GTK, and ICU pulled in by `libdarktable`. The footprint is the S4 link set, not a trimmed viewer.
- **Commit pin.** The shim includes darktable internal headers. An upgrade is a rebuild of `dtbridge.dll` plus a re-run of the oracle diff.
- **Preview is not the oracle.** Bit-identity is the full-frame high-quality export. `Fit(1600, 1600)` downscales early, same as S6.
- **Each render rebuilds a pixelpipe** inside `dt_imageio_export_with_flags`. That is the ~0.24 s preview. Keeping a pipe across slider moves is later work.
- **MSVC Rust, MinGW DLL.** The crate loads `dtbridge.dll` with `LoadLibraryExW` and does not link a MinGW import library. `SetErrorMode` is called before that load.
- **Nikon corpus names.** Files whose names contain `(3:2)` are alternate streams on this NTFS volume. Callers must pass a normal filesystem path. The engine refuses a 0-byte copy, which is what a naive open of the truncated name would import.
