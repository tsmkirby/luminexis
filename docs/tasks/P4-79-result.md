# P4-79 Local Laplacian CPU

The baseline is the original Rust kernel on the full 5984 × 3992 Leica M10
frame from `ports/lx-op-bilat/target/oracle/leica.ppm`. Use release builds,
one warmup, and five measured calls at each worker count. The task supplied
309 ms for darktable CPU on the i9-13900K.

The original operates on 8032 × 6040 padded pixels at level zero. It remaps
one gamma at a time, materializes seven full Gaussian pyramids, and
reconstructs the entire padded image in two passes before copying out the
crop. Padding and the final Labx output pass run serially. The baseline
profile times padding, input Gaussian reduction, six remaps, six gamma
Gaussian reductions, output Gaussian expansion, gamma Laplacian evaluation
and interpolation, and final Labx output separately.

The first rewrite measured 181 ms at 32 workers. It made the finest halo
implicit, cached the reduction's vertical stencil, and fused reconstruction
over the output crop. Fusing each gamma's remap into the first Gaussian
reduction cut that to 129 ms. Gamma runs in the output row let the same
AVX2 curve kernel regenerate the two selected finest remaps. Scheduling the
six pyramids together, followed by storing replicated Gaussian rows once,
brought the next 32-worker measurement to 90 ms. An experiment with separate
horizontal halo pair loops was reverted after a slower 32-worker trial.

### Arithmetic and dependency proof

- The finest logical plane still has the original padded dimensions.
  A padded coordinate retrieves the same normalized input sample by
  saturation. A gamma remap of that sample still uses the source column's
  original four-lane versus scalar-tail classification. Remapping an edge
  once then reusing it is equivalent to copying that remapped edge.
- Reduction still samples the same five rows and columns. Its shared vertical
  result uses the original tree for each column and the odd-width last
  interior column still recomputes its far-right vertical value with the
  special tail tree. The paired loop preserves both horizontal trees. Row
  compression only merges rows whose five taps all map to the same
  replicated row, plus the original outer boundary copies. In particular,
  output row $j$ samples source rows $2(j-1)$ through $2(j-1)+4$, which
  determines where the repeated output rows end.
- The six gamma pyramids are independent. The finest reduction remaps up
  to five source rows into band-local scratch, indexed by source row modulo
  five. No two distinct rows in one window can collide. A band can compute
  an overlap row independently. AVX2 applies the same separate adds,
  subtracts, and multiplies to each lane without FMA. It leaves the original
  scalar-tail columns to the old tree. The fast-exp conversion is truncated,
  then clamped to zero. The product of the two signed differences is
  nonpositive, so the SIMD conversion's out-of-range negative sentinel
  and scalar saturation both clamp to zero. NaN also converts to zero in
  this term.
- Reconstruction follows the dependency footprint back from the output
  crop. Each fine coordinate is clamped exactly as before, then accesses
  parent coordinates at most one sample either side of its halved
  coordinate. The resulting rectangles contain every dependency, including
  the expansion's boundary copies. At each needed pixel, each gamma
  Laplacian is still a fine value minus its expanded Gaussian value.
  Mixed expansion parities still use the original double-precision terms.
  The output is still `(expanded + low * (1 - weight)) + high * weight`.
  The final writer multiplies by 100, copies a and b, and preserves x.
  Workers write disjoint rows and there is no cross-worker FP reduction.

## Done

- Parallelized normalization, Gaussian reduction, gamma pyramid construction,
  reconstruction, Labx output, and gamma pyramid release using `lx-par`.
- Replaced finest remap planes with band-local rows and reconstructed only
  the crop's dependency footprint. Stored Gaussian plane samples for this
  frame occupy about 377 MiB, down from 1,727 MiB by dimensions. This count
  excludes input, output, reconstruction planes and band scratch.
- Kept the oracle and thread-invariance tests unchanged. Both crates'
  release suites passed with `LX_THREADS=1,6,16,32`. The shared
  `lx-bilateral-grid` crate currently declares zero standalone tests.
  Its bilateral dispatch is covered by the `lx-op-bilat` oracle and
  thread-invariance tests.
- Compared every output lane to the original Rust implementation at all
  four worker counts on the full Leica frame and 3,955 synthetic cases.
  Cases cover small, odd, even and skewed dimensions, parameter extremes,
  signed zero, and subnormal inputs. Forcing the scalar curve path on x86
  also matched every lane at 1 and 32 workers.

## Measured

Full Leica M10, 5984 × 3992, i9-13900K. Times in milliseconds, median of
five after one warmup. The end-to-end builds used the same uninstrumented
`examples/bench` driver and default Local Laplacian parameters.
Input decoding and caller buffer allocation are outside the timer.

| Workers | Rust before (ms) | Rust after (ms) | Speedup |
|---:|---:|---:|---:|
| 1 | 2,259.30 | 514.88 | 4.39× |
| 6 | 859.02 | 175.28 | 4.90× |
| 16 | 627.02 | 100.61 | 6.23× |
| 32 | 555.69 | **82.17** | **6.76×** |

At 32 workers the result is **3.76×** faster than the supplied 309 ms
darktable CPU reference and **5.60×** faster than the task's prior 460 ms
Rust result. The speedup column uses the fresh before runs. Those baseline
runs were slower than the prior task figures.

### Per-phase wall time

The profile uses separate builds with temporary `Instant` timing points.
Each column is the median of five after warmup. Individual medians need
not sum to the end-to-end median. The old stages exclude final buffer
release. The new stages include it as a separate row.

| Original phase (ms) | 1 | 6 | 16 | 32 |
|---|---:|---:|---:|---:|
| Input normalization and padding | 67.91 | 70.43 | 58.93 | 61.72 |
| Input Gaussian down | 86.09 | 21.75 | 12.40 | 9.98 |
| Six curves, remap allocation and padding | 708.40 | 232.70 | 174.78 | 163.52 |
| Six gamma Gaussian pyramids down | 559.07 | 131.63 | 82.05 | 61.78 |
| Output Gaussian up and boundary fill | 198.78 | 54.27 | 26.05 | 18.13 |
| Per-gamma Laplacians and collapse | 695.68 | 173.02 | 84.02 | 54.16 |
| Labx output | 42.31 | 43.05 | 46.75 | 48.15 |

| Optimized phase (ms) | 1 | 6 | 16 | 32 |
|---|---:|---:|---:|---:|
| Input normalization, implicit halo | 28.86 | 14.85 | 10.26 | 9.71 |
| Input Gaussian down | 20.39 | 7.25 | 6.03 | 5.56 |
| Six gamma remaps fused with Gaussian down | 175.88 | 52.24 | 28.28 | 24.86 |
| Coarser Gaussian up, gamma Laplacians and collapse | 61.50 | 17.81 | 10.44 | 7.69 |
| Finest Gaussian up, two selected remaps, gamma Laplacians, collapse and Labx output | 249.84 | 72.80 | 34.82 | 26.49 |
| Buffer release | 11.22 | 8.44 | 11.74 | 11.79 |

At 32 workers the original serial input and output loops alone accounted
for about 110 ms. The individual Gaussian and reconstruction phases
scaled better than remap, which allocated, wrote and padded six full-size
planes. Removing those streams saved both computation and memory traffic.
In the optimized run, normalization and buffer release benefit little
from moving from 16 to 32 workers. The fused gamma reduction and finest
collapse/output remain the two largest phases. The profile uses elapsed
time and does not include hardware memory bandwidth counters.

Run from the worktree root. The benchmark also prints the bilateral control.

```powershell
$env:CARGO_BUILD_JOBS = '8'
foreach ($n in 1,6,16,32) {
    $env:LX_THREADS = "$n"
    cargo run --offline --release --manifest-path ports/lx-op-bilat/Cargo.toml --example bench -- ports/lx-op-bilat/target/oracle/leica.ppm
    cargo test --offline --release --manifest-path ports/lx-op-bilat/Cargo.toml
    cargo test --offline --release --manifest-path ports/lx-bilateral-grid/Cargo.toml
}
```

The worktree's ignored `ports/lx-op-bilat/target` directory holds the baseline
source snapshot, instrumented benchmark binaries and individual timing logs.

## Open

No open P4-79 acceptance items. The darktable CPU timing is the task
reference. Non-x86 hardware and NaN or infinity payload behavior are
outside the measured coverage.
