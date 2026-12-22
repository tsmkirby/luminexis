# P5-31 result

## Part 5 GPU masks

On Windows x64, Subject, Background and Depth now prefer WebGPU with CPU fallback. Subject and Background use GreyCard’s pinned model selection rules, including the existing original model for offline stores without the rewrite. Consent and verification cover the selected file. The People tool uses the SAM 3 CPU image encoder and a WebGPU-first decoder, with CPU fallback for the decoder. The existing SAM 3 loader still accepts a common provider list for both sessions.

### BiRefNet subject and background

The original graph has 50 wide decoder splits, 33 with 32 outputs and 17 with 16. The failing node, `/decoder/Split_33`, needs 17 simultaneous storage bindings against the Dawn device limit of 16 on this path. ORT already requests the adapter-reported binding count. Its configurable storage-buffer size is a byte limit. GreyCard’s shipped rewrite replaces those splits with slices, rewrites 20 four-way sums as 60 adds, and moves the integer cast after the safe part of the deformable-convolution index chain. GreyCard’s `tools/ai/birefnet_webgpu.py` documents the index-chain proof and the extra FP16 rounding in the sum replacements. [ORT 1.28 WebGPU device setup](https://github.com/microsoft/onnxruntime/blob/rel-1.28.0/onnxruntime/core/providers/webgpu/webgpu_context.cc#L605-L621)

The editor uses the published rewrite unchanged. Matte and guided output matched GreyCard bit for bit on WebGPU at both sizes and worker counts. On the disc from `tests/models.rs`, the GPU matte averaged 0.9999999 inside and 0.00000707 outside, satisfying the >0.7 and <0.2 bounds. The CPU original and rewrite matched exactly on that disc. The cross-provider mean was 8.36e-5, with 6.01e-5 of pixels switching sides at 0.5. Both meet the <0.003 and <0.002 limits. On the Sony develop, the corresponding means were 0.010426 and 0.006234 at Fit and full, and flip fractions were 0.012045 and 0.006691. The real-image comparison still exceeds both thresholds.

A graph ablation widened all 20 deformable-convolution summations to FP32 with one final cast to FP16. It ran on D3D12 with the same input tensor as the stock and original graphs. The stock means were 0.010430 and 0.006234, with flip fractions 0.012050 and 0.006691. Widening gave 0.010450 and 0.006299, with flip fractions 0.012086 and 0.006788. Assigning the rewritten adds to CPU also gave the stock logits bit for bit on both inputs. The add-chain rounding alone does not account for the Sony discrepancy.

### Depth Anything 3

The editor and Part 4 benchmark passed the render dimensions to `Depth::load`. The loader expects the model input dimensions for its zero-tensor warm-up. It consequently attempted attention at 1613 × 1080 and 3872 × 2592, while normal inference downsizes both to 504 × 336. At oversized dimensions the D3D12 path reported device removal in `/backbone/blocks.0/attn/MatMul_1`. A repeat also produced an access violation for the oversized Fit warm-up. Sizing the warm-up like inference reduces the attention sequence and its quadratic working set. Both sizes now warm and run on the RTX 4090 using the pinned D3D12 runtime. An explicit Vulkan request to that Dawn DLL returned `No supported adapters`. The separate wgpu probe could see the card via Vulkan.

Canonical depth, sky score and guided depth matched GreyCard bit for bit. In the CPU/WebGPU comparison, the canonical maxima were 1.24e-5 and 6.97e-6 at Fit and full. Mean normalized-map deltas were 6.19e-7 and 4.23e-7. Spearman correlation exceeded 0.99999999998 on both inputs. Guided depth max deltas were 3.98e-5 and 4.85e-5. GreyCard’s Torch-reference tests require <0.02 canonical error relative to depth range, <0.001 normalized-map mean error, and >0.98 rank correlation. The separate comparison on the Sony develop satisfies those bounds against the local CPU reference.

### SAM 3

The all-WebGPU path matches GreyCard on both sizes, including every returned query mask. Swapping the four encoder outputs isolated the CPU/WebGPU drift to the FP16 encoder. On the Sony Fit input, the GPU encoder with the CPU decoder moved face presence by 0.0206754, past the 0.02 bound. The CPU encoder with the GPU decoder moved the same field by 8.94e-7. On the 512 × 600 Grace Hopper portrait, the all-GPU face and hair score maxima reached 0.03458 and 0.06055. With CPU features they dropped to 1.88e-6 and 4.60e-5. Counts over the cut agreed throughout. The portrait SHA-256 is `a8ca6d734765703b09728ab47fe59f473d93ae3967fc24c7c0288c3c7adb7130`. [Matplotlib sample](https://github.com/matplotlib/matplotlib/blob/v3.10.8/lib/matplotlib/mpl-data/sample_data/grace_hopper.jpg)

SAM_GATES

## Verification

- The strict WebGPU matrix passed six model-and-size pairs at each of one and eight Rayon workers. Three alternating warmed pairs per case compared 205,764,996 finite f32 values with zero differing bit patterns. All six output fingerprints also agreed across worker counts. BiRefNet contributed 83,252,496 values, DA3 contributed 74,733,840, and SAM 3 contributed 47,778,660.
- The Microsoft CPU-only runtime exercised CPU fallback from a WebGPU-first offer for BiRefNet and DA3. The lx-ai release suites passed 439/439 tests at one worker and 439/439 at eight, including the pinned CPU package extraction. The lx-app and lx-pipe release check passed with AI denoise enabled.
- Before and after SHA-256 matched for the developed Sony RGB inputs and the separate portrait. The harness used the Part 4 copies at 1613 × 1080 Fit and 3872 × 2592 full. GreyCard 0.14.1 is the model oracle. The darktable bridge and source photo files were left in place.

### Commands

Run offscreen. Copy the four registered model directories from the approved store into `$d/models` before rerunning. The task-local store holds provider records and scratch data.

~~~powershell
$d = $env:CARGO_TARGET_DIR
$env:CARGO_BUILD_JOBS = '4'
$rt = "$d/stage/lx-ai/release/onnxruntime.dll"
$env:LUMINEXIS_ORT_DYLIB = $rt
$env:GREYCARD_ORT_DYLIB = $rt
$env:PATH = "$(Split-Path $rt);$env:PATH"
& "$d/msvc1452.cmd" cargo build --offline --locked --release --manifest-path "$d/check/Cargo.toml"
$cases = foreach ($model in 'birefnet-webgpu','da3','sam3') {
    foreach ($size in 'fit','full') { "$model-bayer-$size" }
}
foreach ($workers in '8','1') {
    & "$d/check/run.ps1" -Runtime $rt -Mode webgpu -Workers $workers -Repeats 3 -Only $cases
    & "$d/check/run.ps1" -Runtime $rt -Mode sam-hybrid -Workers $workers -Repeats 1 -Only @('sam3-bayer-fit','sam3-bayer-full')
}
& "$d/check/run.ps1" -Runtime $rt -Mode cpu-webgpu -Workers 8 -Repeats 1 -Internal -Only @('da3-bayer-fit','da3-bayer-full')
& C:/msys64/ucrt64/bin/python.exe "$d/part5/count-exact.py"
& "$d/part5/run-gates.ps1"
& "$d/part5/prepare-subject.ps1"
& C:/msys64/ucrt64/bin/python.exe "$d/part5/promote-sums.py"
& "$d/part5/run-subject-sums.ps1"
$env:LUMINEXIS_REQUIRE_ORT = '1'
$env:LUMINEXIS_ORT_NUPKG = 'C:/Dev/LUMINEXIS_data/models/_extras-misparsed/microsoft.ml.onnxruntime.1.28.0.nupkg'
foreach ($workers in '1','8') {
    $env:RAYON_NUM_THREADS = $workers
    & "$d/msvc1452.cmd" cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-ai -- --include-ignored
}
& "$d/msvc1452.cmd" cargo check --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-app -p lx-pipe --features lx-pipe/ai-denoise
~~~

### Fit and full speed

Wall seconds after warm-up on a shared RTX 4090 host. Each cell reports GreyCard / lx-ai. WebGPU medians use three alternating pairs and include image preparation and model postprocessing. SAM 3 includes one encoding and three decodes. The editor row compares the CPU reference to CPU encoding plus WebGPU decoding and uses one measured pair. Session loading and photo decoding are outside the timed interval.

| Model and provider | Fit, 1 worker | Full, 1 worker | Fit, 8 workers | Full, 8 workers |
|---|---:|---:|---:|---:|
| BiRefNet rewrite, WebGPU | 0.963 / 0.719 | 2.077 / 2.202 | 0.500 / 0.471 | 1.809 / 2.127 |
| DA3, WebGPU | 0.446 / 0.293 | 1.401 / 1.246 | 0.317 / 0.384 | 0.564 / 0.563 |
| SAM 3, all WebGPU diagnostic | 3.135 / 2.274 | 3.132 / 2.974 | 1.202 / 1.382 | 1.631 / 1.955 |
| SAM 3, GreyCard CPU / editor configuration | SAM_SPEED |

The direct DA3 eight-worker pairs took 3.394 / 0.615 at Fit and 3.731 / 1.375 at full seconds (CPU / GPU). Other builds and inference shared the machine during some samples.

## Remaining items

- **BiRefNet real-image CPU/WebGPU agreement.** The stock original is blocked by storage bindings. The shipped rewrite matches GreyCard’s GPU bit patterns and passes its default disc gate. On the Sony develop, its CPU/WebGPU metrics exceed both bounds. Widening the sum chains leaves the discrepancy. Locating the residual requires intermediate comparison across the FP16 backbone and deformable sampling path.
- **SAM 3 encoder on WebGPU.** The FP16 encoder exceeds the original presence or query-score tolerances on the tested images. SAM_BLOCKER
- **Speed across all configurations.** Some paired medians exceed GreyCard’s. A dedicated timing run is needed to separate runtime and postprocessing costs from shared-host variance. Darktable has no equivalent model for this comparison.
- **Historical open items.** The editor still needs RAW denoise model selection. LaMa, both RORem variants and learned highlight fill need approved weights. Publishing AI layers across the native pipe still needs ROI traversal and render-generation cache integration.

## Artifact retention

ARTIFACT_SIZE

## Proposed STATUS row

| AI masks and RAW denoise | Subject, Background and Depth prefer WebGPU on Windows x64 with CPU fallback. People masks use a CPU encoder and a WebGPU-first decoder. | BiRefNet and DA3 match GreyCard on WebGPU at Fit and full resolution. SAM 3’s encoder still exceeds its GPU reference tolerance. | [P5-31 verification and timings](tasks/P5-31-result.md) |

## Proposed README text

Local AI tools cover subject, background, sky, object, people and depth-range masks. Subject, background, depth, object and sky prefer WebGPU on Windows x64 when their models warm up successfully, with CPU fallback. People masks use CPU image encoding and a WebGPU-first decoder. Local RAW AI denoise supports Fast, Balanced and Best tiers for Bayer and X-Trans.
