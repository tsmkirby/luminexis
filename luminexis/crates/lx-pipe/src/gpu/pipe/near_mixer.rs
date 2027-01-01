//! The Mixer of a zoomed drag when Clarity follows it.
//!
//! Clarity reads the whole photo, but far from the visible part only its
//! coarse levels do. The Mixer therefore runs at full size on the visible part
//! plus [`crate::near_mixer::REACH`], and on a reduced picture for the rest.
//! Only its change is enlarged and added to the full-size photo there.
//! The frame after the drag runs the ordinary Mixer.
use super::{stages, GpuError, GpuPipe, Images, Stage, StagePipe, IMAGE};
use super::{build_stage_with_rounding, param_buffer};
use super::stages::run::bind_at;
use crate::near_mixer::{self, REDUCTION};

const WGSL: &str = include_str!("../near_mixer.wgsl");

#[derive(Default)]
pub(super) struct NearMixer {
    /// Requested by the history of this frame.
    rect: Option<[u32; 4]>,
    kernels: Option<[StagePipe; 3]>,
}

impl GpuPipe {
    /// A change of the request makes the last Mixer result stale.
    pub(crate) fn set_near_mixer(&mut self, rect: Option<[u32; 4]>) {
        if self.near_mixer.rect != rect {
            self.near_mixer.rect = rect;
            self.plan.touch(Stage::ColorEqual);
        }
    }

    pub(super) fn near_mixer_pipelines(&mut self) -> [StagePipe; 3] {
        let device = &self.core.device;
        self.near_mixer.kernels.get_or_insert_with(|| {
            let build = |entry: &str, bindings: &[u32]| {
                let mut all: Vec<_> = bindings.iter().map(|b| (*b, false)).collect();
                all.push((4, true));
                build_stage_with_rounding(device, entry, WGSL, entry, &all, false)
            };
            [build("reduce", &[0, 1, 2]), build("cut", &[0, 3]), build("spread", &[0, 1, 2, 3])]
        }).clone()
    }

    /// The part that has to be exact, if this frame can use the split at all.
    pub(super) fn near_mixer_rect(&self) -> Option<[u32; 4]> {
        let keep = self.near_mixer.rect.filter(|_| self.native_running && !self.transient_frame)?;
        let inner = self.clarity_window?;
        near_mixer::covers(keep, inner, [self.width, self.height]).then_some(keep)
    }

    pub(super) fn run_near_mixer(&mut self, keep: [u32; 4]) -> Result<(), GpuError> {
        let full = [self.width, self.height];
        let stride = self.stride;
        let cut = near_mixer::input(keep, full);
        let small = full.map(|n| n.div_ceil(REDUCTION));
        let [small_stride, near_stride] = [small[0], cut[2]].map(super::super::layout::row_stride);
        let params = param_buffer(&self.core.device, "near Mixer", 80);
        self.core.queue.write_buffer(&params, 0, bytemuck::cast_slice(&[
            [full[0], full[1], stride, REDUCTION], [small[0], small[1], small_stride, 0], cut, keep, [near_stride, 0, 0, 0],
        ]));
        let [reduce, take, spread] = self.near_mixer_pipelines();
        let small_bytes = u64::from(small_stride) * u64::from(small[1]) * 16;
        let near_bytes = u64::from(near_stride) * u64::from(cut[3]) * 16;
        let before = self.pooled("near-mixer-before", small_bytes);
        let after = self.pooled("near-mixer-after", small_bytes);
        let near = self.pooled("near-mixer", near_bytes);
        let image = self.images.as_ref().expect("native frame").exposure.clone();
        let run = |pipe: &Self, steps: &[(&StagePipe, &[(u32, &wgpu::Buffer)], [u32; 2])]| {
            let mut encoder = pipe.core.device.create_command_encoder(&Default::default());
            for (kernel, bindings, size) in steps {
                let mut all = bindings.to_vec();
                all.push((4, &params));
                let group = bind_at(&pipe.core.device, &kernel.layout, &all);
                let mut pass = encoder.begin_compute_pass(&Default::default());
                pass.set_pipeline(&kernel.pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.dispatch_workgroups(size[0].div_ceil(16), size[1].div_ceil(16), 1);
            }
            pipe.core.queue.submit([encoder.finish()]);
        };
        run(self, &[
            (&reduce, &[(0, &image), (1, &before), (2, &after)], small),
            (&take, &[(0, &image), (3, &near)], [cut[2], cut[3]]),
        ]);
        let mixed = self.mix_plane(&after, [small[0], small[1], small_stride], 1. / REDUCTION as f32)
            .and_then(|()| self.mix_plane(&near, [cut[2], cut[3], near_stride], 1.));
        if mixed.is_ok() {
            run(self, &[(&spread, &[(0, &image), (1, &before), (2, &after), (3, &near)], full)]);
        }
        for (buffer, bytes) in [(before, small_bytes), (after, small_bytes), (near, near_bytes)] {
            self.pool.recycle(buffer, bytes, IMAGE);
        }
        mixed
    }

    /// The ordinary Mixer on another plane, at a fraction of the frame's scale.
    fn mix_plane(&mut self, plane: &wgpu::Buffer, [width, height, stride]: [u32; 3], scale: f32) -> Result<(), GpuError> {
        let pixels = u64::from(stride) * u64::from(height);
        let frame = self.images.replace(Images {
            source: None, source_cpu: Vec::new(), exposure: plane.clone(), sharpen: None, tone: None, channelmix: None,
            base: None, sigmoid: None, display: None, ping: None, sharpen_temp: None, sharpen_lab: None,
            sharpen_lab_out: None, ce: None, f32_bytes: pixels * 16,
            u8_bytes: u64::from(width) * u64::from(height) * 4, line_bytes: pixels * 4,
        });
        let extent = std::mem::replace(&mut self.width, width);
        let rows = std::mem::replace(&mut self.height, height);
        let line = std::mem::replace(&mut self.stride, stride);
        self.twins.scale_ce(scale);
        let result = self.alloc_ce().and_then(|()| self.submit(&[Stage::ColorEqual], &[]).map(|_| ()));
        self.recycle_ce();
        self.twins.scale_ce(1.);
        self.images = frame;
        (self.width, self.height, self.stride) = (extent, rows, line);
        result
    }

    /// Hand the Mixer scratch to the later stages.
    pub(super) fn recycle_ce(&mut self) {
        if let Some(ce) = self.images.as_mut().and_then(|images| images.ce.take()) {
            for buf in [Some(ce.uv), Some(ce.corr), Some(ce.pack), Some(ce.cov), Some(ce.coeff), Some(ce.temp),
                Some(ce.hold), ce.ds_uv, ce.ds_corr].into_iter().flatten()
            {
                let bytes = buf.size();
                self.pool.recycle(buf, bytes, IMAGE);
            }
        }
    }

    pub(super) fn run_mixer(&mut self, timed: &[Stage]) -> Result<(std::time::Duration, Vec<(Stage, std::time::Duration)>), GpuError> {
        debug_assert!(self.twins.live[stages::LIVE_CE]);
        if let Some(keep) = self.near_mixer_rect() {
            let start = std::time::Instant::now();
            return self.run_near_mixer(keep).map(|()| (start.elapsed(), Vec::new()));
        }
        self.alloc_ce()?;
        crate::cancel::check_gpu()?;
        self.submit(&[Stage::ColorEqual], timed)
    }
}
