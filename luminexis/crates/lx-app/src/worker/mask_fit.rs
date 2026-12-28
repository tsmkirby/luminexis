//! GPU preview for the app's existing local-exposure checkpoint.

use lx_pipe::gpu::allocation::CheckedBuffer as _;
use crate::masks::{Coverage, CoverageCache, same_mask};
use lx_core::ImageF32;
use lx_mask::{BrushOp, Mode, Pos, Shape, Stroke};
use lx_pipe::gpu::Core;
use lx_semantic::masks::{Component, Layer, Source, tree_order};
use slint::wgpu_30::wgpu;
use std::{collections::HashSet, sync::Arc, time::Instant};

pub(crate) struct BrushOverlay {
    pub layer: u64,
    pub component: usize,
    pub source: Component,
    pub texture: wgpu::Texture,
}

pub(super) struct RenderedMask {
    pub texture: wgpu::Texture,
    pub overlays: Vec<BrushOverlay>,
    pub uploaded: u64,
    pub dirty_pixels: u64,
    pub rerendered: u64,
    pub coverage: CoverageCache,
}

pub(super) struct MaskFit {
    core: Core,
    stamp: wgpu::ComputePipeline,
    expose: wgpu::ComputePipeline,
    present: wgpu::ComputePipeline,
    overlay: wgpu::ComputePipeline,
    lut: wgpu::Buffer,
    base: Option<(Arc<ImageF32>, wgpu::Buffer)>,
    layers: Vec<CachedLayer>,
    grained: Option<wgpu::Buffer>,
    grouped: bool,
    coverage: CoverageCache,
}

struct CachedLayer {
    layer: Layer,
    enabled: bool,
    coverage: wgpu::Buffer,
    brush: Option<Brush>,
    output: Option<wgpu::Buffer>,
}

struct Brush {
    weights: wgpu::Buffer,
    texture: wgpu::Texture,
}

/// A trailing additive stroke can be updated independently of the preceding
/// mask. Refined and otherwise composed brushes use the exact CPU coverage.
fn trailing_brush(layer: &Layer) -> Option<(&Component, &Stroke)> {
    let component = layer.components.last()?;
    if layer.refine > 0.0 || component.invert || component.mode != Mode::Add {
        return None;
    }
    match &component.source {
        Source::Geometry {
            shape: Shape::Brush { strokes },
        } => match strokes.as_slice() {
            [stroke] if stroke.op == BrushOp::Add && !stroke.points.is_empty() => {
                Some((component, stroke))
            }
            _ => None,
        },
        _ => None,
    }
}

fn brush_prefix(layer: &Layer) -> &[Component] {
    &layer.components[..layer.components.len() - usize::from(trailing_brush(layer).is_some())]
}

impl MaskFit {
    pub(super) fn supports(core: &Core, source: &ImageF32, layers: &[Layer]) -> bool {
        source.data.len() as u64 * 4
            <= u64::from(core.device.limits().max_storage_buffer_binding_size)
            && tree_order(layers).into_iter().all(|(index, _, enabled)| {
                !enabled || layers[index].adjustments.sharpening == 0.0
            })
    }

    pub(super) fn new(core: Core, lut: &[u8]) -> Self {
        let shader = core
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Fit layer masks"),
                source: wgpu::ShaderSource::Wgsl(include_str!("mask_fit.wgsl").into()),
            });
        let pipeline = |name| {
            core.device
                .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some(name),
                    layout: None,
                    module: &shader,
                    entry_point: Some(name),
                    compilation_options: Default::default(),
                    cache: core.pipeline_cache.as_ref(),
                })
        };
        let lut: Vec<u32> = lut.iter().copied().map(u32::from).collect();
        Self {
            stamp: pipeline("stamp"),
            expose: pipeline("expose"),
            present: pipeline("present"),
            overlay: pipeline("overlay"),
            lut: upload(&core.device, bytemuck::cast_slice(&lut)),
            core,
            base: None,
            layers: Vec::new(),
            grained: None,
            grouped: false,
            coverage: CoverageCache::default(),
        }
    }

    pub(super) fn render(
        &mut self,
        source: Arc<ImageF32>,
        layers: &[Layer],
    ) -> Result<RenderedMask, String> {
        self.render_with_grain(source,layers,None)
    }

    pub(super) fn render_with_grain(
        &mut self, source:Arc<ImageF32>, layers:&[Layer],
        grain:Option<(lx_semantic::effects::grain::Plan,&mut lx_pipe::gpu::GpuPipe)>,
    )->Result<RenderedMask,String>{
        let device = &self.core.device;
        let size = [source.w, source.h];
        let started = Instant::now();
        let mut uploaded = 0;
        let mut dirty_pixels = 0;
        let mut rerendered = 0;
        let changed_base = !self
            .base
            .as_ref()
            .is_some_and(|(old, _)| Arc::ptr_eq(old, &source));
        if changed_base {
            let same_size = self.base.as_ref().is_some_and(|(old, _)| [old.w, old.h] == size);
            uploaded += source.data.len() as u64 * 4;
            self.base = Some((
                source.clone(),
                upload(device, bytemuck::cast_slice(&source.data)),
            ));
            if !same_size || !crate::masks::fixed_coverage(layers) {
                self.layers.clear();
                self.coverage = CoverageCache::default();
            }
        }
        let grouped = layers.iter().any(|layer| layer.group);
        if self.grouped != grouped {
            self.layers.clear();
            self.grouped = grouped;
        }
        let (_, mut input) = self.base.as_ref().unwrap().clone();
        let mut encoder = device.create_command_encoder(&Default::default());
        let mut cpu = Coverage::new(&source);
        let mut changed_masks = HashSet::new();
        let mut upstream_changed = changed_base;
        let mut overlays = Vec::new();
        let previous = std::mem::take(&mut self.layers);
        let order = tree_order(layers);
        let group_members_changed = grouped && (order.len() != previous.len()
            || order.iter().zip(&previous).any(|(&(index, _, _), old)| !same_mask(&old.layer, &layers[index])));
        let mut previous = previous.into_iter();
        let mut next = Vec::with_capacity(layers.len());
        for (index, _, enabled) in order {
            let layer = &layers[index];
            let candidate = previous.next();
            if candidate
                .as_ref()
                .is_some_and(|old| old.layer.id != layer.id && old.output.is_some())
            {
                upstream_changed = true;
            }
            let old = candidate.filter(|old| old.layer.id == layer.id);
            let reused_mask_changed = layer.components.iter().any(|component| {
                matches!(component.source, Source::Reuse { layer } if changed_masks.contains(&layer))
            });
            let mask_changed = group_members_changed
                || reused_mask_changed || old.as_ref().is_none_or(|old| !same_mask(&old.layer, layer));
            if mask_changed {
                changed_masks.insert(layer.id);
            }
            // The group union needs the complete raster of each child.
            let brush = if grouped { None } else { trailing_brush(layer) };
            let coverage = if let Some(old) = old.as_ref().filter(|old| {
                !reused_mask_changed
                    && !group_members_changed
                    && (!mask_changed
                        || (brush.is_some()
                            && brush_prefix(&old.layer) == brush_prefix(layer)
                            && (trailing_brush(&old.layer).is_some()
                                || (!old.layer.invert
                                    && old.layer.opacity == 1.0
                                    && old.layer.refine == 0.0))))
            }) {
                old.coverage.clone()
            } else {
                let weights = if brush.is_some() {
                    let mut prefix = layers[..=index].to_vec();
                    let local = &mut prefix[index];
                    local.components.pop();
                    local.opacity = 1.0;
                    local.invert = false;
                    Coverage::new(&source).layer(&prefix, layer.id)?
                } else {
                    cpu.layer(layers, layer.id)?
                };
                uploaded += weights.len() as u64 * 4;
                upload(device, bytemuck::cast_slice(&weights))
            };
            let brush = brush.map(|(component, stroke)| {
                let old_brush = old.as_ref().and_then(|old| {
                    let (_, saved) = trailing_brush(&old.layer)?;
                    (saved.radius == stroke.radius
                        && saved.feather == stroke.feather
                        && saved.flow == stroke.flow
                        && stroke.points.starts_with(&saved.points))
                    .then_some((old.brush.as_ref()?, saved.points.len()))
                });
                let (weights, from) = old_brush.map_or_else(
                    || {
                        (
                            buffer(device, u64::from(size[0]) * u64::from(size[1]) * 4),
                            0,
                        )
                    },
                    |(old, count)| (old.weights.clone(), count),
                );
                let texture =
                    if let Some((old, _)) = old_brush.filter(|(_, n)| *n == stroke.points.len()) {
                        old.texture.clone()
                    } else {
                        for i in from..stroke.points.len() {
                            let a = stroke.points[i.saturating_sub(1)];
                            let b = stroke.points[i];
                            dirty_pixels += stamp(
                                device,
                                &mut encoder,
                                &self.stamp,
                                size,
                                &weights,
                                a,
                                b,
                                stroke,
                            );
                        }
                        let texture = texture(device, size);
                        dispatch(
                            device,
                            &mut encoder,
                            &self.overlay,
                            size,
                            &size,
                            &[
                                (7, weights.as_entire_binding()),
                                (
                                    6,
                                    wgpu::BindingResource::TextureView(
                                        &texture.create_view(&Default::default()),
                                    ),
                                ),
                            ],
                        );
                        texture
                    };
                overlays.push(BrushOverlay {
                    layer: layer.id,
                    component: layer.components.len() - 1,
                    source: component.clone(),
                    texture: texture.clone(),
                });
                Brush { weights, texture }
            });
            let active = enabled && layer.adjustments.exposure != 0.0 && layer.has_coverage();
            let old_output = old.as_ref().and_then(|old| old.output.as_ref());
            let output = if active {
                let changed = upstream_changed
                    || mask_changed
                    || old_output.is_none()
                    || old.as_ref().is_some_and(|old| {
                        old.enabled != enabled || old.layer.adjustments.exposure != layer.adjustments.exposure
                    });
                let dst = old_output
                    .cloned()
                    .unwrap_or_else(|| buffer(device, source.data.len() as u64 * 4));
                if changed {
                    let data = lx_op_exposure::Data::from_committed(
                        0.0,
                        layer.adjustments.exposure,
                        0.0,
                        0.0,
                        false,
                    );
                    let (_, scale) = lx_op_exposure::black_scale(&data);
                    let opacity = (100.0 * layer.opacity * 0.01).clamp(0.0, 1.0);
                    let params = [
                        size[0],
                        size[1],
                        scale.to_bits(),
                        u32::from(brush.is_some()),
                        u32::from(layer.invert),
                        opacity.to_bits(),
                    ];
                    let stroke = brush.as_ref().map_or(&coverage, |brush| &brush.weights);
                    dispatch(
                        device,
                        &mut encoder,
                        &self.expose,
                        size,
                        &params,
                        &[
                            (7, stroke.as_entire_binding()),
                            (2, coverage.as_entire_binding()),
                            (3, input.as_entire_binding()),
                            (4, dst.as_entire_binding()),
                        ],
                    );
                    rerendered += 1;
                }
                input = dst.clone();
                upstream_changed = changed;
                Some(dst)
            } else {
                upstream_changed |= old_output.is_some();
                None
            };
            next.push(CachedLayer {
                layer: layer.clone(),
                enabled,
                coverage,
                brush,
                output,
            });
        }
        self.layers = next;
        cpu.retain(layers, &mut self.coverage);
        if let Some((plan,pipe))=grain {
            // Never modify a reusable layer output or the guide.
            let bytes=u64::from(size[0])*u64::from(size[1])*16;
            if self.grained.as_ref().is_none_or(|b|b.size()!=bytes) {
                self.grained=Some(device.checked_buffer(&wgpu::BufferDescriptor{
                    label:Some("Grain after masks"),size:bytes,
                    usage:wgpu::BufferUsages::STORAGE|wgpu::BufferUsages::COPY_DST,mapped_at_creation:false,
                }));
            }
            let dst=self.grained.as_ref().unwrap();
            encoder.copy_buffer_to_buffer(&input,0,dst,0,bytes);
            self.core.queue.submit([encoder.finish()]);
            pipe.grain_snapshot(dst,plan,size[0],size[1]);
            input=dst.clone();
            encoder=device.create_command_encoder(&Default::default());
        }
        let display = texture(device, size);
        dispatch(
            device,
            &mut encoder,
            &self.present,
            size,
            &size,
            &[
                (3, input.as_entire_binding()),
                (5, self.lut.as_entire_binding()),
                (
                    6,
                    wgpu::BindingResource::TextureView(&display.create_view(&Default::default())),
                ),
            ],
        );
        self.core.queue.submit([encoder.finish()]);
        if std::env::var_os("LX_MASK_TIMING").is_some() {
            eprintln!(
                "Fit mask GPU submit {:.2} ms, image/coverage upload {uploaded} B, brush rectangle pixels {dirty_pixels}, exposure stages {rerendered}, readback 0 B",
                started.elapsed().as_secs_f64() * 1e3
            );
        }
        Ok(RenderedMask {
            texture: display,
            overlays,
            uploaded,
            dirty_pixels,
            rerendered,
            coverage: self.coverage.clone(),
        })
    }
}

fn stamp(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::ComputePipeline,
    size: [u32; 2],
    weights: &wgpu::Buffer,
    a: Pos,
    b: Pos,
    stroke: &Stroke,
) -> u64 {
    let radius = stroke.radius.max(1e-4);
    let bounds = |axis: usize| {
        let extent = size[axis];
        let lo = ((a[axis].min(b[axis]) - radius) * extent as f32).floor() as u32;
        let hi = ((a[axis].max(b[axis]) + radius) * extent as f32).ceil() as u32;
        lo.min(extent)..hi.min(extent)
    };
    let (x, y) = (bounds(0), bounds(1));
    let rect = [x.end - x.start, y.end - y.start];
    if rect.contains(&0) {
        return 0;
    }
    let params = [
        size[0],
        size[1],
        x.start,
        y.start,
        rect[0],
        rect[1],
        a[0].to_bits(),
        a[1].to_bits(),
        b[0].to_bits(),
        b[1].to_bits(),
        radius.to_bits(),
        stroke.feather.clamp(0.0, 1.0).to_bits(),
        stroke.flow.clamp(0.0, 1.0).to_bits(),
    ];
    dispatch(
        device,
        encoder,
        pipeline,
        rect,
        &params,
        &[(1, weights.as_entire_binding())],
    );
    u64::from(rect[0]) * u64::from(rect[1])
}

fn upload(device: &wgpu::Device, contents: &[u8]) -> wgpu::Buffer {
    device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Fit layer data"),
        contents,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
    })
}

fn buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.checked_buffer(&wgpu::BufferDescriptor {
        label: Some("Fit layer work buffer"),
        size,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    })
}

fn texture(device: &wgpu::Device, [width, height]: [u32; 2]) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Fit layer preview"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

fn dispatch(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::ComputePipeline,
    [w, h]: [u32; 2],
    params: &[u32],
    resources: &[(u32, wgpu::BindingResource<'_>)],
) {
    let params = upload(device, bytemuck::cast_slice(params));
    let mut entries = vec![wgpu::BindGroupEntry {
        binding: 0,
        resource: params.as_entire_binding(),
    }];
    entries.extend(
        resources
            .iter()
            .map(|(binding, resource)| wgpu::BindGroupEntry {
                binding: *binding,
                resource: resource.clone(),
            }),
    );
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Fit layer stage"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    });
    let mut pass = encoder.begin_compute_pass(&Default::default());
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &group, &[]);
    pass.dispatch_workgroups(w.div_ceil(16), h.div_ceil(16), 1);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_output(gpu: &MaskFit, layer: usize) -> Vec<f32> {
        let output = gpu.layers[layer].output.as_ref().unwrap();
        let staging = gpu.core.device.checked_buffer(&wgpu::BufferDescriptor {
            label: Some("Fit mask parity readback"),
            size: output.size(),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = gpu.core.device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(output, 0, &staging, 0, output.size());
        gpu.core.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        staging
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });
        gpu.core.wait();
        rx.recv_timeout(std::time::Duration::from_secs(5))
            .unwrap()
            .unwrap();
        bytemuck::cast_slice(&staging.slice(..).get_mapped_range().unwrap()).to_vec()
    }

    #[test]
    fn appended_and_rewound_strokes_match_the_fit_cpu_compositor() {
        let _quiet = crate::heavy_test();
        let core = Core::headless().unwrap();
        let mut gpu = MaskFit::new(core, crate::display::EncodeLut::new().codes());
        let source = Arc::new(
            ImageF32::new(
                173,
                101,
                4,
                (0..173 * 101)
                    .flat_map(|i| {
                        let c = (i % 127) as f32 / 254.0;
                        [c, c * 0.9, c * 0.8, 0.2]
                    })
                    .collect(),
            )
            .unwrap(),
        );
        let mut first = Layer::new(1);
        first.components.push(Component::new(Source::Circle {
            center: [0.55, 0.45],
            radius: 0.15,
            feather: 0.12,
        }));
        first.adjustments.exposure = -0.7;
        let mut second = Layer::new(2);
        second
            .components
            .push(Component::new(Source::Reuse { layer: 1 }));
        second.opacity = 0.62;
        second.invert = true;
        second.adjustments.exposure = 0.8;
        let mut layers = [first, second];
        let points = [[0.2, 0.25], [0.5, 0.51], [0.52, 0.33], [0.90, 0.8]];
        let mut worst = 0.0f32;
        for (step, count) in [1, 2, 4, 2, 4].into_iter().enumerate() {
            layers[1].components.truncate(1);
            layers[1].components.push(Component::new(Source::Geometry {
                shape: Shape::Brush {
                    strokes: vec![Stroke {
                        points: points[..count].to_vec(),
                        flow: 0.76,
                        ..Stroke::default()
                    }],
                },
            }));
            let rendered = gpu.render(source.clone(), &layers).unwrap();
            assert_eq!(rendered.rerendered, if step == 0 { 2 } else { 1 });
            assert!(rendered.dirty_pixels > 0);
            if step != 0 {
                assert_eq!(rendered.uploaded, 0);
            }
            let actual = read_output(&gpu, 1);
            let reference = crate::masks::apply(&source, &layers).unwrap();
            assert_eq!(actual.len(), reference.data.len());
            for (a, b) in actual.iter().zip(&reference.data) {
                assert!(a.is_finite() && b.is_finite());
                worst = worst.max((a - b).abs());
            }
        }
        eprintln!(
            "Fit CPU/GPU exposure and brush: {} float lanes, max absolute error {worst}",
            source.data.len() * 5
        );
        assert!(worst <= 1e-5, "max absolute error {worst}");
    }

    #[test]
    fn fit_mask_reuses_weights_but_reblends_a_new_guide() {
        let _quiet = crate::heavy_test();
        let core = Core::headless().unwrap();
        let mut gpu = MaskFit::new(core, crate::display::EncodeLut::new().codes());
        for name in ["ai", "path", "refine"] {
            let layers = [crate::headless::zoom_mask(name).unwrap()];
            for v in [0.2, 0.4] {
                let source = Arc::new(ImageF32::new(160, 96, 4, [v, 0.16, 0.12, 0.8].repeat(160 * 96)).unwrap());
                let rendered = gpu.render(source.clone(), &layers).unwrap();
                if v == 0.4 {
                    let base = source.data.len() as u64 * 4;
                    assert_eq!(rendered.uploaded == base, name != "refine");
                }
                let expected = crate::masks::apply(&source, &layers).unwrap();
                let actual = read_output(&gpu, 0);
                assert_eq!(expected.data.len(), actual.len());
                for (a, b) in actual.iter().zip(&expected.data) {
                    assert!((a - b).abs() <= 1e-5, "{name}");
                }
            }
        }
    }

    #[test]
    fn grouped_exposure_matches_cpu_when_members_move() {
        let _quiet = crate::heavy_test();
        let core = Core::headless().unwrap();
        let mut gpu = MaskFit::new(core, crate::display::EncodeLut::new().codes());
        let source = Arc::new(ImageF32::new(160, 96, 4, [0.2, 0.16, 0.12, 0.8].repeat(160 * 96)).unwrap());
        let mut layers = [Layer::group(1), Layer::group(2), Layer::new(3), Layer::new(4)];
        layers[1].parent = Some(1);
        layers[2].parent = Some(2);
        for (index, x) in [(2, 0.42), (3, 0.6)] {
            layers[index].components.push(Component::new(Source::Circle {
                center: [x, 0.48], radius: 0.18, feather: 0.12,
            }));
        }
        for (index, exposure) in [0.6, 0.4, -0.3, 0.7].into_iter().enumerate() {
            layers[index].adjustments.exposure = exposure;
        }
        let mut worst = 0.0f32;
        for parent in [None, Some(1), Some(2), None] {
            layers[3].parent = parent;
            gpu.render(source.clone(), &layers).unwrap();
            let actual = read_output(&gpu, 3);
            let reference = crate::masks::apply(&source, &layers).unwrap();
            for (actual, expected) in actual.iter().zip(&reference.data) {
                assert!(actual.is_finite() && expected.is_finite());
                worst = worst.max((actual - expected).abs());
            }
        }
        eprintln!("Grouped exposure GPU twin: {} lanes, max error {worst}", source.data.len() * 4);
        assert!(worst <= 1e-5, "max absolute error {worst}");
    }
}
