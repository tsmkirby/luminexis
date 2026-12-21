# P5-31 result

The GPL Rust crate lx-ai runs GreyCard's BiRefNet, EoMT, SAM 2.1, SAM 3, Depth Anything 3 and six RAW denoise tiers. The Windows engine loads ONNX Runtime dynamically. Model and runtime downloads are gated by licence acceptance. The native pipeline's optional AI denoise hooks the camera-RGB tap before lens correction.

## Delivered in part 2

- lx-blend now composes registered AI, drawn and parametric weight planes with Add, Subtract and Intersect in layer order. A layer borrows AI weights with lx-ai's existing Mask::plane API and supplies the output buffer. lx-blend checks every component's origin, dimensions and scale before writing, then returns a plane usable by its blend operators. Opacity remains a per-consumer operation. The integration test runs an AI/drawn/parametric composition through the normal RAW blend and exercises an incompatible origin.
- The port's existing runtime tests now stage GreyCard's exact external-weights fixtures under the ignored test directory. Providing the real runtime had uncovered two failures from those missing files. The assertions, provider behavior and tolerances were preserved.
- GreyCard 0.14.1 built from the sibling source with its original lockfile, including rawler revision c335f0ce1c758c7677ac439aa3f491aebf66577f. The comparison driver links the original GreyCard and lx-ai public engines and resolves the same rawler revision. The app gains no dependency on GreyCard or the darktable bridge.

## Verification

~~~powershell
$env:CARGO_BUILD_JOBS='4'
cargo build --offline --locked --release -p greycard-ai --manifest-path C:/Dev/LUMINEXIS/spikes/s5_greycard/src/Cargo.toml --target-dir C:/Dev/LUMINEXIS-ai/target/p531-greycard
cargo build --offline --release --manifest-path target/p531-parity/Cargo.toml --target-dir target/p531-greycard
& target/p531-parity/run.ps1

$dll='C:/Dev/LUMINEXIS_data/runtime/onnxruntime-1.28.0-cpu-windows-x64/onnxruntime.dll'
$env:LUMINEXIS_ORT_DYLIB=$dll
foreach ($workers in @('1','8')) {
    $env:RAYON_NUM_THREADS=$workers
    cargo test --offline --locked --manifest-path luminexis/Cargo.toml -p lx-ai --target-dir target/p531-build
}
$env:LUMINEXIS_ORT_NUPKG='C:/Dev/LUMINEXIS_data/models/_extras-misparsed/microsoft.ml.onnxruntime.1.28.0.nupkg'
cargo test --offline --locked --manifest-path luminexis/Cargo.toml -p lx-ai --target-dir target/p531-build -- --ignored
cargo test --offline --manifest-path ports/lx-blend/Cargo.toml --target-dir target/p531-blend
cargo check --offline --locked --manifest-path luminexis/Cargo.toml -p lx-pipe --features ai-denoise --target-dir target/p531-build
~~~

The driver sets GREYCARD_ORT_DYLIB and LUMINEXIS_ORT_DYLIB to the supplied DLL, checks the selected provider, and uses the CPU for each graph including both BiRefNet variants. The DLL SHA-256 matches the Windows x64 registry member, 18370c375f07357fa5874344a9d9ac17e6b6fe1eb18b1dd209d79483b4470257. All model and runtime inputs were opened read-only. Generated fixtures and logs are in target/p531-parity. All checks ran offscreen and the shared bridge DLL was untouched.

Each source read was bracketed by matching SHA-256 hashes. Masks use the developed Sony image at 3,872 × 2,592 and a 1,613 × 1,080 fit within a fixed 1,920 × 1,080 viewport. Denoise uses the full normalized sensor (Sony 3,880 × 2,608, Fuji 4,096 × 3,012) and a center crop with the CFA phase carried into the Fit-sized input (Sony 1,607 × 1,080, Fuji 1,469 × 1,080). A CFA crop isolates inference scaling while retaining sensor samples. Production AI denoise still processes the full mosaic before preview downscaling.

- Sony Bayer source, corpus/rawspeed/sony/Sony_-_DSLR-A200_-_12bit_12bit_compressed_(3_2).ARW. SHA-256 04eacd403d92e0c90da9d91b87615af8eda1afc963350d3ab774557c36763eef.
- Fujifilm X-Trans source, corpus/rawspeed/fujifilm/Fujifilm_-_X30_-_12bit_12bit_uncompressed_(4_3).RAF. SHA-256 1f65f680600c85a6f561d2b0ad7cd1f9d93ee7f733aafe4ecd37667d984dd6c4.

- CPU matched for 48/48 model, size and worker cases. Direct comparison covered 628,572,616 f32 values and 23,556,528 EoMT labels with zero mismatches in the passing cases.
- 24/24 model and size pairs matched across one and eight Rayon workers. These covered 314,286,308 f32 values and 11,778,264 EoMT labels per engine.
- All 48 model cases completed within the per-case 10-minute limit. No inference command timed out.
- The lx-ai unit suite passed 438 tests at each worker count. The existing opt-in extraction test passed separately against the pinned Microsoft package, covering all three registry platform entries. lx-blend passed both unit tests.

The comparison uses direct f32 bit equality and rejects nonfinite outputs. The across-worker check compares the SHA-256 fingerprints of the same output values. BiRefNet covers model and guided mattes, EoMT covers logits and labeled sky priors, SAM 2.1 covers a positive point (0.50, 0.45) plus a negative point (0.10, 0.10), and a separate box (0.20, 0.25) to (0.75, 0.85), with their decoder scores, SAM 3 covers person, face and hair with presence, all query scores, boxes and masks, and DA3 covers canonical depth, sky and the guided normalized map. Denoise compares the interleaved camera RGB across the whole tested input.

The lx-pipe ai-denoise feature compiled offline. Part 1 verified the 12 staged model entries (17 files, 2,953,385,231 bytes) and source-level CPU bit equality for guided matte, Bayer and X-Trans noise and VST at one and eight workers.

## CPU speed against GreyCard

Release wall time in seconds per application-level call after a warmup in each engine. Each row reports GreyCard / lx-ai. Timing includes the same preparation and postprocessing in both engines. Session creation and corpus decode are outside the reported times. The raw timings include noise estimation and tiled inference. These are single warmed observations per worker setting. The logs retain individual session-load and warmup times.

| Model | Fit, 1 worker | Fit, 8 workers | Full, 1 worker | Full, 8 workers |
|---|---:|---:|---:|---:|
| BiRefNet original | 5.118 / 4.737 | 6.345 / 5.389 | 5.682 / 6.390 | 5.030 / 4.846 |
| BiRefNet WebGPU rewrite | 5.589 / 4.845 | 3.929 / 4.374 | 4.565 / 4.305 | 3.862 / 3.860 |
| EoMT classes, logits, sky prior | 1.489 / 1.962 | 1.231 / 0.961 | 1.519 / 1.496 | 0.726 / 0.781 |
| SAM 2.1 encoding and point/box | 2.327 / 1.723 | 2.009 / 1.693 | 2.021 / 2.295 | 1.981 / 1.628 |
| SAM 3 encoding and three phrases | 17.174 / 15.738 | 17.660 / 20.232 | 14.346 / 13.495 | 15.270 / 14.931 |
| Depth Anything 3 and guided depth | 1.711 / 1.705 | 1.596 / 1.837 | 1.531 / 1.565 | 2.216 / 2.514 |
| Bayer Fast | 2.333 / 2.101 | 2.664 / 2.784 | 5.447 / 5.851 | 5.982 / 6.154 |
| Bayer Balanced | 4.500 / 4.262 | 4.257 / 3.751 | 11.510 / 12.706 | 12.001 / 12.185 |
| Bayer Best | 6.760 / 6.756 | 6.171 / 6.369 | 20.080 / 22.809 | 24.934 / 22.104 |
| X-Trans Fast | 2.132 / 2.068 | 2.275 / 2.314 | 8.256 / 7.715 | 7.712 / 7.075 |
| X-Trans Balanced | 4.680 / 4.138 | 4.165 / 3.897 | 14.274 / 14.815 | 16.305 / 17.184 |
| X-Trans Best | 6.082 / 6.803 | 6.836 / 6.921 | 26.846 / 29.399 | 28.505 / 29.359 |

GreyCard session loads took 0.057–3.463 s.
lx-ai session loads took 0.017–4.376 s.
lx-ai had the lower recorded time in 25 of 48 completed comparisons on an Intel Core i9-13900K. ORT managed its internal worker pool independently of RAYON_NUM_THREADS. Early Fit runs shared the host with verification builds and tests.

## GPU provider

The supplied Microsoft Windows x64 CPU runtime has no WebGPU execution provider. GreyCard's Windows WebGPU build uses the Pyke ONNX Runtime 1.28.0 x86_64-pc-windows-msvc+webgpu.tar.lzma2 archive (SHA-256 7e21d6e157b80e910ef6bc336846ed7958f13b9dbdd0b0369d6225a59aebd825). GreyCard's ort-dylib links its onnxruntime.lib into onnxruntime.dll with webgpu_dawn.dll, dxcompiler.dll and dxil.dll beside it. The source pin and Windows recipe are in crates/ort-dylib/src/main.rs of the GreyCard checkout.

GreyCard defines these fixture-specific gates. They do not change the CPU bit-equality requirement.

- BiRefNet WebGPU rewrite against original on CPU, mean matte difference < 3e-3 and fraction crossing 0.5 < 2e-3. The upstream CPU variant comparison uses max difference ≤ 1e-6. tests/models.rs.
- EoMT WebGPU versus CPU, maximum class logit difference < 1e-3 and mask logit difference < 1e-2 in the logits fixture. In the prior fixture, identical sky gate, label flips < 1e-3, sky-weight max difference < 0.05 and mean difference < 1e-3. Landscape group area, mean and core deltas each < 2e-3 with identical gate decisions and offer count. tests/sky.rs and tests/landscape.rs.
- SAM 2.1 uses a mean weight above 0.8 inside a disc and below 0.1 beyond its boundary for point and box prompts. GreyCard supplies no per-value CPU/WebGPU tolerance in that test. tests/models.rs.
- SAM 3 WebGPU versus Python, aggregate fixture difference < 2e-2 for presence, query scores, best-box coordinates and best-mask mean, with the same number of detections above the cut. The person's signature must pass same_render across CPU and WebGPU. tests/sam3.rs.
- DA3 WebGPU versus the Torch fixture, max canonical-depth error relative to range < 2e-2, mean normalized-map error < 1e-3 and input-to-map Spearman > 0.98. tests/depth.rs.
- GreyCard's generic provider probe grades its probe outputs by max delta ≤ 1e-3 × max absolute CPU output. Its denoise tests do not specify a per-value CPU/WebGPU tolerance for the six output tiers. examples/probe.rs and tests/denoise.rs.

## Remaining items

- CPU timing is limited to one measured call per case after warmup. The at-least-as-fast gate remains open because several observations were slower than GreyCard and the suite has one sample per case. Repeated measurements on an idle host are needed to separate a repeatable difference from run-to-run variation.
- WebGPU parity and speed need the pinned Windows WebGPU runtime and its companion redistributables. CUDA and Core ML were outside this Windows CPU run.
- End-to-end layer publishing needs the pipeline's ROI traversal and render-generation cache plus the editor's layer bindings. The blend API accepts aligned planes today. Worker scheduling, user-facing model licence sheets and app preview/export wiring are still separate integration work.
- LaMa and both RORem variants need their weight files in the approved model store. Learned highlight fill still needs a standalone published, pinned weight artifact to meet the no-bundling rule. Independent review of the Depth Anything 3 pinned model card and the AI source dossier remains open.

## Proposed STATUS row

| AI masks and RAW denoise | 48/48 CPU comparisons matched at Fit or full resolution. 24/24 model and size pairs matched across 1 and 8 Rayon workers. | Windows CPU verified through ONNX Runtime 1.28.0. WebGPU qualification needs the Dawn build. | Registered AI, drawn and parametric mask composition is available. See [P5-31](tasks/P5-31-result.md) for timings. |

## Proposed README text

The local AI engine provides subject, background, sky, landscape, object, people and depth-range mask components. Registered AI weight planes can be combined with drawn and parametric masks. RAW AI denoise offers Fast, Balanced and Best tiers for Bayer and X-Trans. Models are downloaded after licence confirmation and verified before inference runs on the computer. The native APIs are available while editor controls are under development.




