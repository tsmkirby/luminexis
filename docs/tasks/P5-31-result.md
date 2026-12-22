# P5-31 result

## Part 5 GPU masks and denoise

On Windows x64, Subject, Background, Depth and People prefer WebGPU with CPU fallback. People uses GreyCard’s SAM 3 loader, which opens the image encoder and the decoder on the same provider list. Develop has a measured AI denoise entry for the six Bayer and X-Trans tiers. That entry offers WebGPU first, falls back to the CPU, and can hand the camera RGB to the native GPU pipe. The Develop worker files were left unchanged.

### BiRefNet subject and background

The original graph has 50 wide decoder splits, 33 with 32 outputs and 17 with 16. The failing node, `/decoder/Split_33`, needs 17 simultaneous storage bindings. Dawn reports a device limit of 16 on this path for both D3D12 and Vulkan. wgpu on the same RTX 4090 reports 262144 storage buffers per shader stage on DX12 and 524288 on Vulkan. ORT already requests the adapter-reported binding count. Raising the limit through ORT is not available. GreyCard’s shipped rewrite replaces those splits with slices, rewrites 20 four-way sums as 60 adds, and moves the integer cast after the safe part of the deformable-convolution index chain. GreyCard’s `tools/ai/birefnet_webgpu.py` documents the index-chain proof and the extra FP16 rounding in the sum replacements. [ORT 1.28 WebGPU device setup](https://github.com/microsoft/onnxruntime/blob/rel-1.28.0/onnxruntime/core/providers/webgpu/webgpu_context.cc#L605-L621)

The editor uses the published rewrite unchanged. Matte and guided output matched GreyCard bit for bit on WebGPU at both sizes and worker counts. On the disc from `tests/models.rs`, the GPU matte averaged 0.9999999 inside and 0.00000707 outside, satisfying the >0.7 and <0.2 bounds. The CPU original and rewrite matched exactly on that disc. The cross-provider mean was 8.36e-5, with 6.01e-5 of pixels switching sides at 0.5. Both meet the <0.003 and <0.002 limits. On the Sony develop, GreyCard’s own CPU original versus WebGPU rewrite means were 0.010415 and 0.006225 at Fit and full, and flip fractions were 0.012045 and 0.006691. lx-ai’s GPU matte matched GreyCard’s GPU matte with zero differing bits, so the Sony gap is GreyCard’s shipped FP16 path.

A graph ablation widened all 20 deformable-convolution summations to FP32 with one final cast to FP16. Widening left the Sony discrepancy in place. Assigning the rewritten adds to CPU also gave the stock logits bit for bit. The add-chain rounding alone does not account for the Sony discrepancy.

### Depth Anything 3

The editor and Part 4 benchmark passed the render dimensions to `Depth::load`. The loader expects the model input dimensions for its zero-tensor warm-up. It consequently attempted attention at 1613 × 1080 and 3872 × 2592, while normal inference downsizes both to 504 × 336. At oversized dimensions the D3D12 path reported device removal in `/backbone/blocks.0/attn/MatMul_1`. Sizing the warm-up like inference reduces the attention sequence and its quadratic working set. Both sizes now warm and run on the RTX 4090 using the pinned D3D12 runtime.

Canonical depth, sky score and guided depth matched GreyCard bit for bit. In the CPU/WebGPU comparison, the canonical maxima were 1.24e-5 and 6.97e-6 at Fit and full. Mean normalized-map deltas were 6.19e-7 and 4.23e-7. Spearman correlation exceeded 0.99999999998 on both inputs. Guided depth max deltas were 3.98e-5 and 4.85e-5. GreyCard’s Torch-reference tests require <0.02 canonical error relative to depth range, <0.001 normalized-map mean error, and >0.98 rank correlation. The separate comparison on the Sony develop satisfies those bounds against the local CPU reference.

### SAM 3

GreyCard’s `tests/sam3.rs` compares presence, query scores and masks with the Python reference at 1e-3 on the CPU and 2e-2 on WebGPU, and requires the count over the cut to match exactly. GreyCard loads both graphs on the same provider list and ships that path on WebGPU.

The all-WebGPU path matches GreyCard on both sizes, including every returned query mask, with zero differing bit patterns. GreyCard’s own CPU versus WebGPU comparison on the Sony Fit input moved face presence by 0.020675, past 2e-2. Fit person and hair stayed within 2e-2. Full-resolution person, face and hair stayed within 2e-2. On the 512 × 600 Grace Hopper portrait, GreyCard’s face and hair score maxima reached 0.03458 and 0.06055. Counts over the cut agreed throughout. Dawn Vulkan produced the same GPU hashes and the same CPU-versus-GPU deltas as D3D12. The drift is the FP16 encoder. The People tool now uses this GreyCard WebGPU path. The Microsoft CPU-only runtime selected CPU for both SAM 3 sessions from the same WebGPU-first offer.

### AI denoise

`lx_app::ai_denoise` loads a registered tier through `Denoiser::from_store`, runs `run_prepared`, and can call `GpuPipe::set_native_ai_denoise`. lx-app enables the `lx-pipe` `ai-denoise` feature. The ignored test `six_tiers_run_on_the_develop_entry_at_fit_and_full` ran all six tiers at Fit and full on WebGPU. Each camera-RGB hash matched GreyCard’s WebGPU hash. CPU/WebGPU maxima stayed at or below 4.17e-6, inside the 1e-5 linear perceptual bound. The CPU-only runtime selected CPU for Bayer Fast from the WebGPU-first offer.

## Verification

- The strict WebGPU matrix passed six mask model-and-size pairs at each of one and eight Rayon workers. Three alternating warmed pairs per case compared 102,882,498 finite f32 values with zero differing bit patterns on the latest eight-worker rerun, and the same count at one worker.
- The six denoise tiers matched GreyCard bit for bit on WebGPU at Fit and full, at one and eight workers, three pairs each. The Develop entry reproduced those hashes.
- The Microsoft CPU-only runtime exercised CPU fallback from a WebGPU-first offer for BiRefNet, DA3, SAM 3 and Bayer Fast denoise.
- The lx-ai release suites passed 439/439 tests at one worker and 439/439 at eight, including the pinned CPU package extraction.
- Before and after SHA-256 matched for the developed Sony RGB inputs, the RAW mosaics and the portrait. Fit RGB is 1613 × 1080. Full RGB is 3872 × 2592. Bayer RAW Fit is 1607 × 1080. X-Trans RAW Fit is 1469 × 1080. GreyCard 0.14.1 is the model oracle. The darktable bridge and source photo files were left in place.

### Commands

Run offscreen. Copy the registered model directories from the approved store into `$d/models` before rerunning. The task-local store holds provider records and scratch data.

~~~powershell
$d = $env:CARGO_TARGET_DIR
$env:CARGO_BUILD_JOBS = '4'
$rt = "$d/stage/lx-ai/release/onnxruntime.dll"
$env:LUMINEXIS_ORT_DYLIB = $rt
$env:GREYCARD_ORT_DYLIB = $rt
$env:PATH = "$(Split-Path $rt);$env:PATH"
& "$d/msvc1452.cmd" cargo build --offline --locked --release --manifest-path "$d/check/Cargo.toml"
$masks = foreach ($model in 'birefnet-webgpu','da3','sam3') {
    foreach ($size in 'fit','full') { "$model-bayer-$size" }
}
$denoise = foreach ($tier in 'fast','balanced','best') {
    foreach ($mosaic in 'bayer','xtrans') {
        foreach ($size in 'fit','full') { "denoise-$tier-$mosaic-$size" }
    }
}
foreach ($workers in '8','1') {
    & "$d/check/run.ps1" -Runtime $rt -Mode webgpu -Workers $workers -Repeats 3 -Only $masks
    & "$d/check/run.ps1" -Runtime $rt -Mode webgpu -Workers $workers -Repeats 3 -Only $denoise
}
& "$d/check/run.ps1" -Runtime $rt -Mode cpu-webgpu -Workers 8 -Repeats 1 -Internal -Only @($masks + $denoise | Where-Object { $_ -like 'da3*' -or $_ -like 'denoise*' })
& "$d/release/p531-part5b.exe" all
& "$d/release/p531-sam-gate.exe" p5-subject
& "$d/release/p531-sam-gate.exe" p5-depth
& "$d/release/p531-sam-gate.exe" p5-sam3
& "$d/release/p531-sam-gate.exe" p5-denoise
$env:LUMINEXIS_ORT_DYLIB = 'C:/Dev/LUMINEXIS_data/runtime/onnxruntime-1.28.0-cpu-windows-x64/onnxruntime.dll'
foreach ($mode in 'p5-subject-fallback','p5-depth-fallback','p5-sam3-fallback','p5-denoise-fallback') {
    & "$d/release/p531-sam-gate.exe" $mode
}
$env:LUMINEXIS_ORT_DYLIB = $rt
$env:LUMINEXIS_REQUIRE_ORT = '1'
$env:LUMINEXIS_ORT_NUPKG = 'C:/Dev/LUMINEXIS_data/models/_extras-misparsed/microsoft.ml.onnxruntime.1.28.0.nupkg'
foreach ($workers in '1','8') {
    $env:RAYON_NUM_THREADS = $workers
    & "$d/msvc1452.cmd" cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-ai -- --include-ignored
}
$env:RAYON_NUM_THREADS = '8'
& "$d/msvc1452.cmd" cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-app --test ai_denoise -- --ignored --nocapture
~~~

### Fit and full speed

Wall seconds after warm-up on a shared RTX 4090 host. Each cell reports GreyCard / lx-ai. WebGPU medians use three alternating pairs and include image preparation and model postprocessing. SAM 3 includes one encoding and three decodes. Session loading and photo decoding are outside the timed interval. Darktable has no equivalent model for this comparison.

| Model and provider | Fit, 1 worker | Full, 1 worker | Fit, 8 workers | Full, 8 workers |
|---|---:|---:|---:|---:|
| BiRefNet rewrite, WebGPU | 0.319 / 0.321 | 0.688 / 0.668 | 0.246 / 0.255 | 0.357 / 0.326 |
| DA3, WebGPU | 0.136 / 0.127 | 0.544 / 0.521 | 0.094 / 0.089 | 0.282 / 0.240 |
| SAM 3, WebGPU | 0.887 / 0.882 | 0.934 / 0.926 | 0.756 / 0.806 | 0.776 / 0.760 |
| Bayer Fast, WebGPU | 0.282 / 0.270 | 0.723 / 0.697 | 0.255 / 0.249 | 0.679 / 0.665 |
| Bayer Balanced, WebGPU | 0.439 / 0.460 | 1.298 / 1.203 | 0.396 / 0.388 | 1.248 / 1.217 |
| Bayer Best, WebGPU | 0.604 / 0.581 | 1.703 / 1.691 | 0.547 / 0.542 | 1.719 / 1.713 |
| X-Trans Fast, WebGPU | 0.297 / 0.290 | 1.100 / 1.148 | 0.242 / 0.239 | 1.036 / 1.001 |
| X-Trans Balanced, WebGPU | 0.481 / 0.483 | 1.922 / 1.802 | 0.433 / 0.435 | 1.703 / 1.723 |
| X-Trans Best, WebGPU | 0.725 / 0.728 | 2.808 / 2.820 | 0.665 / 0.663 | 2.546 / 2.469 |

The Develop denoise entry, one timed run after warm-up at eight workers, took 0.252 / 0.734 s for Bayer Fast Fit / full, 0.478 / 1.396 s for Bayer Balanced, 0.716 / 2.765 s for Bayer Best, 0.308 / 1.144 s for X-Trans Fast, 0.523 / 1.968 s for X-Trans Balanced and 0.809 / 2.767 s for X-Trans Best.

## Remaining items

- **BiRefNet original graph on WebGPU.** Dawn still reports 16 storage buffers per shader stage on D3D12 and Vulkan, so `/decoder/Split_33` cannot bind 17 outputs. The shipped rewrite is the GPU path and matches GreyCard bit for bit.
- **BiRefNet real-image CPU/WebGPU agreement.** GreyCard’s own Sony develop exceeds the disc mean and flip bounds. lx-ai matches GreyCard’s GPU bits. Locating the residual requires intermediate comparison across the FP16 backbone and deformable sampling path.
- **SAM 3 CPU versus WebGPU.** GreyCard’s FP16 encoder exceeds 2e-2 versus its own CPU on Fit face presence and on portrait face and hair scores. Counts over the cut match. lx-ai matches GreyCard’s WebGPU bits. Closing the CPU gap would mean changing GreyCard’s shipped encoder arithmetic.
- **Develop worker dispatch for AI denoise.** The measured entry and pipe hook are in place. Calling them from Develop requires `lx-app/src/worker/*.rs`, which another job owns.
- **Speed across all configurations.** Some paired medians exceed GreyCard’s, including SAM 3 Fit at eight workers (0.756 / 0.806 s) and several denoise cells. Shared-host variance remains. Darktable has no equivalent model.
- **Historical open items.** LaMa, both RORem variants and learned highlight fill need approved weights. Publishing AI layers across the native pipe still needs ROI traversal and render-generation cache integration.

## Artifact retention

The cargo target directory `D:\Dev-temp\luminexis\P5-31\target` is 9.06 GB after deleting the wgpu limits scratch build and the Part 5 ablation scratch tree. Models, fixtures, staged runtime and comparison logs remain there.

## Proposed STATUS row

| AI masks and RAW denoise | Subject, Background, Depth and People prefer WebGPU on Windows x64 with CPU fallback. Develop has a WebGPU-first AI denoise entry for the six Bayer and X-Trans tiers. | BiRefNet rewrite, DA3, SAM 3 and all six denoise tiers match GreyCard on WebGPU at Fit and full resolution. The original BiRefNet graph remains blocked by Dawn’s 16-buffer limit. Develop worker dispatch for denoise is still open. | [P5-31 verification and timings](tasks/P5-31-result.md) |

## Proposed README text

Local AI tools cover subject, background, sky, object, people and depth-range masks. Subject, background, depth, object, sky and people prefer WebGPU on Windows x64 when their models warm up successfully, with CPU fallback. Local RAW AI denoise supports Fast, Balanced and Best tiers for Bayer and X-Trans, and prefers WebGPU on Windows x64 with CPU fallback.
