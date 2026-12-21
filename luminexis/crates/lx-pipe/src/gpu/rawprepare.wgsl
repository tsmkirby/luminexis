// rawprepare twin. `(sample - sub[id]) / div[id]`, then one bilinear gain.
// Sites use the global output pixel plus the crop, never the workgroup-local id.
// Workgroup height is 1, so a local row id cannot impersonate the sensor row.

struct RpParams {
    width: u32,
    height: u32,
    in_stride: u32,
    out_stride: u32,
    read_x: u32,
    read_y: u32,
    crop_x: u32,
    crop_y: u32,
    out_x: u32,
    out_y: u32,
    site_x: u32,
    site_y: u32,
    channels: u32,
    mosaic: u32,
    apply_gain: u32,
    map_h: u32,
    map_w: u32,
    sub0: f32,
    sub1: f32,
    sub2: f32,
    sub3: f32,
    div0: f32,
    div1: f32,
    div2: f32,
    div3: f32,
    im_to_rel_x: f32,
    im_to_rel_y: f32,
    rel_to_map_x: f32,
    rel_to_map_y: f32,
    origin_h: f32,
    origin_v: f32,
    off0: u32,
    off1: u32,
    off2: u32,
    off3: u32,
    mw0: u32,
    mw1: u32,
    mw2: u32,
    mw3: u32,
    gain_len: u32,
    packed_u16: u32,
    pad_g1: u32,
    pad_g2: u32,
    pad_g3: u32,
}

@group(0) @binding(0) var<storage, read> src: array<u32>;
@group(0) @binding(1) var<storage, read_write> dst: array<f32>;
@group(0) @binding(2) var<storage, read> params: RpParams;
@group(0) @binding(3) var<storage, read> gain: array<f32>;

fn hsub(a: f32, b: f32) -> f32 { return f32(f64(a) - f64(b)); }
// This GPU's f32 division is not divss (it sits 1 ulp high). The f64 quotient
// rounded back matches the CPU on the values rawprepare actually divides.
fn hdiv(a: f32, b: f32) -> f32 { return f32(f64(a) / f64(b)); }

fn read_sample(index: u32) -> f32 {
    if (params.packed_u16 != 0u) {
        let word = src[index >> 1u];
        return f32((word >> ((index & 1u) * 16u)) & 0xffffu);
    }
    return bitcast<f32>(src[index]);
}

fn sub_at(id: u32) -> f32 {
    if (id == 0u) { return params.sub0; }
    if (id == 1u) { return params.sub1; }
    if (id == 2u) { return params.sub2; }
    return params.sub3;
}

fn div_at(id: u32) -> f32 {
    if (id == 0u) { return params.div0; }
    if (id == 1u) { return params.div1; }
    if (id == 2u) { return params.div2; }
    return params.div3;
}

fn off_at(id: u32) -> u32 {
    if (id == 0u) { return params.off0; }
    if (id == 1u) { return params.off1; }
    if (id == 2u) { return params.off2; }
    return params.off3;
}

fn mw_at(id: u32) -> u32 {
    if (id == 0u) { return params.mw0; }
    if (id == 1u) { return params.mw1; }
    if (id == 2u) { return params.mw2; }
    return params.mw3;
}

fn site_of(row: u32, col: u32) -> u32 {
    let sy = (row + params.out_y + params.site_y) & 1u;
    let sx = (col + params.out_x + params.site_x) & 1u;
    return (sy << 1u) + sx;
}

fn gain_of(id: u32, row: u32, col: u32) -> f32 {
    let map_h = params.map_h;
    let map_w = params.map_w;
    if (map_h == 0u || map_w == 0u) { return 1.0; }
    let y_map = clamp(
        (f32(params.out_y + params.crop_y + row) * params.im_to_rel_y - params.origin_v) * params.rel_to_map_y,
        0.0,
        f32(map_h),
    );
    let x_map = clamp(
        (f32(params.out_x + params.crop_x + col) * params.im_to_rel_x - params.origin_h) * params.rel_to_map_x,
        0.0,
        f32(map_w),
    );
    let y_i0 = min(u32(y_map), map_h - 1u);
    let y_i1 = min(y_i0 + 1u, map_h - 1u);
    let x_i0 = min(u32(x_map), map_w - 1u);
    let x_i1 = min(x_i0 + 1u, map_w - 1u);
    let y_frac = y_map - f32(y_i0);
    let x_frac = x_map - f32(x_i0);
    let mw = mw_at(id);
    let off = off_at(id);
    if (mw == 0u) { return 1.0; }
    let i00 = y_i0 * mw + x_i0;
    let i01 = y_i0 * mw + x_i1;
    let i10 = y_i1 * mw + x_i0;
    let i11 = y_i1 * mw + x_i1;
    if (off + i11 >= params.gain_len) { return 1.0; }
    let top = (1.0 - x_frac) * gain[off + i00] + x_frac * gain[off + i01];
    let bot = (1.0 - x_frac) * gain[off + i10] + x_frac * gain[off + i11];
    return (1.0 - y_frac) * top + y_frac * bot;
}

@compute @workgroup_size(32, 1, 1)
fn cs(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let row = gid.y;
    let col = gid.x;
    let ch = params.channels;
    let pin_px = params.in_stride * (row + params.read_y) + params.read_x + col;
    let out_px = row * params.out_stride + col;
    for (var c = 0u; c < ch; c = c + 1u) {
        var id = c;
        if (params.mosaic == 1u) { id = site_of(row, col); }
        let sample = read_sample(pin_px * ch + c);
        let diff = hsub(sample, sub_at(id));
        var v = hdiv(diff, div_at(id));
        if (params.apply_gain == 1u) {
            v = v * gain_of(id, row, col);
        }
        dst[out_px * ch + c] = v;
    }
}
