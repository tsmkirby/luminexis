# Darktable 5.6.2 haze removal source dossier

Paths are relative to the darktable source checkout in `spikes/s4_dt_build/src`. The sibling main workspace contains the source, build objects and installed plugin.

## Parameters and pipe

`src/iop/hazeremoval.c:60–199` declares v3, a 16-byte little-endian struct containing strength f32 in [-1, 1] (default .2), distance f32 in [0, 1] (default .2), a 32-bit compatibility boolean (default false), and a 32-bit adaptive boolean (default true). v1 is the 8-byte strength/distance prefix and migrates to compatibility on, adaptive off. v2 adds the compatibility field and migrates with adaptive off. Other legacy versions fail. The pipe data is the same struct, and the implicit commit copies parameters. The module requests four-lane linear RGB and supports blending. No profile or TRC conversion happens inside the operator.

`process` (145 lines at 559–703) determines radii from clamp(ROI scale / pipe iscale, 0, 1) in adaptive mode and unity otherwise. The dark-channel radius is 2 + ceil(4 * scale) and the guided radius is 3 + ceil(6 * scale). Full-pipe GUI runs can take ambient light and maximum depth from a synchronized preview cache. GUI preview and high-quality full runs can publish the estimate. Headless execution computes it from the current input. Tiling advertises factors 2.5 CPU and 5 OpenCL, zero overlap and unit alignment (823–836).

## Model and CPU apply

- `_dark_channel` (18 lines at 315–332) computes nested RGB minima and then a separable clipped-window box minimum. `_ambient_light` (109 lines at 449–557) quick-selects index trunc(f32(count) * .95), collects RGB sums from qualifying pixels and selects the same percentile again. Its two sections reverse the first half of the candidate set; compatibility reverses it back. The old partition algorithm wrongly assumes the median-of-three pivot ends up at the middle candidate. Preserve this behavior (361–443). The modern partition uses strict scan comparisons and selects the true pivot location.
- Average RGB of pixels meeting both thresholds with a float reduction and integer count. OpenMP reduction order may vary, so test against the shipped single-worker result and compare the port at both worker counts. Maximum depth is -1.125f * logf(haze threshold) for a positive threshold and logf(FLT_MAX) / 2 otherwise.
- `_transition_map` (22 lines at 334–355) uses precomputed reciprocal RGB airlight, then 1 - minimum(normalized RGB) * strength. Apply box max then box min of the dark-channel radius. `src/common/box_filters.cc:388–600` implements strict C comparison in horizontal extrema and fminf/fmaxf in vertical extrema, with clipped windows and rescans when a cached extreme leaves. Signed zero, nonfinite data and zero airlight are edge cases for oracle captures.
- `guided_filter` (32 lines at `src/common/guided_filter.c:242–273`) squares the passed sqrtf(.025), then applies `_guided_filter_tiling` (155 lines at 86–240) on 512-pixel tiles expanded by round_up(3 * radius, 16). The guide and transmission means (4 channels) and covariance/variance products (9 channels) get separable Kahan sliding box averages. Each step removes the old sample before adding the new sample, then divides by the hit count (`box_filters.cc:48–119,185–305`). Form centered covariances and solve Cramer's rule in f32, with constant-only coefficients if abs(det) <= 4 * FLT_EPSILON. Box-average the four coefficients again and evaluate the RGB dot product plus intercept, clamped to ±FLT_MAX.
- Set the transmission floor to clamp(expf(-distance * maximum depth), 1/1024, 1). Output (in - airlight) / max(filtered transmission, floor) + airlight in all four lanes, with zero airlight in lane 3 (`hazeremoval.c:671–699`). The shipped compiler's fast-math lowering needs a differential check, especially for divisions, sum grouping and box-filter compensation.

## OpenCL and gates

`process_cl` (130 lines at 838–967) reads RGB back for the same ambient-light estimator (706–728). The transition, separable extrema and apply use `data/kernels/hazeremoval.cl`, and the guided filter uses `data/kernels/guided_filter.cl` with host setup and fallback in `guided_filter.c:308–725`. OpenCL copies a different fourth-lane value in its final apply. Compare its RGB and fourth lane independently against the matching backend. Reducing the input before the ambient estimate can change thresholds and samples, so a reduced estimate needs equivalence evidence before use.

Capture shipped CPU and OpenCL on deterministic gradients, edges and noise; test v1/v2 migrations, both compatibility values, adaptive radii above and below window-size boundaries, tiny extents, zero airlight, negative strength, and a frame larger than 512 on each axis. Report finite bit comparisons for CPU and max absolute error for OpenCL twins. Record launch and processing timings separately.

## Windows compiler lowering

The s4 optimized `introspection_hazeremoval.c` uses reciprocal multiply for
the ambient average and final four-lane recovery.
`guided_filter.c` adds epsilon before subtracting squared means, partially
reassociates the determinants and intercept, and shares a reciprocal across
the solve. `box_filters.cc` uses reciprocal multiply for the box means.
The optimized box loops eliminate compensation. The four-channel horizontal
loop adds initial samples in pairs and groups the interior entering-minus-leaving
delta. The nine-channel horizontal loop and packed vertical loops update the
sum in two separate operations. The last scalar vertical columns use the
grouped delta in the interior and direct division where the count changes.
Standalone shipped-helper probes confirmed these recurrence choices. The
optimized guided-filter output combines green and blue first in the four- and
two-lane packed loops. The scalar last column on odd-width tiles combines red
and green first. A diagnostic that used the shipped box helpers and reproduced
these sums matched intermediate transmission bit for bit on the 67 × 53
adaptive and 529 × 41 tiled fixtures.
