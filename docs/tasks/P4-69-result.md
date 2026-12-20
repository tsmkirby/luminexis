# P4-69 result (in progress)

## Source and dependency audit

- Cached moxcms versions: 0.8.1 and 0.8.2. Selected 0.8.2 for evaluation. Neither a changelog nor a release history is packaged with 0.8.2; README and source are the local evidence.
- Default features enable LUTs and SSE/AVX/NEON acceleration. Optional features include `any_to_any`, `options` (tetrahedral interpolation), and `extended_range` (matrix-shaper floating point).
- ICC v2 mft1/mft2 and v4 mAB/mBA LUTs are parsed (profile.rs, tag.rs); AToB/BToA tags are selected by intent (transform.rs:1201–1214). Absolute and relative select the same colorimetric tag; absolute adaptation requires separate verification.
- The f32 API uses normalized values and describes its precision as 14-bit. RGB LUT transforms normally resample into a 33³ grid (conversions/lut_transforms.rs:620 onwards). `any_to_any` uses staged evaluation only when its analysis requires it. Interpolation options explicitly force linear interpolation for Lab/XYZ and scene-linear RGB, unlike the lcms2 default tetrahedral interpolation.
- BPC is unavailable: TransformOptions.black_point_compensation and the implementation in conversions/bpc.rs and lut_transforms.rs are commented out. No proofing transform API, gamut-check, or alarm-code API is exposed.
- The referenced C source root `spikes/s4_dt_build/src/src/iop` is missing in this worktree. The existing dossiers docs/ports/colorin.md and docs/ports/colorout.md were read; they are secondary evidence only. No other worktree was accessed.

Darktable requirements from the local dossiers:
- colorin: RGB(A) float → Lab(A) float, selected intent, optional normalization via a second transform and blue mapping. No late correction argument in the lcms2 blue-mapping path. Exact creation flags require the missing C source.
- colorout: cmsCreateProofingTransform, Lab v4 D50 input, TYPE_LabA_FLT → TYPE_RGBA_FLT (TYPE_XYZA_FLT for XYZ). Output intent selected by pipe; proof intent relative colorimetric. Proof profile serialized and reopened; SOFTPROOFING | NOCACHE | BLACKPOINTCOMPENSATION, plus GAMUTCHECK in gamut mode. No COPY_ALPHA flag. Gamut mode replaces negative RGB with [0,1,1,0]. Normal mode uses a two-profile transform. Recovery tries built-in sRGB.
- Proofing cannot be faithfully mirrored with the cached public moxcms API. An unqualified shipping substitution would silently change behavior.


## Reproducible gate (test-only)

The isolated test crate bench/p469_icc has moxcms, lcms2, lcms2-sys and lx-par as dev-dependencies only. The shipping crates and their locks are unchanged. Generated ICCs use lcms2 serialization of 16-bit CLUTs, v2.1 and v4.3, AToB0/BToA0, identity shapers and a cross-channel term. This exercises interpolation and absent-intent fallback. Each direction and intent uses 49³ = 117,649 samples. The test uses normalized Lab packing for moxcms and native Lab float for lcms2. Linear D50 XYZ scores input and captured output profile differences; synthetic RGB output coordinates are directly scored. Delta E is lcms2 CIEDE2000. These diagnostic comparisons use the ordinary two-profile lcms2 float transform and default flags; exact darktable input flags could not be verified without its C source.

Run from the worktree root with CARGO_BUILD_JOBS=8, LX_THREADS=8, LX_QUIET_CRASH=1 and CARGO_TARGET_DIR set to the worktree target directory.

    cargo test --offline --release --manifest-path bench/p469_icc/Cargo.toml -- --nocapture --test-threads=1

**Gate failed.** Baseline synthetic: 15/16 failed (14 construction errors, one numerical failure). Experimental fallback (explicitly fill missing intent tags with perceptual; use generic Lab with Lab PCS) constructed all 16 but 12 failed. The 24 captured output profile files each failed all four intents (96/96). These include built-in profiles captured from darktable, synthetic shapers and p434-proof-narrow tested as an ordinary output profile. The workaround is experimental and does not establish an accurate Lab transform for all profiles. Matrix-shaper results here test the forced ICC route only. Existing exact matrix routines remain separate.

No standalone ICC files were found in the runtime share tree. Corpus contains CR3, NEF and DNG files; no JPEG/TIFF or standalone camera/CMYK ICC files were found there. Existing capture ICC profiles were used, but fixture pixel arrays, CMYK, embedded RAW/JPEG previews, and the actual darktable proof transform were not fully gated.

The synthetic successful constructions were bit-pattern invariant between a direct transform and lx-par bands with LX_THREADS=8. Timings below are single-thread moxcms versus single-thread lcms2, excluding construction. They are diagnostic rather than darktable best-path benchmarks. No GPU twin was evaluated because correctness is the immediate blocker.

### Per-profile and intent measurements

```text
builtins-t15i0-lcms.profile.icc Perceptual: dE00=3.38620133 max_abs_xyz=0.03123891 pass=false
builtins-t15i0-lcms.profile.icc RelativeColorimetric: dE00=3.38620133 max_abs_xyz=0.03123891 pass=false
builtins-t15i0-lcms.profile.icc Saturation: dE00=3.38620133 max_abs_xyz=0.03123891 pass=false
builtins-t15i0-lcms.profile.icc AbsoluteColorimetric: dE00=3.38620133 max_abs_xyz=0.03123891 pass=false
builtins-t1i0-lcms.profile.icc Perceptual: dE00=2.85624359 max_abs_xyz=0.02441108 pass=false
builtins-t1i0-lcms.profile.icc RelativeColorimetric: dE00=2.85624359 max_abs_xyz=0.02441108 pass=false
builtins-t1i0-lcms.profile.icc Saturation: dE00=2.85624359 max_abs_xyz=0.02441108 pass=false
builtins-t1i0-lcms.profile.icc AbsoluteColorimetric: dE00=2.85624359 max_abs_xyz=0.02441108 pass=false
builtins-t20i0-lcms.profile.icc Perceptual: dE00=3.40083421 max_abs_xyz=0.02949142 pass=false
builtins-t20i0-lcms.profile.icc RelativeColorimetric: dE00=3.40083421 max_abs_xyz=0.02949142 pass=false
builtins-t20i0-lcms.profile.icc Saturation: dE00=3.40083421 max_abs_xyz=0.02949142 pass=false
builtins-t20i0-lcms.profile.icc AbsoluteColorimetric: dE00=3.40083421 max_abs_xyz=0.02949142 pass=false
builtins-t21i0-lcms.profile.icc Perceptual: dE00=12.20467874 max_abs_xyz=0.43640324 pass=false
builtins-t21i0-lcms.profile.icc RelativeColorimetric: dE00=12.20467874 max_abs_xyz=0.43640324 pass=false
builtins-t21i0-lcms.profile.icc Saturation: dE00=12.20467874 max_abs_xyz=0.43640324 pass=false
builtins-t21i0-lcms.profile.icc AbsoluteColorimetric: dE00=12.20467874 max_abs_xyz=0.43640324 pass=false
builtins-t22i0-lcms.profile.icc Perceptual: dE00=6.58714783 max_abs_xyz=0.06607886 pass=false
builtins-t22i0-lcms.profile.icc RelativeColorimetric: dE00=6.58714783 max_abs_xyz=0.06607886 pass=false
builtins-t22i0-lcms.profile.icc Saturation: dE00=6.58714783 max_abs_xyz=0.06607886 pass=false
builtins-t22i0-lcms.profile.icc AbsoluteColorimetric: dE00=6.58714783 max_abs_xyz=0.06607886 pass=false
builtins-t23i0-lcms.profile.icc Perceptual: dE00=5.01513338 max_abs_xyz=0.06574935 pass=false
builtins-t23i0-lcms.profile.icc RelativeColorimetric: dE00=5.01513338 max_abs_xyz=0.06574935 pass=false
builtins-t23i0-lcms.profile.icc Saturation: dE00=5.01513338 max_abs_xyz=0.06574935 pass=false
builtins-t23i0-lcms.profile.icc AbsoluteColorimetric: dE00=5.01513338 max_abs_xyz=0.06574935 pass=false
builtins-t24i0-lcms.profile.icc Perceptual: dE00=6.42478499 max_abs_xyz=0.03383264 pass=false
builtins-t24i0-lcms.profile.icc RelativeColorimetric: dE00=6.42478499 max_abs_xyz=0.03383264 pass=false
builtins-t24i0-lcms.profile.icc Saturation: dE00=6.42478499 max_abs_xyz=0.03383264 pass=false
builtins-t24i0-lcms.profile.icc AbsoluteColorimetric: dE00=6.42478499 max_abs_xyz=0.03383264 pass=false
builtins-t25i0-lcms.profile.icc Perceptual: dE00=2.69812953 max_abs_xyz=0.02810264 pass=false
builtins-t25i0-lcms.profile.icc RelativeColorimetric: dE00=2.69812953 max_abs_xyz=0.02810264 pass=false
builtins-t25i0-lcms.profile.icc Saturation: dE00=2.69812953 max_abs_xyz=0.02810264 pass=false
builtins-t25i0-lcms.profile.icc AbsoluteColorimetric: dE00=2.69812953 max_abs_xyz=0.02810264 pass=false
builtins-t26i0-lcms.profile.icc Perceptual: dE00=3.44489922 max_abs_xyz=0.02757311 pass=false
builtins-t26i0-lcms.profile.icc RelativeColorimetric: dE00=3.44489922 max_abs_xyz=0.02757311 pass=false
builtins-t26i0-lcms.profile.icc Saturation: dE00=3.44489922 max_abs_xyz=0.02757311 pass=false
builtins-t26i0-lcms.profile.icc AbsoluteColorimetric: dE00=3.44489922 max_abs_xyz=0.02757311 pass=false
builtins-t2i0-lcms.profile.icc Perceptual: dE00=6.66672555 max_abs_xyz=0.02297729 pass=false
builtins-t2i0-lcms.profile.icc RelativeColorimetric: dE00=6.66672555 max_abs_xyz=0.02297729 pass=false
builtins-t2i0-lcms.profile.icc Saturation: dE00=6.66672555 max_abs_xyz=0.02297729 pass=false
builtins-t2i0-lcms.profile.icc AbsoluteColorimetric: dE00=6.66672555 max_abs_xyz=0.02297729 pass=false
builtins-t3i0-lcms.profile.icc Perceptual: dE00=1.02646850 max_abs_xyz=0.01134360 pass=false
builtins-t3i0-lcms.profile.icc RelativeColorimetric: dE00=1.02646850 max_abs_xyz=0.01134360 pass=false
builtins-t3i0-lcms.profile.icc Saturation: dE00=1.02646850 max_abs_xyz=0.01134360 pass=false
builtins-t3i0-lcms.profile.icc AbsoluteColorimetric: dE00=1.02646850 max_abs_xyz=0.01134360 pass=false
builtins-t4i0-lcms.profile.icc Perceptual: dE00=5.00581138 max_abs_xyz=0.06700775 pass=false
builtins-t4i0-lcms.profile.icc RelativeColorimetric: dE00=5.00581138 max_abs_xyz=0.06700775 pass=false
builtins-t4i0-lcms.profile.icc Saturation: dE00=5.00581138 max_abs_xyz=0.06700775 pass=false
builtins-t4i0-lcms.profile.icc AbsoluteColorimetric: dE00=5.00581138 max_abs_xyz=0.06700775 pass=false
p434-proof-narrow.icc Perceptual: dE00=6.99740914 max_abs_xyz=0.06361157 pass=false
p434-proof-narrow.icc RelativeColorimetric: dE00=6.99740914 max_abs_xyz=0.06361157 pass=false
p434-proof-narrow.icc Saturation: dE00=6.99740914 max_abs_xyz=0.06361157 pass=false
p434-proof-narrow.icc AbsoluteColorimetric: dE00=6.99740914 max_abs_xyz=0.06361157 pass=false
p434-shaper-linear.icc Perceptual: dE00=1.02202129 max_abs_xyz=0.01134187 pass=false
p434-shaper-linear.icc RelativeColorimetric: dE00=1.02202129 max_abs_xyz=0.01134187 pass=false
p434-shaper-linear.icc Saturation: dE00=1.02202129 max_abs_xyz=0.01134187 pass=false
p434-shaper-linear.icc AbsoluteColorimetric: dE00=1.02202129 max_abs_xyz=0.01134187 pass=false
p434-shaper-mixed.icc Perceptual: dE00=3.25797019 max_abs_xyz=0.02956182 pass=false
p434-shaper-mixed.icc RelativeColorimetric: dE00=3.25797019 max_abs_xyz=0.02956182 pass=false
p434-shaper-mixed.icc Saturation: dE00=3.25797019 max_abs_xyz=0.02956182 pass=false
p434-shaper-mixed.icc AbsoluteColorimetric: dE00=3.25797019 max_abs_xyz=0.02956182 pass=false
synthetic-fit-partial.icc Perceptual: dE00=3.95906089 max_abs_xyz=0.02883869 pass=false
synthetic-fit-partial.icc RelativeColorimetric: dE00=3.95906089 max_abs_xyz=0.02883869 pass=false
synthetic-fit-partial.icc Saturation: dE00=3.95906089 max_abs_xyz=0.02883869 pass=false
synthetic-fit-partial.icc AbsoluteColorimetric: dE00=3.95906089 max_abs_xyz=0.02883869 pass=false
synthetic-mask-000.icc Perceptual: dE00=1.02202129 max_abs_xyz=0.01134187 pass=false
synthetic-mask-000.icc RelativeColorimetric: dE00=1.02202129 max_abs_xyz=0.01134187 pass=false
synthetic-mask-000.icc Saturation: dE00=1.02202129 max_abs_xyz=0.01134187 pass=false
synthetic-mask-000.icc AbsoluteColorimetric: dE00=1.02202129 max_abs_xyz=0.01134187 pass=false
synthetic-mask-001.icc Perceptual: dE00=35.00235731 max_abs_xyz=0.20804760 pass=false
synthetic-mask-001.icc RelativeColorimetric: dE00=35.00235731 max_abs_xyz=0.20804760 pass=false
synthetic-mask-001.icc Saturation: dE00=35.00235731 max_abs_xyz=0.20804760 pass=false
synthetic-mask-001.icc AbsoluteColorimetric: dE00=35.00235731 max_abs_xyz=0.20804760 pass=false
synthetic-mask-010.icc Perceptual: dE00=3.33695240 max_abs_xyz=0.02933675 pass=false
synthetic-mask-010.icc RelativeColorimetric: dE00=3.33695240 max_abs_xyz=0.02933675 pass=false
synthetic-mask-010.icc Saturation: dE00=3.33695240 max_abs_xyz=0.02933675 pass=false
synthetic-mask-010.icc AbsoluteColorimetric: dE00=3.33695240 max_abs_xyz=0.02933675 pass=false
synthetic-mask-011.icc Perceptual: dE00=43.96184397 max_abs_xyz=0.23474035 pass=false
synthetic-mask-011.icc RelativeColorimetric: dE00=43.96184397 max_abs_xyz=0.23474035 pass=false
synthetic-mask-011.icc Saturation: dE00=43.96184397 max_abs_xyz=0.23474035 pass=false
synthetic-mask-011.icc AbsoluteColorimetric: dE00=43.96184397 max_abs_xyz=0.23474035 pass=false
synthetic-mask-100.icc Perceptual: dE00=42.72446468 max_abs_xyz=0.23284116 pass=false
synthetic-mask-100.icc RelativeColorimetric: dE00=42.72446468 max_abs_xyz=0.23284116 pass=false
synthetic-mask-100.icc Saturation: dE00=42.72446468 max_abs_xyz=0.23284116 pass=false
synthetic-mask-100.icc AbsoluteColorimetric: dE00=42.72446468 max_abs_xyz=0.23284116 pass=false
synthetic-mask-101.icc Perceptual: dE00=4.07440627 max_abs_xyz=0.02908510 pass=false
synthetic-mask-101.icc RelativeColorimetric: dE00=4.07440627 max_abs_xyz=0.02908510 pass=false
synthetic-mask-101.icc Saturation: dE00=4.07440627 max_abs_xyz=0.02908510 pass=false
synthetic-mask-101.icc AbsoluteColorimetric: dE00=4.07440627 max_abs_xyz=0.02908510 pass=false
synthetic-mask-110.icc Perceptual: dE00=34.79497610 max_abs_xyz=0.20622551 pass=false
synthetic-mask-110.icc RelativeColorimetric: dE00=34.79497610 max_abs_xyz=0.20622551 pass=false
synthetic-mask-110.icc Saturation: dE00=34.79497610 max_abs_xyz=0.20622551 pass=false
synthetic-mask-110.icc AbsoluteColorimetric: dE00=34.79497610 max_abs_xyz=0.20622551 pass=false
synthetic-mask-111.icc Perceptual: dE00=6.01384387 max_abs_xyz=0.03181124 pass=false
synthetic-mask-111.icc RelativeColorimetric: dE00=6.01384387 max_abs_xyz=0.03181124 pass=false
synthetic-mask-111.icc Saturation: dE00=6.01384387 max_abs_xyz=0.03181124 pass=false
synthetic-mask-111.icc AbsoluteColorimetric: dE00=6.01384387 max_abs_xyz=0.03181124 pass=false
workaround=false v2.1 Perceptual output=false: construction FAILED UnsupportedProfileConnection
workaround=false v2.1 Perceptual output=true: dE00=0.00688462 max_abs=0.00001255 invariant=true lcms=11.0996ms moxcms=5.8832ms pass=true
workaround=false v2.1 RelativeColorimetric output=false: construction FAILED UnsupportedLutRenderingIntent(Perceptual)
workaround=false v2.1 RelativeColorimetric output=true: construction FAILED UnsupportedLutRenderingIntent(Perceptual)
workaround=false v2.1 Saturation output=false: construction FAILED UnsupportedLutRenderingIntent(Perceptual)
workaround=false v2.1 Saturation output=true: construction FAILED UnsupportedLutRenderingIntent(Perceptual)
workaround=false v2.1 AbsoluteColorimetric output=false: construction FAILED UnsupportedLutRenderingIntent(Perceptual)
workaround=false v2.1 AbsoluteColorimetric output=true: construction FAILED UnsupportedLutRenderingIntent(Perceptual)
workaround=false v4.3 Perceptual output=false: construction FAILED UnsupportedProfileConnection
workaround=false v4.3 Perceptual output=true: dE00=0.19449512 max_abs=0.00806628 invariant=true lcms=21.1009ms moxcms=1.3413ms pass=false
workaround=false v4.3 RelativeColorimetric output=false: construction FAILED UnsupportedLutRenderingIntent(Perceptual)
workaround=false v4.3 RelativeColorimetric output=true: construction FAILED UnsupportedLutRenderingIntent(Perceptual)
workaround=false v4.3 Saturation output=false: construction FAILED UnsupportedLutRenderingIntent(Perceptual)
workaround=false v4.3 Saturation output=true: construction FAILED UnsupportedLutRenderingIntent(Perceptual)
workaround=false v4.3 AbsoluteColorimetric output=false: construction FAILED UnsupportedLutRenderingIntent(Perceptual)
workaround=false v4.3 AbsoluteColorimetric output=true: construction FAILED UnsupportedLutRenderingIntent(Perceptual)
workaround=true v2.1 Perceptual output=false: dE00=7.97513050 max_abs=0.01490732 invariant=true lcms=19.04ms moxcms=6.6643ms pass=false
workaround=true v2.1 Perceptual output=true: dE00=0.00688462 max_abs=0.00001255 invariant=true lcms=11.0667ms moxcms=6.9133ms pass=true
workaround=true v2.1 RelativeColorimetric output=false: dE00=1.39716133 max_abs=0.01016568 invariant=true lcms=11.4373ms moxcms=9.0447ms pass=false
workaround=true v2.1 RelativeColorimetric output=true: dE00=0.00596284 max_abs=0.00001255 invariant=true lcms=14.2731ms moxcms=10.9541ms pass=true
workaround=true v2.1 Saturation output=false: dE00=1.39716133 max_abs=0.01016568 invariant=true lcms=15.2846ms moxcms=8.169ms pass=false
workaround=true v2.1 Saturation output=true: dE00=0.00596284 max_abs=0.00001255 invariant=true lcms=11.7144ms moxcms=5.8475ms pass=true
workaround=true v2.1 AbsoluteColorimetric output=false: dE00=1.39716133 max_abs=0.01016568 invariant=true lcms=18.4011ms moxcms=10.5724ms pass=false
workaround=true v2.1 AbsoluteColorimetric output=true: dE00=0.00596284 max_abs=0.00001255 invariant=true lcms=19.3057ms moxcms=10.7787ms pass=true
workaround=true v4.3 Perceptual output=false: dE00=1.53403733 max_abs=0.00740166 invariant=true lcms=21.9815ms moxcms=1.7206ms pass=false
workaround=true v4.3 Perceptual output=true: dE00=0.19449512 max_abs=0.00806628 invariant=true lcms=21.5103ms moxcms=1.3349ms pass=false
workaround=true v4.3 RelativeColorimetric output=false: dE00=1.44331819 max_abs=0.01039162 invariant=true lcms=17.1357ms moxcms=1.163ms pass=false
workaround=true v4.3 RelativeColorimetric output=true: dE00=0.02671311 max_abs=0.00095356 invariant=true lcms=15.5445ms moxcms=1.0514ms pass=false
workaround=true v4.3 Saturation output=false: dE00=1.53403733 max_abs=0.00740166 invariant=true lcms=22.9893ms moxcms=1.934ms pass=false
workaround=true v4.3 Saturation output=true: dE00=0.19449512 max_abs=0.00806628 invariant=true lcms=25.2777ms moxcms=1.4296ms pass=false
workaround=true v4.3 AbsoluteColorimetric output=false: dE00=1.44331819 max_abs=0.01039162 invariant=true lcms=15.7432ms moxcms=1.5055ms pass=false
workaround=true v4.3 AbsoluteColorimetric output=true: dE00=0.02671311 max_abs=0.00095356 invariant=true lcms=17.1623ms moxcms=1.0527ms pass=false
```

## Existing gates

Ran both unmodified crates with cargo test --offline --release, shared worktree target, CARGO_BUILD_JOBS=8, LX_QUIET_CRASH=1 and LX_THREADS=8, then LX_THREADS=1. All passed, including colorin 4 gate1 + 9 oracle tests and colorout 18 unit + 9 gate1 + 6 gate3 + 2 thread invariance + 1 timing test. No tolerances changed.

## Upstream issue draft (local, unsent)

**Title:** ICC float LUT compatibility: missing intent fallback, Lab PCS connection failures, precision and proofing/BPC gaps in 0.8.2

**Reproduction:** run the isolated gate above. It generates matrixless display-class RGB/Lab profiles serialized by Little CMS, with v2/v4 CLUT tags. Perceptual-only tags are accepted by Little CMS for all four intents. moxcms rejects non-perceptual transforms with UnsupportedLutRenderingIntent and RGB→Lab using the serialized Lab v4 profile with UnsupportedProfileConnection. Filling missing tags and explicitly setting generic Lab PCS permits construction but still produces material errors (see data above). For example v4 perceptual Lab→RGB yields dE00 0.19449512 and max abs 0.00806628. Expected: equivalent intent selection and stage evaluation with tetrahedral interpolation, including ICC v2/v4 PCS encoding, absolute colorimetry and black-point handling. Please provide a precision-preserving staged float path without 33³ resampling, intent fallback semantics, BPC, and proofing/gamut-check support. Investigate the v4 perceptual discrepancy independently of the missing intent tags. A reduced reproduction is in tests/parity.rs.

## Status

P4-69 is blocked at acceptance. Direct source verification requires the darktable source tree in this worktree (the documented cref source path is absent). Cached moxcms lacks required proofing/BPC features and fails numerical comparisons even with explicit intent fallback. No production fallback wired because the tested implementation cannot satisfy the approved tolerance and would silently change behavior. No lcms2 shipping dependency added. No existing tests weakened. The test-only gate intentionally fails on the current implementation and is isolated from existing shipping crates. The remaining work is to obtain the source in this worktree, address the moxcms compatibility issues, complete corpus/fixture and darktable flags verification, integrate both fallback entry points, and benchmark against darktable with only passing transforms.
Verified with cargo tree --offline --edges normal on colorin, colorout, and the isolated gate: neither lcms2 nor lcms2-sys occurs in any normal dependency graph. All builds used the shared worktree target directory.
