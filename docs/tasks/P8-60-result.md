# P8-60 — Less graphics memory for Fit

Fit held two full-sensor buffers side by side: the highlights scratch (18.7 bytes a pixel, idle once the highlights are recovered) and the RGB of
the demosaic (16 bytes a pixel). The demosaic now writes into the idle scratch whenever its result is resized right after, which is every
view smaller than the sensor. A demosaic result that leaves the graph at full size keeps a buffer of its exact size.

RTX 4090, seven runs, darktable 5.6.2 (OpenCL) → LUMINEXIS before → now. Memory is the sampled dedicated peak (median, 50 ms sampling).

| First Fit | darktable | Before | Now | darktable memory | Before | Now |
|---|---:|---:|---:|---:|---:|---:|
| D750, 1080p | 104 ms | 57 ms | 49 ms | 1.2 to 1.5 GB | 1.8 GB | 1.0 GB |
| D850, 1080p | 169 ms | 112 ms | 97 ms | 2.1 to 2.6 GB | 2.9 GB | 2.2 GB |
| X-T5, 1080p | 249 ms | 151 ms | 139 ms | 5.0 GB | 2.8 GB | 2.2 GB |
| D850, 4K | 208 ms | 142 ms | 130 ms | 2.4 GB | 2.9 GB | 3.1 GB |

The pictures keep the same agreement with darktable, and renders into used scratch are bit-identical (`a_fit_view_shares_its_full_sensor_scratch`).
`LX_PIPE_MEMORY=1` now names every pool allocation.

**Open:** 4K windows, where the D750 also needs more (2.5 against 1.2 GB, P8-61). On the 45 MP file: About 1.2 GB there are the stage pictures of 83 MB each that make edits fast, and 0.9 GB is scratch kept for the
next highlights or white balance edit. The planes of unused stages (Base Curve) could be left out.
