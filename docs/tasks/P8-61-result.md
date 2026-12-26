# P8-61 — A verdict for the 22 GPU rows without one

P8-59 gave no verdict where darktable's OpenCL picture and ours differed by a colour difference of 0.5 or more in any pixel. `run.py whole
--cpu-reference` renders the same steps with darktable on the CPU and judges both GPU pictures against that:

- LUMINEXIS must pass the unchanged limit in every step of every run. It did: the largest colour difference is 0.0055, no pixel reaches 0.5.
- darktable's OpenCL may depart in fewer than 1 of 10,000 pixels; above that the row stays without a verdict. Every row passed. The X-T5
  export came closest (0.89 of 10,000 pixels, largest difference 9.1). The limit was set before the exports were measured.

Same settings, stages, regions and RTX 4090 as P8-59; seven pairs in turn, run outside a sandbox. min/median/max in milliseconds.

| Camera | Window | Case | darktable OpenCL | LUMINEXIS Vulkan | Ratio |
|---|---|---|---:|---:|---:|
| xt5 | 1080p | zoom | 58.9/59.4/61.1 | 19.0/19.7/21.1 | 0.33 |
| xt5 | sensor | export-render | 570.2/571.6/576.8 | 363.8/366.2/370.6 | 0.64 |
| xt5 | 1080p | pan | 57.3/59.1/62.0 | 17.0/17.6/18.8 | 0.30 |
| xt5 | 1080p | loupe | 46.9/49.0/52.7 | 13.1/13.9/14.9 | 0.28 |
| d750 | sensor | export-render | 294.0/298.7/305.1 | 195.6/200.6/205.9 | 0.67 |
| d850 | sensor | export-render | 530.5/541.1/557.8 | 372.2/377.4/381.5 | 0.70 |
| d750 | 4k | fit | 138.5/142.7/146.9 | 83.0/84.9/86.3 | 0.59 |
| d750 | 4k | exposure | 80.9/82.8/83.8 | 24.0/24.5/25.3 | 0.30 |
| d750 | 4k | contrast | 63.8/65.0/65.6 | 23.1/23.7/26.9 | 0.36 |
| d750 | 4k | saturation | 63.1/64.1/67.5 | 22.7/23.7/25.5 | 0.37 |
| d750 | 4k | highlights | 148.7/150.7/153.9 | 27.8/28.5/29.5 | 0.19 |
| d750 | 4k | zoom | 74.0/75.5/77.8 | 35.6/37.2/38.8 | 0.49 |
| d750 | 4k | pan | 71.8/73.4/75.9 | 27.4/28.0/29.3 | 0.38 |
| d750 | 4k | loupe | 33.6/34.4/36.6 | 10.6/11.3/11.8 | 0.33 |
| xt5 | 4k | zoom | 94.7/98.1/99.8 | 66.2/66.9/68.7 | 0.68 |
| xt5 | 4k | pan | 95.5/97.2/100.0 | 40.3/41.2/43.0 | 0.42 |
| xt5 | 4k | loupe | 47.5/48.4/49.4 | 17.9/18.9/19.5 | 0.39 |
| xt5 | 4k | fit | 281.0/286.9/293.9 | 166.4/167.4/168.9 | 0.58 |
| xt5 | 4k | exposure | 80.1/80.8/83.3 | 22.4/23.4/25.4 | 0.29 |
| xt5 | 4k | contrast | 63.0/64.1/64.8 | 22.6/23.2/24.0 | 0.36 |
| xt5 | 4k | saturation | 62.9/63.1/64.3 | 21.8/23.5/24.6 | 0.37 |
| xt5 | 4k | highlights | 292.1/296.2/297.2 | 27.2/27.5/28.2 | 0.09 |

## Graphics memory

A Fit kept up to 0.9 GB (D750) of idle raw-stage scratch while it created the planes of the later stages. The pool now drops idle buffers
whenever those planes are created; before, only when the picture changed size. Median peak of seven runs, GB (1000 MiB):

| | darktable | Before | Now | Time before | Time now |
|---|---:|---:|---:|---:|---:|
| First Fit 1080p, D750 | 1.2 | 1.0 | 1.0 | 49 ms | 46 ms |
| First Fit 1080p, D850 | 2.6 | 2.2 | 2.2 | 96 ms | 100 ms |
| First Fit 1080p, X-T5 | 5.1 | 2.4 | 2.4 | 138 ms | 136 ms |
| First Fit 4K, D750 | 1.2 | 2.5 | 1.8 | 85 ms | 89 ms |
| First Fit 4K, D850 | 2.6 | 3.3 | 2.2 | 128 ms | 142 ms |
| First Fit 4K, X-T5 | 5.1 | 3.5 | 2.2 | 168 ms | 171 ms |
| Full-size export, D750 | 1.2 | 1.5 | 1.3 | 201 ms | 197 ms |
| Full-size export, D850 | 2.5 | 2.3 | 2.3 | 377 ms | 379 ms |
| Full-size export, X-T5 | 5.1 | 3.1 | 2.8 | 366 ms | 381 ms |

The Fit times are nine runs in turn of both builds under one file name. Later edits take the same time, except that the first white balance
step creates the scratch again: 47 → 71 ms once, D850 at 4K. While white balance is dragged the peak returns to the old level (2.6 GB in the
pool there). **Open:** the D750 at 4K and in the export.

**Benchmark builds must share one file name.** NVIDIA's driver caches compiled shaders per program name. The same file under a new name took
130 to 270 ms instead of 85 for the first Fit, over many runs. This probably also explains the slow GPU rows of the sandboxed P8-59 run.
