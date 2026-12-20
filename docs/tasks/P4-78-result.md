# P4-78 bilateral grid

## Oracle and measurement setup

Darktable partitions image rows into ceil(height / logical slices) rows per
slice. Each slice accumulates in raster order into private grid rows. After
splat, it adds complete slice rows into the final grid in ascending slice
order and clears consumed rows in the final grid region. This changes the
floating-point rounding at slice boundaries. Local contrast pins six logical
slices to match its shipped gate. Shadows and highlights pins one logical slice
and runs the shipped-object gate with x86 FTZ/DAZ enabled.

Both timing examples will use the same 5976 × 3984 Leica M10 Lab capture from
P4-77, with one warmup and the median of five release calls at each worker count.

## Accumulation order and implementation

Work is partitioned by destination Y rows within the original logical slices.
An input at base grid row y can write only grid rows y and y+1. Each band
selects the source rows that can touch it, scans them in the original image
row/column order, and writes only the corners that it owns. If an input row
touches two bands, both read it and each writes its own corners. The eight
corners of an input pixel address distinct cells. For any one cell, this is
therefore exactly the same ordered subsequence of contributions starting
from +0 as in the old logical slice. There is no added reduction and no
reassociation. The local contrast path applies the old ordered merge and
clear sequence to those partial rows. Shadows and highlights uses the grid
directly because its oracle has only one logical slice.

The shared crate precomputes spatial coordinates, retains the shipped order
of the weight multiplies, and maintains the caller's denormal mode for local
contrast and FTZ/DAZ for shadows and highlights on x86. The X, Y and Z passes
each parallelize independent lines in place. X and Z work on disjoint grid
rows; Y works on disjoint contiguous column strips. The passes still complete
in X/Y/Z order and retain the endpoint-specific addition trees. Slicing uses
independent image row bands. x86-64 SSE2 interpolates the two neighboring
range values in separate lanes before the final scalar sum. The splat updates
adjacent range cells with separate multiply and add operations that LLVM also
packs on x86-64. The shadows and highlights slice feeds the mixer directly,
avoiding a write and reread of the intermediate Lab buffer. The existing
Gaussian path uses the same pixel mixer after its filter.

## Done

- Replaced both copies with `ports/lx-bilateral-grid`. The module entry points
  preserve the six-slice and single-slice oracles, respectively.
- The unchanged suites passed with `LX_THREADS=1,6,16,32`, including all
  34 local contrast and 612 shadows and highlights oracle cases, the history
  tests and both existing thread-invariance tests.
- An independent differential harness compared every lane against the
  original serial Rust implementation at all four worker counts. Both modes
  matched on the full 5976 x 3984 Leica Lab capture, and on synthetic cases
  covering narrow and skewed dimensions, spatial and range settings, signed
  zeros and subnormals. The existing oracle data was reused.

## Measured

All values are milliseconds. Build mode was release, with one warmup followed
by five timed calls per mode. These are medians from each port's `examples/bench`,
using the same P4-77 Leica Lab frame for both. Local contrast used spatial
sigma 50, range sigma 20 and detail 0.25. Shadows and highlights used
radius 100 and the other default controls. Buffer allocation in the examples
and file I/O are outside the timers, while each module's internal allocation
is included. The before build uses copies of the original kernels with the
same benchmark drivers.

| Workers | Local contrast bilateral before | After | Shadows/highlights bilateral before | After | Shadows/highlights Gaussian before | After |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | 449.80 | 152.65 | 1060.22 | 626.70 | 2842.53 | 1975.23 |
| 6 | 239.15 | 44.11 | 426.64 | 166.64 | 558.82 | 554.68 |
| 16 | 241.96 | 34.01 | 361.53 | 81.12 | 278.79 | 280.41 |
| 32 | 237.51 | **30.38** | 335.00 | **52.21** | 185.09 | 178.06 |
| Darktable CPU, all workers (task reference) | 65 | | 136 | | 212 | |

The 32-worker bilateral medians are 2.14x and 2.60x faster than the supplied
darktable CPU times and 7.82x and 6.42x faster than the paired Rust baselines.
The task's prior Rust measurements were 210 ms, 317 ms and 181 ms at 32
workers. The table uses fresh paired runs. The original timings varied
between runs, especially with one worker.

Separate instrumented runs at 32 workers give the following per-phase
medians of five. Blur remains below 1 ms in both modes. The larger grids
can exploit its line-level parallelism.

| Phase | Local contrast before | After | Shadows/highlights before | After |
|---|---:|---:|---:|---:|
| Splat including merge | 47.292 | 12.525 | 293.846 | 12.933 |
| X blur | 0.102 | 0.203 | 0.015 | 0.179 |
| Y blur | 0.102 | 0.102 | 0.013 | 0.044 |
| Z blur | 0.087 | 0.053 | 0.004 | 0.037 |
| Slice | 204.647 | 17.010 | 21.068 | Fused below |
| Apply | Included in slice | Included in slice | About 33.6 including setup | 40.108 including slice |

The old shadows and highlights apply time is the remainder after the separately
timed grid stages. Per-phase medians can differ from end-to-end medians.

From the worktree root, the benchmark commands are:

```powershell
$env:CARGO_BUILD_JOBS = '8'
foreach ($n in 1,6,16,32) {
    $env:LX_THREADS = "$n"
    cargo run --offline --release --manifest-path ports/lx-op-bilat/Cargo.toml --example bench -- ports/lx-op-shadhi/target/cref/full/leica.lab.f32 --bilateral-only
    cargo run --offline --release --manifest-path ports/lx-op-shadhi/Cargo.toml --example bench
}
```

## Open

No open P4-78 acceptance items. The darktable CPU figures came from the
task and were not rerun. Non-x86 execution was not measured on this host.
