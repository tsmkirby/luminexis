# P5-34 result

## Implemented

- Develop shows Texture, Clarity and Dehaze in a Presence group after Blacks. The controls use the existing Light slider widget and persist as sparse semantic values. The mask panel has the same controls in its Presence group.
- Presence generates native history instances. Texture uses Atrous with a Lab L-channel blend, Clarity uses the existing Local Laplacian port, and Dehaze uses Haze Removal. A neutral state generates no Presence instance. Fit, edited thumbnails, detail loupe and export consume the native history. Native drawn adjustments use the same parameter mapping and mask instance API.
- The two Rust modules have history decoding and independent shipped CPU gates. The Vulkan operators follow the shipped OpenCL paths. Dehaze computes the full-input ambient model on CPU and applies the transition, guided filter and recovery on GPU. Ambient estimation uses every pixel at the current pipeline resolution.
- The exact slider parameters are in [Controls](../ui/CONTROLS.md), with oracles and source details in the [Atrous dossier](../ports/atrous.md) and [Haze Removal dossier](../ports/hazeremoval.md).

## Verification

The installed s4 plugins have these SHA-256 values.

- `libatrous.dll` — `CAA9162C287CE98B3201C17280710181609FAB5AC65C76BB8FCAE166DA86902D`
- `libhazeremoval.dll` — `3B127D3AE240416E9FC09042A0FB117F0FDF9978C7B74E481D39EC5DF398D464`

The original p448 harness left pipe iscale unset and its CPU haze run raised `0xc0000374` or `0xc0000005`. The task-local oracle DLL sets both pipe and piece scale and uses the same installed process callbacks. It was built as `target/oracle/p534_oracle.dll` on D:. The captures used the original shared runtime and task-local adapter. The synthetic input DNG SHA-256 was `26BE5E06DFB53A2938DAB3CA8F06024533A9C0DD0C652938F39EB48BC325F95E` before and after the captures.

```powershell
$oracle = 'D:/Dev-temp/luminexis/P5-34/target/oracle'
$py = 'C:/msys64/ucrt64/bin/python.exe'
& $py tools/module_oracle/p534_build_oracle.py C:/Dev/LUMINEXIS $oracle
& $py tools/module_oracle/p534_capture.py C:/Dev/LUMINEXIS $oracle --bridge "$oracle/p534_oracle.dll"
& $py tools/module_oracle/p534_capture.py C:/Dev/LUMINEXIS $oracle --bridge "$oracle/p534_oracle.dll" --opencl
$env:P534_ORACLE_DIR = $oracle
$env:CARGO_BUILD_JOBS = '4'
foreach ($workers in 1, 8) {
    $env:LX_THREADS = "$workers"
    cargo test --offline --release --manifest-path ports/lx-op-atrous/Cargo.toml
    cargo test --offline --release --manifest-path ports/lx-op-hazeremoval/Cargo.toml
}
cargo test --offline --release -p lx-pipe --manifest-path luminexis/Cargo.toml --test presence_twin -- --nocapture
cargo test --offline -p lx-semantic --manifest-path luminexis/Cargo.toml --test presence
```

- **Atrous CPU.** Three captured cases, 20,732 lanes per case set, matched shipped darktable at both 1 and 8 OpenMP workers. The Rust gate passed with `LX_THREADS=1` and `LX_THREADS=8`.
- **Dehaze CPU.** Parameter version tests passed. Compared against darktable at one worker because the legacy and tiled references differ at eight workers in 8,898/14,204 and 60,708/86,756 lanes respectively. The Rust strict gate fails at both worker counts with the same residual counts. Adaptive differs in 83/14,204 lanes, max abs `1.1920929e-7`. Legacy differs in 31/14,204 lanes, max abs `5.9604645e-8`. A frame crossing the 512-pixel tile boundary differs in 524/86,756 lanes, max abs `2.3841858e-7`. Feeding the Rust transition map directly into the shipped guided filter isolates a residual of `5.9604645e-8` in its transmission output.
- **Semantic.** All three mapping, neutral and round-trip tests passed.

- **Offscreen app.** The release integration test passed global endpoints, neutral frame hashes, undo and redo, all three drawn-mask controls, decoding of the persisted catalogue edit, and PNG export. It uses the default Nikon D750 corpus original with matching before and after SHA-256 `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665`.
- **Vulkan Atrous.** Three OpenCL fixture comparisons matched bit for bit across 20,732 lanes. The NVIDIA OpenCL build uses a range-reduced exponential with separate multiply and add instructions for the tap sums. Recovering those choices from the installed OpenCL cache removed the initial 1.91e-5 residual.
- **Vulkan Dehaze.** Three OpenCL fixture comparisons passed with a max abs of `5.9604645e-8` across 115,164 lanes.
- **Review set.** Nine 1920 ? 1080 offscreen screenshots under `D:/Dev-temp/luminexis/P5-34/review/` show the complete Presence group. Texture and Clarity use the D750 interior detail, and Dehaze uses the Z6 II woodland image from the corpus. The Z6 II original SHA-256 is `1B67D15817DBD4143A1F1089E2F09E319A2A2327C124E2643284509DD7621030`.

```powershell
$env:LX_RUNTIME = 'C:/Dev/LUMINEXIS/luminexis/runtime/darktable'
$env:LX_DATA = 'D:/Dev-temp/luminexis/P5-34/target/app-data'
$env:LX_TEST_ARTIFACTS = 'D:/Dev-temp/luminexis/P5-34/target/artifacts'
$env:P534_REVIEW = 'D:/Dev-temp/luminexis/P5-34/review'
cargo test --offline --release -p lx-app --manifest-path luminexis/Cargo.toml --test presence -- --nocapture --test-threads=1
cargo test --offline --release -p lx-app --manifest-path luminexis/Cargo.toml --no-fail-fast -- --nocapture --test-threads=1
```

## Speed

The table reports five-sample medians after warmup. The `--repeats 5` oracle times include the adapter and exclude fixture writes. Vulkan times cover upload, compute and readback on an NVIDIA GeForce RTX 4090. The shared machine was under load. For example, warm Atrous Vulkan samples for the 67 ? 53 case ranged from 0.61 to 20.08 ms. Treat these as small-input command-overhead observations. Photo-resolution throughput remains open.

| Case | Shipped CPU, 1 worker | Shipped CPU, 8 workers | Shipped OpenCL | Vulkan |
| --- | ---: | ---: | ---: | ---: |
| Atrous curve, 67 × 53 | 1.203 ms | 17.992 ms | 1.521 ms | 1.235 ms |
| Atrous Fit, 49 × 33 | 7.292 ms | 6.090 ms | 1.993 ms | 0.631 ms |
| Dehaze adaptive, 67 × 53 | 58.461 ms | 67.110 ms | 5.191 ms | 14.026 ms |
| Dehaze legacy, 67 × 53 | 129.545 ms | 20.083 ms | 5.659 ms | 2.599 ms |
| Dehaze tiled, 529 × 41 | 23.409 ms | 120.062 ms | 11.595 ms | 5.791 ms |

Five release live changes per slider were timed from callback to completed offscreen paint on the D750 at 1169 ? 782. Texture took 1.44?2.40 s, median 1.65 s. Clarity took 0.80?1.48 s, median 1.42 s. Dehaze took 0.96?1.26 s, median 1.17 s. These samples still include the repeated RAW prefix and rendering under shared machine load.

## Remaining

- Haze Removal needs the remaining guided filter rounding differences resolved. The emitted packed and scalar box recurrences are implemented, and the strict gate still sees up to `2.3841858e-7` after recovery.
- Full-resolution CPU and OpenCL comparisons still need a performance run with larger captures and a warmup protocol. The small timings above include different fixed overheads.
- The native Develop schedule still runs Presence on the CPU. The GPU methods currently evaluate the operator in isolation. Fit reprocesses the RAW prefix and spatial work on each request.
- The corpus endpoints are a first-pass mapping. Calibration needs matched textured, midtone edge and hazy scenes across multiple RAW files.
- Additional oracle fixtures remain for malformed input, exceptional floats, tiling and Octaves boundary cases. Develop history routing also needs qualification for non-RAW sources.

## Proposed STATUS row

| P5-34 | Presence | Partial | Develop and drawn-mask controls, native CPU rendering, shipped Atrous CPU bit parity and both Vulkan twins passing the captured OpenCL cases. Haze Removal CPU parity and interactive performance remain open. |

## Proposed README text

Develop groups Texture, Clarity and Dehaze under Presence directly after Tone. The same adjustments are available inside drawn mask layers. Texture adjusts medium-scale lightness detail, Clarity uses Local Laplacian contrast, and Dehaze adjusts atmospheric contrast. Each slider runs from -100 to +100 and defaults to zero.
