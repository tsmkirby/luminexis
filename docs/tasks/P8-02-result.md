# P8-02 Trial-build robustness

## Done

The trial build now writes a local crash report, backs up the catalogue before a schema migration, falls back from Vulkan to DX12 to CPU with a non-modal notice, and reports unsupported files, a full disk, and a missing GPU feature in readable text.

1. **Crash log.** `lx-app` installs a panic hook and, on Windows, `SetUnhandledExceptionFilter`. Each report records the backtrace, app version, GPU adapter, OS, and the last 200 log lines. Reports go to `%LOCALAPPDATA%\LUMINEXIS\crashes\`. Tests redirect that folder with `LX_CRASH_DIR` or `LX_DATA`. On the next start a non-blocking notice offers **Open folder**. Nothing is uploaded. Windows-only handler code sits behind `cfg(windows)`. The macOS counterpart is a POSIX signal handler or `NSSetUncaughtExceptionHandler`; opening the folder uses `open`.
2. **Catalogue backup.** `Catalogue::open` copies `catalogue.sqlite3` and its WAL beside the store before any schema migration from version 1–4 to 5, keeping the last five backups. **File > Back up catalogue now** writes the same timestamped copy.
3. **GPU fallback.** Adapter and device creation try Vulkan, then DX12, then Slint's software renderer. A machine with no working GPU still starts. One non-modal notice names the backend in use and why. `lx-pipe` `Core::open` uses the same Vulkan-then-DX12 order, with Metal after those on macOS. `WGPU_BACKEND` remains the existing switch. `LX_GPU=off` still disables Develop GPU only.
4. **Readable errors.** An unsupported or corrupt file names the file. Export and import map Windows disk-full codes 112 and 39, and `StorageFull`, to a sentence that names the destination. A missing GPU feature such as `SHADER_F64` says rendering continues on the CPU. These paths return errors.

`lx-app` enables the existing `windows-sys` features `Win32_System_Console`, `Win32_System_Diagnostics_Debug`, and `Win32_System_Pipes` for the crash handler. No new crate was added.

## Verification

Release, offscreen, `--offline`. Adapter: NVIDIA GeForce RTX 4090, driver 610.88. `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P8-02\target`, `CARGO_BUILD_JOBS=3`, `LX_THREADS=6`.

The Map test needs the ignored Natural Earth asset. This worktree did not have `bench/work/map-review/natural-earth.lxmap`. The asset was generated from the read-only shapefiles in `C:\Dev\LUMINEXIS_data\naturalearth` with `luminexis/crates/lx-app/examples/map_prep.rs`. The generated file is 8,429,602 bytes and stays in the ignored review directory.

```powershell
$env:CARGO_BUILD_JOBS='3'
$env:CARGO_TARGET_DIR='D:\Dev-temp\luminexis\P8-02\target'
$env:LX_THREADS='6'
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-library --tests --lib -- --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --tests --lib --no-fail-fast -- --test-threads=1
```

| Suite | Result |
| --- | --- |
| `lx-library` lib + tests | 33 passed, 0 failed. Includes `backup` 2/2 and `migrates_v1_catalogue`. |
| `lx-app` lib | 66 passed, 0 failed, 6 ignored. Includes crash ring, disk-full, missing GPU feature, and unsupported-file unit tests. |
| `lx-app` bins + integration tests | 64 passed, 0 failed, 11 ignored. Includes `robustness` 6/6 and `map_workspace`. |
| `lx-app` total | **130 passed, 0 failed, 17 ignored.** |

`panic_writes_a_local_crash_report` re-enters the same test in a child process that panics on purpose. That child exits non-zero after writing the report; the parent then checks the report and passes.

`gpu_fallback_follows_the_env_switches` forces `WGPU_BACKEND=dx12`, `WGPU_BACKEND=vulkan`, and `WGPU_BACKEND=gl`. Vulkan off selects DX12 or CPU. DX12 off selects Vulkan or CPU. Both GPU backends off selects CPU and the message contains `CPU rendering`.

An earlier debug `native_routes_never_call_bridge` run was killed after more than 10 minutes. The later release suite passed that test.

No numerical tolerance was changed. No test was deleted or skipped. Original photos were not written. The shared `dtbridge.dll` was not rebuilt.

## Speed

P8-02 is robustness work. It has no darktable speed gate. The Map 50k offscreen frames in the release suite stayed well under 16.67 ms on this adapter: globe pan median 1.737 ms, projection sweep 1.976 ms, flat pan/zoom 1.972 ms.

| Operation | Median (ms) | p95 (ms) |
| --- | ---: | ---: |
| Globe pan, 50k | 1.737 | 2.144 |
| Projection sweep, 50k | 1.976 | 3.454 |
| Flat pan/zoom, 50k | 1.972 | 2.193 |

## Remaining items

- **macOS unhandled-exception handler.** Windows uses `SetUnhandledExceptionFilter`. Blocker: this task is Windows-first; the panic hook already runs on every platform, and the macOS native handler is the remaining seam.
- **Map asset in a packaged build.** The Map test needs `natural-earth.lxmap` beside the executable, in `LX_MAP_DATA`, or in `bench/work/map-review/`. Blocker: the asset is generated and git-ignored; installers still need to stage it.

## Disk

`D:\Dev-temp\luminexis\P8-02\target` is **6.17 GB** (6,630,190,325 bytes) after deleting the stale debug tree, test scratch, map converter, and empty workspace `target/`.

## Proposed STATUS row

| P8-02 | Trial-build robustness | Crash reports stay in `%LOCALAPPDATA%\LUMINEXIS\crashes\` with a next-start notice and no upload. Catalogue backups run before schema migration and from File > Back up catalogue now, keeping five copies. GPU start tries Vulkan, then DX12, then CPU, with one non-modal notice. Unsupported files, a full disk, and a missing GPU feature report readable errors. `lx-app` release suite 130 passed, 0 failed, 17 ignored. [P8-02](tasks/P8-02-result.md) |

## Proposed README text

If LUMINEXIS closes unexpectedly, the next start offers to open a local crash folder. Reports stay on this computer and are never uploaded. The catalogue is copied before a schema update, and **File > Back up catalogue now** writes the same backup. If Vulkan cannot start, the app tries Direct3D 12 and then CPU rendering, and a short notice says which one is in use. A damaged photo, a full disk, or a missing GPU feature shows a clear message that names the file or the problem.
