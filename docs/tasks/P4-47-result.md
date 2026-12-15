# P4-47 result

This review uses the local s4 darktable 5.6.2 source, generated introspection and build metadata. The fixture JSON files are capture plans for the next porting gate. Estimates below are engineering days for faithful CPU implementation and shipped-oracle parity, including capture work. OpenCL work is additional. The two estimates that use the bilateral grid assume it is implemented once under bilat.

## bilat

- **Changed.** Traced effective sigmas, round/ceil grid sizing, thread-slice merging, X/Y smoothing and the Z derivative, and eight-corner reconstruction without weight division. Traced the local-Laplacian pyramid, six remaps, parity-dependent expansion, band selection, crop and tiling gate. Corrected the lane 3 contract and documented how the shared preview-boundary branches relate to bilat. Expanded v1/v2/v3 history, preset, grid, pyramid, backend and boundary cases. [Dossier](../ports/bilat.md) · [Fixture plan](../ports/bilat-fixtures.json)
- **Open.** Pin the shipped CPU reduction and exceptional conversions with stage captures. Zero bilateral range sigma and the CPU one-level pyramid perform operations with undefined C behavior, so isolate those probes. Capture output prefill/lane 3 through the pipe, device atomic ordering and measured tile seams. Local-Laplacian mode disables standard module tiling.
- **Difficulty.** 8–12 days, roughly 3–4 for the shared grid and 5–8 for the local-Laplacian route. OpenCL adds an estimated 3–5 days.

## atrous

- **Changed.** Traced both-coordinate mix, Catmull–Rom setup and evaluation, ROI limits independent of history octaves, every scale-control power and weight exponential, the CPU stencil and packed threshold path, and the actual s4 OpenCL branch. Identified the CPU/CL lane 3 difference. Added v1/v2, defaults, presets, mixed-knot, scale, threshold, tile and backend cases. [Dossier](../ports/atrous.md) · [Fixture plan](../ports/atrous-fixtures.json)
- **Open.** Verify the installed CPU's exact arithmetic lowering against anchor, LUT-free curve and wavelet taps. The EAW worker object confirms packed conversion, division, min/max and streaming stores. Observe s4 behavior for the undefined nonpositive-scale shifts and out-of-range exponential casts in isolation. Record device exp lowering and seam behavior when tile dimensions change scale count.
- **Difficulty.** 6–9 days for CPU, plus an estimated 2–4 for OpenCL.

## shadhi

- **Changed.** Specified all history layouts, recursive Gaussian orders and seeds, bilateral base reuse, and the full Lab overlay including the CPU shadow-input highlight flag, reciprocal floor and lane 3 behavior. Added v1–v5, algorithm/order, flag, overlay-boundary, ROI and device cases. [Dossier](../ports/shadhi.md) · [Fixture plan](../ports/shadhi-fixtures.json)
- **Open.** Capture shipped coefficients, each recursion pass and overlay chunks at the floor, compression and strength boundaries. Pin libm/compiler behavior for tiny-sigma order 2 and zero low approximation. Measure real halos and CPU/device residuals where sign, clamp bits and lane 3 differ.
- **Difficulty.** 4–6 days for CPU with the shared grid available, plus an estimated 2–3 for OpenCL.

All three fixture plans parse as JSON. Pixel fixtures and parity runs are pending. No tolerances were changed.
