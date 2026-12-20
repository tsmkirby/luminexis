struct Dimensions {
    src_width: u32,
    src_height: u32,
    src_stride: u32,
    dst_width: u32,
    dst_height: u32,
    dst_stride: u32,
}

@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> dst: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> dims: Dimensions;

// Use integer edges in units of 1 / dst_size. Adjacent boxes then share
// exactly the same boundary, including when the scale is fractional.
fn overlap(start: u32, end: u32, pixel: u32, scale: u32) -> u32 {
    return min(end, (pixel + 1u) * scale) - max(start, pixel * scale);
}

@compute @workgroup_size(8, 8)
fn cs(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= dims.dst_width || id.y >= dims.dst_height { return; }

    let left = id.x * dims.src_width;
    let right = left + dims.src_width;
    let top = id.y * dims.src_height;
    let bottom = top + dims.src_height;
    let last_x = (right - 1u) / dims.dst_width;
    let last_y = (bottom - 1u) / dims.dst_height;
    var total = vec4<f32>(0.0);
    // The caller rejects ratios above 64:1 on either axis.
    for (var y = top / dims.dst_height; y <= last_y; y++) {
        let wy = overlap(top, bottom, y, dims.dst_height);
        for (var x = left / dims.dst_width; x <= last_x; x++) {
            let wx = overlap(left, right, x, dims.dst_width);
            total += src[y * dims.src_stride + x] * f32(wx * wy);
        }
    }
    dst[id.y * dims.dst_stride + id.x] = total / f32(dims.src_width * dims.src_height);
}
