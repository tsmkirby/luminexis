# P7-04 result: native module inventory

## Done

- Read `docs/BRIDGE-FREE.md` (audit, “Native coverage and module gaps”, and work-package row 4), `docs/STATUS.md`,
  `docs/PORTING.md`, semantic/control implementation, and owner direction in `docs/design/`.
- Added [module-inventory.md](../ports/module-inventory.md): source-versioned module table, corpus counts, ordered
  default histories, flags and per-file membership, current native parity state, P7-01/P7-03 hand-offs, and ranked
  missing-port work with source files and effort estimates.
- Added a read-only history mode to `bench/bridge_bench/src/main.rs`. It loads through the existing
  `lx-dtbridge::Engine::load` and reads `Engine::history`. The shared `dtbridge.dll` was not rebuilt.
- Created one small JPEG, PNG and TIFF in ignored `bench/work/p704/` using .NET System.Drawing.

## Verification evidence

Commands run from `C:\Dev\LUMINEXIS-bf4`:

```powershell
$env:CARGO_BUILD_JOBS='4'
cargo build --offline --manifest-path bench/bridge_bench/Cargo.toml
bench/bridge_bench/target/debug/bridge-bench.exe history "@$(Resolve-Path 'bench/work/p704/corpus-files.txt')"
```

The probe completed in about 14 seconds. It loaded **109/109** files and returned **1,175** history rows across
**12** distinct operation names and **4** distinct ordered stacks. All 1,175 rows had enabled flag `1`. Per-module
file counts were: `colorin` 109, `colorout` 109, `gamma` 109, `flip` 109, `rawprepare` 106, `temperature` 106,
`highlights` 106, `channelmixerrgb` 106, `exposure` 106, `sigmoid` 106, `demosaic` 101 and `rotatepixels` 2.
The inventory gives every file’s stack membership and the source-derived 5.6.2 parameter version tuple.

Source inputs had SHA-256 snapshots before and after history reads: **109 before, 109 after, 0 mismatches**. The
snapshots and raw probe log are in ignored `bench/work/p704/`. The bridge logged a missing Lensfun database search
path; history reads succeeded despite that warning.

The runtime `dtb_history` ABI omits parameter versions. Version numbers in the inventory therefore come from the
pinned source `DT_MODULE_INTROSPECTION` declarations; the probe did not claim that it read per-file serialized
parameter blob versions. No tests were added or run, no app dependency on the bridge was added, and no GUI was opened.

## Speed table

This inventory task did not implement operators or run module benchmarks. Existing module timings below are the
STATUS values (milliseconds) and are included for traceability; `n/a` means the current task did not establish a
timing.

| Module | Native timing vs darktable best | Evidence/status |
|---|---|---|
| `rawprepare` | 0.58 vs 4 | CPU/GPU bit-exact, STATUS |
| `temperature` | 0.34 vs 3 | CPU/GPU bit-exact, STATUS |
| `colorin` | 11.3 vs 18; ICC LUT 150 vs 220 | CPU exact; GPU matrix path, STATUS |
| `colorout` | ICC LUT 149 vs 167 | CPU exact; GPU display encode, STATUS |
| `exposure` | 0.8 vs 16 | CPU/GPU bit-exact, STATUS |
| `sigmoid` | 0.8 vs 16 | CPU/GPU bit-exact, STATUS |
| `channelmixerrgb` | 18.2 vs 35 | CPU/GPU bit-exact, STATUS |
| `highlights` | 0.36–687 vs 3–1,085 by mode | CPU/GPU status as described in STATUS |
| `flip` | 0.9 vs 17 | CPU/GPU bit-exact, STATUS |
| `rotatepixels` | n/a | No native port |
| `toneequal` | GPU 5.3; CPU 66 vs 78 | CPU/GPU bit-exact, STATUS |
| `colorbalancergb` | 0.8 vs 18 | CPU/GPU bit-exact, STATUS |
| `colorequal` | 87.6 vs 297 | CPU/GPU bit-exact, STATUS |
| `shadhi` | GPU 49 vs 73 (Gaussian); bilateral 21 vs 56 | CPU/GPU bit-exact, STATUS |
| `denoiseprofile` | See P4-94; no single speed claim copied here | RAW-backed precision remains open |
| `lens` | CPU 247 vs 255 (Nikon); 406 vs 563 (X-T5); 755 vs 881 (61 MP Sony) | GPU lensfun within 1e-5, STATUS |
| `sharpen` | See P4-95 | Exact USM base plus capture-driven detail stage |
| `defringe` | n/a | No native port |
| masks/blending | 0.167 vs 0.062 ms (OpenCL) | CPU speed acceptance remains open, STATUS |

## Remaining items

- **P7-01 defaults/legacy crosswalk:** no matching P7-01 history-model result exists here. The only visible
  `docs/tasks/P7-01-wgpu30-result.md` covers wgpu 30. A module-by-module default-parameter, legacy-migration and
  auto-preset matrix still needs that work package’s result; individual port dossiers alone do not prove app-level
  history-model coverage.
- **P7-03 camera data:** no P7-03 result file exists here. Resolve corpus camera matrices, WB preset matches, noise
  profiles, lens metadata and profile choices against the reference and replace the provisional dependency notes.
- **`rotatepixels`:** 2 corpus files require it. Port `src/iop/rotatepixels.c` plus required geometry/image helpers,
  write a dossier and compare params, ROI and pixel permutations to the shipped 5.6.2 object at 1 and 8 workers.
- **Rasters:** the requested set includes one synthetic JPEG, PNG and TIFF. Broaden to multiple encoded modes,
  metadata/profile variants and bit depths when the P7-02 decoder matrix is available.
- **Lens setup:** the staged runtime does not find a Lensfun database at its configured shared-runtime search path.
  History is complete, but default-history evidence cannot establish active lens corrections until the database path
  is repaired or the runtime with data is used.
- **Owner-approved follow-on ports:** defringe remains unported; masks/blending remain partial. Denoise, lens and
  sharpening have the residuals listed in the module inventory/STATUS and are not default-history hits in this run.

## Proposed STATUS row

| Module inventory (P7-04) | Default histories captured for 109/109 files (1,175 enabled items; 12 ops, 4 stacks). Only unported default-history op: `rotatepixels` (2 files). P7-01 defaults/legacy and P7-03 camera-data joins remain open. | n/a | [P7-04 inventory](ports/module-inventory.md) |

## Proposed README text

The darktable 5.6.2 default module inventory now covers 109 RAW and raster inputs. Native ports cover every observed default-history operation except `rotatepixels`, which is required by two files; module defaults, legacy history compatibility and camera-data resolution remain tracked separately.
