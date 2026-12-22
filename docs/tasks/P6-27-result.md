# P6-27 — First test build

## Changes

- The default build hides Map in both the workspace bar and Library. Its UI, controller and tests are available through the off-by-default Cargo feature `map-workspace`. The default Help, menu, command bar and keyboard routing cannot open Map.
- The Map destination routes to Library in the default build. This covers the saved destination name `Map`, the launch argument `luminexis://workspace/map` and direct workspace-open requests. The visible Map mode also checks feature availability, so a stale active flag cannot display the workspace. This worktree has no saved-workspace loader or OS protocol registration. `request_map_workspace` is the entry point for a future loader.
- The Slint window icon uses the approved 32, 48 and 64 px Counterform PNGs as display scale increases. The current Slint Windows backend applies that single image to the window and taskbar. The PNGs and splash use Slint’s embedded-file mode, which includes their compressed bytes unchanged. They total 66,423 bytes before PE resource overhead.
- Windows builds embed the approved seven-frame ICO through the Windows-only `winresource` 0.1.34 build dependency (MIT). Version info uses the Cargo app version, ProductName **LUMINEXIS**, FileDescription **LUMINEXIS photo editor**, a blank CompanyName and LegalCopyright **GPL-3.0**. The Windows resource build is gated by both Windows host and Windows target. A macOS release supplies the dock and Finder icon in the application bundle, using the approved macOS artwork as the source for the bundle icon.
- **Help > About LUMINEXIS** displays the original splash card, the Cargo app version `0.1.0-test.1` and GPL-3.0. Its **Third-party notices** link opens an in-app view of the bundled [notices document](../THIRD_PARTY.md). It works offline and after moving the executable.

## Verification

The reproduction commands ran in `C:\Dev\LUMINEXIS-smallbrand` with Cargo offline. The load limit used three Cargo build jobs, six render workers and one test thread. Build outputs and test scratch live on D:. The offline resolver also selected the seven locally cached AccessKit versions when updating the lockfile for `winresource`. No accessibility feature settings changed.

### Windows executable

The PE resource directory contains seven **RT_ICON** entries (type 3), one **RT_GROUP_ICON** entry (type 14), and **RT_VERSION** (type 16). All seven icon payloads match the approved ICO byte for byte. Windows file metadata reports `LUMINEXIS`, `LUMINEXIS photo editor`, `0.1.0-test.1`, a blank CompanyName and `GPL-3.0`.

```powershell
$exe = Join-Path $env:CARGO_TARGET_DIR 'debug/lx-app.exe'
& C:/msys64/ucrt64/bin/objdump.exe -p $exe |
    Select-String -Pattern 'The .rsrc Resource Directory section:' -Context 0,45
(Get-Item $exe).VersionInfo |
    Format-List ProductName,FileDescription,CompanyName,LegalCopyright,ProductVersion,FileVersion
& C:/msys64/ucrt64/bin/python.exe D:/Dev-temp/luminexis/P6-27/check-pe-icon.py
```

The resource listing and exact payload comparisons are in `D:/Dev-temp/luminexis/P6-27/pe-resource.txt` and `pe-icon-frames.txt`.

### Screenshots

The review folder `D:/Dev-temp/luminexis/P6-27/review/` contains `develop-map-hidden.png`, `library-map-hidden.png` and `about-luminexis.png`. All were rendered offscreen at 1920 × 1080.

## Speed

## Remaining items

- The darktable Map-view port is a later task. The first test build keeps its Map entry points behind the Cargo feature.
- macOS packaging and the live desktop taskbar appearance need a macOS build host and a desktop review, respectively. This run used Windows PE inspection and offscreen Slint tests.

## Proposed STATUS row

| P6-27 | First test build branding and Map visibility | Map is hidden by default with Library fallback. Counterform icons and Help > About LUMINEXIS are integrated. |

## Proposed README text

The first test build hides Map. Map destinations open Library. **Help > About LUMINEXIS** shows the Counterform splash, the build version, the GPL-3.0 licence and the third-party notices.
