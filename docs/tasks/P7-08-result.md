# P7-08 completion audit result

## Done

- Published the [Core audit](../CORE-AUDIT.md#core) before reviewing and writing [Other completed items](../CORE-AUDIT.md#other-completed-items). Both sections give row-level parity evidence, current app wiring, explicit decisions, comparable medians where available and ranked gaps. Archived kernel measurements and current end-to-end measurements have separate boundaries.
- Reconciled the [STATUS](../STATUS.md), [MIGRATION](../MIGRATION.md), [README](../../README.md#project-status), task results, crate trees and live dispatch. The default Develop renderer is Bridge. Native Vulkan is selectable and supports eligible histories, with CPU or hybrid routes for several active edits.
- The current RawSpeed release build matched the shipped archive in **176/176 comparisons**, 88 each at one and eight workers. The 88 Rust dump hashes were invariant, and all 88 original SHA-256 values matched before and after. The speed matrix recorded 79 successful decodes and nine matching typed rejections at both measured thread counts.
- Closed the missing Develop reference. Earlier evidence had no darktable Fit or full-resolution figure at all, so the Develop rows could only be marked "reference —". Fresh D750 darktable 5.6.2 runs at NVIDIA OpenCL and CPU now bound every Develop row, including a 1169-long-edge Fit that matches the app's own 1169×782 viewport.
- Identified the measured cause of the Fit slider-drag gap as a cache key rather than a missing kernel, and separated "the GPU twin exists" from "the app dispatches it". The audit now records the three distinct gates between a ported twin and a Develop frame.
- Measurements and reports only. The shared bridge and source photos were opened read-only for verification. There are no production edits or new dependencies.

## Current verification

Commands ran from the speed-audit worktree. Cargo used the redirected D: target, `CARGO_BUILD_JOBS=4`, `CARGO_INCREMENTAL=0` and offline resolution. The final instruction specifying four build jobs took precedence over the earlier three-job bound. Timing workers followed the existing runners.

```powershell
cargo test --offline --all-targets --manifest-path ports/lx-rawspeed/Cargo.toml
cargo test --offline --all-targets --manifest-path ports/lx-libraw/Cargo.toml
cargo test --offline --all-targets --manifest-path ports/lx-jpeg/Cargo.toml
cargo build --offline --release --examples --manifest-path ports/lx-rawspeed/Cargo.toml
```

- RawSpeed **55 passed**, LibRaw **5 passed**, JPEG **17 passed**. Zero failures or ignores in those runs. The examples compiled and registered zero tests. These are local suites, separate from the shipped-archive differential.
- For the differential and speed runs, staged the existing `oracle/build-archive.ps1`, `archive_dump.cpp`, `shared_probe.h`, timing scripts and camera XML under `D:/Dev-temp/luminexis/P7-08/target/rawspeed-audit`. The builder linked the read-only archive under `C:/Dev/LUMINEXIS/spikes/s4_dt_build/build/lib/darktable/rawspeed/librawspeed.a` and used task-local GCC temporary paths. It built a separate executable.
- Re-ran the differential for all 88 corpus inputs at `LX_THREADS=OMP_NUM_THREADS=1` and `8`. `archive_dump.exe cameras.xml INPUT archive.lxrs` writes the shipped-archive dump; `compare_image.exe INPUT archive.lxrs native.lxrs` writes the Rust dump and then compares the two through the port's own `lx_rawspeed::oracle::compare`. That comparator ignores the free-text `message` of a typed error but compares every other header field and the whole pixel payload byte for byte, which is the intended rule. A plain SHA-256 of the two dumps is stricter than the gate and falsely flags the nine files where both sides reject the same input with different diagnostic wording. Reused two dump filenames, compared Rust dump SHA-256 across worker counts, and hashed every original before and after. Deleted the temporary dumps.
- The previously staged archive executable accepted the existing wall method but exited 2 on `--stages`. The local build initially reported a missing `shared_probe.h`. Staging the checked-in header and building the existing oracle resolved it. Both stage sweeps then completed.

```powershell
$audit = 'D:/Dev-temp/luminexis/P7-08'
$oracle = "$audit/target/rawspeed-audit/oracle"
$raw = 'C:/Dev/LUMINEXIS_data/corpus/rawspeed'
$native = "$audit/target/release/examples/compare_image.exe"
$py = 'C:/msys64/ucrt64/bin/python.exe'
& $py -B "$oracle/benchmark_families.py" $raw --rust $native --workers 8
& "$oracle/build-archive.ps1"
foreach ($workers in 8,16) {
    & $py -B "$oracle/benchmark_stages.py" $raw --rust $native --workers $workers --rounds 2 --iterations 3
}
```

The runners hash source files before and after use. Wall has five rotated trials per engine per family. In-memory stages use two rotated rounds of three decodes, discarding the first timing in each round. The stage summary excludes matched rejections and sums per-photo medians. The raw JSONL files are `rawspeed-wall-8.jsonl`, `rawspeed-stages-8.jsonl` and `rawspeed-stages-16.jsonl` beneath the task root. Those three files were written by PowerShell redirection and are UTF-16, so a reader must decode them as such.

Recomputed from those files: **88/88 comparisons pass at 1 worker and 88/88 at 8**, with all 88 Rust dump hashes invariant across worker counts. The speed matrix has 79 successful decodes and nine agreed rejections at both counts. **23 of the 79 files** are slower than the archive at their best measured worker count. Per family those are Canon 3/9, DNG 4/10, Fujifilm 0/8, Nikon 2/10, Olympus 1/5, Other 1/6, Panasonic 6/10, Pentax 1/7, Samsung/Phase One 3/7 and Sony 2/7. Every family aggregate is still ahead at 8 workers except Pentax at 16 (341.221 vs 339.124 ms), and Panasonic's aggregate is ahead at 8 workers despite six of its ten files being individually slower.

### Develop reference

The earlier pass had no darktable Develop reference, so its Develop rows could not be scored. `reference_matrix.py` fills that gap: five timed runs after one warm-up, eight OpenMP threads, NVIDIA OpenCL (`28/28` or `27/27` events) and CPU, on the same D750 the app bench uses.

| Shape | Size | OpenCL pipeline | CPU pipeline | OpenCL wall | CPU wall |
| --- | --- | ---: | ---: | ---: | ---: |
| Fit, `--hq false` | 1600×1069 | 204 ms | 704 ms | 2494 ms | 2787 ms |
| Fit, `--hq false` | 1169×781 | 199 ms | 757 ms | 2470 ms | 2728 ms |
| Full, `--hq true` | 6032×4032 | 290 ms | 812 ms | 7256 ms | 7399 ms |

An earlier sweep of the same configurations, minutes apart, gave 106/123/303 ms OpenCL and 234/264/749 ms CPU. The audit reports the range across both sweeps because the CPU figures moved by up to 3× under shared machine load; the OpenCL figures moved far less. Darktable's pipeline clock covers module execution only, while the app figures cover input through software paint, so the two are not interchangeable and the Develop rows stay gaps until a matched input-to-visible darktable endpoint exists.

Commands:

```powershell
cd D:/Dev-temp/luminexis/P7-08/target/bench-audit
$py = 'C:/msys64/ucrt64/bin/python.exe'
& $py -B reference_matrix.py          # writes D:/Dev-temp/luminexis/P7-08/darktable-develop-reference.jsonl
& $py -B oracle/parity_diff.py        # from target/rawspeed-audit; writes rawspeed-parity.jsonl
```

### Offscreen Windows application

`cargo build --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-app` finished in 6m 24s. It reported the existing unused `rcpss_pos` warning in Filmic. Ran the following built-in entry points serially using private scratch, eight pipeline workers and the D750 from `bench/work/corpus`.

- `LX_TEST_RENDER_ENGINE=bridge lx-app --bench-latency <D750>` and `LX_TEST_RENDER_ENGINE=native-vulkan lx-app --bench-latency <D750>` each completed 20 exposure drags, 8 colour-touch drags, 5 variation opens and 5 Compare opens. The window renderer is the harness's offscreen software paint path. Both workers reported GPU-assisted exposure frames. Native logged 31 prefix uploads through revision 30. First visible Fit was **1943.9 ms** Bridge and **1342.9 ms** forced Native Vulkan, one opening per worker. Those samples establish no first-Fit median.
- `LX_TEST_RENDER_ENGINE=native-vulkan lx-app --bench-loupe <D750>` presented a **6032×4032** texture. Background readiness was **2778.2 ms** after initial Fit and rebootstrapping the wait. The subsequent prefetched Z paint took **8.69 ms**, cached reopen **3.69 ms**, and 60 pointer-to-paint samples were **3.74 ms p50 / 6.64 ms p95**. The Z clock starts after the background texture is ready.
- All three invocations exited 0 within the 120-second cap. D750 SHA-256 `f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665` and bridge SHA-256 `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d` matched after each. Logs are `bridge-latency.log`, `native-vulkan-latency.log` and `native-vulkan-loupe.log`.

## Speed results

All times are medians or aggregates of medians with the named boundary. The [main audit](../CORE-AUDIT.md#core) includes the per-family, per-module and per-path numbers and indicates where Fit or full timing is missing.

| Workload | Ours | Reference | Result |
| --- | ---: | ---: | --- |
| RawSpeed stage, Nikon, 8 workers | 286.073 ms | 311.958 ms archive | Family aggregate faster. Two photos missed at best measured worker count. |
| RawSpeed stage, Samsung SRW, 16 workers | 476.087 ms | 419.522 ms archive | GAP. Three individual Samsung cases missed at best measured worker count. |
| RawSpeed routine wall, DNG, 8 workers | 0.711695 s | 0.708469 s archive | GAP at this boundary. |
| RawSpeed stage, Fujifilm, 16 workers | 199.032 ms | 253.272 ms archive | Scoped decoder PASS across both measured configurations and the original corpus. |
| D750 Fit exposure drag, 1169×782, 20 frames per worker | 133.7 ms default Bridge p50 / 663.3 ms forced Native Vulkan p50 | 199 ms DT OpenCL pipeline, 757 ms CPU, same 1169 edge | GAP. Both app routes are above the reference; Native is at least 3.3× above it. The app figure spans input through software paint, so a matched DT input-to-visible endpoint is still needed. |
| D750 Fit first visible frame, 1169×782 | 1943.9 ms Bridge / 1342.9 ms Native Vulkan | 199 ms DT OpenCL pipeline, 757 ms CPU | GAP on the pipeline boundary; app totals include decode, upload and paint. |
| D750 full Loupe pointer-to-paint, 60 frames | 3.74 ms p50, forced Native Vulkan app | 290–303 ms DT OpenCL full pipeline, 749–812 ms CPU | Pointer-to-paint after residency is far below a full DT render, but it excludes load and readiness (2778.2 ms). Not a like-for-like PASS. |
| D750 full-resolution first frame | 400.947 ms seeded probe entry, P7-05 | 290–303 ms DT OpenCL, 749–812 ms CPU | GAP against the fresh OpenCL figure; the probe boundary differs from both. |
| Develop Fit, seeded pipeline entry, P7-05 | 145.977 ms | 506.591 ms DT OpenCL | Archived probe win. App input-to-visible gate open. |
| Develop full-first, seeded pipeline entry, P7-05 | 400.947 ms | 680.264 ms DT OpenCL | Archived probe win. Full Loupe input-to-visible gate open. |
| AMaZE single, signed 2048×1536 CFA, P4-93 | 132.399 ms resident Vulkan | 71.117 ms DT CPU | GAP. |
| Presence Dehaze adaptive, 67×53, P5-34 | 14.026 ms Vulkan | 5.191 ms DT OpenCL | GAP on synthetic fixture and photo-scale coverage open. |
| Mask blend, prepared Normal, P4-96 and STATUS | 0.22 ms | 0.19 ms DT OpenCL | GAP on host-visible single dispatch. |
| Other app workflows | See second inventory section | Matched fastest reference absent for several endpoints | GAP where evidence is incomplete. |

## Remaining items and concrete blockers

- **Interactive Develop and full Loupe.** A comparable persistent darktable input-to-visible reference is still missing, but the pipeline clock is now measured at both Fit sizes and at full resolution. Pipeline probe medians and offscreen application medians answer different questions. The worker refuses several active edit combinations on its stock Native Vulkan route. A qualified run must record the actual backend and fallback for each sample.
- **GPU reach.** The single largest structural blocker is that the app reaches the GPU through two narrow gates while the GPU pipeline plans 26 stages. Widening those gates is a wiring task with no numerics work attached, and it would move most Core rows at once. See gaps 1 and 2 in the [Core ranked gaps](../CORE-AUDIT.md#core-ranked-gaps).
- **Core per-module qualifications.** Historical results omit matched Fit/full medians for several modes and backends. AMaZE, Defringe, Presence, masked composites and AI have measured misses or app wiring blocks. General ICC and named GPU backend parity need explicit coverage. Use the ranked [Core gaps](../CORE-AUDIT.md#core-ranked-gaps).
- **RAW.** Per-file time is unresolved on 23 fixtures in the fresh 8/16 sweep despite favorable successful-decode family aggregates. The native RAW input adapter has independent overhead, CR3 has slower cases, and the real lossy-DNG corpus is missing. LibRaw API and metadata gaps remain beyond the published cases.
- **Thumbnails, Export, Import and Library.** No matched cold/warm darktable thumbnail and import matrix was found. Historical Native Export has missing reference pairs and pre-export decoder failures, and the whole-container metadata gate failed. The per-format encoding and pixel evidence is retained in the second inventory section.
- **Other completed items.** ChromaScope selection/Amount needs a matched reference workload and the Exiv2 FileIo and image-level slices require host and application verification. Print needs an end-to-end darktable job, with the complete Windows build lacking the CUPS module. [Other ranked gaps](../CORE-AUDIT.md#other-ranked-gaps)
- **Portability.** Windows offscreen only. The macOS/Metal build follows on a macOS host. No platform-specific code or dependency was added.
- **Disk.** The redirected `target/` finished at **2.73 GiB (6,129 files)** after deleting the superseded `target/debug` scratch build (415.2 MB) and the staged 26 MB D750 copy, which the runners re-copy on demand. Empty placeholder logs from the interrupted pass were removed. Evidence kept: `rawspeed-parity.jsonl`, `rawspeed-wall-8.jsonl`, `rawspeed-stages-8/16.jsonl`, `darktable-develop-reference.jsonl`, the three app logs and the three crate test logs.
- **Sources unchanged.** The D750 SHA-256 `f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665` and the shared bridge SHA-256 `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d` were re-checked by every reference and parity run. All 88 RawSpeed corpus inputs hashed identically before and after the differential.

## Proposed STATUS row

| P7-08 | Completion audit | Partial qualification | RAW and Develop inventoried first. Current RawSpeed matched 176/176 archive comparisons, with 23 individual speed misses at the best measured 8/16-worker settings. Fresh darktable 5.6.2 Develop references now bound every Develop row: Fit pipeline 199 ms OpenCL / 757 ms CPU at the app's 1169 edge, full resolution 290–303 / 749–812 ms. Default Develop uses Bridge at 133.7 ms per drag frame; forced Native Vulkan takes 663.3 ms because capture sharpening invalidates its cached source on every edit. The app reaches the GPU through two narrow gates while the GPU pipeline plans 26 stages, so most ported twins are not dispatched. Parity, app wiring and reference speed gaps are tracked per item. [Completion audit](CORE-AUDIT.md) |

## Proposed README text

Native RAW decoding and Develop rendering are available on supported paths. The default Develop renderer continues to use Bridge. The [completion audit](docs/CORE-AUDIT.md) tracks parity, GPU coverage and performance for individual operations and app workflows, measured against the shipped darktable 5.6.2 build.
