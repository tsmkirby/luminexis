use crate::gpu::allocation::CheckedBuffer as _;
use super::{build_stage_with_rounding, StagePipe};
use bytemuck::{Pod, Zeroable};
use lx_op_filmicrgb::{
    pixels::{get_scales, Ctx},
    Data,
};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    width: u32,
    height: u32,
    stride: u32,
    step: u32,
    level: u32,
    scales: u32,
    variant: u32,
    distribution: u32,
    normalize: f32,
    feather: f32,
    noise: f32,
    gamma: f32,
    gamma_comp: f32,
    beta: f32,
    beta_comp: f32,
    delta: f32,
}

// Exact UCRT math over the discrete input domains used by reconstruction.
const RANDOM_SIZE: usize = 1 << 24;
const MASK_LOW_SIZE: usize = 8 * (1 << 19);
const MASK_SIZE: usize = MASK_LOW_SIZE + 32 * (1 << 20) + 1;
fn reconstruction_table() -> &'static [f32] {
    static TABLE: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let mut values = vec![0.0; RANDOM_SIZE * 3 + MASK_SIZE];
        let workers = std::thread::available_parallelism().map_or(1, usize::from);
        let chunk = values.len().div_ceil(workers);
        std::thread::scope(|scope| {
            for (part, band) in values.chunks_mut(chunk).enumerate() {
                scope.spawn(move || {
                    for (offset, out) in band.iter_mut().enumerate() {
                        let i = part * chunk + offset;
                        let u = (i % RANDOM_SIZE) as f32 * (1.0 / RANDOM_SIZE as f32);
                        *out = if i < RANDOM_SIZE {
                            (-2.0 * lx_op_filmicrgb::crt::log(u.max(f32::MIN_POSITIVE))).sqrt()
                        } else if i < 2 * RANDOM_SIZE {
                            lx_op_filmicrgb::crt::cos(6.283185307179586f32 * u)
                        } else if i < 3 * RANDOM_SIZE {
                            lx_op_filmicrgb::crt::sin(6.283185307179586f32 * u)
                        } else {
                            let offset = i - 3 * RANDOM_SIZE;
                            let arg = if offset < MASK_LOW_SIZE {
                                -24.0 + offset as f32 * (1.0 / (1 << 19) as f32)
                            } else {
                                (offset as i64 - MASK_LOW_SIZE as i64 - 16 * (1 << 20)) as f32
                                    * (1.0 / (1 << 20) as f32)
                            };
                            1.0 / (1.0 + lx_op_filmicrgb::crt::exp2(arg))
                        };
                    }
                });
            }
        });
        values
    })
}

fn precise_f64(device: &wgpu::Device) -> bool {
    device.features().contains(wgpu::Features::SHADER_F64)
        && device.features().contains(wgpu::Features::PASSTHROUGH_SHADERS)
}

fn recon_wgsl(device: &wgpu::Device) -> String {
    if precise_f64(device) {
        // Vulkan keeps the original f64 division and square root. Those
        // helpers are what made highlight reconstruction match the CPU port.
        return include_str!("../filmic_recon_f64.wgsl").to_owned();
    }
    format!(
        "{}\n{}\n{}\n{}",
        include_str!("../ieee32.wgsl"),
        include_str!("../ucrt_pow_tables_df64.wgsl"),
        include_str!("../ucrt_pow_df64.wgsl"),
        include_str!("../filmic_recon.wgsl"),
    )
}

// All committed fields read by encode, independent of the downstream spline.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Key(u64, [u32; 15]);
impl Key {
    pub fn new(input: u64, d: &Data, ctx: &Ctx<'_>, stride: u32) -> Self {
        Self(input, [ctx.roi_width as u32, ctx.roi_height as u32, stride,
            ctx.roi_scale.to_bits(), ctx.iscale.to_bits(),
            get_scales(ctx.roi_scale, ctx.iscale, ctx.buf_w, ctx.buf_h) as u32,
            d.normalize.to_bits(), d.reconstruct_threshold.to_bits(), d.reconstruct_feather.to_bits(),
            d.noise_level.to_bits(), d.noise_distribution as u32, d.high_quality_reconstruction as u32,
            d.reconstruct_structure_vs_texture.to_bits(), d.reconstruct_grey_vs_color.to_bits(),
            d.reconstruct_bloom_vs_details.to_bits()])
    }
}

pub(super) struct ReconPipes {
    pub kept: std::sync::Mutex<Option<(Key, wgpu::Buffer)>>,
    table: wgpu::Buffer,
    mask: StagePipe,
    inpaint: StagePipe,
    init: StagePipe,
    vertical: StagePipe,
    horizontal: StagePipe,
    subtract: StagePipe,
    subtract_in_place: StagePipe,
    accumulate: StagePipe,
    ratios: StagePipe,
    restore: StagePipe,
}
impl ReconPipes {
    pub fn auxiliary_bytes(&self) -> u64 {
        self.table.size() + self.kept.lock().unwrap().as_ref().map_or(0, |(_, b)| b.size())
    }
    pub fn new(device: &wgpu::Device) -> Self {
        let code = recon_wgsl(device);
        let make = |name, bindings: &[(u32, bool)]| {
            build_stage_with_rounding(device, name, &code, name, bindings, true)
        };
        let table = device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("filmic reconstruction math"),
            contents: bytemuck::cast_slice(reconstruction_table()),
            usage: wgpu::BufferUsages::STORAGE,
        });
        Self {
            table,
            kept: Default::default(),
            mask: make(
                "clipped_mask",
                &[(0, true), (4, false), (6, false), (7, true), (8, true)],
            ),
            inpaint: make(
                "inpaint",
                &[
                    (0, true),
                    (3, false),
                    (4, false),
                    (6, false),
                    (7, true),
                    (8, true),
                ],
            ),
            init: make(
                "init",
                &[(0, true), (3, false), (4, false), (6, false), (7, true)],
            ),
            vertical: make("blur_v", &[(0, true), (3, false), (6, false), (7, true)]),
            horizontal: make("blur_h", &[(0, true), (3, false), (6, false), (7, true)]),
            subtract: make(
                "subtract",
                &[(0, true), (1, true), (3, false), (6, false), (7, true)],
            ),
            subtract_in_place: make(
                "subtract_in_place",
                &[(1, true), (3, false), (6, false), (7, true)],
            ),
            accumulate: make(
                "accumulate",
                &[
                    (0, true),
                    (1, true),
                    (2, true),
                    (3, false),
                    (4, false),
                    (6, false),
                    (7, true),
                ],
            ),
            ratios: make(
                "ratios",
                &[(0, true), (3, false), (5, false), (6, false), (7, true)],
            ),
            restore: make("restore", &[(3, false), (5, false), (6, false), (7, true)]),
        }
    }

    /// Record the complete reconstruction. If the mask counts at most nine
    /// pixels, init simply copies the source and the remaining passes exit.
    pub fn encode(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        input: &wgpu::Buffer,
        d: &Data,
        ctx: &Ctx<'_>,
        stride: u32,
        first_timestamp: Option<(&wgpu::QuerySet, u32)>,
    ) -> wgpu::Buffer {
        let width = ctx.roi_width as u32;
        let height = ctx.roi_height as u32;
        let pixels = u64::from(stride) * u64::from(height);
        let buffer = |label, size| {
            device.checked_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let mask = buffer("filmic-recon-mask", pixels * 4);
        let norms = buffer("filmic-recon-norms", pixels * 4);
        let count = buffer("filmic-clipped-count", 4);
        let inpainted = buffer("filmic-inpainted", pixels * 16);
        let lf = [
            buffer("filmic-lf-even", pixels * 16),
            buffer("filmic-lf-odd", pixels * 16),
        ];
        let temp = buffer("filmic-blur-temp", pixels * 16);
        let smoothed = buffer("filmic-hf-smoothed", pixels * 16);
        let acc = buffer("filmic-reconstruction", pixels * 16);
        encoder.clear_buffer(&count, 0, None);
        let params = Params {
            width,
            height,
            stride,
            step: 1,
            level: 0,
            scales: get_scales(ctx.roi_scale, ctx.iscale, ctx.buf_w, ctx.buf_h) as u32,
            variant: 0,
            distribution: d.noise_distribution as u32,
            normalize: d.normalize,
            feather: d.reconstruct_feather,
            noise: (d.noise_level / (ctx.iscale / ctx.roi_scale).max(1.0))
                * (1.0 / d.reconstruct_threshold),
            gamma: d.reconstruct_structure_vs_texture,
            gamma_comp: 1.0 - d.reconstruct_structure_vs_texture,
            beta: d.reconstruct_grey_vs_color,
            beta_comp: 1.0 - d.reconstruct_grey_vs_color,
            delta: d.reconstruct_bloom_vs_details,
        };
        let param_buffer = |p: &Params| {
            device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("filmic-recon-params"),
                contents: bytemuck::bytes_of(p),
                usage: wgpu::BufferUsages::STORAGE,
            })
        };
        let base = param_buffer(&params);
        macro_rules! dispatch {
            ($pipe:expr, $bindings:expr, $timestamp:expr) => {{
                let pipe: &StagePipe = $pipe;
                let bindings: &[(u32, &wgpu::Buffer)] = $bindings;
                let timestamp: Option<(&wgpu::QuerySet, u32)> = $timestamp;
            let entries: Vec<_> = bindings
                .iter()
                .map(|(binding, buffer)| wgpu::BindGroupEntry {
                    binding: *binding,
                    resource: buffer.as_entire_binding(),
                })
                .collect();
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("filmic reconstruction"),
                layout: &pipe.layout,
                entries: &entries,
            });
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("filmic reconstruction"),
                timestamp_writes: timestamp.map(|(query_set, index)| {
                    wgpu::ComputePassTimestampWrites {
                        query_set,
                        beginning_of_pass_write_index: Some(index),
                        end_of_pass_write_index: None,
                    }
                }),
            });
            pass.set_pipeline(&pipe.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(width.div_ceil(16), height.div_ceil(16), 1);
            }};
        }
        dispatch!(&self.mask,
            &[
                (0, input),
                (4, &mask),
                (6, &count),
                (7, &base),
                (8, &self.table),
            ],
            first_timestamp
        );
        dispatch!(&self.inpaint,
            &[
                (0, input),
                (3, &inpainted),
                (4, &mask),
                (6, &count),
                (7, &base),
                (8, &self.table),
            ],
            None
        );
        for pass_index in 0..=d.high_quality_reconstruction.max(0) {
            let variant = u32::from(pass_index != 0);
            let pass_params = Params { variant, ..params };
            let pass_buffer = param_buffer(&pass_params);
            if variant != 0 {
                dispatch!(&self.ratios,
                    &[
                        (0, &acc),
                        (3, &inpainted),
                        (5, &norms),
                        (6, &count),
                        (7, &pass_buffer),
                    ],
                    None
                );
            }
            dispatch!(&self.init,
                &[
                    (0, &inpainted),
                    (3, &acc),
                    (4, &mask),
                    (6, &count),
                    (7, &pass_buffer),
                ],
                None
            );
            for level in 0..params.scales {
                // The previous low-pass plane becomes the raw detail plane.
                let detail = if level == 0 {
                    &inpainted
                } else {
                    &lf[(level % 2) as usize]
                };
                let low = &lf[((level + 1) % 2) as usize];
                let raw = &lf[(level % 2) as usize];
                let level_buffer = param_buffer(&Params {
                    level,
                    step: 1 << level,
                    ..pass_params
                });
                let hf_buffer = param_buffer(&Params {
                    level,
                    step: 1,
                    ..pass_params
                });
                dispatch!(&self.vertical,
                    &[(0, detail), (3, &temp), (6, &count), (7, &level_buffer)],
                    None
                );
                dispatch!(&self.horizontal,
                    &[(0, &temp), (3, low), (6, &count), (7, &level_buffer)],
                    None
                );
                if level == 0 {
                    dispatch!(&self.subtract,
                        &[
                            (0, detail),
                            (1, low),
                            (3, raw),
                            (6, &count),
                            (7, &level_buffer),
                        ],
                        None
                    );
                } else {
                    dispatch!(&self.subtract_in_place,
                        &[(1, low), (3, raw), (6, &count), (7, &level_buffer)],
                        None
                    );
                }
                dispatch!(&self.vertical,
                    &[(0, raw), (3, &temp), (6, &count), (7, &hf_buffer)],
                    None
                );
                dispatch!(&self.horizontal,
                    &[(0, &temp), (3, &smoothed), (6, &count), (7, &hf_buffer)],
                    None
                );
                dispatch!(&self.accumulate,
                    &[
                        (0, &smoothed),
                        (1, low),
                        (2, raw),
                        (3, &acc),
                        (4, &mask),
                        (6, &count),
                        (7, &level_buffer),
                    ],
                    None
                );
            }
            if variant != 0 {
                dispatch!(&self.restore,
                    &[(3, &acc), (5, &norms), (6, &count), (7, &pass_buffer)],
                    None
                );
            }
        }
        acc
    }
}

#[test]
fn reconstruction_dependencies() {
    let ctx = Ctx { roi_width: 320, roi_height: 240, roi_scale: 1., iscale: 1.,
        buf_w: 320, buf_h: 240, fast_pipe: false, work: None, export: None };
    let d = lx_op_filmicrgb::commit_params(&Default::default());
    let key = Key::new(1, &d, &ctx, 320);
    assert_ne!(key, Key::new(2, &d, &ctx, 320));
    assert_ne!(key, Key::new(1, &d, &ctx, 384));
    macro_rules! changes {
        ($($field:ident),*) => { $({
            let mut changed = d;
            changed.$field += 1.;
            assert_ne!(key, Key::new(1, &changed, &ctx, 320), stringify!($field));
        })* };
    }
    changes!(normalize, reconstruct_threshold, reconstruct_feather, noise_level,
        reconstruct_structure_vs_texture, reconstruct_grey_vs_color, reconstruct_bloom_vs_details);
    let mut changed = d;
    changed.high_quality_reconstruction += 1;
    assert_ne!(key, Key::new(1, &changed, &ctx, 320));
    changed = d;
    changed.noise_distribution += 1;
    assert_ne!(key, Key::new(1, &changed, &ctx, 320));
    changed = d;
    changed.output_power += 1.;
    assert_eq!(key, Key::new(1, &changed, &ctx, 320));
}
