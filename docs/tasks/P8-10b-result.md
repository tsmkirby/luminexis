# P8-10b - Rectilinear lens profiles

## Delivered

- Replaced the Lensfun conversion with Adobe's three radial terms, both tangential terms, channel scales and per-plane focal lengths and centres. The donor is RawTherapee 5.13, credited in the source and THIRD_PARTY.md. See [the port notes](../ports/lcp.md).
- Distortion, colour fringing and vignetting each select their own shots. Selection uses log focal length, log focus and APEX aperture. Unknown focus prefers the far shot. A missing focal calibration falls back to the equivalent focal length divided by 35. The longer side sets the focal unit. The body/calibration format ratio scales focal lengths and optical-centre offsets from the frame centre.
- The reader retains primary and alternate names and IDs. Selection requires a normalised whole name. Numeric IDs alone are ambiguous. The worker checks the maker when available, requires a known format for a different named body, and rejects rendered profiles and fisheyes. TIFF and CR3 metadata now supply 35 mm equivalent and subject distance when present.
- Explicit LCP selection owns the optical stage. A missing part stays neutral. No second pass through embedded or Lensfun corrections. The base distortion takes precedence over the green CA distortion. The red and blue models operate relative to green. Vignetting uses reciprocal polynomial falloff before resampling. Automatic scale fits the RGB border. ROI planning includes all channels and interpolation support. Masks and control points use green.
- CPU and WGSL share the prepared calibration. The device receives 12 floats per plane and uses the existing lens colour and warp pipelines. The profile digest travels through saved edits, undo/redo, Optics Sync, Reset, History, CPU stage and GPU cache keys. The worker loads a hash-checked catalogue copy or the path from `LX_BENCH_EXPORT_EDIT=lens-profile=<path>`. Unavailable selections log a warning and fall back to the ordinary history.
- No UI, bridge dependency, Windows dependency or distributed Adobe files. The implementation uses portable Rust and WGSL. Metal remains unverified on this Windows host.

## Verification

Cargo ran offline from `luminexis` with debug info and incremental compilation disabled for dev. GPU checks used offscreen Vulkan on an RTX 4090. All image fixtures were synthetic. No source photos were opened.

| Command after `cargo test --offline` | Result |
|---|---|
| `-p lx-profiles --test lcp -- --nocapture` | 10 passed |
| `-p lx-profiles --lib --test discover` | 5 + 8 passed |
| `-p lx-semantic --lib` | 43 passed |
| `-p lx-app --lib profile_` | 4 passed |
| `-p lx-pipe --lib lcp_` | 4 passed each at LX_THREADS=1 and 8 |
| `-p lx-pipe --test lens_twin` | 3 passed, 2 existing ignored external corpus tests |

The readable system LensProfiles directory contained 3,652 physical files. All 3,490 non-fisheye files parsed with a nonempty calibration. The 162 fisheyes were classified unsupported. Discovery deduplicated to 3,650 entries, of which 2,777 were ready RAW profiles and 873 were unsupported.

| Part | Physical files |
|---|---:|
| Rectilinear distortion | 3,416 |
| Rectilinear fringing | 851 |
| Rectilinear vignetting | 2,198 |
| Tangential | 11 |
| Alternate names | 435 |
| Alternate IDs | 68 |
| Fringing tags including fisheyes | 899 |
| Vignetting tags including fisheyes | 2,311 |

Before and after both installed test runs, the SHA-256 of concatenated uppercase SHA-256 hex digests in sorted path order was `BBB922094A18542A48D14F3A20BB5882C309B5EC8B40C3DDCD826234FD94A9FB`. The separate inventory also matched before and after. The stated 3,654 total could not be reproduced. PowerShell denied enumeration of the user CameraRaw LensProfiles directory. No claim is made about its contents.

| Check | Maximum absolute difference |
|---|---:|
| Plain f64 normalised grid and flat field | 2.10e-7 |
| CPU vs GPU lens module | 3.58e-7 |
| Fit, Bayer and X-Trans | 1.38e-6 or less |
| Rotated crop | 1.26e-6 or less |
| Whole vs banded Lab export | 0 |
| CPU strips vs observed resized export | 0 |
| 144x96 region vs full image | Bayer 1 code at 16 bits, X-Trans 0 |

The Bayer region measured 1.347065e-5 in float and passed the owner's 16-bit criterion. The mask test compares a warped subject with its corrected green image and checks a forward/backward point round trip. Profile-on and profile-off images differed on both engines. Restoring the original history recovered the same bits. Resized GPU export changed with the profile and matched CPU dimensions.

## Speed

From `ports/lx-op-lens`, build with `cargo build --offline --release --locked --example lcp_speed`. Run the example with LX_THREADS set to each row. Synthetic 1536x1024 RGBA, distortion, CA and shading, reused output and scratch, one warmup and seven timed calls. This measures the CPU module only.

| Workers | Median ms | Range ms | Output fingerprint |
|---:|---:|---:|---|
| 1 | 161.90 | 159.44-168.92 | d6ce329bff84aff3 |
| 8 | 22.25 | 21.88-22.67 | d6ce329bff84aff3 |
| 32 | 11.75 | 11.26-12.17 | d6ce329bff84aff3 |

The scratch builds and assembly dump were removed. Final redirected target size was 284,378 bytes.

## Performance guide section 9

- [x] New parity suite green at 1 and 8 workers. The old conversion test failed before the rewrite. Its symmetry, monotonicity and edge checks now exercise the native polynomial.
- [ ] No lx-vmath eight-lane implementation. The new coordinate arithmetic feeds the existing scalar bicubic gather. No eight-lane NaN or signed-zero claim.
- [x] Release `cargo rustc --offline --release --locked --lib -- --emit=asm=<target>/lens.s -C codegen-units=1` in the port crate, zero calls matching `call.*__mm256_`.
- [ ] GPU pool reused. Unique camera input receives in-place gain. Shared camera input needs scratch and the existing CPU lens stage allocates its output on a cache miss.
- [x] Parallel row bands for both CPU passes. Only border planning and calibration setup are serial. See 1 and 32 worker rows above.
- [x] No profile leaves the original stage selection in effect. Shading-only profiles avoid the warp.
- [x] Neighbourhood sampling uses the lens ROI and interpolation halo. Banded export matched the whole frame.
- [x] Stage hash changes on digest alone. Fit cache tested on/off and back.
- [ ] Bayer and X-Trans synthetic Fit, 100% region, banded and resized export, crop and rotation passed. The separate app Loupe interaction was not exercised.
- [x] f32 device twin uses the existing lens pipelines and pool. No new pipeline or intermediate readback.
- [ ] No matched darktable timing or peak memory comparison. See below.

## Remaining verification and limits

- Darktable 5.6.2 has no equivalent Adobe LCP method. The shipped object cannot supply a same-work pixel or speed oracle. The independent f64 test covers the polynomial. Real-photo speed, peak process and device memory, and the offscreen app benchmark need a matching RAW/profile pair with usable EXIF. GPU timing requires an outside-sandbox run under the performance guide.
- The explicit export selector compiled. No matching real RAW was established for an end-to-end bench or a separate Loupe interaction. The generic CA controls were left unchanged. Their combined effect with LCP was not measured.
- The loader has no reliable cross-brand mount identifier. It conservatively rejects conflicting makers and does not infer identity from numeric IDs. Non-rectilinear profiles, rendered-image profiles and optional piecewise falloff tables remain outside the polynomial implementation.
- No new performance rule proposed. Sharing host-computed inverse focal lengths reduced the synthetic Fit discrepancy from 7.04e-5 to 1.08e-6 on Bayer. This is a correctness observation, with no isolated timing comparison.

## Integration on real photos

18 photos with a matching installed profile, 14 corrected. CPU and GPU differ by at most 1 code at 16 bit in the exports.

Found and fixed while integrating:

- Every Canon profile was refused, because the files carry no 35 mm equivalent. The sensor format now also comes from the pixel density.
- CPU and GPU showed different fine grain, because each route started its demosaic window elsewhere. All routes now use the 92-pixel tile grid.
- Fit failed at uneven sizes: the window was rounded up beyond the photo.
- Reduced-size Canon RAWs failed in Fit and zoom. The linear input is now read as a whole.
- Masks with local adjustments were refused as soon as any lens correction was on, also the existing ones. Their shapes now go through the
  correction. A circle near a corner lands within 0.2 pixel of its place and keeps its size (47.0 against 47.1 pixels without a lens).
- Previews with Clarity, Texture, Dehaze or local adjustments did not notice a changed camera or lens profile. The profiles are now part of the key.
- The CPU repeated the lens step on every slider move. The corrected picture is now kept, bit for bit the same.

Exposure drag on a Canon R5, CPU, median ms, camera and lens profile, before and after keeping the picture: Fit 28.5 / 16.3, 1.2x 36.8 / 18.9,
2x 80.4 / 34.9, 100 % 72.3 / 32.9. Without profiles: 16.0, 18.4, 33.0, 30.0.
GPU with both profiles: 4.8, 5.5, 9.2, 7.9. Without: 4.6, 5.0, 6.7, 6.4.

Open:

- 50D (no lens name in the file) and M10-R (name spelt differently) need a manual lens choice.
- Embedded and lensfun corrections keep darktable's window. They can show the same difference in fine grain between CPU and GPU.
- Reduced-size Canon RAWs (sRAW, mRAW) have no GPU route. With the GPU engine, an exposure step at 100 % takes 292 ms on a 50D without any
  profile and 368 ms on a 5D Mark III with one. The CPU engine takes 64 ms on the 50D, so the fallback repeats work. Older than this change.
- Sony ILCE-7M5, ILME-FX2, Hasselblad Lunar and Sigma DP1 Merrill RAWs do not open at all. Also older than this change.
- Masks with a crop, turn or lens correction still use the composited route on the GPU for exposure.

## Proposed STATUS row

| P8-10b | Rectilinear RAW LCP corrections on CPU and GPU, saved profiles and Optics Sync | 3,490 readable non-fisheye profiles parsed. Synthetic Bayer and X-Trans checks pass. Real-photo app timing pending. |

## Proposed README text

Saved edits can use a matching rectilinear RAW lens profile for distortion, colour fringing and corner shading. Corrections follow the photo's focal length, aperture and focus distance when available. Lens profiles travel with Optics Sync. Fisheye profiles are unsupported.
