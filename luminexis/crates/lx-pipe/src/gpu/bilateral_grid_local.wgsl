struct Params {
    image: vec4<u32>,
    grid: vec4<u32>,
    factors: vec4<f32>,
    band: vec4<u32>,
}

@group(0) @binding(0) var<storage, read> pixels: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read> bounds: array<vec2<u32>>;
@group(0) @binding(2) var<storage, read_write> splat_output: array<f32>;
@group(0) @binding(3) var<storage, read> grid_input: array<f32>;
@group(0) @binding(4) var<storage, read_write> slice_output: array<vec2<f32>>;
@group(0) @binding(5) var<storage, read> p: Params;
@group(0) @binding(6) var<storage, read_write> local_output: array<vec4<f32>>;

// Local contrast stays within 1e-5 without the workgroup pin. Shadows and
// highlights keep the pinned shader because unpinned DX12 exceeds that gate.
const native_rounding = true;
var<workgroup> rounded: array<atomic<u32>, 256>;
var<private> rounding_lane: u32;
fn pin(v: f32) -> f32 {
    if (native_rounding) { return v; }
    atomicStore(&rounded[rounding_lane], bitcast<u32>(v));
    return bitcast<f32>(atomicLoad(&rounded[rounding_lane]));
}
fn add(a: f32, b: f32) -> f32 { return pin(a + b); }
fn sub(a: f32, b: f32) -> f32 { return pin(a - b); }
fn mul(a: f32, b: f32) -> f32 { return pin(a * b); }

struct Coordinate {
    index: u32,
    fraction: f32,
    complement: f32,
}

fn coordinate(value: f32, size: u32) -> Coordinate {
    let v = min(select(0.0, value, value >= 0.0), f32(size - 1u));
    let i = min(u32(v), size - 2u);
    return Coordinate(i, sub(v, f32(i)), add(sub(1.0, v), f32(i)));
}

fn offset(x: u32, y: u32, z: u32) -> u32 {
    return (y * p.grid.x + x) * p.grid.z + z;
}

fn weights(z: Coordinate, weight: f32, bins: vec4<u32>) -> vec4<f32> {
    let lo = select(vec4<f32>(0.0), vec4<f32>(mul(weight, z.complement)), bins == vec4<u32>(z.index));
    return select(lo, vec4<f32>(mul(weight, z.fraction)), bins == vec4<u32>(z.index + 1u));
}

// Gather all five L bins of a spatial cell in CPU raster order. Successive
// row bands read the five previous accumulators and continue adding to them.
@compute @workgroup_size(32)
fn splat(@builtin(global_invocation_id) id: vec3<u32>,
         @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let i = p.band.x + id.x;
    if id.x >= p.band.y || i >= p.grid.x * p.grid.y { return; }
    let x = i % p.grid.x;
    let y = i / p.grid.x;
    let xs = bounds[x];
    let ys = bounds[p.grid.x + y];
    let base = i * 5u;
    var sum = vec4<f32>(0.0);
    var last = 0.0;
    if p.band.z != 0u {
        sum = vec4<f32>(splat_output[base], splat_output[base + 1u],
                        splat_output[base + 2u], splat_output[base + 3u]);
        last = splat_output[base + 4u];
    }
    let y_start = ys.x + p.band.z;
    let y_end = min(ys.y, y_start + p.band.w);
    for (var row = y_start; row < y_end; row++) {
        let cy = coordinate(mul(f32(row), p.factors.x), p.grid.y);
        let wy = mul(p.factors.z, mul(select(cy.fraction, cy.complement, cy.index == y), 100.0));
        for (var col = xs.x; col < xs.y; col++) {
            let v = pixels[row * p.image.z + col].x;
            let cz = coordinate(mul(v, p.factors.y), p.grid.z);
            let cx = coordinate(mul(f32(col), p.factors.x), p.grid.x);
            let w = mul(wy, select(cx.fraction, cx.complement, cx.index == x));
            let addw = weights(cz, w, vec4<u32>(0u, 1u, 2u, 3u));
            sum = vec4<f32>(add(sum.x, addw.x), add(sum.y, addw.y), add(sum.z, addw.z), add(sum.w, addw.w));
            last = add(last, select(0.0, mul(w, cz.fraction), cz.index == 3u));
        }
    }
    splat_output[base] = sum.x;
    splat_output[base + 1u] = sum.y;
    splat_output[base + 2u] = sum.z;
    splat_output[base + 3u] = sum.w;
    splat_output[base + 4u] = last;
}

fn slice_start(slice_index: u32) -> u32 {
    return slice_index * ((p.image.y + 5u) / 6u);
}

fn slice_grid_row(slice_index: u32) -> u32 {
    return u32(f32(slice_start(slice_index)) * p.factors.x);
}

// Local contrast uses six logical slices. A group of four adjacent range
// bins shares the sample loads while keeping each bin's own running sum.
@compute @workgroup_size(32)
fn splat_sliced(@builtin(global_invocation_id) id: vec3<u32>,
                @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let i = p.band.x + id.x;
    if id.x >= p.band.y { return; }
    let groups_z = (p.grid.z + 3u) / 4u;
    let range_index = (i % groups_z) * 4u;
    let cell = i / groups_z;
    let x = cell % p.grid.x;
    let storage_y = cell / p.grid.x;
    let s = storage_y / p.image.w;
    let y = slice_grid_row(s) + storage_y % p.image.w;
    let base = cell * p.grid.z + range_index;
    let bins = vec4<u32>(range_index) + vec4<u32>(0u, 1u, 2u, 3u);
    var sum = vec4<f32>(0.0);
    if p.band.z != 0u {
        if bins.x < p.grid.z { sum.x = splat_output[base]; }
        if bins.y < p.grid.z { sum.y = splat_output[base + 1u]; }
        if bins.z < p.grid.z { sum.z = splat_output[base + 2u]; }
        if bins.w < p.grid.z { sum.w = splat_output[base + 3u]; }
    }
    if y < p.grid.y {
        let xs = bounds[x];
        let ys = bounds[p.grid.x + y];
        let y_start = max(ys.x, slice_start(s)) + p.band.z;
        let y_end = min(min(ys.y, slice_start(s + 1u)), y_start + p.band.w);
        for (var row = y_start; row < y_end; row++) {
            let cy = coordinate(mul(f32(row), p.factors.x), p.grid.y);
            let wy = mul(p.factors.z, mul(select(cy.fraction, cy.complement, cy.index == y), 100.0));
            for (var col = xs.x; col < xs.y; col++) {
                let cz = coordinate(mul(pixels[row * p.image.z + col].x, p.factors.y), p.grid.z);
                let cx = coordinate(mul(f32(col), p.factors.x), p.grid.x);
                let w = mul(wy, select(cx.fraction, cx.complement, cx.index == x));
                let addw = weights(cz, w, bins);
                sum = vec4<f32>(add(sum.x, addw.x), add(sum.y, addw.y), add(sum.z, addw.z), add(sum.w, addw.w));
            }
        }
    }
    for (var k = 0u; k < 4u; k++) {
        if bins[k] < p.grid.z { splat_output[base + k] = sum[k]; }
    }
}

@compute @workgroup_size(64)
fn merge_slices(@builtin(global_invocation_id) id: vec3<u32>,
                @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let row_len = p.grid.x * p.grid.z;
    let col = p.band.x + id.x;
    if id.x >= p.band.y || col >= row_len { return; }
    let rows = min(p.image.w, 503u);
    for (var s = 1u; s < 6u; s++) {
        let first = slice_grid_row(s);
        for (var y = 0u; y < rows; y++) {
            let src_row = s * rows + y;
            let dst_row = first + y;
            if dst_row >= 6u * rows { continue; }
            splat_output[dst_row * row_len + col] = add(splat_output[dst_row * row_len + col], splat_output[src_row * row_len + col]);
            if src_row < p.grid.y { splat_output[src_row * row_len + col] = 0.0; }
        }
    }
}

fn at(i: u32, step: u32, coord: i32, delta: i32, n: u32) -> f32 {
    if coord + delta < 0 || coord + delta >= i32(n) { return 0.0; }
    return grid_input[u32(i32(i) + delta * i32(step))];
}

@compute @workgroup_size(64)
fn blur(@builtin(global_invocation_id) id: vec3<u32>,
        @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let i = p.band.x + id.x;
    if id.x >= p.band.y || i >= p.grid.w { return; }
    let axis = p.band.z;
    let step = vec3<u32>(p.grid.z, p.grid.x * p.grid.z, 1u)[axis];
    let n = p.grid[axis];
    let pos = (i / step) % n;
    let b1 = at(i, step, i32(pos), -1, n);
    let b2 = at(i, step, i32(pos), -2, n);
    let a1 = at(i, step, i32(pos), 1, n);
    let a2 = at(i, step, i32(pos), 2, n);
    if axis == 2u {
        splat_output[i] = add(mul(0.25, sub(a1, b1)), mul(0.125, sub(a2, b2)));
    } else {
        let center = mul(grid_input[i], 0.375);
        let near = mul(0.25, add(a1, b1));
        let far = mul(0.0625, add(a2, b2));
        var result = add(add(center, near), far);
        if pos == 0u || pos == n - 1u { result = add(center, add(near, far)); }
        else if pos == 1u || pos == n - 2u { result = add(add(center, far), near); }
        splat_output[i] = result;
    }
}

fn along_xy(x: Coordinate, y: Coordinate, z: u32) -> f32 {
    let a = grid_input[offset(x.index, y.index, z)];
    let b = grid_input[offset(x.index + 1u, y.index, z)];
    let c = grid_input[offset(x.index, y.index + 1u, z)];
    let d = grid_input[offset(x.index + 1u, y.index + 1u, z)];
    return add(mul(add(mul(a, x.complement), mul(b, x.fraction)), y.complement),
               mul(add(mul(c, x.complement), mul(d, x.fraction)), y.fraction));
}

fn slice_l(x: u32, y: u32, l: f32) -> f32 {
    let cx = coordinate(mul(f32(x), p.factors.x), p.grid.x);
    let cy = coordinate(mul(f32(y), p.factors.x), p.grid.y);
    let cz = coordinate(mul(l, p.factors.y), p.grid.z);
    let sum = add(mul(along_xy(cx, cy, cz.index), cz.complement), mul(along_xy(cx, cy, cz.index + 1u), cz.fraction));
    return max(0.0, add(l, mul(p.factors.w, sum)));
}

@compute @workgroup_size(16, 16)
fn slice(@builtin(global_invocation_id) id: vec3<u32>,
         @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let y = p.band.x + id.y;
    if id.x >= p.image.x || id.y >= p.band.y || y >= p.image.y { return; }
    let pixel = pixels[y * p.image.z + id.x];
    slice_output[y * p.image.x + id.x] = vec2<f32>(slice_l(id.x, y, pixel.x), pixel.w);
}

@compute @workgroup_size(16, 16)
fn slice_local(@builtin(global_invocation_id) id: vec3<u32>,
               @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let y = p.band.x + id.y;
    if id.x >= p.image.x || id.y >= p.band.y || y >= p.image.y { return; }
    let index = y * p.image.z + id.x;
    let pixel = pixels[index];
    local_output[index] = vec4<f32>(slice_l(id.x, y, pixel.x), pixel.yzw);
}
