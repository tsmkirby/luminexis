//! Coverage and local blend for the current Develop render checkpoint.

use lx_blend::{BlendMode, MaskCombine, MaskPlane, Roi, drawn, refinement, scene};
use lx_core::ImageF32;
use lx_pipe::{
    defringe,
    gpu::{Core, DefringeGpu},
    masks::{MaskGeometry, MaskRender, MaskStage},
};
use lx_mask::{Mode, Sample, Shape, WeightContext};
use lx_semantic::masks::{AiKind, Component, DepthRange, Layer, Raster, Source, tree_order};
use std::collections::HashMap;
use std::sync::Arc;

pub(crate) mod ai;
pub(crate) mod adjustments;
pub(crate) mod gpu_export;
pub(crate) mod native;

pub(crate) fn has_brush(layers: &[Layer]) -> bool {
    layers.iter().any(|layer| layer.components.iter().any(|component| {
        matches!(component.source, Source::Geometry { shape: Shape::Brush { .. } })
    }))
}

pub(crate) fn active(layers: &[Layer]) -> bool {
    layers.iter().any(|layer| {
        layer.enabled
            && (layer.adjustments.exposure != 0.0 || layer.adjustments.sharpening != 0.0)
            && layer.has_coverage()
    })
}

fn fringe_layer(layer: &Layer) -> bool {
    cfg!(feature = "local-defringe")
        && layer.enabled
        && layer.opacity > 0.0
        && layer.has_coverage()
        && layer.adjustments.defringe != 0.0
}

pub(crate) fn has_defringe(state: &lx_semantic::SemanticState) -> bool {
    state.defringe().active() || state.mask_layers.iter().any(fringe_layer)
}

/// The same edit with every defringe amount closed, so a checkpoint can be
/// rendered on the CPU stock path that the Native oracle uses.
pub(crate) fn without_defringe(state: &lx_semantic::SemanticState) -> lx_semantic::SemanticState {
    let mut plain = state.clone();
    plain.clear_defringe();
    for layer in &mut plain.mask_layers {
        layer.adjustments.defringe = 0.0;
    }
    plain
}

pub(crate) fn fringe_options(state: &lx_semantic::SemanticState, scale: f32) -> defringe::DefringeOptions {
    let window = |[amount, center, width]: [f32; 3]| {
        defringe::HueWindow { amount: amount / 100.0, center, width }
    };
    let [purple, green] = state.defringe().windows().map(window);
    defringe::DefringeOptions { purple, green, ..Default::default() }
        .at_pixels_per_site(scale.max(0.1))
}

/// Register every combined layer raster at the packed working checkpoint.
/// Each defringe instance consumes its own plane in catalogue layer order.
pub(crate) fn apply_defringe(
    source: &ImageF32,
    state: &lx_semantic::SemanticState,
    scale: f32,
    cache: &mut CoverageCache,
) -> Result<ImageF32, String> {
    apply_defringe_on(source, state, scale, cache, None)
}

/// Same defringe as [`apply_defringe`], using the Develop GPU twin when a device is present.
pub(crate) fn apply_defringe_on(
    source: &ImageF32,
    state: &lx_semantic::SemanticState,
    scale: f32,
    cache: &mut CoverageCache,
    gpu: Option<&Core>,
) -> Result<ImageF32, String> {
    let options = fringe_options(state, scale);
    let mut result = source.clone();
    let global = state.defringe();
    if global.active() {
        use lx_semantic::defringe::Control;
        process_defringe(&mut result, &defringe::DefringeOptions {
            radius: global.get(Control::Radius),
            threshold: global.get(Control::Threshold),
            ..options
        }, gpu);
    }
    let layers = &state.mask_layers;
    let instances: Vec<_> = tree_order(layers).into_iter()
        .filter_map(|(i, _, enabled)| (enabled && fringe_layer(&layers[i])).then_some(&layers[i]))
        .collect();
    if instances.is_empty() {
        return Ok(result);
    }
    cache.resize_to(layers);
    let mut coverage = Coverage::new(source);
    coverage.combined = std::mem::take(&mut cache.combined);
    let roi = coverage.roi;
    let stages: Vec<_> = (0..instances.len() as u64 * 2).map(|instance| MaskStage {
        instance, active: true, writes_raster: instance % 2 == 0,
        input: roi, output: roi, geometry: MaskGeometry::None,
    }).collect();
    let mut masks = MaskRender::new(&stages).map_err(error)?;
    for (index, layer) in instances.into_iter().enumerate() {
        let producer = index as u64 * 2;
        masks.publish(producer, 0, roi, coverage.layer(layers, layer.id)?).map_err(error)?;
        let mask = masks.raster(producer, 0, producer + 1).map_err(error)?
            .ok_or("Missing combined defringe mask")?;
        masked_defringe_instance(
            &mut result, source, &options, layer.adjustments.defringe, mask.plane(), gpu,
        )?;
    }
    cache.combined = coverage.combined;
    Ok(result)
}

fn process_defringe(
    image: &mut ImageF32,
    options: &defringe::DefringeOptions,
    gpu: Option<&Core>,
) {
    if let Some(core) = gpu {
        thread_local! {
            static KERNEL: std::cell::RefCell<Option<DefringeGpu>> = const { std::cell::RefCell::new(None) };
        }
        let ran = KERNEL.with(|slot| {
            let mut slot = slot.borrow_mut();
            if slot.is_none() {
                *slot = Some(DefringeGpu::new(core.clone()));
            }
            slot.as_ref().expect("defringe GPU").process(image, options).is_ok()
        });
        if ran {
            return;
        }
    }
    defringe::process(image, options);
}

fn masked_defringe_instance(
    image: &mut ImageF32,
    uncorrected: &ImageF32,
    options: &defringe::DefringeOptions,
    amount: f32,
    coverage: MaskPlane<'_>,
    gpu: Option<&Core>,
) -> Result<(), String> {
    if gpu.is_none() {
        return defringe::masked_instance(image, uncorrected, options, amount, coverage)
            .map_err(error);
    }
    if amount == 0.0 || coverage.weights().iter().all(|&weight| weight == 0.0) {
        return Ok(());
    }
    let mut output = if amount < 0.0 {
        let mut corrected = image.clone();
        let amount = (-amount * 0.01).min(1.0);
        let options = defringe::DefringeOptions {
            purple: defringe::HueWindow { amount, ..options.purple },
            green: defringe::HueWindow { amount, ..options.green },
            ..*options
        };
        process_defringe(&mut corrected, &options, gpu);
        corrected
    } else {
        let mut protected = image.clone();
        let amount = (amount * 0.01).min(1.0);
        for (out, original) in protected.data.chunks_exact_mut(4).zip(uncorrected.data.chunks_exact(4)) {
            for channel in 0..3 {
                out[channel] += amount * (original[channel] - out[channel]);
            }
        }
        protected
    };
    scene::blend(
        &image.data,
        coverage.roi(),
        &mut output.data,
        coverage.roi(),
        coverage,
        scene::Settings {
            mode: BlendMode::NORMAL,
            exposure: 0.0,
            inherit_mask_display: true,
        },
    )
    .map_err(error)?;
    *image = output;
    Ok(())
}

pub(crate) fn apply(source: &ImageF32, layers: &[Layer]) -> Result<ImageF32, String> {
    apply_cached(source, layers, 1.0, &mut CoverageCache::default())
}

#[derive(Clone, Default)]
pub(crate) struct CoverageCache {
    layers: Vec<Layer>,
    combined: HashMap<u64, Arc<[f32]>>,
    shapes: HashMap<u64, Arc<[f32]>>,
}

impl CoverageCache {
    // A changed guide invalidates ranges, refined weights and their consumers.
    // Independent sibling layers can still share their finished planes.
    pub(crate) fn new_guide(&mut self, layers: &[Layer]) {
        self.resize_to(layers);
        if !fixed_coverage(layers) {
            for layer in layers {
                if layer.group || !fixed_coverage(std::slice::from_ref(layer)) {
                    self.combined.remove(&layer.id);
                }
            }
        }
    }

    fn resize_to(&mut self, layers: &[Layer]) {
        // A change invalidates this layer and every later raster consumer.
        let unchanged = self
            .layers
            .iter()
            .zip(layers)
            .take_while(|(old, new)| same_mask(old, new))
            .count();
        if unchanged != self.layers.len() || unchanged != layers.len() {
            // Group coverage can depend on a row anywhere in catalogue order.
            for group in self.layers.iter().filter(|layer| layer.group) {
                self.combined.remove(&group.id);
            }
            for layer in &self.layers[unchanged..] {
                self.combined.remove(&layer.id);
                self.shapes.remove(&layer.id);
            }
            self.layers = layers.to_vec();
        }
    }

    pub(crate) fn planes(
        &mut self,
        image: &ImageF32,
        layers: &[Layer],
        rendered: Option<&Self>,
    ) -> Vec<Option<Arc<[f32]>>> {
        self.resize_to(layers);
        if let Some(rendered) = rendered.filter(|cache| {
            cache.layers.len() == layers.len()
                && cache.layers.iter().zip(layers).all(|(a, b)| same_mask(a, b))
        }) {
            self.combined.extend(rendered.combined.iter().map(|(&id, plane)| (id, plane.clone())));
        }
        let mut coverage = Coverage::new(image);
        coverage.combined = std::mem::take(&mut self.combined);
        let planes = layers.iter().map(|layer| coverage.layer(layers, layer.id).ok()).collect();
        self.combined = coverage.combined;
        planes
    }
}

pub(crate) fn same_mask(a: &Layer, b: &Layer) -> bool {
    a.id == b.id
        && a.group == b.group
        && a.parent == b.parent
        && a.enabled == b.enabled
        && a.components == b.components
        && a.opacity == b.opacity
        && a.invert == b.invert
        && a.refine == b.refine
}

/// A single Exposure layer can read the immutable guide throughout the
/// blend. No copy of the original or second full-size work plane is needed.
pub(crate) fn apply_fit(
    source: &ImageF32, layers: &[Layer], cache: &mut CoverageCache, mut data: Vec<f32>,
) -> Result<ImageF32, String> {
    let [layer] = layers else { return apply_cached(source, layers, 1., cache) };
    if layer.adjustments.sharpening != 0. || layer.adjustments.exposure == 0.
        || !layer.has_coverage() || !active(layers)
        || !tree_order(layers).into_iter().any(|(_, _, enabled)| enabled)
    {
        return apply_cached(source, layers, 1., cache);
    }
    cache.resize_to(layers);
    let mut coverage = Coverage::new(source);
    coverage.combined = std::mem::take(&mut cache.combined);
    coverage.shapes = std::mem::take(&mut cache.shapes);
    let weights = coverage.layer(layers, layer.id)?;
    cache.combined = coverage.combined;
    cache.shapes = coverage.shapes;
    let exposure = lx_op_exposure::Data::from_committed(0., layer.adjustments.exposure, 0., 0., false);
    if data.len() != source.data.len() { data = vec![0.; source.data.len()]; }
    lx_op_exposure::process(&exposure, &source.data, weights.len(), 4, &mut data);
    blend(&source.data, &mut data, MaskPlane::new(coverage.roi, &weights).map_err(error)?)?;
    Ok(ImageF32 { w: source.w, h: source.h, channels: source.channels, data })
}

pub(crate) fn apply_cached(
    source: &ImageF32,
    layers: &[Layer],
    scale: f32,
    cache: &mut CoverageCache,
) -> Result<ImageF32, String> {
    let mut result = source.clone();
    if !active(layers) {
        return Ok(result);
    }
    cache.resize_to(layers);
    let mut coverage = Coverage::new(source);
    std::mem::swap(&mut coverage.combined, &mut cache.combined);
    std::mem::swap(&mut coverage.shapes, &mut cache.shapes);
    let mut processed = vec![0.0; result.data.len()];
    for (index, _, enabled) in tree_order(layers) {
        let layer = &layers[index];
        if !enabled
            || !layer.has_coverage()
            || (layer.adjustments.exposure == 0.0 && layer.adjustments.sharpening == 0.0)
        {
            continue;
        }
        let weights = coverage.layer(layers, layer.id)?;
        let roi = coverage.roi;
        let plane = MaskPlane::new(roi, &weights).map_err(error)?;
        if layer.adjustments.exposure != 0.0 {
            let exposure = lx_op_exposure::Data::from_committed(
                0.0,
                layer.adjustments.exposure,
                0.0,
                0.0,
                false,
            );
            lx_op_exposure::process(&exposure, &result.data, weights.len(), 4, &mut processed);
            blend(&result.data, &mut processed, plane)?;
            std::mem::swap(&mut result.data, &mut processed);
        }
        if layer.adjustments.sharpening != 0.0 {
            let controls = lx_pipe::sharpening::Sharpening {
                amount: layer.adjustments.sharpening,
                ..Default::default()
            };
            let mut sharpened =
                controls.render_rec2020(&result, scale, lx_pipe::sharpening::Output::Image);
            blend(&result.data, &mut sharpened.data, plane)?;
            result = sharpened;
        }
    }
    cache.combined = coverage.combined;
    cache.shapes = coverage.shapes;
    Ok(result)
}

fn radius([w, h]: [usize; 2], refine: f32) -> usize {
    ((w.min(h) as f32 * 0.02) * refine).round().max(1.) as usize
}

// Pixels a window needs around it. The independent moment boxes feed the
// coefficient boxes, hence two radii. A window starts its running sums nearer
// than the whole photo does, so refined weights differ in the last f32 bits.
pub(crate) fn support(layers: &[Layer], extent: [u32; 2]) -> u32 {
    let mut reach = 0;
    let mut sharp = 0;
    for (i, _, enabled) in tree_order(layers) {
        let layer = &layers[i];
        if !enabled { continue; }
        if layer.refine > 0. {
            reach = reach.max(2 * radius(extent.map(|v| v as usize), layer.refine) as u32);
        }
        if layer.adjustments.sharpening != 0. { sharp += 32; }
    }
    reach + sharp
}

pub(crate) fn fixed_coverage(layers: &[Layer]) -> bool {
    layers.iter().all(|l| l.refine == 0. && fixed_components(l))
}

/// None of the layer's masks reads the picture.
fn fixed_components(layer: &Layer) -> bool {
    layer.components.iter().all(|c| matches!(c.source,
        Source::Geometry { shape: Shape::Radial { .. } | Shape::Linear { .. } | Shape::Brush { .. } }
        | Source::Ai { .. } | Source::Path { .. } | Source::Circle { .. } | Source::Ellipse { .. }))
}

pub(crate) fn window_supported(layers: &[Layer]) -> bool {
    !native::needed(layers) && layers.iter().all(|layer| {
        (layer.refine == 0. || layer.parent.is_none())
            && layer.adjustments.local.is_empty()
            && layer.components.iter().all(|c| matches!(c.source, Source::Geometry {
                shape: Shape::Radial { .. } | Shape::Linear { .. } | Shape::Brush { .. }
                    | Shape::Color { .. } | Shape::Luminance { .. }
            } | Source::Ai { .. } | Source::Path { .. } | Source::Parametric { .. }))
    })
}

#[derive(Default)]
pub(crate) struct WindowCoverage {
    region: [u32; 6],
    projected: Option<(lx_semantic::geometry::Edit, Vec<Layer>, Vec<Layer>)>,
    cache: CoverageCache,
    sharp: Vec<f32>,
}

pub(crate) fn apply_window(
    image: &mut ImageF32, layers: &[Layer], origin: [u32; 2], extent: [u32; 2],
    saved: &mut WindowCoverage,
) -> Result<(), String> {
    apply_mapped_window(image, layers, origin, extent, Default::default(), saved)
}

pub(crate) fn apply_mapped_window(
    image: &mut ImageF32, layers: &[Layer], origin: [u32; 2], extent: [u32; 2],
    edit: lx_semantic::geometry::Edit, saved: &mut WindowCoverage,
) -> Result<(), String> {
    apply_region(image, layers, origin, extent, edit, saved, None)
}

pub(crate) fn apply_warped_window(
    image: &mut ImageF32, layers: &[Layer], origin: [u32; 2], extent: [u32; 2],
    edit: lx_semantic::geometry::Edit, saved: &mut WindowCoverage, warp: &lx_pipe::raw_prefix::MaskWarp,
) -> Result<(), String> {
    apply_region(image, layers, origin, extent, edit, saved, Some(warp))
}

fn apply_region(
    image: &mut ImageF32, layers: &[Layer], origin: [u32; 2], extent: [u32; 2],
    edit: lx_semantic::geometry::Edit, saved: &mut WindowCoverage, warp: Option<&lx_pipe::raw_prefix::MaskWarp>,
) -> Result<(), String> {
    debug_assert!(window_supported(layers));
    let mut coverage = Coverage::new(image);
    coverage.origin = origin.map(|n| n as usize);
    coverage.extent = extent.map(|n| n as usize);
    let region = [origin[0], origin[1], image.w, image.h, extent[0], extent[1]];
    if saved.region != region {
        saved.cache = Default::default();
        saved.projected = None;
        saved.region = region;
    }
    let layers = if edit.changes_pixels() {
        if !saved.projected.as_ref().is_some_and(|(old, input, _)| *old == edit && input == layers) {
            let mut output = layers.to_vec();
            if let Some(plan) = warp {
                project_layers(image, &mut output, plan)?;
            } else {
                reframe_region(image, &mut output, edit, origin, extent);
            }
            saved.projected = Some((edit, layers.to_vec(), output));
            saved.cache = Default::default();
        }
        coverage.local_rasters = true;
        saved.projected.as_ref().unwrap().2.as_slice()
    } else {
        if saved.projected.take().is_some() { saved.cache = Default::default(); }
        layers
    };
    saved.cache.new_guide(layers);
    coverage.combined = std::mem::take(&mut saved.cache.combined);
    coverage.shapes = std::mem::take(&mut saved.cache.shapes);
    // All range masks sample the original guide, even above another edit.
    let mut edits = Vec::new();
    for (i, _, enabled) in tree_order(layers) {
        let layer = &layers[i];
        let ev = layer.adjustments.exposure;
        let amount = layer.adjustments.sharpening;
        if enabled && layer.has_coverage() && (ev != 0. || amount != 0.) {
            edits.push((ev, amount, coverage.layer(layers, layer.id)?));
        }
    }
    saved.cache.combined = coverage.combined;
    saved.cache.shapes = coverage.shapes;
    saved.cache.new_guide(layers);
    let roi = coverage.roi;
    let mut pending = Vec::new();
    for (ev, amount, weights) in edits {
        if ev != 0. {
            pending.push((lx_op_exposure::Data::from_committed(0., ev, 0., 0., false), weights.clone()));
        }
        if amount != 0. {
            apply_strips(image, &pending);
            pending.clear();
            let controls = lx_pipe::sharpening::Sharpening { amount, ..Default::default() };
            let mut output = controls.render_rec2020_into(image, 1., lx_pipe::sharpening::Output::Image,
                std::mem::take(&mut saved.sharp));
            blend(&image.data, &mut output.data, MaskPlane::new(roi, &weights).map_err(error)?)?;
            saved.sharp = std::mem::replace(&mut image.data, output.data);
        }
    }
    apply_strips(image, &pending);
    Ok(())
}

fn apply_strips(image: &mut ImageF32, edits: &[(lx_op_exposure::Data, Arc<[f32]>)]) {
    if edits.is_empty() { return; }
    let stride = image.w as usize * 4;
    lx_par::par_bands_mut(&mut image.data, stride, 4, |y, rows| {
        let mut scratch = [0.; 4096];
        for (i, pixels) in rows.chunks_mut(scratch.len()).enumerate() {
            let start = (y * stride + i * scratch.len()) / 4;
            let width = pixels.len() / 4;
            let roi = Roi { x: 0, y: 0, width, height: 1, scale: 1. };
            let output = &mut scratch[..pixels.len()];
            for (data, weights) in edits {
                let mask = MaskPlane::new(roi, &weights[start..start + width]).expect("mask strip");
                lx_op_exposure::process(data, pixels, width, 4, output);
                blend(pixels, output, mask).expect("matching mask and image strips");
                pixels.copy_from_slice(output);
            }
        }
    });
}

#[test]
fn guided_window_and_fixed_cache() {
    let (w, h) = (511u32, 351u32);
    let mut image = ImageF32 { w, h, channels: 4,
        data: (0..w*h*4).map(|k| ((k*71)%509) as f32 / 509.).collect() };
    for name in ["ai", "path", "refine", "local-sharpen"] {
        let layers = [crate::headless::zoom_mask(name).unwrap()];
        let halo = support(&layers, [w,h]);
        let refined = name == "refine";
        if refined { assert_eq!(halo, 14); }
        let mut saved = WindowCoverage::default();
        for gain in [0.75, 1.25] {
            for v in &mut image.data { *v *= gain; }
            let expected = apply_cached(&image, &layers, 1., &mut Default::default()).unwrap();
            let lo = 96;
            let end = 256 + halo;
            let crop = |source: &ImageF32, from: u32, to: u32| (from..to).flat_map(|y| {
                let offset = ((y*source.w+from)*4) as usize;
                source.data[offset..offset+((to-from)*4) as usize].iter().copied()
            }).collect::<Vec<_>>();
            let mut work = ImageF32 { w: end-lo, h: end-lo, channels: 4, data: crop(&image, lo, end) };
            let prior = saved.cache.combined.get(&1).cloned();
            apply_window(&mut work, &layers, [lo; 2], [w,h], &mut saved).unwrap();
            if let Some(old) = prior { assert!(Arc::ptr_eq(&old, &saved.cache.combined[&1])); }
            assert_eq!(saved.cache.combined.contains_key(&1), !refined);
            for (a,b) in crop(&work, 128-lo, 256-lo).iter().zip(crop(&expected, 128, 256)) {
                if refined { assert!((a - b).abs() <= 1e-5, "{name} {a} {b}"); }
                else { assert_eq!(a.to_bits(), b.to_bits(), "{name}"); }
            }
        }
    }
}

#[test]
fn mapped_mask_windows_follow_changed_crop() {
    let (w, h) = (311, 207);
    let image = ImageF32 { w, h, channels: 4,
        data: (0..w*h*4).map(|i| ((i * 113) % 997) as f32 / 997.).collect() };
    let mut cases: Vec<_> = ["radial", "ai", "path"].map(|name| crate::headless::zoom_mask(name).unwrap()).into();
    for shape in [
        Shape::Linear { from: [0., 0.], to: [1., 1.] },
        Shape::Brush { strokes: vec![lx_mask::Stroke {
            points: vec![[0., 0.], [0.5, 0.48], [1., 1.]], ..Default::default()
        }] },
        Shape::Color { hue: 210., width: 120., hue_feather: 30., chroma: 0.02, chroma_feather: 0.01 },
        Shape::Luminance { low: 0.3, high: 0.8, low_feather: 0.1, high_feather: 0.1 },
    ] {
        let mut layer = Layer::new(1);
        layer.components.push(Component::new(Source::Geometry { shape }));
        layer.adjustments.exposure = 0.75;
        cases.push(layer);
    }
    let mut saved = WindowCoverage::default();
    for layer in cases {
        for n in 0..8 {
            for crop in [[0.07, 0.13, 0.91, 0.88], [0.11, 0.04, 0.95, 0.79]] {
                let edit = lx_semantic::geometry::Edit { crop, quarter_turns: n % 4, mirror: n >= 4, ..Default::default() };
                let mut projected = [layer.clone()];
                reframe(&image, &mut projected, edit);
                let expected = apply_cached(&image, &projected, 1., &mut Default::default()).unwrap();
                let extract = |source: &ImageF32| (69..134).flat_map(|y| {
                    let at = ((y*w + 97)*4) as usize;
                    source.data[at..at + 93*4].iter().copied()
                }).collect::<Vec<_>>();
                let mut part = ImageF32 { w: 93, h: 65, channels: 4, data: extract(&image) };
                apply_mapped_window(&mut part, std::slice::from_ref(&layer), [97, 69], [w, h], edit, &mut saved).unwrap();
                for (a, b) in part.data.iter().zip(extract(&expected)) {
                    assert!((a-b).abs() <= 1e-5, "turn {n} {crop:?} {a} {b}");
                }
            }
        }
    }
}

#[test]
fn exposure_windows_match_full_masks() {
    let (w, h) = (311, 207);
    let source = ImageF32 { w, h, channels: 4,
        data: (0..w*h*4).map(|i| ((i * 113) % 997) as f32 / 997.).collect() };
    let mut group = Layer::group(1);
    group.adjustments.exposure = -0.25;
    let mut layers = vec![group];
    let check = |layers: &[Layer]| {
        assert!(window_supported(layers));
        let full = apply_cached(&source, layers, 1., &mut Default::default()).unwrap();
        let fit = apply_fit(&source, layers, &mut Default::default(), vec![f32::NAN; source.data.len()]).unwrap();
        for (a, b) in fit.data.iter().zip(&full.data) { assert_eq!(a.to_bits(), b.to_bits()); }
        assert!(full.data != source.data, "empty test mask {}", layers[0].id);
        let mut saved = WindowCoverage::default();
        for [x, y] in [[0, 0], [97, 69], [w-93, h-65]] {
            let crop = |image: &ImageF32| (y..y+65).flat_map(|row| {
                let offset = ((row*w+x)*4) as usize;
                image.data[offset..offset+93*4].iter().copied()
            }).collect::<Vec<_>>();
            let mut window = ImageF32 { w: 93, h: 65, channels: 4, data: crop(&source) };
            apply_window(&mut window, layers, [x, y], [w, h], &mut saved).unwrap();
            let mut max = 0.0f32;
            for (a, b) in window.data.iter().zip(crop(&full)) {
                assert!((a-b).is_finite());
                max = max.max((a-b).abs());
            }
            eprintln!("mask {} at {x},{y} max abs={max:e}", layers[0].id);
            assert!(max <= 1e-5);
        }
    };
    for shape in [
        Shape::Radial { center: [0.5; 2], radius: [0.64, 0.39], angle: 0.3, feather: 0.6 },
        Shape::Linear { from: [0., 0.], to: [1., 1.] },
        Shape::Brush { strokes: vec![lx_mask::Stroke {
            points: vec![[0., 0.], [0.5, 0.48], [1., 1.]], ..Default::default()
        }] },
        Shape::Color { hue: 210., width: 120., hue_feather: 30., chroma: 0.02, chroma_feather: 0.01 },
        Shape::Luminance { low: 0.3, high: 0.8, low_feather: 0.1, high_feather: 0.1 },
    ] {
        let mut layer = Layer::new(layers.len() as u64 + 1);
        layer.components.push(Component::new(Source::Geometry { shape }));
        layer.adjustments.exposure = 0.75;
        check(std::slice::from_ref(&layer));
        layer.parent = Some(1);
        layers.push(layer);
    }
    for channel in 0..4 {
        let mut range = Layer::new(100 + channel as u64);
        range.adjustments.exposure = 0.5;
        range.components.push(Component::new(Source::Parametric {
            channel, points: [0.1, 0.3, 0.6, 0.8],
        }));
        check(std::slice::from_ref(&range));
        layers.push(range);
    }
    check(&layers);
    layers[1].refine = 0.5;
    assert!(!window_supported(&layers));
}

fn blend(input: &[f32], processed: &mut [f32], mask: MaskPlane<'_>) -> Result<(), String> {
    scene::blend(
        input,
        mask.roi(),
        processed,
        mask.roi(),
        mask,
        scene::Settings {
            mode: BlendMode::NORMAL,
            exposure: 0.0,
            inherit_mask_display: true,
        },
    )
    .map_err(error)
}

/// Only coverage is retained. It cannot depend on RGB, the profile or the
/// global edit. Use a separate slot for each view on this document.
#[derive(Default)]
pub(crate) struct DeviceCoverage {
    region: [u32; 6],
    edit: lx_semantic::geometry::Edit,
    layers: Vec<Layer>,
    planes: Vec<(usize, lx_pipe::gpu::OverlayPlane)>,
}

impl DeviceCoverage {
    pub(crate) fn supports(state: &lx_semantic::SemanticState) -> bool {
        let layers = &state.mask_layers;
        active(layers) && !native::needed(layers) && !has_defringe(state)
            && fixed_coverage(layers)
            && layers.iter().all(|l| l.adjustments.sharpening == 0. && l.adjustments.local.is_empty())
    }

    pub(crate) fn prepare(
        &mut self, pipe: &mut lx_pipe::gpu::GpuPipe, source: &lx_pipe::raw_input::RawSource,
        history: &lx_history::History, state: &lx_semantic::SemanticState,
        [x, y, w, h]: [u32; 4], extent: [u32; 2],
    ) -> Result<Vec<(&lx_pipe::gpu::OverlayPlane, f32)>, String> {
        let layers = &state.mask_layers;
        let edit = state.geometry();
        let region = [x, y, w, h, extent[0], extent[1]];
        if self.region != region || self.edit != edit || self.layers.len() != layers.len()
            || !self.layers.iter().zip(layers).all(|(a,b)| same_mask(a,b)
                && (a.adjustments.exposure == 0.) == (b.adjustments.exposure == 0.))
            || !self.planes.iter().all(|(_,p)| p.matches(pipe, [w,h]))
        {
            // Fixed shapes use the ROI only. Never allocate a dummy RGB guide.
            if !Self::supports(state) { return Err("mask requires a guide".into()); }
            let size = ImageF32 { w, h, channels: 4, data: Vec::new() };
            let mut projected = layers.clone();
            if edit.warped() {
                let plan = lx_pipe::raw_prefix::MaskWarp::window(source, history, extent, [x,y,w,h])?;
                project_layers(&size, &mut projected, &plan.ok_or("missing mask transform")?)?;
            } else if edit.changes_pixels() {
                reframe_region(&size, &mut projected, edit, [x,y], extent);
            }
            let mut coverage = Coverage::new(&size);
            coverage.origin = [x as usize, y as usize];
            coverage.extent = extent.map(|v| v as usize);
            coverage.local_rasters = edit.changes_pixels();
            let mut planes = Vec::new();
            for (i, _, enabled) in tree_order(&projected) {
                let layer = &projected[i];
                if enabled && layer.has_coverage() && layer.adjustments.exposure != 0. {
                    let weights = coverage.layer(&projected, layer.id)?;
                    planes.push((i, pipe.upload_overlay([w,h], &weights).map_err(|e| e.to_string())?));
                }
            }
            *self = Self { region, edit, layers: layers.clone(), planes };
        }
        Ok(self.planes.iter().map(|(i, plane)| {
            let data = lx_op_exposure::Data::from_committed(0., layers[*i].adjustments.exposure, 0., 0., false);
            (plane, lx_op_exposure::black_scale(&data).1)
        }).collect())
    }
}

pub(crate) struct Coverage<'a> {
    image: &'a ImageF32,
    origin: [usize; 2],
    extent: [usize; 2],
    local_rasters: bool,
    roi: Roi,
    combined: HashMap<u64, Arc<[f32]>>,
    /// Coverage before refinement, where it does not read the picture.
    shapes: HashMap<u64, Arc<[f32]>>,
}

impl<'a> Coverage<'a> {
    pub(crate) fn new(image: &'a ImageF32) -> Self {
        Self {
            image,
            origin: [0, 0],
            extent: [image.w as usize, image.h as usize],
            local_rasters: false,
            roi: Roi {
                x: 0,
                y: 0,
                width: image.w as usize,
                height: image.h as usize,
                scale: 1.0,
            },
            combined: HashMap::new(),
            shapes: HashMap::new(),
        }
    }

    pub(crate) fn retain(self, layers: &[Layer], cache: &mut CoverageCache) {
        cache.resize_to(layers);
        cache.combined.extend(self.combined);
    }

    pub(crate) fn layer(&mut self, layers: &[Layer], id: u64) -> Result<Arc<[f32]>, String> {
        if let Some(existing) = self.combined.get(&id) {
            return Ok(existing.clone());
        }
        let index = layers
            .iter()
            .position(|layer| layer.id == id)
            .ok_or("Missing mask layer")?;
        let layer = &layers[index];
        let mut combined = vec![0.0; self.roi.width * self.roi.height];
        if layer.group {
            let mut planes = Vec::new();
            for child in layers.iter().filter(|child| child.parent == Some(id) && child.enabled) {
                planes.push(self.layer(layers, child.id)?);
            }
            let children = planes.iter().enumerate().map(|(index, plane)| Ok(drawn::GroupChild {
                plane: MaskPlane::new(self.roi, plane).map_err(error)?,
                state: u32::from(index > 0) << 3, // DT_MASKS_STATE_UNION after the initial copy
                opacity: 1.0,
            })).collect::<Result<Vec<_>, String>>()?;
            let has_children = drawn::combine_group_roi(self.roi, &mut combined, &children).map_err(error)?;
            lx_blend::raw::prepare_mask(
                &mut combined, 100.0 * layer.opacity, layer.invert && has_children,
            );
            let weights: Arc<[f32]> = combined.into();
            self.combined.insert(id, weights.clone());
            return Ok(weights);
        }
        let refined = layer.refine > 0.0 && !layer.components.is_empty();
        if let Some(shape) = self.shapes.get(&id).filter(|shape| refined && shape.len() == combined.len()) {
            combined.copy_from_slice(shape);
        } else {
            let mut planes = Vec::with_capacity(layer.components.len());
            for component in &layer.components {
                planes.push(self.component(&layers[..index], component)?);
            }
            let registered = planes
                .iter()
                .zip(&layer.components)
                .map(|(plane, component)| {
                    let operation = match component.mode {
                        Mode::Add => MaskCombine::Add,
                        Mode::Subtract => MaskCombine::Subtract,
                        Mode::Intersect => MaskCombine::Intersect,
                    };
                    Ok((MaskPlane::new(self.roi, plane).map_err(error)?, operation))
                })
                .collect::<Result<Vec<_>, String>>()?;
            lx_blend::compose_mask(self.roi, &registered, &mut combined).map_err(error)?;
            // The guide moves with every edit below it, a drawn shape does not.
            if refined && fixed_components(layer) {
                self.shapes.insert(id, combined.as_slice().into());
            }
        }
        if refined {
            let pixels = &self.image.data;
            let mut guide = vec![0f32; pixels.len() / 4];
            lx_par::par_bands_mut(&mut guide, 1, 4096, |first, band| {
                for (v, pixel) in band.iter_mut().zip(pixels[first * 4..].chunks_exact(4)) {
                    *v = crate::photo::luma(pixel);
                }
            });
            let radius = radius(self.extent, layer.refine);
            combined = lx_ai::refine(
                &lx_ai::Mask::new(self.roi.width, self.roi.height, combined),
                &guide,
                self.roi.width,
                self.roi.height,
                radius,
                1e-3,
            )
            .data;
        }
        lx_blend::raw::prepare_mask(
            &mut combined,
            100.0 * layer.opacity,
            layer.invert && !layer.components.is_empty(),
        );
        let weights: Arc<[f32]> = combined.into();
        self.combined.insert(id, weights.clone());
        Ok(weights)
    }

    pub(crate) fn component(
        &mut self,
        earlier: &[Layer],
        component: &Component,
    ) -> Result<Vec<f32>, String> {
        let size = [self.roi.width as u32, self.roi.height as u32];
        let [left, top] = self.origin;
        let [width, height] = self.extent;
        let roi = self.roi;
        let mut plane = vec![0.0; roi.width * roi.height];
        match &component.source {
            Source::Geometry {
                shape: shape @ Shape::Brush { strokes },
            } if strokes.len() == 1 => {
                let stroke = &strokes[0];
                if let Some(first) = stroke.points.first() {
                    let radius = stroke.radius.max(1e-4);
                    let (min, max) =
                        stroke
                            .points
                            .iter()
                            .fold((*first, *first), |(min, max), p| {
                                (
                                    [min[0].min(p[0]), min[1].min(p[1])],
                                    [max[0].max(p[0]), max[1].max(p[1])],
                                )
                            });
                    let bounds = |axis: usize, local: usize| {
                        let pixels = self.extent[axis];
                        let lower = ((min[axis] - radius) * pixels as f32).floor() as usize;
                        let upper = ((max[axis] + radius) * pixels as f32).ceil() as usize;
                        let clip = |p: usize| p.saturating_sub(self.origin[axis]).min(local);
                        clip(lower)..clip(upper)
                    };
                    let x = bounds(0, roi.width);
                    let y = bounds(1, roi.height);
                    lx_par::par_bands_mut(
                        &mut plane[y.start * roi.width..y.end * roi.width],
                        roi.width,
                        16,
                        |start, rows| {
                            let ctx = WeightContext {
                                sample: None,
                                depth: None,
                                aspect: 1.0,
                                maps: &|_| None,
                            };
                            for (row, weights) in rows.chunks_exact_mut(roi.width).enumerate() {
                                let v = ((top + y.start + start + row) as f32 + 0.5) / height as f32;
                                for column in x.clone() {
                                    let u = ((left + column) as f32 + 0.5) / width as f32;
                                    weights[column] = shape.weight(u, v, &ctx);
                                }
                            }
                        },
                    );
                }
            }
            Source::Geometry { shape } => {
                let is_range = matches!(shape, Shape::Luminance { .. } | Shape::Color { .. });
                lx_par::par_bands_mut(&mut plane, roi.width, 16, |start, rows| {
                    for (row, weights) in rows.chunks_exact_mut(roi.width).enumerate() {
                        let y = start + row;
                        for (x, weight) in weights.iter_mut().enumerate() {
                            let offset = (y * roi.width + x) * 4;
                            let sample = is_range.then(|| {
                                let p = &self.image.data[offset..offset + 4];
                                let [lightness, a, b] =
                                    lx_chroma::colour::linear_rec2020_to_oklab([p[0], p[1], p[2]]);
                                Sample { lightness, a, b }
                            });
                            *weight = shape.weight(
                                ((left + x) as f32 + 0.5) / width as f32,
                                ((top + y) as f32 + 0.5) / height as f32,
                                &WeightContext {
                                    sample,
                                    depth: None,
                                    aspect: height as f32 / width as f32,
                                    maps: &|_| None,
                                },
                            );
                        }
                    }
                });
            }
            Source::Circle {
                center,
                radius,
                feather,
            } => {
                drawn::circle::Circle {
                    center: *center,
                    radius: *radius,
                    feather: *feather,
                }
                .rasterize_roi(size, roi, &drawn::Identity, &mut plane)
                .map_err(geometry_error)?;
            }
            Source::Ellipse {
                center,
                radii,
                feather,
            } => {
                drawn::ellipse::Ellipse {
                    center: *center,
                    radii: *radii,
                    feather: *feather,
                    proportional_feather: false,
                    rotation_degrees: 0.0,
                }
                .rasterize_roi(size, roi, &drawn::Identity, &mut plane)
                .map_err(geometry_error)?;
            }
            Source::Path { points, feather } if points.len() >= 3 => {
                let knots: Vec<_> = points
                    .iter()
                    .map(|&point| drawn::path::Knot {
                        corner: point,
                        incoming: point,
                        outgoing: point,
                        border: [*feather; 2],
                    })
                    .collect();
                // Clipping the polygon before rasterization changes edge rounding.
                // Keep the finished window in the same cache as the other shapes.
                let path = drawn::path::sample_stored(&knots, [width as u32, height as u32], &drawn::Identity)
                    .map_err(geometry_error)?;
                if [roi.width, roi.height] == self.extent {
                    path.outline().rasterize_roi(roi, &mut plane).map_err(geometry_error)?;
                } else {
                    let mut full = vec![0.; width * height];
                    path.outline().rasterize_roi(Roi { width, height, ..roi }, &mut full)
                        .map_err(geometry_error)?;
                    lx_par::par_bands_mut(&mut plane, roi.width, 16, |first, rows| {
                        for (dy, row) in rows.chunks_exact_mut(roi.width).enumerate() {
                            let at = (top + first + dy) * width + left;
                            row.copy_from_slice(&full[at..at + roi.width]);
                        }
                    });
                }
            }
            Source::Path { .. } => {}
            Source::Parametric { channel, points } => {
                use lx_blend::rgb_mask::{MaskSettings, RgbMaskSpace, make_parametric_mask};
                if *channel > 3 {
                    return Err("Invalid parametric RGB channel".into());
                }
                let mut ranges =
                    lx_blend::ranges::Parameters::for_space(lx_blend::ColorSpace::DisplayRgb);
                ranges.flags = 1 << channel;
                ranges.points[*channel as usize] = *points;
                plane.fill(1.0);
                make_parametric_mask(
                    &self.image.data,
                    roi,
                    &self.image.data,
                    roi,
                    &mut plane,
                    &ranges,
                    MaskSettings {
                        opacity_percent: 100.0,
                        conditional: true,
                        inclusive: false,
                        invert: false,
                    },
                    RgbMaskSpace::Display(None),
                )
                .map_err(error)?;
            }
            Source::Details { threshold } => {
                let source = refinement::scharr(self.image.data.as_chunks::<4>().0, roi, None)
                    .map_err(error)?;
                if let Some(detail) = refinement::detail_mask(
                    MaskPlane::new(roi, &source).map_err(error)?,
                    *threshold,
                ) {
                    plane = detail;
                }
            }
            Source::Reuse { layer } => {
                if !earlier.iter().any(|source| source.id == *layer && !source.group) {
                    return Err("Missing reused mask".into());
                }
                plane.copy_from_slice(&self.layer(earlier, *layer)?);
            }
            Source::Ai { kind, map, depth } => sample_raster(
                map,
                (*kind == AiKind::Depth).then_some(*depth),
                roi, if self.local_rasters { [0, 0] } else { self.origin },
                if self.local_rasters { [roi.width, roi.height] } else { self.extent },
                &mut plane,
            )?,
        }
        if component.invert {
            for weight in &mut plane {
                *weight = 1.0 - *weight;
            }
        }
        Ok(plane)
    }
}

pub(crate) fn original_point(edit: lx_semantic::geometry::Edit, [u, v]: [f32; 2]) -> [f32; 2] {
    let [l, t, r, b] = edit.crop;
    let mut p = [l + u * (r - l), t + v * (b - t)];
    for _ in 0..edit.quarter_turns {
        p = [p[1], 1. - p[0]];
    }
    if edit.mirror {
        p[0] = 1. - p[0];
    }
    p
}

/// A crop changes the units of lengths. Keep vector primitives on the fast
/// path. A circular brush in normalized space becomes elliptical under a
/// nonuniform crop, so evaluate that case in its original metric.
pub(crate) fn reframe(image: &ImageF32, layers: &mut [Layer], edit: lx_semantic::geometry::Edit) {
    reframe_region(image, layers, edit, [0, 0], [image.w, image.h]);
}

fn reframe_region(image: &ImageF32, layers: &mut [Layer], edit: lx_semantic::geometry::Edit,
    [left, top]: [u32; 2], extent: [u32; 2]) {
    let [l, t, r, b] = edit.crop;
    let (sx, sy) = (r - l, b - t);
    let [w, h] = extent.map(|n| n as f32);
    let length = (w / sx).min(h / sy) / w.min(h);
    let turn = |mut p: [f32; 2]| {
        if edit.mirror {
            p[0] = 1. - p[0];
        }
        for _ in 0..edit.quarter_turns {
            p = [1. - p[1], p[0]];
        }
        p
    };
    let display = |p| {
        let [x, y] = turn(p);
        [(x - l) / sx, (y - t) / sy]
    };
    let inverse =
        |x: usize, y: usize| original_point(edit, [((left as usize + x) as f32 + 0.5) / w, ((top as usize + y) as f32 + 0.5) / h]);
    let swap = edit.quarter_turns % 2 != 0;
    for c in layers.iter_mut().flat_map(|layer| &mut layer.components) {
        match &mut c.source {
            Source::Circle {
                center,
                radius,
                feather,
            } => {
                *center = display(*center);
                *radius *= length;
                *feather *= length;
            }
            Source::Ellipse {
                center,
                radii,
                feather,
            } => {
                *center = display(*center);
                if swap {
                    radii.swap(0, 1);
                }
                for v in radii {
                    *v *= length;
                }
                *feather *= length;
            }
            Source::Path { points, feather } => {
                for p in points {
                    *p = display(*p);
                }
                *feather *= length;
            }
            Source::Geometry {
                shape: Shape::Linear { from, to },
            } => {
                // Transform the gradient's normal by the inverse transpose.
                let ([x, y], [u, v]) = (turn(*from), turn(*to));
                let (dx, dy) = (u - x, v - y);
                let (a, b) = (dx * sx, dy * sy);
                let k = (dx * dx + dy * dy) / (a * a + b * b).max(f32::MIN_POSITIVE);
                *from = display(*from);
                *to = [from[0] + a * k, from[1] + b * k];
            }
            Source::Geometry {
                shape:
                    Shape::Radial {
                        center,
                        radius,
                        angle,
                        ..
                    },
            } if *angle == 0. => {
                *center = display(*center);
                if swap {
                    radius.swap(0, 1);
                }
                radius[0] /= sx;
                radius[1] /= sy;
            }
            Source::Geometry {
                shape: Shape::Brush { strokes },
            } if sx == sy => {
                for stroke in strokes {
                    for p in &mut stroke.points {
                        *p = display(*p);
                    }
                    stroke.radius /= sx;
                }
            }
            Source::Ai { map, .. }
                if map.width > 0
                    && map.height > 0
                    && map.values.len() == map.width as usize * map.height as usize =>
            {
                let mut values = vec![0u16; image.w as usize * image.h as usize];
                lx_par::par_bands_mut(&mut values, image.w as usize, 16, |start, rows| {
                    for (j, row) in rows.chunks_exact_mut(image.w as usize).enumerate() {
                        for (x, dst) in row.iter_mut().enumerate() {
                            let [u, v] = inverse(x, start + j);
                            let i = ((u * map.width as f32) as u32).min(map.width - 1);
                            let j = ((v * map.height as f32) as u32).min(map.height - 1);
                            *dst = map.values[j as usize * map.width as usize + i as usize];
                        }
                    }
                });
                *map = Raster {
                    width: image.w,
                    height: image.h,
                    values: values.into(),
                };
            }
            Source::Geometry {
                shape: shape @ (Shape::Brush { .. } | Shape::Radial { .. }),
            } => {
                let mut values = vec![0u16; image.w as usize * image.h as usize];
                lx_par::par_bands_mut(&mut values, image.w as usize, 16, |start, rows| {
                    let ctx = WeightContext {
                        sample: None,
                        depth: None,
                        aspect: 1.,
                        maps: &|_| None,
                    };
                    for (j, row) in rows.chunks_exact_mut(image.w as usize).enumerate() {
                        for (x, dst) in row.iter_mut().enumerate() {
                            let [u, v] = inverse(x, start + j);
                            *dst = (shape.weight(u, v, &ctx) * 65535.).round() as u16;
                        }
                    }
                });
                c.source = Source::Ai {
                    kind: AiKind::Subject,
                    map: Raster {
                        width: image.w,
                        height: image.h,
                        values: values.into(),
                    },
                    depth: Default::default(),
                };
            }
            _ => {}
        }
    }
}

/// Only spatial masks live in original coordinates. Range masks read the
/// displayed pixels and refinement still uses the warped guide.
pub(crate) fn project_layers(image: &ImageF32, layers: &mut [Layer], warp: &lx_pipe::raw_prefix::MaskWarp) -> Result<(),String> {
    let [w,h]=warp.original_size();
    let mut original=Coverage::new(image);
    original.roi.width=w as usize;
    original.roi.height=h as usize;
    original.extent=[w as usize,h as usize];
    for component in layers.iter_mut().flat_map(|layer| &mut layer.components) {
        match &component.source {
            Source::Geometry { shape: Shape::Luminance {..} | Shape::Color {..} }
            | Source::Details {..} | Source::Parametric {..} | Source::Reuse {..} => continue,
            _ => {}
        }
        let plane=warp.project(original.component(&[],component)?)?;
        let mut values=vec![0u16;plane.len()];
        lx_par::par_bands_mut(&mut values,1,4096,|i,block| {
            for (dst,src) in block.iter_mut().zip(&plane[i..]) { *dst=(*src*65535.).round() as u16; }
        });
        component.invert=false;
        component.source=Source::Ai { kind:AiKind::Subject,
            map:Raster { width:image.w,height:image.h,values:values.into() },depth:Default::default() };
    }
    Ok(())
}

fn sample_raster(
    map: &Raster,
    depth: Option<DepthRange>,
    roi: Roi, [left, top]: [usize; 2], [fw, fh]: [usize; 2],
    plane: &mut [f32],
) -> Result<(), String> {
    let (width, height) = (map.width as usize, map.height as usize);
    if width == 0 || height == 0 || width.checked_mul(height) != Some(map.values.len()) {
        return Err("Invalid full-resolution mask raster".into());
    }
    lx_par::par_bands_mut(plane, roi.width, 16, |start, rows| {
        for (row, weights) in rows.chunks_exact_mut(roi.width).enumerate() {
            let y = (top + start + row) * height / fh;
            for (x, weight) in weights.iter_mut().enumerate() {
                let value = f32::from(map.values[y * width + (left + x) * width / fw]) / 65535.0;
                *weight = if let Some(depth) = depth {
                    let low = if depth.near == 0.0 {
                        1.0
                    } else {
                        lx_mask::smoothstep(depth.near - 0.12, depth.near, value)
                    };
                    let high = if depth.far == 1.0 {
                        1.0
                    } else {
                        1.0 - lx_mask::smoothstep(depth.far, depth.far + 0.12, value)
                    };
                    low * high
                } else {
                    value
                };
            }
        }
    });
    Ok(())
}

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn geometry_error(error: drawn::RasterError) -> String {
    format!("Mask geometry: {error:?}")
}
