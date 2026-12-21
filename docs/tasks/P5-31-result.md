# P5-31 result

## Part 4 Windows WebGPU runtime

GreyCard 0.14.1's unchanged ort-dylib recipe linked the pinned Pyke ONNX Runtime 1.28.0 WebGPU archive twice under MSVC x64 14.52.37025. The selected linker was
C:/Program Files (x86)/Microsoft Visual Studio/18/BuildTools/VC/Tools/MSVC/14.52.37025/bin/Hostx64/x64/link.exe.
The toolchain used that installation's x64 libraries and Windows SDK 10.0.26100.0. The new toolchain resolved all 19 STL imports from Part 3. Both links emitted LNK4001 because the recipe links an archive and an import library without a standalone object.

The archive SHA-256 was 7e21d6e157b80e910ef6bc336846ed7958f13b9dbdd0b0369d6225a59aebd825. All five files in each local extraction matched the supplied files. The two release trees each have four DLLs in release, release/deps and release/examples. All six copies of each DLL matched by SHA-256. Dumpbin reported the single export OrtGetApiBase. Both DLLs returned version 1.28.0, API table 28, and WebGpuExecutionProvider and CPUExecutionProvider.

| DLL | SHA-256 |
|---|---|
| onnxruntime.dll | 1be6cb0213d9ea2b1a9d0f04676c6ad3200573dc9471d7db60435ac66672da3e |
| webgpu_dawn.dll | e501c2a450ec81bf85f34081570ac2242b1e507101bde576f792b41f21e34a7 |
| dxcompiler.dll | 0e34fed27b131a851ea6118c328d9ab441d7d08a43e043368e31f2e9d529fd45 |
| dxil.dll | fda4dde92222ddb8564c3173ce48faa56f7e1c7b46b0b67dada1182ee07a4123 |

The DLLs are in D:/Dev-temp/luminexis/P5-31/target/stage/{greycard,lx-ai}/release. The same four verified files were placed beside Cargo release executables, dependency test binaries and examples so lx-ai can discover the runtime beside a normal app build. The existing [third-party notices](../THIRD_PARTY.md#local-ai-engines-and-model-downloads) cover the DLL set.

### Link and verification commands

Run from C:/Dev/LUMINEXIS-ai. The wrapper calls Build Tools' vcvars64.bat with -vcvars_ver=14.52. Before linking, each stage received the verified five-file extraction in ort-dylib/7e21d6e157b80e91/src, with the full pin followed by LF in the .unpacked stamp. The stock recipe wrote the .def, linked the DLL and staged its companions.

~~~powershell
$d = 'D:/Dev-temp/luminexis/P5-31/target'
$env:CARGO_TARGET_DIR = $d
$env:CARGO_BUILD_JOBS = '4'
$grey = 'C:/Dev/LUMINEXIS/spikes/s5_greycard/src/Cargo.toml'
$dist = 'C:/Dev/LUMINEXIS_data/runtime/pyke-ort-1.28.0-windows-x64-webgpu'
Get-FileHash -LiteralPath "$dist/x86_64-pc-windows-msvc+webgpu.tar.lzma2"
& "$d/msvc1452.cmd" cargo build --offline --locked --release -p ort-dylib --manifest-path $grey
foreach ($name in 'greycard','lx-ai') {
    & "$d/msvc1452.cmd" "$d/release/ort-dylib.exe" --target-dir "$d/stage/$name" release
}
& "$d/msvc1452.cmd" dumpbin /EXPORTS "$d/stage/lx-ai/release/onnxruntime.dll"
~~~

The link logs, export and dependency lists, provider probe and 24 staged DLL hashes are under the task target root. The supplied archive and all five extracted files retained their input hashes after linking.

## WebGPU model parity and speed

The offscreen harness linked GreyCard and lx-ai, used the same DLL in a single process, and asserted the selected provider for each model session, including both halves of SAM 2.1 and SAM 3. The matrix used the Part 2 dimensions, prompts, RAW tiling and output checks. ONNX Runtime may assign individual operations to CPU inside a WebGPU session. Provider assertions apply to the sessions. The host had an RTX 4090 (24,564 MiB, driver 610.88) and was shared. Rayon worker counts control Rust work. ORT manages its own pools. Fit is the input within 1,920 × 1,080. For RAW inference, Fit is a CFA-preserving center crop at the same scale as in Part 2.

The harness copied and hash-checked the existing generated Part 2 inputs. It read no source photo or corpus file. Model copies in a task-local store allowed GreyCard to record provider outcomes while leaving the shared store read-only. Each finished case logged input and output fingerprints, mismatch counts and numerical deltas.

## Engine qualification

GreyCard and lx-ai both hit ONNX Runtime's 16-storage-buffer limit in the original BiRefNet graph at /decoder/Split_33. The graph needs 17 in a single shader. DA3 failed in /backbone/blocks.0/attn/MatMul_1 because Dawn's D3D12 root-signature creation returned DXGI_ERROR_DEVICE_REMOVED (0x887A0005). Both models failed during warm-up. The adapter record uses wgpu's Vulkan probe to identify the NVIDIA card. The DA3 error came from Dawn's D3D12 execution path.

The 20/24 model-and-size pairs that both engines finished on WebGPU matched bit-for-bit. The primary matrix compared 2,303,642,016 f32 values and 94,226,112 EoMT labels across five measured pairs at eight workers and three at one worker. The 20 successful pairs produced identical output fingerprints at one and eight workers. The four blocked cases are original BiRefNet and DA3 at both sizes.

The direct lx-ai CPU versus WebGPU matrix completed 20/24 cases with the same two model failures. It compared 287,955,252 f32 values and 11,778,264 EoMT labels at eight workers. EoMT labels matched throughout. Affected output fields are quantified below.

- **BiRefNet rewrite.** On Fit and full, the rewrite matched GreyCard bit-for-bit on WebGPU. Against the original on CPU, the matte mean absolute differences were 0.010426 and 0.006234. The fractions crossing 0.5 were 0.012045 and 0.006691. GreyCard's published comparison limits are <0.003 and <0.002, respectively. A focused rerun of the rewrite on both providers produced the same CPU and WebGPU matte hashes as the original-to-rewrite comparison. The subject and background app paths use CPU.
- **EoMT.** On Fit and full, class-logit maxima were 8.21e-5 and 1.18e-4, mask-logit maxima were 2.04e-3 and 1.13e-3, and the sky plane and labels matched. Both providers returned the same sky-gate result on both inputs. On GreyCard's synthetic ridge, the class and mask errors were 5.53e-5 and 7.17e-4, with zero label flips, 4.53e-6 maximum and 1.12e-7 mean sky-plane delta. Both providers accepted the sky and measured 46.86% sky area. The existing limits are 1e-3 on classes, 1e-2 on masks, <1e-3 on label flips, <0.05 on maximum sky weight and <1e-3 on mean sky weight.
- **SAM 2.1.** The largest Fit and full point/box weight or IOU differences were 6.74e-6 and 1.48e-5, with no 0.5 crossings. The full point mask exceeded the generic 1e-5 comparison by 4.78e-6. GreyCard's model-specific disc assertions passed on WebGPU and CPU. The GPU point averaged 1.000 inside and 0.000 outside, and the box averaged 0.953 inside and 0.000 outside. Both satisfy the upstream >0.8 and <0.1 limits. The two-box, boxes-and-clicks, and background assertions also passed.
- **SAM 3.** Both providers kept the same number of detections above the cut for all three phrases at both sizes. On Fit, face presence differed by 0.020675, exceeding the 0.02 value used in GreyCard's Python comparison. The direct CPU/WebGPU values are diagnostic on these inputs. The Python reference and person-signature fixture were outside this run. The people app path uses CPU.
- **RAW denoise.** All 12 RAW cases matched GreyCard bit-for-bit on WebGPU. lx-ai's CPU/WebGPU camera-RGB maximum was at most 4.18e-6 over the 12 cases, within the 1e-5 comparison. The recorded tiling was identical across engines for each case.

## Default provider and implementation

On Windows x64 the app offers WebGPU first to the EoMT sky and SAM 2.1 object tools, then CPU. The existing runtime warms accelerated sessions before keeping them. The explicit CPU model setting continues to offer CPU alone. SAM 2.1 selected WebGPU for both halves with the staged runtime. SAM 2.1 and EoMT selected CPU with the pinned CPU-only runtime while receiving the same WebGPU-first offer. EoMT produced the same sky-area reading of 0.4685628 in the fallback fixture. The app binary uses the runtime's existing shutdown path after inference has loaded ORT.

The EoMT letterbox casts samples in the triangle filter's horizontal pass, avoiding a full-image f32 staging buffer. Mask resampling computes the horizontal offsets and interpolation weights once. Bayer and X-Trans tiles precompute the reflected source-column indices, removing repeated coordinate calculations from their row loops. All three changes retain the original operation order for each output sample. The 32 strict focused retests compared 1,678,379,964 f32 values and 70,669,584 labels and matched the corresponding primary-matrix fingerprints. The four focused CPU retests matched 21,387,737 f32 values and 1,742,040 labels. The focused mask timings overlapped CPU diagnostics or builds. The RAW timing reruns ran in sequence before the final regression build.

### Inference and regression commands

The task-local comparison harness and logs are in D:/Dev-temp/luminexis/P5-31/target/check. The provider unit tests use the matching runtime with LUMINEXIS_REQUIRE_ORT=1. The opt-in extraction test uses the pinned Microsoft package in the shared model store, opened read-only. CARGO_TARGET_DIR also controls the lx-ai test fixture scratch path.

~~~powershell
$rt = "$d/stage/lx-ai/release/onnxruntime.dll"
& "$d/msvc1452.cmd" cargo build --offline --locked --release --manifest-path "$d/check/Cargo.toml"
& "$d/check/run.ps1" -Runtime $rt -Mode webgpu-stats -Workers 8 -Repeats 5
& "$d/check/run.ps1" -Runtime $rt -Mode webgpu-stats -Workers 1 -Repeats 3
& "$d/check/run.ps1" -Runtime $rt -Mode cpu-webgpu -Workers 8 -Repeats 1 -Internal
$maskCases = 'birefnet-webgpu-bayer-fit','birefnet-webgpu-bayer-full','eomt-bayer-fit','eomt-bayer-full'
$rawCases = foreach ($size in 'fit','full') {
    foreach ($sensor in 'bayer','xtrans') {
        foreach ($tier in 'fast','balanced','best') { "denoise-$tier-$sensor-$size" }
    }
}
foreach ($workers in '8','1') {
    & "$d/check/run.ps1" -Runtime $rt -Mode webgpu -Workers $workers -Repeats 3 -Only $maskCases
    & "$d/check/run.ps1" -Runtime $rt -Mode webgpu -Workers $workers -Repeats 3 -Only $rawCases
}
$env:P531_SAME_SUBJECT_GRAPH = '1'
& "$d/check/run.ps1" -Runtime $rt -Mode cpu-webgpu -Workers 8 -Repeats 1 -Internal -Only @("birefnet-webgpu-bayer-fit","birefnet-webgpu-bayer-full")
Remove-Item Env:P531_SAME_SUBJECT_GRAPH
$cpuCases = 'birefnet-webgpu-bayer-fit','eomt-bayer-fit','denoise-fast-bayer-fit','denoise-fast-xtrans-fit'
& "$d/check/run.ps1" -Runtime $rt -Mode cpu -Workers 8 -Repeats 1 -Only $cpuCases
$env:LUMINEXIS_ORT_DYLIB = $rt
$env:LUMINEXIS_REQUIRE_ORT = '1'
$env:LUMINEXIS_ORT_NUPKG = 'C:/Dev/LUMINEXIS_data/models/_extras-misparsed/microsoft.ml.onnxruntime.1.28.0.nupkg'
foreach ($workers in '1','8') {
    $env:RAYON_NUM_THREADS = $workers
    & "$d/msvc1452.cmd" cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-ai -- --include-ignored
}
& "$d/msvc1452.cmd" cargo check --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-app -p lx-pipe --features lx-pipe/ai-denoise
~~~

The final release suite passed 439/439 tests at each worker setting, including the pinned package extraction test. The release check for lx-app and lx-pipe with ai-denoise passed. The shared bridge DLL was left in place and was neither built nor staged. No per-case timeout fired.

The standalone provider probe used the same default provider offer as the app. With LUMINEXIS_ORT_DYLIB naming the staged Pyke DLL, p531-sam-gate.exe ran GreyCard's SAM 2.1 disc assertions and p531-sam-gate.exe sky ran the EoMT ridge assertions. Naming the pinned Microsoft CPU DLL and passing cpu or sky-fallback verified each engine's fallback. Logs are sam-gate-webgpu.log, sky-gate.log, sam-gate-cpu-fallback.log and sky-gate-cpu-fallback.log under the task target root.

### WebGPU speed against GreyCard

Median wall time in seconds, GreyCard / lx-ai. One warmup per engine preceded alternating timed calls. Session creation and corpus decode are outside the timed interval. RAW timings include noise estimation. Cells for the BiRefNet rewrite, EoMT and RAW tiers use the strict focused retests when available.

| Model | Fit, 1 worker | Fit, 8 workers | Full, 1 worker | Full, 8 workers |
|---|---:|---:|---:|---:|
| BiRefNet original | Storage limit | Storage limit | Storage limit | Storage limit |
| BiRefNet WebGPU rewrite | 0.439 / 0.427 | 0.785 / 0.568 | 0.949 / 0.989 | 1.235 / 1.128 |
| EoMT classes, logits and sky prior | 1.577 / 1.530 | 0.255 / 0.231 | 2.098 / 2.055 | 0.660 / 0.539 |
| SAM 2.1 encoding and point/box | 0.123 / 0.108 | 0.125 / 0.119 | 0.171 / 0.165 | 0.111 / 0.107 |
| SAM 3 encoding and three phrases | 0.842 / 0.793 | 1.054 / 0.917 | 1.170 / 1.170 | 1.062 / 1.019 |
| Depth Anything 3 and guided depth | Device removed | Device removed | Device removed | Device removed |
| Bayer Fast | 0.307 / 0.301 | 0.296 / 0.283 | 0.996 / 1.100 | 0.724 / 0.696 |
| Bayer Balanced | 0.498 / 0.565 | 0.459 / 0.475 | 1.751 / 1.788 | 1.366 / 1.290 |
| Bayer Best | 0.601 / 0.722 | 0.689 / 0.693 | 3.445 / 3.029 | 1.905 / 1.869 |
| X-Trans Fast | 0.339 / 0.325 | 0.317 / 0.293 | 2.585 / 1.973 | 1.442 / 1.300 |
| X-Trans Balanced | 0.598 / 0.636 | 0.443 / 0.435 | 2.519 / 2.583 | 2.038 / 2.052 |
| X-Trans Best | 0.805 / 0.917 | 0.733 / 0.719 | 3.591 / 3.714 | 2.821 / 2.851 |

lx-ai met the speed target in 10/20 completed cases at 1 Rayon worker.
lx-ai met the speed target in 16/20 completed cases at 8 Rayon workers.

### lx-ai WebGPU against lx-ai CPU

One measured pair per case after warmup. The CPU and WebGPU sessions use the same Pyke DLL. The BiRefNet variant comparison uses the CPU original and GPU rewrite, as in GreyCard's mixed-provider gate.

| Model | Fit max absolute delta | Full max absolute delta |
|---|---:|---:|
| BiRefNet original | Storage limit | Storage limit |
| BiRefNet WebGPU rewrite | 0.946311 | 0.930217 |
| EoMT classes, logits and sky prior | 0.00204468 | 0.00112915 |
| SAM 2.1 encoding and point/box | 6.73532e-06 | 1.4782e-05 |
| SAM 3 encoding and three phrases | 0.0206748 | 0.00991252 |
| Depth Anything 3 and guided depth | Device removed | Device removed |
| Bayer Fast | 1.54972e-06 | 1.78814e-06 |
| Bayer Balanced | 2.86102e-06 | 3.8147e-06 |
| Bayer Best | 3.57628e-06 | 2.563e-06 |
| X-Trans Fast | 2.5034e-06 | 2.6226e-06 |
| X-Trans Balanced | 3.45707e-06 | 3.69549e-06 |
| X-Trans Best | 4.17232e-06 | 3.8147e-06 |

EoMT reports mask logits. The BiRefNet rewrite reports the model matte. SAM 3 reports presence, query scores and top-box coordinates. The denoisers report camera RGB.

## Part 2 CPU results

### Delivered

- lx-blend now composes registered AI, drawn and parametric weight planes with Add, Subtract and Intersect in layer order. A layer borrows AI weights with lx-ai's existing Mask::plane API and supplies the output buffer. lx-blend checks every component's origin, dimensions and scale before writing, then returns a plane usable by its blend operators. Opacity remains a per-consumer operation. The integration test runs an AI/drawn/parametric composition through the normal RAW blend and exercises an incompatible origin.
- The port's existing runtime tests now stage GreyCard's exact external-weights fixtures under the ignored test directory. Providing the real runtime had uncovered two failures from those missing files. The assertions, provider behavior and tolerances were preserved.
- GreyCard 0.14.1 built from the sibling source with its original lockfile, including rawler revision c335f0ce1c758c7677ac439aa3f491aebf66577f. The comparison driver links the original GreyCard and lx-ai public engines and resolves the same rawler revision. The app gains no dependency on GreyCard or the darktable bridge.

### Verification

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

### CPU speed against GreyCard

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

## Remaining items

- **Original BiRefNet and DA3 on WebGPU.** The original graph exceeds the adapter's storage-buffer limit. DA3's attention MatMul fails D3D12 root-signature creation. Both failures prevent inference and timing on this backend at either size.
- **BiRefNet rewrite and SAM 3 as app defaults.** The rewrite exceeds GreyCard's CPU-to-WebGPU matte limits on both inputs. SAM 3's Fit face presence exceeds the 0.02 fixture limit on the direct CPU-to-WebGPU comparison. The corresponding upstream SAM 3 Python/person-signature reference was unavailable for this run.
- **Speed across the matrix.** Some warm medians exceed GreyCard's, particularly at one worker. The paired calls include both Rust image work and ORT dispatch, and the shared host's timing spread prevents attributing the residual to a particular stage. The individual timings are retained for stage profiling.
- **Default RAW denoise in the editor.** The native hook takes a preloaded Denoiser. The app has no model-selection entry point for that hook, so the six verified tiers currently require a caller to provide a model and provider order.
- **Additional weights and integration.** LaMa and both RORem variants need weights in the approved store. Learned highlight fill needs a published, pinned standalone weight artifact. AI layer publishing across the native pipeline still needs ROI traversal and render-generation cache integration.

## Artifact retention

The final D:/Dev-temp/luminexis/P5-31/target contains 681428886 bytes (0.635 GiB). It retains the staged DLLs, harness executables and source, generated inputs, hashes and logs. The copied models and compiler scratch were removed. To rerun inference, copy the model directories from C:/Dev/LUMINEXIS_data/models into the task's target/models, excluding _extras-misparsed. The C:/Dev/LUMINEXIS-ai/target directory contains 11175934 bytes (10.66 MiB) after removing the duplicate fixtures and stale Part 3 build folders.

PowerShell Remove-Item reported Access denied for the empty D:/Dev-temp/luminexis/P5-31/target/tmp/Intel directory during cleanup. The directory remains and contributes zero file bytes.

## Proposed STATUS row

| AI masks and RAW denoise | 48/48 historical CPU cases matched. 20/24 WebGPU cases matched GreyCard bit-for-bit at 1 and 8 Rayon workers. All six RAW tiers were within 1e-5 of CPU at both sizes. | Windows x64 ORT 1.28.0 linked with MSVC 14.52. WebGPU is the default for object and sky masks, with CPU fallback. | BiRefNet original and DA3 fail GPU warm-up on the tested host. See [P5-31](tasks/P5-31-result.md) for CPU/WebGPU deltas and timings. |

## Proposed README text

The local AI engine provides subject, background, sky, landscape, object, people and depth-range mask components. Registered AI weight planes can be combined with drawn and parametric masks. RAW AI denoise supports Fast, Balanced and Best tiers for Bayer and X-Trans. Model downloads require licence confirmation and files are verified before local inference. On Windows x64, the object and sky tools prefer WebGPU when their models can load and warm up, with CPU fallback.
