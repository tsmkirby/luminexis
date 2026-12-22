// SPDX-License-Identifier: GPL-3.0-or-later
// Two GreyCard Richardson-Lucy iterations on one 32x32 stop block,
// with a five-pixel halo. The original estimate is read from the frame.

struct Params {
    width: u32,
    height: u32,
    stride: u32,
    output_kind: u32,
    amount_detail: f32,
    mask_weight: f32,
    mask_inverse: f32,
    pedestal: f32,
    has_usm: u32,
    has_capture: u32,
    has_mask: u32,
    taps: array<f32, 3>,
    mask_kernel: array<f32, 25>,
    iterations: u32,
    tile_area: u32,
    first_tile: u32,
}

@group(0) @binding(0) var<storage, read> lab: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read> p: Params;
@group(0) @binding(2) var<storage, read_write> capture_src: array<f32>;
@group(0) @binding(3) var<storage, read_write> capture_gain: array<f32>;
@group(0) @binding(4) var<storage, read> scharr: array<f32>;
@group(0) @binding(5) var<storage, read_write> response: array<f32>;
@group(0) @binding(6) var<storage, read> usm: array<vec4<f32>>;
@group(0) @binding(7) var<storage, read_write> dst: array<vec4<f32>>;
@group(0) @binding(8) var<storage, read_write> global_planes: array<f32>;

// Vulkan uses NoContraction. On WGSL-only backends preserve each
// rounded product with the same per-lane atomic used by the RAW twins.
const native_rounding = false;
var<workgroup> rounding: array<atomic<u32>, 256>;
var<private> rounding_lane: u32;

fn pin(value: f32) -> f32 {
    if native_rounding { return value; }
    atomicStore(&rounding[rounding_lane], bitcast<u32>(value));
    return bitcast<f32>(atomicLoad(&rounding[rounding_lane]));
}

fn luminance(lstar: f32) -> f32 {
    let f = pin(pin(lstar + 16.0) * (1.0 / 116.0));
    return select(pin(pin(f - 16.0 / 116.0) * (1.0 / 7.787)), pin(pin(f * f) * f), lstar > 8.0);
}

fn index(xy: vec2<u32>) -> u32 {
    return xy.y * p.stride + xy.x;
}

fn split_high(value: f32) -> f32 {
    let scaled = pin(4097.0 * value);
    return pin(scaled - pin(scaled - value));
}

// FXC's mad need not fuse. Recover the low product with Dekker splitting.
fn product_residual(x: f32, a: f32, b: f32) -> f32 {
    if native_rounding { return fma(-a, b, x); }
    let a_hi = split_high(a);
    let b_hi = split_high(b);
    let a_lo = pin(a - a_hi);
    let b_lo = pin(b - b_hi);
    let product = pin(a * b);
    let cross = pin(pin(pin(a_hi * b_hi) - product) + pin(a_hi * b_lo));
    let error = pin(pin(cross + pin(a_lo * b_hi)) + pin(a_lo * b_lo));
    return pin(x - product) - error;
}

// Correct the approximate division before rounding to the nearest float.
fn ratio_for(a: f32, b: f32) -> f32 {
    let seed = a / b;
    let q = seed + pin(product_residual(a, seed, b) / b);
    let residual = product_residual(a, q, b);
    let bits = bitcast<u32>(q);
    let adjacent = bitcast<f32>(select(bits - 1u, bits + 1u, residual > 0.0));
    let midpoint = abs(adjacent - q) * 0.5 * b;
    if (abs(residual) > midpoint || (abs(residual) == midpoint && (bits & 1u) != 0u)) {
        return adjacent;
    }
    return q;
}

@compute @workgroup_size(16, 16)
fn prepare_capture(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    if id.x >= p.width || id.y >= p.height { return; }
    let i = index(id.xy);
    let y = luminance(lab[i].x);
    capture_src[i] = pin(max(0.0, pin(pin(pin(0.2627 * y) + pin(0.6780 * y)) + pin(0.0593 * y))) + p.pedestal);
}

const TILE = 32u;
const BORDER = 5u;
const SIDE = TILE + 2u * BORDER;
const AREA = SIDE * SIDE;
// The DX12 FXC path falls back to storage-backed tile planes.
const global_scratch = false;
var<workgroup> local_planes: array<f32, 3u * AREA>;

fn plane_read(base: u32, i: u32) -> f32 {
    if global_scratch { return global_planes[base + i]; }
    return local_planes[i];
}

fn plane_write(base: u32, i: u32, value: f32) {
    if global_scratch { global_planes[base + i] = value; }
    else { local_planes[i] = value; }
}

fn plane_barrier() {
    if global_scratch { storageBarrier(); }
    else { workgroupBarrier(); }
}

var<workgroup> votes: array<u32, 256>;
var<workgroup> stopped: u32;

fn blur(a: f32, b: f32, c: f32) -> f32 {
    return pin(pin(p.taps[0] * a) + pin(p.taps[1] * b)) + pin(p.taps[2] * c);
}

fn tile_input(origin: vec2<u32>, i: u32) -> f32 {
    let xy = vec2<i32>(origin + vec2<u32>(i % SIDE, i / SIDE)) - vec2<i32>(i32(BORDER));
    return capture_src[index(vec2<u32>(clamp(xy, vec2<i32>(0), vec2<i32>(i32(p.width) - 1, i32(p.height) - 1))))];
}

@compute @workgroup_size(256)
fn capture_sharpen(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    var origin = group.xy * TILE;
    var base = 0u;
    if global_scratch {
        let columns = (p.width + TILE - 1u) / TILE;
        let tile_id = p.first_tile + group.x;
        origin = vec2<u32>(tile_id % columns, tile_id / columns) * TILE;
        base = group.x * (3u * AREA);
    }
    let estimate = 0u;
    let scratch = AREA;
    let ratio = 2u * AREA;
    let area = min(p.tile_area, AREA);
    for (var i = lane; i < area; i += 256u) {
        plane_write(base, estimate + i, tile_input(origin, i));
    }
    plane_barrier();

    for (var iteration = 0u; iteration < p.iterations; iteration++) {
        for (var i = lane; i < area; i += 256u) {
            let x = i % SIDE;
            let a = plane_read(base, estimate + i - u32(x > 0u));
            let b = plane_read(base, estimate + i);
            let c = plane_read(base, estimate + i + u32(x + 1u < SIDE));
            plane_write(base, scratch + i, blur(a, b, c));
        }
        plane_barrier();
        for (var i = lane; i < area; i += 256u) {
            let y = i / SIDE;
            let a = plane_read(base, scratch + i - SIDE * u32(y > 0u));
            let b = plane_read(base, scratch + i);
            let c = plane_read(base, scratch + i + SIDE * u32(y + 1u < SIDE));
            let v = blur(a, b, c);
            plane_write(base, ratio + i, ratio_for(tile_input(origin, i), max(v, 1e-6)));
        }
        plane_barrier();
        for (var i = lane; i < area; i += 256u) {
            let x = i % SIDE;
            let a = plane_read(base, ratio + i - u32(x > 0u));
            let b = plane_read(base, ratio + i);
            let c = plane_read(base, ratio + i + u32(x + 1u < SIDE));
            plane_write(base, scratch + i, blur(a, b, c));
        }
        plane_barrier();
        for (var i = lane; i < area; i += 256u) {
            let y = i / SIDE;
            let a = plane_read(base, scratch + i - SIDE * u32(y > 0u));
            let b = plane_read(base, scratch + i);
            let c = plane_read(base, scratch + i + SIDE * u32(y + 1u < SIDE));
            let v = blur(a, b, c);
            plane_write(base, estimate + i, plane_read(base, estimate + i) * v);
        }
        plane_barrier();

        if iteration == 0u {
            var below_floor = false;
            for (var j = lane; j < TILE * TILE; j += 256u) {
                let local = vec2<u32>(j % TILE, j / TILE);
                let xy = origin + local;
                if xy.x < p.width && xy.y < p.height {
                    let start = capture_src[index(xy)];
                    let floor_value = pin((start - p.pedestal) * 0.5) + pin(p.pedestal * 0.9);
                    let i = (local.y + BORDER) * SIDE + local.x + BORDER;
                    below_floor |= plane_read(base, estimate + i) < floor_value;
                }
            }
            votes[lane] = u32(below_floor);
            workgroupBarrier();
            if lane == 0u {
                var vote = 0u;
                for (var i = 0u; i < 256u; i++) { vote |= votes[i]; }
                stopped = vote;
            }
            workgroupBarrier();
        }
        // Commit the selected iteration with every lane aligned at barriers.
        if (iteration == 0u) == (stopped != 0u) {
            for (var j = lane; j < TILE * TILE; j += 256u) {
                let local = vec2<u32>(j % TILE, j / TILE);
                let xy = origin + local;
                if xy.x < p.width && xy.y < p.height {
                    let i = index(xy);
                    let start = capture_src[i];
                    let end = start + (plane_read(base, estimate + (local.y + BORDER) * SIDE + local.x + BORDER) - start);
                    capture_gain[i] = 0.25 + min(2.0 * abs(ratio_for(end, start) - 1.0), 0.75);
                }
            }
        }
        workgroupBarrier();
    }
}

// Compare the square-root seed with the midpoint to its adjacent float.
// The fused residual avoids the error from rounding the square first.
fn rounded_sqrt(x: f32) -> f32 {
    let root = sqrt(x);
    if root == 0.0 { return root; }
    let residual = product_residual(x, root, root);
    let bits = bitcast<u32>(root);
    let adjacent = bitcast<f32>(select(bits - 1u, bits + 1u, residual > 0.0));
    let delta = pin((adjacent - root) * 0.5);
    let midpoint = pin(delta * delta) + pin((2.0 * root) * delta);
    if (residual > 0.0 && residual > midpoint) || (residual < 0.0 && residual < midpoint) {
        return adjacent;
    }
    return root;
}

fn sample_luma(x: u32, y: u32) -> f32 {
    return rounded_sqrt(max(0.0, luminance(lab[y * p.stride + x].x)));
}

fn scharr_at(xy: vec2<u32>) -> f32 {
    if p.width < 3u || p.height < 3u { return 0.0; }
    let at = clamp(xy, vec2<u32>(1), vec2<u32>(p.width - 2u, p.height - 2u));
    let x = at.x;
    let y = at.y;
    let nw = sample_luma(x - 1u, y - 1u);
    let ne = sample_luma(x + 1u, y - 1u);
    let sw = sample_luma(x - 1u, y + 1u);
    let se = sample_luma(x + 1u, y + 1u);
    let gx = pin(pin((47.0 / 255.0) * pin(pin(nw + sw) - pin(ne + se))) +
        pin((162.0 / 255.0) * pin(sample_luma(x - 1u, y) - sample_luma(x + 1u, y))));
    let gy = pin(pin((47.0 / 255.0) * pin(pin(nw + ne) - pin(sw + se))) +
        pin((162.0 / 255.0) * pin(sample_luma(x, y - 1u) - sample_luma(x, y + 1u))));
    return min(pin(rounded_sqrt(pin(pin(gx * gx) + pin(gy * gy))) * (1.0 / 16.0)), 1.0);
}

fn store_response(i: u32, g: f32) {
    let exponent = 16.0 - pin(p.mask_inverse * g);
    let bits = i32(f32(0x3f800000) + pin(exponent * f32(0x402df854 - 0x3f800000)));
    response[i] = ratio_for(1.0, 1.0 + bitcast<f32>(u32(max(0, bits))));
}

@compute @workgroup_size(16, 16)
fn local_mask(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    if id.x >= p.width || id.y >= p.height { return; }
    store_response(index(id.xy), scharr_at(id.xy));
}

@compute @workgroup_size(16, 16)
fn registered_mask(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    if id.x >= p.width || id.y >= p.height { return; }
    let i = index(id.xy);
    store_response(i, clamp(scharr[i], 0.0, 1.0));
}

fn at(i: u32, x: i32, y: i32) -> f32 {
    return response[u32(i32(i) + y * i32(p.stride) + x)];
}

fn axis(i: u32, a: i32) -> f32 {
    return pin(pin(at(i, 0, -a) + at(i, -a, 0)) + pin(at(i, a, 0) + at(i, 0, a)));
}

fn diag(i: u32, a: i32) -> f32 {
    return pin(pin(at(i, -a, -a) + at(i, a, -a)) + pin(at(i, -a, a) + at(i, a, a)));
}

fn mixed(i: u32, a: i32, b: i32) -> f32 {
    return pin(pin(pin(at(i, -b, -a) + at(i, b, -a)) + pin(at(i, -a, -b) + at(i, a, -b)))
        + pin(pin(at(i, -a, b) + at(i, a, b)) + pin(at(i, -b, a) + at(i, b, a))));
}

fn blurred_mask(xy: vec2<u32>, i: u32) -> f32 {
    if xy.x < 4u || xy.y < 4u || xy.x + 4u >= p.width || xy.y + 4u >= p.height {
        var v = 0.0;
        let lo = max(vec2<i32>(0), vec2<i32>(xy) - vec2<i32>(4));
        let hi = min(vec2<i32>(i32(p.width) - 1, i32(p.height) - 1), vec2<i32>(xy) + vec2<i32>(4));
        for (var y = lo.y; y <= hi.y; y++) {
            for (var x = lo.x; x <= hi.x; x++) {
                v = pin(v + pin(at(i, x - i32(xy.x), y - i32(xy.y)) *
                    p.mask_kernel[5 * abs(i32(xy.y) - y) + abs(i32(xy.x) - x)]));
            }
        }
        return clamp(v, 0.0, 1.0);
    }
    let t0 = pin(p.mask_kernel[14] * mixed(i, 4, 2));
    let t1 = pin(p.mask_kernel[9] * mixed(i, 4, 1));
    let t2 = pin(p.mask_kernel[4] * axis(i, 4));
    let t3 = pin(p.mask_kernel[18] * diag(i, 3));
    let t4 = pin(p.mask_kernel[13] * mixed(i, 3, 2));
    let t5 = pin(p.mask_kernel[8] * mixed(i, 3, 1));
    let t6 = pin(p.mask_kernel[3] * axis(i, 3));
    let t7 = pin(p.mask_kernel[12] * diag(i, 2));
    let t8 = pin(p.mask_kernel[7] * mixed(i, 2, 1));
    let t9 = pin(p.mask_kernel[2] * axis(i, 2));
    let t10 = pin(p.mask_kernel[6] * diag(i, 1));
    let t11 = pin(p.mask_kernel[1] * axis(i, 1));
    let t12 = pin(p.mask_kernel[0] * at(i, 0, 0));
    return clamp(pin(pin(t10 + pin(t4 + pin(t12 + pin(t2 + t6))))
        + pin(pin(pin(t1 + pin(t9 + t11)) + t5) + pin(t8 + pin(t0 + pin(t3 + t7))))), 0.0, 1.0);
}

fn fine_detail(xy: vec2<u32>, original: f32) -> f32 {
    let left = xy.x - u32(xy.x > 0u);
    let right = min(xy.x + 1u, p.width - 1u);
    let top = xy.y - u32(xy.y > 0u);
    let bottom = min(xy.y + 1u, p.height - 1u);
    return pin(pin(pin(original - lab[index(vec2<u32>(left, xy.y))].x)
        + pin(original - lab[index(vec2<u32>(right, xy.y))].x))
        + pin(pin(original - lab[index(vec2<u32>(xy.x, top))].x)
        + pin(original - lab[index(vec2<u32>(xy.x, bottom))].x)));
}

@compute @workgroup_size(16, 16)
fn compose(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    if id.x >= p.width || id.y >= p.height { return; }
    let i = index(id.xy);
    let pixel = lab[i];
    var unsharp = pixel.x;
    if p.has_usm != 0u { unsharp = usm[i].x; }
    var m = 1.0;
    if p.has_mask != 0u {
        m = blurred_mask(id.xy, i);
        if p.mask_weight < 1.0 { m = pin(1.0 + pin(p.mask_weight * pin(m - 1.0))); }
    }
    var sharpened = unsharp;
    if p.has_capture != 0u {
        sharpened = pin(sharpened + pin(p.amount_detail * pin(pin(0.25 * fine_detail(id.xy, pixel.x)) * capture_gain[i])));
    }
    var masked = sharpened;
    if m == 0.0 { masked = pixel.x; }
    else if m != 1.0 && bitcast<u32>(sharpened) != bitcast<u32>(pixel.x) {
        masked = pin(pixel.x + pin(m * pin(sharpened - pixel.x)));
    }
    switch p.output_kind {
        case 1u: { dst[i] = vec4<f32>(clamp(masked, 0.0, 100.0), 0.0, 0.0, pixel.w); }
        case 2u: { dst[i] = vec4<f32>(min(100.0, pin(pin(4.0 * m) * abs(pin(unsharp - pixel.x)))), 0.0, 0.0, pixel.w); }
        case 3u: { dst[i] = vec4<f32>(min(100.0, pin(4.0 * abs(pin(masked - pixel.x)))), 0.0, 0.0, pixel.w); }
        case 4u: { dst[i] = vec4<f32>(pin(100.0 * m), 0.0, 0.0, pixel.w); }
        default: { dst[i] = vec4<f32>(masked, pixel.yzw); }
    }
}
