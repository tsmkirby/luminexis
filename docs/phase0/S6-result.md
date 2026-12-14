# S6 result: Rust to libdarktable bridge

Status: the bridge works. A Rust process loads `dtbridge.dll`, drives darktable 5.6.2 in-process with no GUI, and gets back linear Rec.2020 RGBA float. Full-resolution renders of both fixtures are bit-identical to the S3 `darktable-cli` oracle (max abs diff 0). Setting `exposure` and sigmoid `contrast` through introspection works. Replacing exposure by scaling the final export does not; replacing it at a pipe tap does, bit-exactly, when the module is a pure multiply.

Machine: Windows 11 (build 26300), RTX 4090, driver 610.88. Toolchain: gcc 16.2.0 (MSYS2 UCRT64), rustc 1.100.1, darktable 5.6.2 commit `20891f6c6fa7be995e5bf9dff9d1ee5062051773` (the S4 tree, read-only). Oracle: installed darktable-cli via `spikes/s3_oracle/oracle.py` (CPU, `--disable-opencl`, linear Rec.2020). Python for the diff: ChromaScope's venv (numpy 2.5.5, tifffile). Fixture SHA256 unchanged before and after (`26be5e06…` leica, `4775df76…` canon).

## What was built

Code is only under `spikes/s6_dt_bridge`. The S4 tree was not modified.

- `c/dtbridge.h`, `c/dtbridge.c`: GPL-3.0-or-later C shim. `dtbridge.dll` is 38,134 bytes and imports `libdarktable.dll` plus glib. It does not export GTK types.
- `src/lib.rs`: `dt_bridge::Bridge`, hand-written `extern "C"` via `LoadLibraryExW`. Bindgen was not used; the stable surface is the header above, and an MSVC Rust crate cannot link a MinGW import library cleanly.
- `examples/render.rs`: the measurement CLI.
- `build.sh`, `compare.py`. Numbers: `work/manifest.json`, `work/oracle_diff.json`.

`dtb_init` calls `dt_init(..., FALSE /* no GUI */, FALSE, NULL)` with `--disable-opencl`, `--library :memory:`, `write_sidecar_files=never`, and absolute `--datadir` / `--moduledir`. `gtk_init` is not called. `SetErrorMode` suppresses the Windows missing-DLL dialog. Inputs are copies under `work/`; nothing is written beside the originals.

## ABI

| call | behaviour |
|---|---|
| `dtb_init(datadir, configdir, cachedir)` | one process, one darktable. `datadir` is `install/share/darktable`. The shim derives `install/lib/darktable` and passes it as `--moduledir`, so the exe does not have to sit next to `libdarktable.dll`. |
| `dtb_load(path) -> id` | `dt_film_new` + `dt_image_import` on a copy. |
| `dtb_apply_xmp(id, xmp)` | `dt_exif_xmp_read`, same path as the S4 stub. |
| `dtb_set_param(id, module, field, value)` | last enabled history item. Field lookup is `get_f`, then introspection `field_name`, then the English description. `contrast` therefore hits sigmoid `middle_grey_contrast`. Float, int, enum, and bool fields are writable. |
| `dtb_get_param` | same lookup, returns `double`. |
| `dtb_set_enabled(id, module, 0/1)` | every history row of that module. Needed for the seam. |
| `dtb_render(id, max_w, max_h, out, out_len, &w, &h)` | linear Rec.2020 RGBA f32, alpha 0. Both limits `<= 0` is the S4 high-quality full-resolution export. A positive limit downscales early (after demosaic), which is the preview path. |
| `dtb_render_filter(..., "pre:<op>")` | darktable's export filter: modules after `<op>` are disabled. This is the module tap. |
| `dtb_history` | `num, enabled, op` lines. |
| `dtb_shutdown` | `dt_cleanup`. |

Not thread-safe. `dt_init` is a process singleton. The shim keeps one `dt_develop_t` cached so repeated `dtb_set_param` does not reload every IOP; each render still goes through `dt_imageio_export_with_flags`, which builds its own develop from the database.

Stock history after import (both cameras), all enabled: `rawprepare`, `demosaic`, `colorin`, `colorout`, `gamma`, `temperature`, `highlights`, `channelmixerrgb`, `exposure`, `flip`, `sigmoid`. Auto exposure params read back: exposure 0.70, black −0.000244140625, compensate exposure bias on, compensate highlight preservation on. Sigmoid contrast (description `contrast`) reads back 1.5.

## Oracle

RGBA from the bridge, RGB from the oracle TIFF. Alpha max is 0 in every case.

| case | size | bridge s | oracle s | max abs | mean abs |
|---|---|---:|---:|---:|---:|
| leica stock | 5976×3984 | 0.685 | 6.722 | 0 | 0 |
| leica exposure +1 EV XMP | 5976×3984 | 0.616 | 7.192 | 0 | 0 |
| leica color balance rgb sat +25% | 5976×3984 | 1.148 | 7.930 | 0 | 0 |
| canon stock | 5496×3670 | 0.501 | 5.803 | 0 | 0 |
| canon exposure +1 EV XMP | 5496×3670 | 0.452 | 5.629 | 0 | 0 |
| canon color balance rgb sat +25% | 5496×3670 | 0.902 | 5.702 | 0 | 0 |

Oracle means match S3 (leica stock about `[0.398, 0.318, 0.245]`, canon stock about `[0.247, 0.213, 0.184]`). Those are `np.mean` on the float32 TIFF, which is how S3 was measured. `work/manifest.json` stores an f64 sum of the same bytes (leica stock `[0.387, 0.338, 0.268]`). Summing ~24 million samples in float32 drifts by about 0.01, so the two means are not interchangeable. Pixel identity is the max-abs column. The in-process render is the same pixels without process start or a 32-bit TIFF write, which is why 0.5–1.1 s replaces 5.6–7.9 s.

`dtb_set_param` of the seven exposure fields to the XMP blob (`mode 0`, `black 0`, `exposure 1`, deflicker percentile 50, deflicker target −4, bias compensation off, highlight compensation on) matches `dtb_apply_xmp` of `exposure_p1ev.xmp` with max abs 0 on both fixtures.

`dtb_set_param(id, "sigmoid", "contrast", 3)` reads back 3.0. Against the stock 1600 px preview the max abs diff is 0.302 (leica) and 0.298 (canon). The description alias works.

## Timing

Init: 0.447 s (plugins, config, in-memory library). First full-resolution render is the stock column above (0.685 s leica, 0.501 s canon), after init.

Slider: 50 exposure values from −2 EV to +2 EV, re-render at max width 1600. Percentiles use nearest rank, index `round(p * (n − 1))`, over all 50 (the cold sample is included).

| | leica 1600×1066 | canon 1599×1068 |
|---|---:|---:|
| render p50 | 0.233 s | 0.173 s |
| render p95 | 0.241 s | 0.183 s |
| render min / max | 0.225 / 0.247 s | 0.160 / 0.189 s |
| `dtb_set_param` p50 / p95 | 0.63 / 0.78 ms | 0.64 / 0.88 ms |
| round trip p50 / p95 | 0.234 / 0.243 s | 0.174 / 0.185 s |

The first `set_param` loads the develop (0.130 s leica, 0.065 s canon). Later edits are under a millisecond because the develop stays cached and only the history blob is rewritten. Canon is 1599 px wide because the pipe scale is floored (`floor(scale * width)`), not because the request was 1599.

At this size the preview is about 3× faster than the full frame (0.23 s vs 0.69 s on the Leica). It is not interactive-at-60 Hz. The cost is still a CPU pixelpipe inside `dt_imageio_export_with_flags`, including building the pipe each call. OpenCL was left off so the numbers stay on the oracle path.

## Module seam

Exposure's pixel math, with black level 0, is `out = in * 2^ev` (`white = 2^(-ev)`, `scale = 1/(white - black)`). Two experiments:

**E1, as specified: scale the bridge's final export.** Stock auto exposure left in place (0.70 EV, black −1/4096, both compensations on). Disable `exposure`, render full frame, multiply RGB by `2^0.70` (and, separately, by the black-corrected scale). Compare to the stock render.

| | max abs (`* 2^0.70`) | max abs (black-corrected) | mean abs (`* 2^0.70`) |
|---|---:|---:|---:|
| leica 5976×3984 | 0.540 | 0.540 | 0.064 |
| canon 5496×3670 | 0.150 | 0.150 | 0.077 |

This does not reproduce darktable. The export is display-referred linear Rec.2020 after sigmoid and colorout. Exposure runs in scene-linear RGB before those modules, and with the compensations on its effective EV is `0.70 − exif_exposure_bias + highlight_preservation`, not the field alone.

**E2, the seam that works: tap the pipe at the module.** Force a pure multiply: `exposure = 1`, `black = 0`, both compensations off. `dtb_render_filter(..., "pre:exposure")` disables every module after exposure. Disable exposure, render the same tap, multiply all four channels by 2 in Rust, compare to the tap with exposure on.

| | tap size | tap RGB max / mean | tap all-channel max | final export `* 2` max / mean |
|---|---|---:|---:|---:|
| leica | 1600×1066 | 0 / 0 | 0 | 0.887 / 0.107 |
| canon | 1599×1068 | 0 / 0 | 0 | 0.401 / 0.029 |

The tap matches bit for bit. The same multiply on the final Rec.2020 buffer does not, which is the same blocker as E1, isolated from EXIF compensation and from the black offset. A module can be swapped for Rust only at its place in the pipe (a tap, or a real IOP replacement). Post-processing `dtb_render`'s buffer can replace only modules that sit after tone mapping, or that commute with it.

## Build

From an MSYS2 UCRT64 shell (`MSYSTEM=UCRT64`), `spikes/s6_dt_bridge/build.sh` compiles `c/dtbridge.c` with the S4 include set and `-L spikes/s4_dt_build/build/bin -ldarktable` plus glib. Then, with cargo on `PATH`:

```
cargo build --release --example render
cargo run --release --example render -- all
```

The example prepends `spikes/s4_dt_build/install/bin` and `C:\msys64\ucrt64\bin` to `PATH` before `LoadLibrary`, because `libdarktable.dll` and the UCRT64 GTK/glib/gomp DLLs are not next to the Rust exe. The oracle diff is `compare.py` (reads `work/manifest.json`).

## Risks

- **GTK in the address space.** The Rust crate does not link GTK. `libdarktable.dll` does, and so does every IOP plugin. `init_gui = FALSE` skips `gtk_init` and no window was opened. A second GUI toolkit in the same process can still collide with GTK's DLL set. The shim's public header has none of those types, which is what keeps the Rust crate free of them.
- **Singleton `dt_init`.** One library, one config, no concurrent renders. A slider thread and an export thread cannot share this process without a lock around the whole ABI.
- **DLL placement.** whereami would look next to the exe. Explicit `--datadir` and `--moduledir` remove that requirement. The Windows loader still needs `libdarktable.dll` and `C:\msys64\ucrt64\bin` on `PATH` (or beside the exe). The plain S4 install does not bundle those runtime DLLs.
- **Commit pin.** The shim includes darktable's internal headers (`common/darktable.h`, `develop/develop.h`, introspection). `WINDOWS_EXPORT_ALL_SYMBOLS` is not a stable API. The ABI is the struct layouts and ordinals of commit `20891f6`. A darktable upgrade is a rebuild and a re-run of the oracle diff, not a drop-in DLL swap.
- **Preview vs export.** Full-frame bit-identity uses the high-quality export path. The 1600 px numbers use early downscale. Those preview pixels are not the oracle.
- **Pipe lifetime.** Every `dtb_render` rebuilds a develop and a pixelpipe. That is most of the 0.23 s. A day-one interactive engine would keep the pipe and only recommit the changed module; this spike did not, because the export call is what S4 already proved bit-identical.
