# Crop and perspective: darktable and GreyCard

## Source and algorithm

darktable's `crop.c` computes normalized crop geometry, constrains it to the available frame, handles aspect presets and transforms the crop box through orientation. Its `process` copies the selected region; `_commit_box` and `commit_params` establish pipeline geometry and ROI. `rotatepixels.c` applies a rotation transform and resampling; `ashift.c` implements rotation and perspective correction, including line/quad-guided structure, automatic line detection (`line_detect`, `ransac`, `_do_get_structure_auto`), homography fitting (`_homography`, `model_fitness`, `nmsfit`) and crop fitting (`do_crop`, `crop_adjust`). See `spikes/s4_dt_build/src/src/iop/{crop,rotatepixels,ashift}.c` (and `ashift_lsd.c`, `ashift_nmsimplex.c`).

GreyCard stores normalized fractional crop plus turns, mirror, fine angle, vertical/horizontal keystone, stretch and shear in `greycard-edit/src/geometry.rs`. `Geometry::matrix`, `to_source`, `bounds` and `auto_perspective` compose transforms, compute crop bounds and solve from horizontal/vertical guide lines; `PerspectiveGuide` represents one/two line inputs. The edit keeps crop values reusable across image size and explicitly defines out-of-image behavior. `greycard-ui` provides crop handles, angle and perspective guide interactions. See `geometry.rs`, `crates/greycard-slint/ui/widgets/crop-handle.slint`, and notes `966` and `944`.

## Controls and UX

darktable offers crop box/ratio presets, rotation/orientation controls and an ashift panel for automatic, vertical/horizontal, guided-line and quad perspective modes. Fine controls are in module panels and overlay handles. GreyCard's model supports Free/Original/named/custom ratios, quarter-turns, mirror, fine straighten, keystone, stretch/shear and past-edge crop. UX centers on a direct crop handle, on-photo guide lines and auto-perspective. Both are global geometry transforms; local-layer crop/perspective is not sensible in normal photographic editing.

## Quality strengths and weaknesses

darktable's geometry code is a mature, parameterized reference and integrates lens geometry and crop fitting. Automated edge detection can mistake window frames/tree trunks for architecture guides, and auto crop can discard more image than desired. Strong perspective correction stretches the far plane and magnifies noise/blur; an incorrect guide line produces visibly bent or converging architecture. Crop resampling affects sharpness and must be stage/scale consistent.

GreyCard's compact edit model and explicit fractional geometry make it easy to persist and apply consistently at preview/export sizes. Its line-based perspective is more transparent than a hidden auto result. Extreme keystone, near-horizon points and crops extending beyond the picture can create large black/empty areas; the code clamps horizon and bounds but cannot invent missing content. Manual guide placement can be wrong, and fine angle on a long horizon magnifies tiny pointer error.

No comparison renders were produced. The deciding set should include an architectural façade, handheld horizon, portrait crop and strong wide-angle convergence.

## Headless render status (P5-28 continuation)

No crop/perspective comparison is claimed. The available D750 fixture is not an architectural perspective target. GreyCard's direct `develop` CLI has no geometry arguments; its `export` path reads saved edit state, which was not constructed for this fixture. A useful next run needs a façade image and matching normalized crop/guides in both edit stacks. No geometry timing is recorded.

## Speed and GPU-friendliness

Both are dominated by resampling and should map naturally to parallel GPU inverse sampling. darktable has OpenCL for crop/rotation/ashift paths where supported; Ashift's line detection and nonlinear fitting are largely setup/CPU work. GreyCard uses a compact transform model suitable for a GPU sampler and does detection/guide interpretation in model/CPU code. GPU crop is straightforward; bit-exact parity is harder due interpolation, coordinate rounding, edge fill and transform order. Geometry is usually one interactive GPU pass, so performance is less risky than fidelity and preview/export consistency.

## Port effort and LUMINEXIS fit

Exact darktable port effort is high for ashift and medium for crop/rotate: preserve crop offsets, ROI scale, interpolation, order, all perspective models and source-build numerical behavior. Faithful GreyCard port is medium/high: transform and normalized storage are clear, but auto fit, edge conditions and exact output sampling need careful validation. Lightroom-style controls should present crop ratios, straighten, upright, guided perspective and refine sliders, not expose module internals. Use direct handles and preserve reversible edit state. Darktable geometry should remain the bit-exact compatibility implementation; do not use the bridge in production.

## Recommendation for the owner

**Recommend a blended design: darktable's geometry as the exact engine and GreyCard's normalized model/direct-manipulation UX as the product surface.** LUMINEXIS needs darktable parity while GreyCard offers an approachable gesture model and reusable fractional edits. Alternative: adopt GreyCard's transform and renderer as the sole geometry engine if it proves more stable across preview/export and the owner explicitly accepts departures from bit-exact darktable geometry.

**Confidence: medium-high** for the design split; visual and resampling parity remain unmeasured.
