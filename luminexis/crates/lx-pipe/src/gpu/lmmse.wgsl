// Darktable LMMSE, using the CPU port's 32-worker scratch order.
// SPDX-License-Identifier: GPL-3.0-or-later
// Derived from darktable lmmse.c, Copyright (C) 2021-2026 darktable developers.

struct Params {
    width: i32,
    height: i32,
    filters: u32,
    scaler: f32,
    inv_scaler: f32,
    col_start: i32,
    row_start: i32,
    tile_cols: i32,
    tile_rows: i32,
    phase: i32,
    worker: i32,
}
@group(0) @binding(0) var<storage, read> raw: array<f32>;
@group(0) @binding(1) var<storage, read_write> output: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> scratch: array<f32>;
@group(0) @binding(3) var<storage, read> param_table: array<Params>;
var<private> p: Params;
@group(0) @binding(4) var<storage, read> tables: array<u32>;

const stride = 136;
const plane_size = stride * stride;
const group_size = 128;
const native_rounding = false;
var<workgroup> rounded: array<atomic<u32>, group_size>;
var<private> lane: u32;

fn pin(value: f32) -> f32 {
    if native_rounding { return value; }
    atomicStore(&rounded[lane], bitcast<u32>(value));
    return bitcast<f32>(atomicLoad(&rounded[lane]));
}

fn mul(a: f32, b: f32) -> f32 { return pin(a * b); }

fn scratch_index(plane: i32, i: i32) -> i32 {
    return p.worker * 6 * plane_size + plane * plane_size + i;
}

fn at(plane: i32, i: i32) -> f32 {
    return scratch[scratch_index(plane, i)];
}

fn put(plane: i32, i: i32, value: f32) {
    scratch[scratch_index(plane, i)] = value;
}

fn color(row: i32, col: i32) -> i32 {
    return i32((p.filters >> u32((4 * (row & 7) + 2 * (col & 1)))) & 3u);
}

fn gamma(value: f32, offset: u32) -> f32 {
    let index = mul(value, 65535.0);
    if index < 0.0 { return 0.0; }
    if index > 65534.99 { return 1.0; }
    let i = u32(index);
    let a = bitcast<f32>(tables[offset + i]);
    let b = bitcast<f32>(tables[offset + i + 1u]);
    return a + mul(b - a, index - f32(i));
}

fn difference(i: i32, step: i32, diagonal: f32, green: bool, packed: bool, pair: bool, first_pair: bool) -> f32 {
    let center = at(5, i);
    let near = at(5, i - step);
    let far = at(5, i + step);
    let outer = mul(at(5, i - 2 * step) + at(5, i + 2 * step), 0.25);
    var inner = ((near + center) + far) * 0.5;
    if step == stride && (packed || (pair && !green)) {
        inner = ((near + far) + center) * 0.5;
    } else if step == 1 && (packed || (pair && (first_pair || !green))) {
        inner = ((center + far) + near) * 0.5;
    }
    inner = pin(inner);
    if green { return clamp(outer - inner, -1.0, 0.0) + center; }
    let value = inner - outer;
    if center > 1.75 * (mul(value, 0.5) + diagonal) {
        return max(min(value, near), min(max(value, near), far)) - center;
    }
    return clamp(value, 0.0, 1.0) - center;
}

fn low_pass(plane: i32, i: i32, step: i32) -> f32 {
    let center = mul(at(plane, i), 0.2041637);
    let near = mul(at(plane, i - step) + at(plane, i + step), 0.18017383);
    let second = mul(at(plane, i - 2 * step) + at(plane, i + 2 * step), 0.12383155);
    let third = mul(at(plane, i - 3 * step) + at(plane, i + 3 * step), 0.06628225);
    let far = mul(at(plane, i - 4 * step) + at(plane, i + 4 * step), 0.027630553);
    return (third + far) + ((near + second) + center);
}

fn square(value: f32) -> f32 { return mul(value, value); }

fn variance(s: array<f32, 9>) -> f32 {
    return ((s[7] + (s[0] + s[1])) + 1e-7) + ((s[6] + (s[2] + s[3])) + (s[8] + (s[4] + s[5])));
}

fn estimate(plane: i32, i: i32, step: i32) -> vec2<f32> {
    let first = i - 4 * step;
    var low: array<f32, 9>;
    for (var j = 0; j < 9; j++) { low[j] = at(plane + 2, first + j * step); }
    let mean = mul((low[8] + (low[4] + low[5])) + ((low[6] + (low[0] + low[1])) + (low[7] + (low[2] + low[3]))), 1.0 / 9.0);
    var signal_squared: array<f32, 9>;
    var noise_squared: array<f32, 9>;
    for (var j = 0; j < 9; j++) {
        signal_squared[j] = square(low[j] - mean);
        noise_squared[j] = square(low[j] - at(plane, first + j * step));
    }
    let signal = variance(signal_squared);
    let noise = variance(noise_squared);
    let sum = signal + noise;
    return vec2<f32>((mul(signal, at(plane, i)) + mul(noise, low[4])) / sum, signal * noise / sum);
}

fn bilinear_green(i: i32, c: i32, horizontal_pair: bool) {
    let g = at(1, i);
    let vc = 2 - c;
    var delta = (at(c, i - 1) + at(c, i + 1)) - (at(1, i - 1) + at(1, i + 1));
    if horizontal_pair {
        delta = (at(c, i - 1) - at(1, i - 1)) + (at(c, i + 1) - at(1, i + 1));
    }
    let vertical = (at(vc, i - stride) + at(vc, i + stride)) - (at(1, i - stride) + at(1, i + stride));
    put(c, i, g + mul(0.5, delta));
    put(vc, i, g + mul(0.5, vertical));
}

fn bilinear_opposite(i: i32, c: i32, k: i32, span: i32) {
    let pu = at(c, i - stride);
    let pl = at(c, i - 1);
    let pr = at(c, i + 1);
    let pd = at(c, i + stride);
    let gu = at(1, i - stride);
    let gl = at(1, i - 1);
    let gr = at(1, i + 1);
    let gd = at(1, i + stride);
    let wide = ((span - 1) / 8) * 4;
    let count = (span + 1) / 2;
    var delta: f32;
    if k < wide {
        delta = (((pu + pl) - gu) - gr) + (((pr + pd) - gl) - gd);
    } else if count % 2 == 1 && k == count - 1 {
        delta = (((pu + pr) + pd) - ((gr + gd) + (gu + gl))) + pl;
    } else if k >= wide + 2 {
        delta = (((pu + pr) - gr) - gd) + (pl + ((pd - gl) - gu));
    } else {
        delta = (((pu + pr) - gu) + pd) + (((pl - gl) - gr) - gd);
    }
    put(c, i, at(1, i) + mul(0.25, delta));
}

fn ordered_min(a: f32, b: f32) -> f32 { return select(b, a, a < b); }
fn ordered_max(a: f32, b: f32) -> f32 { return select(b, a, a > b); }

fn sort3(a: f32, b: f32, c: f32) -> vec3<f32> {
    let lo = ordered_min(b, c);
    let hi = ordered_max(b, c);
    let mid = ordered_max(a, lo);
    return vec3<f32>(ordered_min(a, lo), ordered_min(mid, hi), ordered_max(mid, hi));
}

fn delta(c: i32, i: i32) -> f32 { return at(c, i) - at(1, i); }

fn median_row(c: i32, i: i32) -> vec3<f32> {
    return sort3(delta(c, i - 1), delta(c, i), delta(c, i + 1));
}

fn median(c: i32, i: i32) -> f32 {
    let a = median_row(c, i - stride);
    let b = median_row(c, i);
    let d = median_row(c, i + stride);
    let lo = ordered_max(ordered_max(a.x, b.x), d.x);
    let mid = ordered_min(ordered_max(a.y, ordered_min(b.y, d.y)), ordered_max(b.y, d.y));
    let hi = ordered_min(a.z, ordered_min(b.z, d.z));
    return ordered_min(ordered_max(mid, hi), ordered_max(lo, ordered_min(mid, hi)));
}

fn reciprocal(d: f32) -> f32 {
    let bits = bitcast<u32>(d);
    let exponent = bits >> 23u;
    if exponent >= 253u { return 0.0; }
    let r = bitcast<f32>(tables[131072u + ((bits >> 12u) & 2047u)] | ((253u - exponent) << 23u));
    return (r + r) - mul(mul(d, r), r);
}

const four = 0;
const two = 1;
const first_green_pair = 2;
const scalar = 3;

fn refine_lowering(k: i32, span: i32, update_green: bool) -> i32 {
    let wide = ((span - 1) / 8) * 4;
    if k < wide { return four; }
    if k >= ((span + 1) / 4) * 2 { return scalar; }
    if update_green && k < wide + 2 { return first_green_pair; }
    return two;
}

fn weight(center: i32, i: i32, j: i32, d: f32, green_site_wide: bool) -> f32 {
    let near = abs(at(center, j) - at(center, i));
    if green_site_wide { return reciprocal(near + (d + 1.0)); }
    return reciprocal((near + d) + 1.0);
}

fn correction(i: i32, center: i32, across: i32, c: i32, lowering: i32) -> f32 {
    let green_site_wide = center == 1 && lowering == four;
    let dh = abs(at(across, i + 1) - at(across, i - 1));
    let dv = abs(at(across, i + stride) - at(across, i - stride));
    var left = weight(center, i, i - 2, dh, green_site_wide);
    if lowering == first_green_pair {
        left = reciprocal((abs(at(center, i - 2) - at(center, i)) + 1.0) + dh);
    }
    let right = weight(center, i, i + 2, dh, green_site_wide);
    let up = weight(center, i, i - 2 * stride, dv, green_site_wide);
    let down = weight(center, i, i + 2 * stride, dv, green_site_wide);
    let l = mul(at(1, i - 1) - at(c, i - 1), left);
    let r = mul(at(1, i + 1) - at(c, i + 1), right);
    let u = mul(at(1, i - stride) - at(c, i - stride), up);
    let d = mul(at(1, i + stride) - at(c, i + stride), down);
    if green_site_wide { return ((l + u) + (r + d)) * reciprocal((left + up) + (right + down)); }
    if lowering == first_green_pair { return ((l + d) + (r + u)) * reciprocal((left + down) + (right + up)); }
    if lowering != scalar { return ((l + r) + (u + d)) * reciprocal((left + right) + (up + down)); }
    return ((l + d) + (r + u)) / ((left + down) + (right + up));
}

// One compute dispatch per phase, with all workgroups writing disjoint sites.
@compute @workgroup_size(16, 8)
fn tile(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lid: u32,
        @builtin(workgroup_id) group: vec3<u32>) {
    p = param_table[group.z];
    lane = lid;
    let rows = min(p.height - p.row_start, 128) + 8;
    let cols = min(p.width - p.col_start, 128) + 8;
    let first_row = p.row_start == 0;
    let last_row = p.row_start == (p.tile_rows - 1) * 112;
    let first_col = p.col_start == 0;
    let last_col = p.col_start == (p.tile_cols - 1) * 112;
    let top = select(0, 6, first_row);
    let bottom = rows - select(0, 6, last_row);
    let left = select(0, 6, first_col);
    let right = cols - select(0, 6, last_col);

    let row = i32(id.y);
    let col = i32(id.x);
    if col >= cols || row >= rows { return; }
    switch p.phase {
        case 0: { // Load CFA
            if row >= 4 && row < rows - 4 && col >= 4 && col < cols - 4 {
                let source = (p.row_start + row - 4) * p.width + p.col_start + col - 4;
                put(5, row * stride + col, gamma(p.inv_scaler * raw[source], 0u));
            }
        }
        case 1: { // Directional differences
            if row >= 2 && row < rows - 2 && col >= 2 && col < cols - 2 {
                let i = row * stride + col;
                let start = 2 + (col & 1);
                let span = cols - 2 - start;
                let count = (span + 1) / 2;
                let k = (col - start) / 2;
                let wide = ((span - 1) / 8) * 4;
                let packed = k < wide;
                let pair = !packed && count - wide >= 3 && k < (count / 2) * 2;
                let green = color(row, col) == 1;
                let ul = at(5, i - stride - 1); let ur = at(5, i - stride + 1);
                let dl = at(5, i + stride - 1); let dr = at(5, i + stride + 1);
                let corners = select((ul + ur) + (dl + dr), (ul + dl) + (ur + dr), pair);
                let diagonal = mul(corners, 0.0625) + mul(at(5, i), 0.25);
                put(0, i, difference(i, 1, diagonal, green, packed, pair, k < wide + 2));
                put(1, i, difference(i, stride, diagonal, green, packed, pair, k < wide + 2));
            }
        }
        case 2: { // Low pass
            if row >= 4 && row < rows - 4 && col >= 4 && col < cols - 4 {
                let i = row * stride + col;
                put(2, i, low_pass(0, i, 1));
                put(3, i, low_pass(1, i, stride));
            }
        }
        case 3: { // Directional estimate
            if row >= 4 && row < rows - 4 && col >= 4 && col < cols - 4 && color(row, col) != 1 {
                let i = row * stride + col;
                let h = estimate(0, i, 1);
                let v = estimate(1, i, stride);
                put(4, i, (mul(h.x, v.y) + mul(h.y, v.x)) / (h.y + v.y));
            }
        }
        case 4: { // Initialize RGB
            let i = row * stride + col;
            let c = color(row, col);
            let inside = p.row_start + row >= 4 && p.row_start + row < p.height + 4 &&
                         p.col_start + col >= 4 && p.col_start + col < p.width + 4;
            let sample = select(0.0, at(5, i), inside);
            put(c, i, sample);
            if c != 1 { put(1, i, select(0.0, sample + at(4, i), inside)); }
        }
        case 5: { // Bilinear red and blue at green sites
            if row >= 1 && row < rows - 1 && col >= 1 && col < cols - 1 && color(row, col) == 1 {
                let start = 1 + (color(row, 2) & 1);
                let span = cols - start - 1;
                let k = (col - start) / 2;
                let wide = ((span - 1) / 8) * 4;
                let count = (span + 1) / 2;
                bilinear_green(row * stride + col, color(row, col + 1), k >= wide && !(count % 2 == 1 && k == count - 1));
            }
        }
        case 6: { // Bilinear opposite color
            let c = color(row, col);
            if row >= 1 && row < rows - 1 && col >= 1 && col < cols - 1 && c != 1 {
                let start = 1 + (color(row, 1) & 1);
                bilinear_opposite(row * stride + col, 2 - c, (col - start) / 2, cols - start - 1);
            }
        }
        case 7: { // Median color differences
            if row >= 1 && row < rows - 1 && col >= 1 && col < cols - 1 {
                let i = row * stride + col;
                put(3, i, median(0, i));
                put(4, i, median(2, i));
            }
        }
        case 8: { // Apply medians
            if row >= top && row < bottom - 1 && col >= left && col < right {
                let i = row * stride + col;
                let c = color(row, col);
                let g = at(1, i);
                if c == 1 {
                    put(0, i, g + at(3, i));
                    put(2, i, g + at(4, i));
                } else {
                    let opposite = 2 - c;
                    put(opposite, i, g + at(3 + opposite / 2, i));
                    put(1, i, 0.5 * ((at(0, i) + at(2, i)) - (at(3, i) + at(4, i))));
                }
            }
        }
        case 9: { // Restore samples
            if row >= 4 && row < rows - 4 && col >= 4 && col < cols - 4 {
                let i = row * stride + col;
                put(color(row, col), i, at(5, i));
            }
        }
        case 10, 11, 12: { // Iterative correction
            let phase = p.phase - 10;
            let c = color(row, col);
            if row >= top + 2 && row < bottom - 2 && col >= left + 2 && col < right - 2 && ((c == 1) == (phase == 1)) {
                let start = left + 2 + (color(row, select(2, 3, phase == 1)) & 1);
                let lowering = refine_lowering((col - start) / 2, right - 2 - start, phase == 0);
                let i = row * stride + col;
                if phase == 0 {
                    put(1, i, at(c, i) + correction(i, c, 1, c, lowering));
                } else if phase == 1 {
                    put(0, i, at(1, i) - correction(i, 1, 0, 0, lowering));
                    put(2, i, at(1, i) - correction(i, 1, 2, 2, lowering));
                } else {
                    put(2 - c, i, at(1, i) - correction(i, c, 1, 2 - c, lowering));
                }
            }
        }
        default: { // Output
            if row >= select(12, 8, first_row) && row < rows - select(12, 8, last_row) &&
               col >= select(12, 8, first_col) && col < cols - select(12, 8, last_col) {
                let i = row * stride + col;
                let dest = (p.row_start + row - 4) * p.width + p.col_start + col - 4;
                let rgb = vec3<f32>(gamma(at(0, i), 65536u), gamma(at(1, i), 65536u), gamma(at(2, i), 65536u));
                output[dest] = vec4<f32>(max(vec3<f32>(0.0), p.scaler * rgb), 0.0);
            }
        }
    }
}
