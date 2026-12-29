//! Residual colour fringes after the lens. The prepared planes survive every
//! edit behind them, so an amount drag is one point pass.
use super::*;

/// A padded part of the picture at unity. Both reduction grids stay those of
/// the whole picture. Without a window the input is its own whole.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FringeWindow {
    pub whole: [u32; 2],
    pub origin: [u32; 2],
    /// What later stages need, relative to the input.
    pub inner: [u32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Fringes {
    pub guide: u32,
    pub mode: u32,
    pub radius: f32,
    pub strength: f32,
    pub window: Option<FringeWindow>,
}

impl Fringes {
    fn prepared(self) -> Self {
        Self { strength: 0., ..self }
    }
}

pub(super) struct Prepared {
    settings: Fringes,
    size: [u32; 2],
    input: wgpu::Buffer,
    planes: wgpu::Buffer,
}

#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    size: [u32; 4],
    whole: [u32; 4],
    origin: [u32; 4],
    inner: [u32; 4],
    mode: [u32; 4],
    step: [f32; 4],
    ahead: [f32; 4],
    back: [f32; 4],
    feed: [f32; 4],
}

impl Params {
    fn gaussian(mut self, sigma: f32) -> Self {
        let alpha = 1.695 / sigma;
        let e = (-alpha).exp();
        let e2 = (-2. * alpha).exp();
        let (b1, b2) = (-2. * e, e2);
        let k = (1. - e) * (1. - e) / (-((-2. * alpha) * e) - e2 + 1.);
        let [a0, a1, a2, a3] = [k, k * ((alpha - 1.) * e), k * ((alpha + 1.) * e), -k * e2];
        self.ahead = [a0, a1, (a0 + a1) / (b1 + (1. + b2)), (22. / alpha).ceil() + 2.];
        self.back = [a2, a3, (a2 + a3) / (b1 + (1. + b2)), 0.];
        self.feed = [b1, b2, 0., 0.];
        self
    }
}

impl GpuPipe {
    pub(super) fn drop_fringes(&mut self, held: Option<Prepared>) {
        for buffer in held.into_iter().flat_map(|held| [held.input, held.planes]) {
            let bytes = buffer.size();
            self.pool.recycle(buffer, bytes, IMAGE);
        }
    }

    /// The finished picture from planes prepared earlier, if they still apply.
    pub(super) fn cached_fringes(&mut self, held: &Prepared, settings: Fringes) -> Option<(wgpu::Buffer, u32, u32)> {
        (held.settings == settings.prepared())
            .then(|| self.fringe_amount(&held.input, &held.planes, held.size, settings))
    }

    fn fringe_amount(&mut self, input: &wgpu::Buffer, planes: &wgpu::Buffer, size: [u32; 2],
        settings: Fringes) -> (wgpu::Buffer, u32, u32) {
        let inner = settings.window.map_or([0, 0, size[0], size[1]], |v| v.inner);
        let [_, _, w, h] = inner;
        let out = self.pooled_at_least("colour fringes", u64::from(w) * u64::from(h) * 16);
        let mut params = Params {
            size: [size[0], size[1], 0, 0], inner, mode: [5, settings.guide, 0, 0], ..Default::default()
        };
        params.back[3] = 20f32.powf(1. - settings.strength);
        let mut encoder = self.core.device.create_command_encoder(&Default::default());
        self.fringe_pass(&mut encoder, false, params, [Some(input), Some(planes), Some(&out), None], [w, h]);
        self.core.queue.submit([encoder.finish()]);
        (out, w, h)
    }

    fn fringe_pass(&self, encoder: &mut wgpu::CommandEncoder, blur: bool, params: Params,
        buffers: [Option<&wgpu::Buffer>; 4], extent: [u32; 2]) {
        let uniform = param_buffer(&self.core.device, "colour fringe parameters", size_of::<Params>() as u64);
        self.core.queue.write_buffer(&uniform, 0, bytemuck::bytes_of(&params));
        let empty = buffers.map(|b| b.is_none().then(|| param_buffer(&self.core.device, "unused plane", 16)));
        let pipe = &self.fringe_pipes[usize::from(blur)];
        let [a, b, c, d] = std::array::from_fn(|i| buffers[i].or(empty[i].as_ref()).unwrap());
        let group = bind_n(&self.core.device, &pipe.layout, &[&uniform, a, b, c, d]);
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("colour fringes"), timestamp_writes: None,
        });
        pass.set_pipeline(&pipe.pipeline);
        pass.set_bind_group(0, &group, &[]);
        if blur {
            pass.dispatch_workgroups(extent[0].div_ceil(16), extent[1].div_ceil(128), 1);
        } else {
            pass.dispatch_workgroups(extent[0].div_ceil(8), extent[1].div_ceil(8), 1);
        }
    }

    /// Takes the picture after the lens and returns the part later stages need.
    /// `keep` hands back the planes for the next edit.
    pub(super) fn run_fringes(&mut self, input: wgpu::Buffer, size: [u32; 2], scale: f32,
        settings: Fringes, keep: bool) -> Result<((wgpu::Buffer, u32, u32), Option<Prepared>), GpuError> {
        let [w, h] = size;
        let bytes = u64::from(w) * u64::from(h) * 16;
        if bytes > u64::from(self.core.device.limits().max_storage_buffer_binding_size) {
            return Err(GpuError::Message("picture too large for colour fringes on this device".into()));
        }
        // rgb.rs prepare_region, on the same reduction lattice.
        let sigma = (settings.radius * scale.min(1.)).max(1.);
        let factor = sigma.min(3.);
        let (whole, start) = settings.window.map_or((size, [0; 2]), |v| (v.whole, v.origin));
        if let Some(FringeWindow { inner: [x, y, iw, ih], .. }) = settings.window
            && (x + iw > w || y + ih > h || start[0] + w > whole[0] || start[1] + h > whole[1])
        {
            return Err(GpuError::Message("invalid colour fringe window".into()));
        }
        let axis = |i: usize| {
            let reduced = ((whole[i] as f32 / factor) as u32).max(1);
            let (n, m) = (u64::from(whole[i]), u64::from(reduced));
            let first = (u64::from(start[i]) * m / n) as u32;
            let end = (u64::from(start[i] + size[i]) * m).div_ceil(n) as u32;
            let step = |n: u32, m: u32| n as f32 * (1. / m as f32);
            (reduced, first, end - first, step(whole[i], reduced), step(reduced, whole[i]))
        };
        let (x, y) = (axis(0), axis(1));
        let [rw, rh] = [x.2, y.2];
        let base = Params {
            size: [w, h, rw, rh],
            whole: [whole[0], whole[1], x.0, y.0],
            origin: [start[0], start[1], x.1, y.1],
            step: [x.3, y.3, x.4, y.4],
            ..Default::default()
        };
        let op = |op: u32| Params { mode: [op, settings.guide, settings.mode, 0], ..base };
        let small_bytes = u64::from(rw) * u64::from(rh) * 16;
        let small: [wgpu::Buffer; 5] =
            std::array::from_fn(|_| self.pooled("colour fringe manifold", small_bytes));
        let planes = self.pooled("colour fringe planes", bytes);
        let full = [self.pooled("colour fringe blur", bytes), self.pooled("colour fringe blur", bytes)];
        let mut encoder = self.core.device.create_command_encoder(&Default::default());
        let blur = |encoder: &mut wgpu::CommandEncoder, src: &wgpu::Buffer, tmp: &wgpu::Buffer,
            dst: &wgpu::Buffer, wide: bool| {
            let [bw, bh] = if wide { [w, h] } else { [rw, rh] };
            let params = base.gaussian(if wide { sigma } else { sigma / factor });
            let mode = |axis| Params { mode: [0, 0, wide.into(), axis], ..params };
            self.fringe_pass(encoder, true, mode(0), [Some(src), Some(tmp), None, None], [bw, bh]);
            self.fringe_pass(encoder, true, mode(1), [Some(tmp), Some(dst), None, None], [bh, bw]);
        };
        let [reduced, mean, high, low, tmp] = &small;
        let grid = [rw, rh];
        self.fringe_pass(&mut encoder, false, op(0), [Some(&input), Some(reduced), None, None], grid);
        blur(&mut encoder, reduced, tmp, mean, false);
        self.fringe_pass(&mut encoder, false, op(1), [Some(reduced), Some(mean), Some(high), Some(low)], grid);
        for plane in [high, low] {
            blur(&mut encoder, plane, tmp, plane, false);
            self.fringe_pass(&mut encoder, false, op(2), [Some(plane), Some(mean), None, None], grid);
        }
        self.fringe_pass(&mut encoder, false, op(3), [Some(&input), Some(&planes), Some(high), Some(low)], size);
        blur(&mut encoder, &planes, &full[0], &full[1], true);
        self.fringe_pass(&mut encoder, false, op(4), [Some(&full[1]), Some(&planes), None, None], size);
        self.core.queue.submit([encoder.finish()]);
        for buffer in small.into_iter().chain(full) {
            let bytes = buffer.size();
            self.pool.recycle(buffer, bytes, IMAGE);
        }
        let result = self.fringe_amount(&input, &planes, size, settings);
        let held = Prepared { settings: settings.prepared(), size, input, planes };
        if keep { return Ok((result, Some(held))); }
        self.drop_fringes(Some(held));
        Ok((result, None))
    }
}
