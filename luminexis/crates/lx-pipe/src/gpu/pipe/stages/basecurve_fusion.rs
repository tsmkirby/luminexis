use crate::gpu::allocation::CheckedBuffer as _;
use super::{BaseGpu, StagePipe};
use crate::gpu::pipe::build_stage_with_rounding;
use bytemuck::{Pod, Zeroable};
use std::cell::RefCell;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Dims {
    w: u32,
    h: u32,
    stride: u32,
    first: u32,
    top_weight_scale: f32,
}

struct Workspace {
    levels: Vec<(u32, u32)>,
    radius: u32,
    col: Vec<wgpu::Buffer>,
    comb: Vec<wgpu::Buffer>,
    scratch: wgpu::Buffer,
}

impl Workspace {
    fn new(device: &wgpu::Device, w: u32, h: u32, radius: u32) -> Self {
        let mut levels = vec![(w, h)];
        while levels.len() < 8 {
            let (x, y) = *levels.last().unwrap();
            let next = (x.div_ceil(2), y.div_ceil(2));
            if (1u32 << levels.len()) > w.min(radius) || next.0 < 4 || next.1 < 4 {
                break;
            }
            levels.push(next);
        }
        let buffer = |label, x: u32, y: u32| {
            device.checked_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: u64::from(x) * u64::from(y) * 16,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            })
        };
        let col = levels
            .iter()
            .map(|&(x, y)| buffer("basecurve gaussian", x, y))
            .collect();
        let comb = levels
            .iter()
            .map(|&(x, y)| buffer("basecurve combined", x, y))
            .collect();
        Self {
            levels,
            radius,
            col,
            comb,
            scratch: buffer("basecurve reduction scratch", w.div_ceil(2), h),
        }
    }
}

pub(super) struct Fusion {
    curve: StagePipe,
    reduce_h: StagePipe,
    reduce_v: StagePipe,
    adjust: StagePipe,
    blend: StagePipe,
    blend_top: StagePipe,
    normalize_top: StagePipe,
    reconstruct: StagePipe,
    finalize: StagePipe,
    workspace: RefCell<Option<Workspace>>,
}
impl Fusion {
    pub(super) fn workspace_bytes(&self) -> u64 {
        self.workspace.borrow().as_ref().map_or(0, |s| {
            s.col
                .iter()
                .chain(&s.comb)
                .map(wgpu::Buffer::size)
                .sum::<u64>()
                + s.scratch.size()
        })
    }

    pub(super) fn release_workspace(&self) {
        self.workspace.borrow_mut().take();
    }

    pub(super) fn new(device: &wgpu::Device) -> Self {
        let code = super::fusion_wgsl(device);
        let make = |entry, bindings: &[(u32, bool)]| {
            build_stage_with_rounding(device, entry, &code, entry, bindings, true)
        };
        let reduce = &[(0, true), (1, false), (3, true)];
        let expand = &[(1, false), (2, true), (3, true)];
        Self {
            curve: build_stage_with_rounding(
                device,
                "fusion_curve",
                &super::base_wgsl(device),
                "fusion_curve",
                &[(0, true), (1, false), (2, true), (3, true)],
                true,
            ),
            reduce_h: make("reduce_h", reduce),
            reduce_v: make("reduce_v", reduce),
            adjust: make("adjust", expand),
            blend: make("blend", &[(0, true), (1, false), (2, true), (3, true)]),
            blend_top: make("blend_top", reduce),
            normalize_top: make("normalize_top", &[(1, false), (3, true)]),
            reconstruct: make("reconstruct", expand),
            finalize: make("finalize", &[(0, true), (1, false), (2, true), (3, true)]),
            workspace: RefCell::new(None),
        }
    }
    pub(super) fn encode(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        src: &wgpu::Buffer,
        dst: &wgpu::Buffer,
        lut: &wgpu::Buffer,
        mut base: BaseGpu,
        multipliers: &[f32],
        radius: u32,
        start: Option<(&wgpu::QuerySet, u32)>,
        end: Option<(&wgpu::QuerySet, u32)>,
    ) {
        let mut cache = self.workspace.borrow_mut();
        if cache
            .as_ref()
            .is_none_or(|s| s.levels[0] != (base.width, base.height) || s.radius != radius)
        {
            *cache = Some(Workspace::new(device, base.width, base.height, radius));
        }
        let s = cache.as_ref().unwrap();
        let params = |bytes: &[u8]| {
            device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("basecurve fusion parameters"),
                contents: bytes,
                usage: wgpu::BufferUsages::STORAGE,
            })
        };
        let dims = |first| {
            s.levels
                .iter()
                .map(|&(w, h)| {
                    params(bytemuck::bytes_of(&Dims {
                        w,
                        h,
                        stride: base.stride,
                        first,
                        // The CPU port skips the undefined first reduction on
                        // single-level images. With zero detail, contrast is 0.1.
                        top_weight_scale: if s.levels.len() == 1 { 0.1 } else { 1.0 },
                    }))
                })
                .collect::<Vec<_>>()
        };
        let first_dims = dims(1);
        let rest_dims = dims(0);
        let mut dispatch =
            |pipe: &StagePipe, pairs: &[(u32, &wgpu::Buffer)], w: u32, h: u32, first, last| {
                let entries = pairs
                    .iter()
                    .map(|&(binding, b)| wgpu::BindGroupEntry {
                        binding,
                        resource: b.as_entire_binding(),
                    })
                    .collect::<Vec<_>>();
                let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &pipe.layout,
                    entries: &entries,
                });
                let timestamp_writes = if first {
                    start.map(|(set, index)| wgpu::ComputePassTimestampWrites {
                        query_set: set,
                        beginning_of_pass_write_index: Some(index),
                        end_of_pass_write_index: None,
                    })
                } else if last {
                    end.map(|(set, index)| wgpu::ComputePassTimestampWrites {
                        query_set: set,
                        beginning_of_pass_write_index: None,
                        end_of_pass_write_index: Some(index),
                    })
                } else {
                    None
                };
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("basecurve fusion"),
                    timestamp_writes,
                });
                pass.set_pipeline(&pipe.pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.dispatch_workgroups(w.div_ceil(16), h.div_ceil(16), 1);
            };
        let top = s.levels.len() - 1;
        for (e, &mul) in multipliers.iter().enumerate() {
            let ds = if e == 0 { &first_dims } else { &rest_dims };
            base.mul = mul;
            let cp = params(bytemuck::bytes_of(&base));
            dispatch(
                &self.curve,
                &[(0, src), (1, &s.col[0]), (2, lut), (3, &cp)],
                base.width,
                base.height,
                e == 0,
                false,
            );
            let reduce = |k: usize,
                          dispatch: &mut dyn FnMut(
                &StagePipe,
                &[(u32, &wgpu::Buffer)],
                u32,
                u32,
                bool,
                bool,
            )| {
                let (_, h) = s.levels[k];
                let (cw, ch) = s.levels[k + 1];
                dispatch(
                    &self.reduce_h,
                    &[(0, &s.col[k]), (1, &s.scratch), (3, &ds[k])],
                    cw,
                    h,
                    false,
                    false,
                );
                dispatch(
                    &self.reduce_v,
                    &[(0, &s.scratch), (1, &s.col[k + 1]), (3, &ds[k])],
                    cw,
                    ch,
                    false,
                    false,
                );
            };
            if top > 0 {
                reduce(0, &mut dispatch);
                dispatch(
                    &self.adjust,
                    &[(1, &s.col[0]), (2, &s.col[1]), (3, &ds[0])],
                    base.width,
                    base.height,
                    false,
                    false,
                );
            }
            for k in 0..top {
                reduce(k, &mut dispatch);
            }
            for k in (0..=top).rev() {
                let (w, h) = s.levels[k];
                if k == top {
                    dispatch(
                        &self.blend_top,
                        &[(0, &s.col[k]), (1, &s.comb[k]), (3, &ds[k])],
                        w,
                        h,
                        false,
                        false,
                    );
                } else {
                    dispatch(
                        &self.blend,
                        &[
                            (0, &s.col[k]),
                            (1, &s.comb[k]),
                            (2, &s.col[k + 1]),
                            (3, &ds[k]),
                        ],
                        w,
                        h,
                        false,
                        false,
                    );
                }
            }
        }
        for k in (0..=top).rev() {
            let (w, h) = s.levels[k];
            if k == top {
                dispatch(
                    &self.normalize_top,
                    &[(1, &s.comb[k]), (3, &rest_dims[k])],
                    w,
                    h,
                    false,
                    false,
                );
            } else {
                dispatch(
                    &self.reconstruct,
                    &[(1, &s.comb[k]), (2, &s.comb[k + 1]), (3, &rest_dims[k])],
                    w,
                    h,
                    false,
                    false,
                );
            }
        }
        dispatch(
            &self.finalize,
            &[(0, src), (1, dst), (2, &s.comb[0]), (3, &rest_dims[0])],
            base.width,
            base.height,
            false,
            true,
        );
    }
}
