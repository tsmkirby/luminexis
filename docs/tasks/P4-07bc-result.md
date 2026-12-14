# P4-07b/c Luna result

Completed the three read-only-source dossiers and fixture plans:

- `docs/ports/rawprepare.md` and `rawprepare-fixtures.json`
- `docs/ports/temperature.md` and `temperature-fixtures.json`
- `docs/ports/colorin.md` and `colorin-fixtures.json`

Verified source-map scan items against the three C modules, including rawprepare crop/CFA phase, temperature coefficient fallback and colorin dispatch. Plans include corpus coverage where decode is available, both pre:colorin camera-RGB and post:colorin working-RGB taps where applicable, synthetic phase/branch probes, and legacy versions.

## Open questions for Sol

- Please append the planned 07d review of these dossiers; in particular check CFA crop scaling/metadata and gainmap interpolation, WB fallback arithmetic, and colorin matrix/GPU branch coverage.
- Confirm exact s4 CPU and OpenCL kernel selection/lowering from the DLL/runtime captures, especially colorin proper versus blue mapping and rawprepare gainmap paths.
- The Leica corpus file's CFA and embedded gainmap availability should be read from its actual decode metadata; fixtures request recording that rather than assuming a camera-specific CFA.
- Resolve whether the fixture harness can deliberately force the colorin nonlinear “proper” matrix branch and matrixless lcms2 fallback with stable profile assets.

No git commands or tests were run. Only the six requested port files and this result file were written.
