# P7-05 Native pipeline, part 4

**Partial.** The offscreen CPU pipeline matches **40/40** unmasked and
**8/8** drawn-mask Fit and full frames at each of one and eight workers
against the shipped darktable 5.6.2 one-worker reference. The offscreen
GPU route rendered the same 48 cases. Its packed output met the
`1e-5` absolute ceiling in **16/40** unmasked cases and **4/8** drawn-mask
cases. Production Develop, Export and Mixer Auto use the existing routes.

## What is done

- The CPU probe executes history-ordered exposure, toneequal,
  channelmixerrgb, colorequal, colorbalancergb, shadhi, and the selected
  Sigmoid or AgX with their serialized parameters. The suffix also accepts
  sharpen, rgbcurve, Filmic RGB and basecurve history. The 40-frame gate
  exercises Sigmoid and AgX. The four additional branches have no new frame
  qualification in this slice.
- Toneequal uses the original sensor extent and one virtual reference
  chunk for the shipped packed/scalar tail selection. Colorequal commits
  the gamut LUT in the shipped one-thread accumulation order. Existing
  fixture entry points retain their original reference settings. At full
  size, finalscale requests working RGB even when the preceding shadhi
  produced Lab. Fit passes that Lab directly to colorout.
- Native RCD explicitly starts with +0 in lane 4. In the supported
  unmasked Bayer path, exposure and toneequal have no cross-lane
  dependence on the fourth word. Camera-matrix colorin discards it.
  Deliberately seeding the shipped fourth lane changed packed exposure
  on **20/20** full frames and packed toneequal on **12/12** edited full
  frames, while preserving packed colorin and colorout on **20/20** full
  frames. The seed replay preserved **40/40** canonical unmasked frames
  and **8/8** drawn-mask frames. The stage trace retains the upstream packed
  difference. [Port dossier](../ports/native-pipeline.md#visibility-of-the-unwritten-demosaic-lane)
- `tools/p705_circle_mask.xmp` adds a drawn exposure case for all four
  photos at both sizes. The CPU route uses P4-96 history masks and
  transports normalized form coordinates from the original sensor
  through rawprepare's left and top offsets. The GPU graph uses the
  same registration for stored exposure masks.
- `LX_PIPELINE=native-gpu` enables the offscreen raw graph with
  GPU rawprepare, temperature, opposed highlights, RCD, and the selected
  working-color stages. Export-type Fit uses full RCD at the requested
  input ROI before resampling. GPU colorin converts Lab to working
  Rec.2020 before channelmixerrgb. The graph bypasses disabled Sigmoid
  for AgX and returns float Rec.2020 without display gamma. History-driven
  GPU exposure masks currently use P4-96's CPU mask and blend path with
  readback and upload at the exposure boundary.

## Verification

- The canonical 40-frame matrix is four Bayer photos × five histories
  (stock, tone, mixer, AgX and reset) × two sizes. At eight workers the
  native CPU capture matched **40/40** dimensions and packed BLAKE3
  digests. At one worker it matched **40/40** when the last photo's
  completed retry was combined with the first capture. Its overlapping
  Z6 II records matched the retry.
- A one-thread shipped oracle replay of the drawn exposure XMP returned
  eight frames. Native CPU matched **8/8** at both worker counts. Coverage
  includes sensors with and without a rawprepare offset.
- The GPU frame comparator used the saved one-thread oracle float words
  and checked every lane at its existing `1e-5` absolute ceiling. In the
  unmasked matrix the D750 passed **10/10** and Canon passed **6/10**
  (stock, reset and tone at both sizes). Leica and Z6 II exceeded the
  ceiling on all ten frames each. The largest unmasked error was
  **0.0110477805**, in full-size Leica blue. Canon's four remaining
  mixer and AgX errors were between **1.26e-5** and **2.11e-5**. In the
  drawn-mask matrix Canon and D750 passed both sizes. Leica and Z6 II
  exceeded the ceiling at both sizes, with a maximum of **0.014030814**
  on full-size Leica blue. GPU returned hashes were identical at one and
  eight workers on the original **40/40** cases. The final rebuilt app
  reproduced **10/10** Canon GPU frame digests.
- Toneequal standalone tests passed **11/11** and colorequal standalone
  tests passed **3/3** at both one and eight workers. The two native
  mask-layer tests passed, and all three toneequal GPU tests passed,
  including the existing full-frame timing test. The 22 toneequal
  GPU fixtures retained zero maximum absolute and ULP error. The offscreen
  pipe unit suite passed **29/29** and the Mixer Auto release tests passed
  **2/2**, including its native graph checkpoint test.
- Source photos and the sidecar were SHA-256 checked before and after
  their capture runs. The GPU comparator also verified saved oracle
  frame SHA-256 before and after comparison. The separate oracle shim
  used S4 `libdarktable.dll` SHA-256
  `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`.
  The shared bridge remained at SHA-256
  `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d`.
- Two one-worker matrix attempts hit the harness's 590-second cutoff
  under concurrent diagnostics. The harness terminated both and verified
  the source snapshots in its cleanup. A separate Z6 II retry completed
  in 170 seconds and closed the 40-frame CPU gate. Cargo also encountered a
  Windows executable lock at
  `C:/Dev/LUMINEXIS-bf5/target/p705/build/debug/lx-app.exe`.
  After the capture released that path the build succeeded. Subsequent
  captures used copies under `target/p705` so Cargo could relink.

### Reproduction

Use the saved canonical `target/p705/oracle/smoke-1` reference or capture
it at one darktable thread with `p705_oracle.py`. Use fresh output names.
The fragment below runs the CPU gates and the GPU tolerance comparison.

```powershell
$py = 'C:/msys64/ucrt64/bin/python.exe'
$env:CARGO_BUILD_JOBS = '4'
$env:QT_QPA_PLATFORM = 'offscreen'
$o = 'target/p705/oracle'
$b = 'target/p705/build'
$photos = 'bench/work/corpus'
$opts = @('lx-op-demosaic-rcd','lx-op-finalscale','lx-op-colorin','lx-op-colorout',
          'lx-op-exposure','lx-op-channelmixerrgb','lx-op-sigmoid','sha2',
          'lx-op-toneequal','lx-op-colorequal','lx-op-colorbalancergb','lx-op-shadhi',
          'lx-op-agx','lx-bilateral-grid','lx-op-rgbcurve','lx-op-basecurve',
          'lx-op-filmicrgb','lx-op-sharpen') |
  ForEach-Object { '--config'; "profile.dev.package.$_.opt-level=3" }
cargo build --offline --locked --manifest-path luminexis/Cargo.toml --target-dir $b @opts -p lx-app
$app = 'target/p705/part4-repro.exe'
Copy-Item "$b/debug/lx-app.exe" $app
$unused = "$o/unused-native-runtime"

& $py -B tools/p705_oracle.py --runtime-name runtime-part4 build
& $py -B tools/p705_oracle.py --runtime-name runtime-part4 capture repro-seeded 1 $photos --jobs 2 --trace --detail --seed-demosaic
& $py -B tools/p705_oracle.py --runtime-name runtime-part4 capture repro-mask 1 $photos --jobs 2 --xmp tools/p705_circle_mask.xmp --save
& $py -B tools/p705_oracle.py --runtime-name runtime-part4 capture repro-mask-seeded 1 $photos --jobs 2 --xmp tools/p705_circle_mask.xmp --trace --detail --seed-demosaic
foreach ($w in 1,8) {
  & $py -B tools/p705_probe.py $app $unused "$o/repro-cpu-$w" $photos --backend native --workers $w --edited-frames --per-photo
  $captures = @(Get-ChildItem "$o/repro-cpu-$w" -Recurse -Filter capture.tsv | ForEach-Object FullName)
  & $py -B tools/p705_oracle.py check-frames "$o/smoke-1" @captures
  $env:LX_PIPELINE_PROBE_XMP = (Resolve-Path tools/p705_circle_mask.xmp).Path
  & $py -B tools/p705_probe.py $app $unused "$o/repro-mask-$w" $photos --backend native --workers $w
  & $py -B tools/p705_oracle.py check-frames "$o/repro-mask" "$o/repro-mask-$w/native-$w/capture.tsv"
  Remove-Item Env:LX_PIPELINE_PROBE_XMP
}

rustc --edition 2024 -O tools/p705_compare_frames.rs -o target/p705/p705_compare_frames.exe
$env:LX_PIPELINE_PROBE_SAVE_FRAMES = (New-Item -ItemType Directory "$o/repro-gpu-f32").FullName
& $py -B tools/p705_probe.py $app $unused "$o/repro-gpu" $photos --backend native-gpu --workers 8 --edited-frames
& $py -B tools/p705_oracle.py check-gpu "$o/smoke-1" "$o/repro-gpu/native-gpu-8/capture.tsv" "$o/repro-gpu-f32" target/p705/p705_compare_frames.exe
Remove-Item Env:LX_PIPELINE_PROBE_SAVE_FRAMES
& $py -B tools/p705_probe.py $app $unused "$o/repro-gpu-warm" $photos --backend native-gpu --workers 8 --warm-frames
& $py -B tools/p705_probe.py $app $unused "$o/repro-cpu-warm" $photos --backend native --workers 8 --warm-frames

foreach ($w in 1,8) {
  $env:LX_THREADS = "$w"
  cargo test --offline --locked --release --manifest-path ports/lx-op-toneequal/Cargo.toml --target-dir target/p705/port-tests -- --test-threads=1
  cargo test --offline --locked --release --manifest-path ports/lx-op-colorequal/Cargo.toml --target-dir target/p705/port-tests -- --test-threads=1
}
cargo test --offline --locked --manifest-path luminexis/Cargo.toml --target-dir $b -p lx-pipe --test native_mask_layers --test toneequal_twin -- --include-ignored --nocapture --test-threads=1
cargo test --offline --locked --manifest-path luminexis/Cargo.toml --target-dir $b -p lx-pipe --lib -- --include-ignored --test-threads=1
cargo test --offline --locked --manifest-path luminexis/Cargo.toml --target-dir $b -p lx-app --lib mixer_auto::tests -- --test-threads=1
```

## Speed

Median milliseconds across four stock photos, Fit bounds 1600 × 1600.
The app timer starts after source load and stops before hashing, file
writes or comparison. GPU timings include upload and float readback
on the RTX 4090 Vulkan device. The first photo also starts lazy GPU
pipeline compilation. The darktable reference rows are the part 3
captures of the same workload. Darktable retains the Fit cache on the
repeat, while the native probes reprocess the frame.

| Path | Workers | First Fit | First full | Repeated Fit | Repeated full |
| --- | ---: | ---: | ---: | ---: | ---: |
| Darktable CPU | 1 | 1,516.469 | 4,780.456 | 19.178 | 4,729.849 |
| Darktable CPU | 8 | 502.985 | 1,319.721 | 17.683 | 1,270.298 |
| Darktable OpenCL | 8 | 482.771 | 674.986 | 16.028 | 655.262 |
| Native CPU | 8 | 1,535.757 | 5,450.956 | 1,490.572 | 5,574.089 |
| Native GPU | 8 | 318.750 | 592.193 | 299.667 | 478.140 |

The Vulkan medians were approximately **34% lower at Fit** and **12%
lower at full** for first stock renders. Cold first-photo Canon Fit
took **1,863.771 ms**, including lazy pipeline compilation. The GPU
performance qualification remains open because the frame parity gate
fails and repeated Fit remains slower.

## Remaining items and blockers

- **GPU parity and promotion.** Leica and Z6 II exceed the ceiling
  even on stock frames, before semantic edits are necessary. Compare
  their GPU rawprepare, opposed highlights, RCD and colorin planes against
  the matched CPU stages to locate the upstream residual. Canon also
  needs a color equalizer stage comparison for the mixer and AgX
  histories. The drawn-mask result has the same camera split. Broader
  masked edits need draws, parametric channels and raster reuse in the
  RAW frame matrix, with device-side exposure blending to remove the
  history path's readback and upload.
- **Lens and broader CPU/GPU coverage.** Lens remains outside the
  supported Develop probe histories. It needs per-image Lensfun database
  and embedded calibration inputs, plus the reverse lens ROI propagated
  to demosaic on Fit. Native sharpen needs an ordered Lab checkpoint
  before colorequal on GPU. Edited rgbcurve, Filmic RGB, basecurve and
  sharpen need their own packed frame comparisons. Crop, orientation,
  non-Bayer input, embedded ICCs, GainMaps and the full 106-source stock
  corpus still need qualification.
- **Export.** The exporter still needs a native high-quality request with
  export-local exposure bias, finalscale ROI and upscaling, profile
  and encoder handoff, and the existing 630-pair export gate. No encoded
  pairs were compared in part 4.
- **Mixer Auto editor.** The native graph already exposes the pre-mixer
  checkpoint. The editor still needs a worker-owned, qualified native
  render session to provide that checkpoint for the current document
  revision and preserve manual overrides and stale-result rejection.

## Proposed STATUS row

| P7-05 | Native pipeline, preview and full render | Partial | Native CPU matches 40 unmasked and eight drawn-mask Bayer frames at one and eight workers. The offscreen GPU graph meets the first-render median speed target, with GPU frame parity, lens, Export and Mixer Auto editor integration open. |

## Proposed README text

The offscreen `lx-app --pipeline-probe` command offers native Bayer
previews in linear Rec.2020. `LX_PIPELINE=native` selects the CPU
reference for stock, tone, mixer, AgX, reset and drawn exposure-mask
frames. `LX_PIPELINE=native-gpu` selects the experimental Vulkan route.
Develop and Export use the existing darktable path.
