# P3-07d result — GreyCard vs darktable in linear Rec.2020

## Status

The measurement did not run in this environment, so no image metrics or difference maps are claimed. The harness is at [`tools/greycard_diff/measure.py`](../../tools/greycard_diff/measure.py). The expected Python executable, `C:\Dev\ChromaScope\.venv\Scripts\python.exe`, is a Windows venv launcher whose configured base interpreter is missing (`C:\Users\tsmki\AppData\Local\Programs\Python\Python312\python.exe`); invoking it returns “No Python at …”. `py -0p` reports no installed Python runtimes. Consequently NumPy, tifffile, Pillow, and the oracle could not be run.

The GreyCard executable is present and its help was inspected. Its current `develop` command accepts neither `--cpu` nor `--no-sidecars`. The corresponding source implements `develop` directly through the CPU `develop` path and has no sidecar option in `DevelopArgs`; the harness therefore uses the actual supported CLI arguments, develops a scratch copy, and isolates `APPDATA`, `LOCALAPPDATA`, and `XDG_CONFIG_HOME`. No GreyCard or darktable render was run. No GUI, build, git command, or spike-source modification was performed.

**Unverified:** darktable's acceptance and effective application of the generated XMP history entry that disables sigmoid. The harness must be run and its darktable logs/output checked before treating its metrics as evidence.

## Metrics

`n/r` means not run. The harness compares the 0 EV darktable render and the +0.7 EV variant, aligns images using downsampled luminance correlation, calculates mean luminance and per-channel ratios, fits the mid-tone scale, and reports dE OKLab ×100 percentiles for all pixels, mid-tones, highlights, and top-5% Sobel edges. It writes the requested heatmaps and comparison crops under `docs/tasks/p307d/` when run successfully.

| Fixture | Geometry offset (dy, dx) | Mean Y ratio | Fitted scale | Channel ratios (R/G/B) | Scaled dE all (median/p95/p99/max) | Mid-tones | Highlights | Edges | +0.7 EV metrics |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| Nikon D750 | n/r | n/r | n/r | n/r | n/r | n/r | n/r | n/r | n/r |
| Nikon D850 | n/r | n/r | n/r | n/r | n/r | n/r | n/r | n/r | n/r |
| Nikon Z6 II | n/r | n/r | n/r | n/r | n/r | n/r | n/r | n/r | n/r |
| Nikon Zf | n/r | n/r | n/r | n/r | n/r | n/r | n/r | n/r | n/r |
| Leica M10 DNG | n/r | n/r | n/r | n/r | n/r | n/r | n/r | n/r | n/r |
| Canon R6 CR3 | n/r | n/r | n/r | n/r | n/r | n/r | n/r | n/r | n/r |

## Difference attribution

No large differences can be attributed without rendered images. In particular, the earlier S5 note about a Leica brightness offset compared default display renders does not establish a cause in the linear pipeline; this run provides no new evidence for or against baseline exposure, white balance, camera matrix, highlight reconstruction, or demosaic differences.

## Original fixture SHA-256

Hashes were recorded before attempting the measurement and checked again afterward; the values were identical. Originals were not written.

| Original | SHA-256 before | SHA-256 after |
|---|---|---|
| Nikon D750 | `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665` | same |
| Nikon D850 | `0C9438258DDAE5260B9F5A1AACE6658A723F1CB1ACACE3A6CB507116DC6DA4F2` | same |
| Nikon Z6 II | `1B67D15817DBD4143A1F1089E2F09E319A2A2327C124E2643284509DD7621030` | same |
| Nikon Zf | `83C82BE0BE8865D796096DFBCC8EF2ABF5AF1BD37DB44DFAD6715070B0C99D15` | same |
| Leica M10 DNG | `26BE5E06DFB53A2938DAB3CA8F06024533A9C0DD0C652938F39EB48BC325F95E` | same |
| Canon R6 CR3 | `4775DF76433B1E5844BC7A42B95D93EFC8438C0A4CD9681E120E23FE3E3007E8` | same |

## Command to run with a working Python environment

From `C:\Dev\LUMINEXIS`, after restoring the configured Python 3.12 base interpreter and installing `numpy`, `tifffile`, and `Pillow` into the ChromaScope venv:

```powershell
& 'C:\Dev\ChromaScope\.venv\Scripts\python.exe' tools\greycard_diff\measure.py
```

The script uses the existing GreyCard binary and darktable oracle and stores rendered intermediates under `spikes/s5_greycard/work/p307d/`; generated metric JSON and PNGs go under `docs/tasks/p307d/`.

## Opus run (2026-12-14)
Luna's sandbox had no Python, so Opus ran the harness after one change: GreyCard runs with darktable-matched settings
(`--demosaic rcd --no-ca --no-hot-pixels --highlights opposed`; `LX_GC_MODE=default` restores GreyCard's own defaults).
The results are in `docs/tasks/p307d/measurements.json`, and the table and reading are in `docs/SOURCING.md`. The
originals' hashes were unchanged, as checked by the harness.
