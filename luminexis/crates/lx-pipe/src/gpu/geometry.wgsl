struct Params {
    width: u32,
    height: u32,
    out_width: u32,
    out_height: u32,
    channels: u32,
    orientation: u32,
    dx: i32,
    dy: i32,
    in_stride: u32,
    out_stride: u32,
}
@group(0) @binding(0) var<storage, read> src: array<u32>;
@group(0) @binding(1) var<storage, read_write> dst: array<u32>;
@group(0) @binding(2) var<storage, read> p: Params;

@compute @workgroup_size(16, 16)
fn cs(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= p.out_width || id.y >= p.out_height) { return; }
    var x = id.x;
    var y = id.y;
    if ((p.orientation & 4u) != 0u) { x = id.y; y = id.x; }
    if ((p.orientation & 2u) != 0u) { x = p.width - 1u - x; }
    if ((p.orientation & 1u) != 0u) { y = p.height - 1u - y; }
    let sx = i32(x) + p.dx;
    let sy = i32(y) + p.dy;
    let base = (id.y * p.out_stride + id.x) * p.channels;
    for (var c = 0u; c < p.channels; c++) {
        var value = 0u;
        if (sx >= 0 && sy >= 0 && sx < i32(p.width) && sy < i32(p.height)) {
            value = src[(u32(sy) * p.in_stride + u32(sx)) * p.channels + c];
        }
        dst[base + c] = value;
    }
}
