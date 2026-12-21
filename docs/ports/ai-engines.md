# P5-31 GreyCard AI source dossier

Source tree is the local GreyCard snapshot in the main checkout at
`C:/Dev/LUMINEXIS/spikes/s5_greycard/src`. The worktree omits that ignored
checkout. Paths below are relative to the upstream `crates/greycard-ai/src`
unless they name another crate.

- `registry.rs:70–123,783–855` defines model layout, licence notes, advertised
  models and tier/mosaic resolution. `store.rs:445–674` resolves local files,
  stages resumable requests, verifies SHA-256 and stores the notice.
  `whole.rs:21–107` stages complete sets for fetch jobs. The registry records
  external ONNX data by exact filename. RORem's optional fast variant shares
  the base model directory and owns a separate variant notice.
- `runtime.rs:70–150` orders optional CUDA, Core ML on macOS, WebGPU, then CPU.
  `runtime/dylib.rs:254–418` selects a dynamic library, including Windows
  processor checks and Microsoft CPU-only packages. Runtime session builders
  bind model shapes, warm runs and keep per-model provider decisions.
- `subject.rs:103–162` selects and runs the BiRefNet graph. `image.rs:13–65,
  162–223` contains the input layout and mask interpolation. `sky.rs:137–216,
  232–295,369–603` prepares EoMT's letterbox and resolves panoptic labels.
  `matte.rs:587` uses full-frame linear Rec.2020 RGB for edge recovery.
  `landscape.rs:241–489` maps queries into selectable groups and refines them.
- `sam.rs:50–216` keeps the image embedding separate from click/box prompt
  inference. `sam3.rs:853–1055,1766–1895` reuses image/crop encodings, searches
  people and resolves parts. `depth.rs:86–178,194–424,449–530` sizes model
  input to patch multiples, derives a near-to-far normalized plane from
  metric depth and sky scores, and upsamples under a luma guide.
- `denoise.rs:49–326,762–815,867–1133,1166–1328,1727–1766` selects the graph
  for the Bayer or X-Trans layout, runs tiled variance-stabilized samples and
  reconstructs camera RGB. The defaults are a 1024-pixel Bayer core with
  96-pixel context, a 512-pixel small core, and X-Trans alignment in 48-pixel
  steps. `greycard-core/src/develop/denoise.rs:763–885` defines the f32
  transform and inverse. `greycard-core/src/develop/noise.rs:132–256` handles
  frame-measured shot/read noise at the normalized, pre-white-balance RAW tap.
- The comparison gate uses the same ONNX files, provider, input values and
  dimensions in both engines. Compare f32 bits for mask weights and camera
  RGB at one and eight Rayon workers. Time warmed runs on each provider and
  report any separate session initialization costs. Upstream test tolerances
  remain unchanged. Darktable profiled denoise keeps its own oracle.
