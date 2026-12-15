// temperature twin. Bayer and X-Trans multiply the site coefficient.
// The site is `global_invocation_id + origin`, which is the sensor coordinate
// when `filters` is the unshifted word. Workgroup height is 1, so a local row
// id cannot impersonate the sensor row.

struct TpParams {
    width: u32,
    height: u32,
    stride: u32,
    kind: u32,
    origin_x: u32,
    origin_y: u32,
    filters: u32,
    pad0: u32,
    c0: f32,
    c1: f32,
    c2: f32,
    c3: f32,
}

@group(0) @binding(0) var<storage, read> src: array<f32>;
@group(0) @binding(1) var<storage, read_write> dst: array<f32>;
@group(0) @binding(2) var<storage, read> params: TpParams;
@group(0) @binding(3) var<storage, read> xt: array<u32>;

fn coeff(i: u32) -> f32 {
    if (i == 0u) { return params.c0; }
    if (i == 1u) { return params.c1; }
    if (i == 2u) { return params.c2; }
    return params.c3;
}

fn fc_bayer(row: u32, col: u32) -> u32 {
    let r = (row << 1u) & 14u;
    let c = col & 1u;
    return (params.filters >> ((r + c) << 1u)) & 3u;
}

fn fc_x(row: u32, col: u32) -> u32 {
    let irow = (row + 600u) % 6u;
    let icol = (col + 600u) % 6u;
    return xt[irow * 6u + icol];
}

@compute @workgroup_size(32, 1, 1)
fn cs(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.width || gid.y >= params.height) { return; }
    let row = gid.y + params.origin_y;
    let col = gid.x + params.origin_x;
    if (params.kind == 2u) {
        let i = (gid.y * params.stride + gid.x) * 4u;
        dst[i] = src[i] * params.c0;
        dst[i + 1u] = src[i + 1u] * params.c1;
        dst[i + 2u] = src[i + 2u] * params.c2;
        dst[i + 3u] = src[i + 3u] * params.c3;
        return;
    }
    let i = gid.y * params.stride + gid.x;
    var site = fc_bayer(row, col);
    if (params.kind == 1u) {
        site = min(fc_x(row, col), 3u);
    }
    dst[i] = src[i] * coeff(site);
}
