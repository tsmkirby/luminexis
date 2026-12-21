# P5-28 result: darktable vs GreyCard overlap reports

## Done

- Kept the five source-based feature reports and the owner summary, then added render evidence to dehaze and defringe plus concrete headless-render status for CA, geometry, and heal/clone.
- Produced paired darktable/GreyCard full-frame and native-resolution center-crop images for dehaze and defringe under ignored `bench/work/overlap/`.
- Wrote every generated XMP into `bench/work/overlap/xmp/`. The stock TIFF's embedded XMP contained camera metadata only, not a darktable history. The final module XMPs use the history schema from an existing darktable sidecar fixture and the correct operation IDs (`hazeremoval`, `defringe`); they do not derive a darktable history stack from the stock TIFF. An initial `dehaze` operation ID was rejected by darktable's log; it was corrected before the evidence renders. The final module renders have decoded pixel hashes different from the stock TIFF.
- Used the existing GreyCard headless `develop` CLI. It directly accepts dehaze and defringe settings and writes sRGB preview PNGs; direct `develop` does not expose crop/perspective or repair strokes.
- Left confidence unchanged: the available D750 corpus fixture depicts small metallic components, not a haze landscape, strong fringe, CA corner edge, architecture, or blemish/dust case. The dehaze and defringe comparisons confirm functioning headless paths but do not validate quality superiority.
- No application code or shared crates were changed. No GUI was opened. No git commands were run.

## Verification evidence

Source photo: `bench/work/corpus/d750.nef`. SHA-256 before and after all source-reading/render commands: `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665` (unchanged).

The named executables were present in the sibling source checkout at `C:\Dev\LUMINEXIS\spikes\s4_dt_build\install\bin\darktable-cli.exe` and `C:\Dev\LUMINEXIS\spikes\s5_greycard\target\release\greycard.exe`; the corresponding paths under this worktree did not exist. Those exact executables were run, and every `--configdir` and generated output remained under this worktree's ignored `bench/work/`.

Commands and evidence:

1. `darktable-cli.exe <photo> <stock-d750.tif> --core --configdir <bench/work/target/dt-stock-config2> --disable-opencl` — exit 0; exported the stock TIFF. Its embedded TIFF tag 700 was read and written to `bench/work/overlap/xmp/stock-d750.xmp`.
2. `darktable-cli.exe <photo> <xmp/d750-dehaze.xmp> <dt-dehaze-valid_01.tif> --core --configdir <bench/work/target/dt-dehaze-measured> --disable-opencl` — exit 0; accepted the enabled `hazeremoval` record. Decoded TIFF pixel SHA-256 differs from the stock TIFF.
3. `darktable-cli.exe <photo> <xmp/d750-defringe.xmp> <dt-defringe-valid.tif> --core --configdir <bench/work/target/dt-defringe-valid> --disable-opencl` — exit 0; accepted the enabled `defringe` record. Decoded TIFF pixel SHA-256 differs from the stock TIFF.
4. `greycard.exe develop <photo> --preview <gc-dehaze.png> --dehaze 50 --on-exists overwrite` — exit 0.
5. `greycard.exe develop <photo> --preview <gc-defringe.png> --defringe --defringe-radius 2 --defringe-threshold 13 --on-exists overwrite` — exit 0.
6. `C:/msys64/ucrt64/bin/python.exe` checked XMP XML well-formedness and decoded TIFF strips to confirm darktable module renders differ from stock. `System.Drawing` generated two full-frame side-by-sides and two 100% center-crop comparisons.

| Feature | darktable time | GreyCard time | darktable output | GreyCard output |
|---|---:|---:|---:|---:|
| Dehaze | 4.092 s | 2.944 s | 6032×4032 TIFF | 6016×4016 sRGB PNG |
| Defringe | 3.905 s | 3.194 s | 6032×4032 TIFF | 6016×4016 sRGB PNG |

These are single wall-time samples for whole headless commands, with darktable OpenCL disabled and GreyCard's normal CLI preview path. They are not module-only timings or speed-gate measurements. The controls differ: darktable dehaze strength/distance 0.5/0.2 versus GreyCard amount 50; darktable defringe radius/threshold 4/20 versus GreyCard 2/13.

Artifacts (ignored):

- [Dehaze full-frame side-by-side](../../bench/work/overlap/dehaze-side-by-side.jpg), [100% center crops](../../bench/work/overlap/dehaze-100pct-crops.jpg)
- [Defringe full-frame side-by-side](../../bench/work/overlap/defringe-side-by-side.jpg), [100% center crops](../../bench/work/overlap/defringe-100pct-crops.jpg)
- Final XMP inputs: `bench/work/overlap/xmp/d750-dehaze.xmp`, `bench/work/overlap/xmp/d750-defringe.xmp`

## Speed table

| Feature | darktable 5.6.2 CPU | GreyCard CLI | Evidence limit |
|---|---:|---:|---|
| Dehaze | 4.092 s | 2.944 s | One whole-command wall-time sample per engine; different controls and outputs |
| Defringe | 3.905 s | 3.194 s | One whole-command wall-time sample per engine; different controls and outputs |
| Chromatic aberration | Not measured | Not measured | No representative corner-edge input or matched raw/RGB-stage settings |
| Crop/perspective | Not measured | Not measured | No matched guide/crop edit states; GreyCard direct `develop` has no geometry controls |
| Heal/clone | Not measured | Not measured | No paired brush/source strokes; GreyCard direct `develop` has no repair controls |

## Remaining items and blockers

- **Dehaze quality and speed gate:** rerun on a representative hazy landscape with matched output color management and calibrated control mapping. The current CC0 D750 fixture is not hazy, so no visual winner or module speed ranking follows from these timings.
- **Defringe quality:** rerun on a documented purple/green fringe or backlit high-contrast edge. Current fixture lacks the target artifact; controls are not equivalent.
- **Chromatic aberration:** source a corner-edge RAW and compare darktable raw `cacorrect` separately from post-demosaic `cacorrectrgb`; GreyCard's manual radial lens CA does not match both stages.
- **Crop/perspective:** construct and preserve equivalent crop plus guide-line state in both edit stacks on an architectural façade. GreyCard's direct `develop` CLI exposes no geometry arguments.
- **Heal/clone:** construct equivalent darktable source/target strokes and GreyCard patch state on a documented dust/blemish image. GreyCard's direct `develop` CLI exposes no repair strokes.
- No exact-port, thread-invariance, GPU-twin, or best-darktable-speed gate was run; this task pass produced comparative workflow evidence, not a port or parity claim.

## Proposed STATUS row

| Darktable/GreyCard overlap review | Five decision-preparation reports complete; dehaze and defringe headless renders/timings recorded with corpus and control limitations; three feature comparisons remain | See [P5-28](tasks/P5-28-result.md) |

## Proposed README text

LUMINEXIS evaluates overlapping photo-editing tools against darktable and GreyCard source implementations before selecting its native controls and rendering behavior. The overlap reports document algorithms, interaction models, headless render comparisons, known failure cases and parity considerations; product choices remain owner decisions.
