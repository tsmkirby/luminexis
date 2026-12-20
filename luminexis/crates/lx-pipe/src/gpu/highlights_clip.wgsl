// Clip and mosaic passthrough use only f32 and integer indexing.
struct HlParams {
    op: u32,
    linear: u32,
    width: u32,
    height: u32,
    stride: u32,
    out_w: u32,
    out_h: u32,
    out_stride: u32,
    filters: u32,
    mwidth: u32,
    mheight: u32,
    msize: u32,
    bands: u32,
    per: u32,
    in_x: i32,
    in_y: i32,
    out_x: i32,
    out_y: i32,
    clear_n: u32,
    clear_span: u32,
    passthru: u32,
    pad_u: u32,
    clip0: f32,
    clip1: f32,
    clip2: f32,
    clip3: f32,
    corr0: f32,
    corr1: f32,
    corr2: f32,
    corr3: f32,
    lo0: f32,
    lo1: f32,
    lo2: f32,
    lo3: f32,
    gate: f32,
    pad0: f32,
    pad1: f32,
    pad2: f32,
    pad3: f32,
    pad4: f32,
}

@group(0) @binding(0) var<storage, read> src: array<f32>;
@group(0) @binding(1) var<storage, read_write> dst: array<f32>;
@group(0) @binding(2) var<storage, read_write> mask: array<atomic<u32>>;
@group(0) @binding(3) var<storage, read_write> partials: array<u32>;
@group(0) @binding(4) var<storage, read_write> chroma: array<f32>;
@group(0) @binding(5) var<storage, read> params: HlParams;
@group(0) @binding(6) var<storage, read> xt: array<u32>;

fn clip_at(c: u32) -> f32 {
    if (c == 0u) { return params.clip0; }
    if (c == 1u) { return params.clip1; }
    if (c == 2u) { return params.clip2; }
    return params.clip3;
}

fn fcol(row: u32, col: u32) -> u32 {
    if (params.filters == 9u) {
        let irow = (row + 600u) % 6u;
        let icol = (col + 600u) % 6u;
        return xt[irow * 6u + icol];
    }
    let r = (row << 1u) & 14u;
    let c = col & 1u;
    return (params.filters >> ((r + c) << 1u)) & 3u;
}

fn clip_rgba(x: u32, y: u32) {
    if (x >= params.out_w || y >= params.out_h) { return; }
    let i = (y * params.out_stride + x) * 4u;
    let cl = params.clip0;
    for (var c = 0u; c < 4u; c = c + 1u) {
        var v = src[i + c];
        if (v > cl) { v = cl; }
        dst[i + c] = v;
    }
}

fn clip_mosaic(x: u32, y: u32) {
    if (x >= params.out_w || y >= params.out_h) { return; }
    let irow = i32(y) + params.out_y - params.in_y;
    let icol = i32(x) + params.out_x - params.in_x;
    let o = y * params.out_stride + x;
    let inside = irow >= 0 && icol >= 0 && irow < i32(params.height) && icol < i32(params.width);
    if (!inside) {
        dst[o] = 0.0;
        return;
    }
    let row = u32(irow);
    let col = u32(icol);
    let sample = src[row * params.stride + col];
    if (params.passthru == 1u) {
        dst[o] = sample;
        return;
    }
    let cl = clip_at(fcol(row, col));
    var v = sample;
    if (v > cl) { v = cl; }
    dst[o] = v;
}

@compute @workgroup_size(32, 1, 1)
fn cs(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (params.op == 0u) { clip_rgba(gid.x, gid.y); }
    else { clip_mosaic(gid.x, gid.y); }
}
