// SPDX-License-Identifier: GPL-3.0-or-later
// Derived from darktable amaze.cc, Copyright (C) 2011-2024 darktable developers.
// The CPU port defines the scratch aliases and 32-worker static tile order.

struct Params {
    width: i32, height: i32, filters: u32, clip: f32, left: i32, top: i32, phase: i32, worker: i32,
}
@group(0) @binding(0) var<storage, read> raw: array<f32>;
@group(0) @binding(1) var<storage, read_write> output: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> scratch: array<u32>;
@group(0) @binding(3) var<storage, read> param_table: array<Params>;
var<private> p: Params;

const ts = 160;
const samples = ts * ts;
const half_tile = samples / 2;
const padded_half = half_tile + 32;
// Each plane takes a full plane stride, including those used only at half resolution.
const cfa = 0;
const green = 1;
const gradient = 2;
const vw = 3;
const hw = 4;
const vd = 5;
const hd = 6;
const va = 7;
const ha = 8;
const vf = 9;
const hf = 10;
const squared_diff = 11;
const gp = 12;
const gm = 13;
const gp2 = 14;
const gm2 = 15;
const ip = 16;
const im = 17;
const pm_weight = 18;
const red_blue = 19;
const cardinal_weight = 20;
const nyquist = 21;
const majority = 22;
const tile_data = 23;
const group_size = 160;
const eps = 1e-5;
const eps_sq = 1e-10;
const ratio_threshold = 0.75;
const native_rounding = false;

var<private> lane: u32;
var<workgroup> first_row: atomic<i32>;
var<workgroup> first_col: atomic<i32>;
var<workgroup> last_row: atomic<i32>;
var<workgroup> last_col: atomic<i32>;
var<workgroup> weight_rows: array<f32, ts>;

var<workgroup> rounded: array<atomic<u32>, 256>;
fn pin(value: f32) -> f32 {
    if native_rounding { return value; }
    atomicStore(&rounded[lane], bitcast<u32>(value));
    return bitcast<f32>(atomicLoad(&rounded[lane]));
}
fn mul(a: f32, b: f32) -> f32 { return pin(a * b); }
fn add(a: f32, b: f32) -> f32 { return pin(a + b); }
fn sub(a: f32, b: f32) -> f32 { return pin(a - b); }
fn square(a: f32) -> f32 { return mul(a, a); }
fn scale_exp(value: f32, exponent: i32) -> f32 {
    let bits = bitcast<u32>(value);
    if (bits & 0x7fffffffu) == 0u { return value; }
    return bitcast<f32>(bits + (bitcast<u32>(exponent) << 23u));
}
fn half(value: f32) -> f32 { return scale_exp(value, -1); }
fn div(a: f32, b: f32) -> f32 {
    let q = pin(a / b);
    if b == 0.0 || !(abs(q) < 3.402823466e38) { return q; }
    return pin(fma(pin(fma(-q, b, a)), pin(1.0 / b), q));
}
fn color(row: i32, col: i32) -> i32 {
    return i32((p.filters >> u32(4 * (row & 7) + 2 * (col & 1))) & 3u);
}
fn rb(row: i32, col: i32) -> bool { return color(row, col) != 1; }
const scratch_words = 23 * samples + 5 + samples / 2;
fn scratch_index(plane: i32, i: i32) -> i32 { return p.worker * scratch_words + plane * samples + i; }
fn at(plane: i32, i: i32) -> f32 { return bitcast<f32>(scratch[scratch_index(plane, i)]); }
fn put(plane: i32, i: i32, value: f32) { scratch[scratch_index(plane, i)] = bitcast<u32>(value); }
fn flag(plane: i32, j: i32) -> u32 { return scratch[scratch_index(plane, j)]; }
fn set_flag(plane: i32, j: i32, value: u32) { scratch[scratch_index(plane, j)] = value; }
fn byte(word: u32, j: i32) -> u32 { return (word >> u32(8 * j)) & 255u; }

fn fill_rect(y1: i32, y2: i32, x1: i32, x2: i32, corner: bool) {
    let width = x2 - x1;
    for (var n = i32(lane); n < (y2 - y1) * width; n += group_size) {
        let row = y1 + n / width;
        let col = x1 + n % width;
        var y = p.top + row;
        var x = p.left + col;
        let offset = select(0, 16, corner);
        if y < 0 { y = -y + offset; }
        else if y >= p.height { y = 2 * p.height - y - 2; }
        if x < 0 { x = -x + offset; }
        else if x >= p.width { x = 2 * p.width - x - 2; }
        let source = y * p.width + x;
        var value = 0.0;
        if source >= 0 && source < p.width * p.height { value = raw[source]; }
        let i = row * ts + col;
        if i < samples {
            put(cfa, i, value);
            put(green, i, value);
        } else if i >= samples + 32 {
            let j = i - samples - 32;
            let bits = bitcast<u32>(value);
            for (var k = 0; k < 4; k++) { set_flag(nyquist, 4 * j + k, byte(bits, k)); }
            put(gradient, j, value);
        }
    }
}
fn gradient_weight(i: i32, step: i32, d: f32) -> f32 {
    let center = at(cfa, i);
    let next = abs(sub(at(cfa, i + 2 * step), center));
    let previous = abs(sub(center, at(cfa, i - 2 * step)));
    return add(add(next, d), add(previous, eps));
}

fn cardinal_estimate(i: i32, step: i32, weights: i32, green_site: bool) -> vec4<f32> {
    let center = at(cfa, i);
    let before = at(cfa, i - step);
    let after = at(cfa, i + step);
    let before_two = at(cfa, i - 2 * step);
    let after_two = at(cfa, i + 2 * step);
    let w = at(weights, i);
    let wb = at(weights, i - 2 * step);
    let wa = at(weights, i + 2 * step);
    let ratio_b = div(mul(before, add(wb, w)), add(mul(add(center, eps), wb), mul(add(before_two, eps), w)));
    let ratio_a = div(mul(after, add(wa, w)), add(mul(add(center, eps), wa), mul(add(after_two, eps), w)));
    let hb = add(before, half(sub(center, before_two)));
    let h_a = add(after, half(sub(center, after_two)));
    let ab = select(hb, mul(center, ratio_b), abs(sub(1.0, ratio_b)) < ratio_threshold);
    let aa = select(h_a, mul(center, ratio_a), abs(sub(1.0, ratio_a)) < ratio_threshold);
    let weight = div(at(weights, i - step), add(at(weights, i - step), at(weights, i + step)));
    let alternative = add(mul(weight, h_a), mul(sub(1.0, weight), hb));
    let weighted_after = mul(weight, aa);
    let difference = select(add(sub(mul(ab, sub(1.0, weight)), center), weighted_after),
                            sub(add(center, mul(ab, sub(weight, 1.0))), weighted_after), green_site);
    return vec4<f32>(alternative, difference, square(sub(hb, h_a)), square(sub(ab, aa)));
}
fn variance3(a: f32, b: f32, c: f32) -> f32 {
    return sub(mul(3.0, add(add(square(a), square(b)), square(c))), square(add(add(a, b), c)));
}
fn bound_difference(i: i32, step: i32, primary: i32, alternative: i32, previous: f32, green_site: bool) -> f32 {
    let center = at(cfa, i);
    let a = variance3(at(alternative, i - 2 * step), at(alternative, i), at(alternative, i + 2 * step));
    let b = variance3(previous, at(primary, i), at(primary, i + 2 * step));
    let value = select(at(primary, i), at(alternative, i), a < b);
    let estimate = select(add(value, center), sub(center, value), green_site);
    let before = at(cfa, i - step);
    let after = at(cfa, i + step);
    let low = min(before, after);
    let high = max(before, after);
    let limited = clamp(estimate, low, high);
    let sum = add(estimate, center);
    let triple = mul(3.0, value);
    let vertical = step == ts;
    let correction = select(select(value, add(sub(value, center), center), vertical), sub(center, limited),
                            estimate < low || estimate >= high);
    if green_site && value > 0.0 {
        if triple > sum || estimate > p.clip { return correction; }
        let ratio = div(triple, add(sum, eps));
        return add(mul(sub(1.0, ratio), value), mul(ratio, correction));
    }
    if !green_site && value < 0.0 {
        if estimate > p.clip { return sub(limited, center); }
        if triple < -sum {
            return select(sub(limited, center), value, !vertical && estimate >= low && estimate < high);
        }
        let ratio = div(triple, add(sum, eps));
        return add(mul(add(1.0, ratio), value), mul(ratio, sub(center, limited)));
    }
    if estimate > p.clip { return select(sub(limited, center), correction, green_site); }
    return value;
}

fn variance4(plane: i32, i: i32, axis: i32) -> f32 {
    let a = at(plane, i);
    let b = at(plane, i + axis);
    let c = at(plane, i + 2 * axis);
    let d = at(plane, i + 3 * axis);
    let partial = add(add(a, b), c);
    let sum = add(partial, d);
    return add(add(square(sub(a, sum)), square(sub(b, sum))), add(square(sub(c, sum)), square(partial)));
}
fn variation(plane: i32, i: i32, axis: i32) -> f32 {
    return add(add(at(plane, i), at(plane, i + axis)), at(plane, i + 2 * axis));
}
fn direction_weight(i: i32) -> f32 {
    let v = div(at(vw, i - ts), add(at(vw, i - ts), at(vw, i + ts)));
    let h = div(at(hw, i - 1), add(at(hw, i - 1), at(hw, i + 1)));
    let vertical = add(mul(v, variance4(vd, i, ts)), mul(sub(1.0, v), variance4(vd, i, -ts)));
    let horizontal = add(add(mul(h, variance4(hd, i, 1)), eps_sq), mul(sub(1.0, h), variance4(hd, i, -1)));
    let var_weight = div(horizontal, add(add(horizontal, eps_sq), vertical));
    let down = add(mul(v, variation(vf, i, ts)), eps_sq);
    let up = mul(sub(1.0, v), variation(vf, i, -ts));
    let horizontal_var = add(add(mul(h, variation(hf, i, 1)), eps_sq), mul(sub(1.0, h), variation(hf, i, -1)));
    let diff = div(horizontal_var, add(down, add(horizontal_var, up)));
    let dv = sub(0.5, var_weight);
    let dd = sub(0.5, diff);
    return select(diff, var_weight, ((dv > 0.0 && dd > 0.0) || (dv < 0.0 && dd < 0.0)) && abs(dd) < abs(dv));
}

fn diagonal_sum(plane: i32, i: i32, radius: i32) -> f32 {
    return add(add(at(plane, i - ts * radius - radius), at(plane, i - ts * radius + radius)),
               add(at(plane, i + ts * radius - radius), at(plane, i + ts * radius + radius)));
}
fn axis_sum(plane: i32, i: i32, radius: i32) -> f32 {
    return add(add(at(plane, i - ts * radius), at(plane, i - radius)),
               add(at(plane, i + radius), at(plane, i + ts * radius)));
}
fn nyquist_score(i: i32) -> f32 {
    let near = add(add(at(gradient, i - ts), at(gradient, i + 1)), add(at(gradient, i - 1), at(gradient, i + ts)));
    let outer = add(add(add(at(gradient, i - 2 * ts - 1), at(gradient, i - 2 * ts + 1)),
                        add(at(gradient, i - ts - 2), at(gradient, i - ts + 2))),
                    add(add(at(gradient, i + ts - 2), at(gradient, i + ts + 2)),
                        add(at(gradient, i + 2 * ts - 1), at(gradient, i + 2 * ts + 1))));
    let center = sub(mul(0.14659728, at(squared_diff, i)), mul(0.03692206, at(gradient, i)));
    let mid = sub(add(mul(0.103592716, diagonal_sum(squared_diff, i, 1)), mul(0.073203616, axis_sum(squared_diff, i, 2))),
                  mul(0.018437097, axis_sum(gradient, i, 2)));
    let far = sub(mul(0.036554355, diagonal_sum(squared_diff, i, 2)),
                  add(mul(0.03103756, near), mul(0.02609091, diagonal_sum(gradient, i, 1))));
    return add(sub(sub(center, mul(0.009206597, diagonal_sum(gradient, i, 2))), mul(0.015498661, outer)), add(mid, far));
}
fn majority_vote(i: i32) -> u32 {
    let count = flag(nyquist, (i - 2 * ts) / 2) + flag(nyquist, (i + 2 * ts) / 2) +
                flag(nyquist, (i - ts - 1) / 2) + flag(nyquist, (i - ts + 1) / 2) +
                flag(nyquist, (i + ts - 1) / 2) + flag(nyquist, (i + ts + 1) / 2) +
                flag(nyquist, (i - 2) / 2) + flag(nyquist, (i + 2) / 2);
    return select(u32(count > 4u), flag(nyquist, i / 2), count == 4u);
}
fn nyquist_area(i: i32) -> f32 {
    var c = 0.0; var h = 0.0; var v = 0.0;
    var hh = 0.0; var vv = 0.0; var count = 0.0;
    for (var row = -6; row <= 6; row += 2) {
        for (var col = -6; col <= 6; col += 2) {
            let j = i + row * ts + col;
            if flag(majority, j / 2) != 0u {
                let center = at(cfa, j);
                let left = at(cfa, j - 1); let right = at(cfa, j + 1);
                let up = at(cfa, j - ts); let down = at(cfa, j + ts);
                c = add(c, center); h = add(h, add(left, right)); v = add(v, add(up, down));
                hh = add(hh, add(square(sub(center, left)), square(sub(center, right))));
                vv = add(vv, add(square(sub(center, up)), square(sub(center, down))));
                count = add(count, 1.0);
            }
        }
    }
    let horizontal = add(abs(sub(mul(half(count), hh), square(sub(c, half(h))))), eps_sq);
    let vertical = add(abs(sub(mul(half(count), vv), square(sub(c, half(v))))), eps_sq);
    return div(horizontal, add(vertical, horizontal));
}
fn curvature_at(i: i32, offset: i32, direction: i32) -> f32 {
    return at(vf, 2 * ((i + offset) / 2) + direction);
}
fn curvature(i: i32, direction: i32) -> f32 {
    let cross = add(add(curvature_at(i, -2 * ts, direction), curvature_at(i, -2, direction)),
                    add(curvature_at(i, 2, direction), curvature_at(i, 2 * ts, direction)));
    let diagonals = add(add(curvature_at(i, -ts - 1, direction), curvature_at(i, -ts + 1, direction)),
                        add(curvature_at(i, ts - 1, direction), curvature_at(i, ts + 1, direction)));
    let corners = add(add(curvature_at(i, -2 * ts - 2, direction), curvature_at(i, -2 * ts + 2, direction)),
                      add(curvature_at(i, 2 * ts - 2, direction), curvature_at(i, 2 * ts + 2, direction)));
    return add(add(add(mul(cross, 0.069855), mul(diagonals, 0.108947)),
                   add(mul(corners, 0.0287182), mul(curvature_at(i, 0, direction), 0.169917))), eps_sq);
}

fn diagonal_estimate(i: i32, step: i32) -> f32 {
    let center = at(cfa, i);
    let adjacent = at(cfa, i + step);
    let outer = at(cfa, i + 2 * step);
    let ratio = div(scale_exp(adjacent, 1), add(add(center, eps), outer));
    return select(add(adjacent, half(sub(center, outer))), mul(center, ratio), abs(sub(1.0, ratio)) < ratio_threshold);
}
fn diagonal_blend(i: i32, step: i32, gradients: i32) -> f32 {
    let j = i / 2;
    let before = add(add(at(gradients, (i - 2 * step) / 2), add(at(gradients, j), eps)), at(gradients, (i - step) / 2));
    let after = add(add(at(gradients, (i + 2 * step) / 2), add(at(gradients, j), eps)), at(gradients, (i + step) / 2));
    var estimate = div(add(mul(before, diagonal_estimate(i, step)), mul(after, diagonal_estimate(i, -step))), add(before, after));
    let a = at(cfa, i - step);
    let b = at(cfa, i + step);
    let bounded = clamp(estimate, min(a, b), max(a, b));
    let center = at(cfa, i);
    if estimate < center {
        if scale_exp(estimate, 1) < center {
            estimate = bounded;
        } else {
            let sum = select(add(add(estimate, eps), center), add(add(center, estimate), eps), step == ts - 1);
            let weight = div(scale_exp(sub(center, estimate), 1), sum);
            estimate = add(mul(weight, estimate), mul(sub(1.0, weight), bounded));
        }
    }
    if estimate > p.clip { return clamp(estimate, min(a, b), max(a, b)); }
    return estimate;
}
fn diagonal_variance(plane: i32, i: i32) -> vec2<f32> {
    let cross = add(add(at(plane, (i - ts) / 2), at(plane, (i + ts) / 2)),
                    add(at(plane, (i - 1) / 2), at(plane, (i + 1) / 2)));
    let corners = add(add(at(plane, (i - 2 * ts - 1) / 2), at(plane, (i - 2 * ts + 1) / 2)),
                      add(at(plane, (i + 2 * ts - 1) / 2), at(plane, (i + 2 * ts + 1) / 2)));
    let sides = add(add(at(plane, (i - ts - 2) / 2), at(plane, (i - ts + 2) / 2)),
                    add(at(plane, (i + ts - 2) / 2), at(plane, (i + ts + 2) / 2)));
    return vec2<f32>(add(mul(cross, 0.13719495), eps_sq), mul(add(sides, corners), 0.056402527));
}
fn diagonal_green_estimate(i: i32, step: i32, center: f32) -> f32 {
    let sample = at(cfa, i + step);
    let outer = at(red_blue, i / 2 + step);
    let ratio = div(mul(2.0, sample), add(add(center, eps), outer));
    return select(add(sample, half(sub(center, outer))), mul(center, ratio), abs(sub(1.0, ratio)) < ratio_threshold);
}
fn diagonal_green(i: i32, step: i32, weights: i32, center: f32) -> f32 {
    let before = at(weights, i - step);
    let after = at(weights, i + step);
    var value = div(add(mul(before, diagonal_green_estimate(i, step, center)),
                        mul(after, diagonal_green_estimate(i, -step, center))), add(before, after));
    let a = at(cfa, i - step); let b = at(cfa, i + step);
    if value < center {
        let limited = clamp(value, min(a, b), max(a, b));
        if mul(2.0, value) < center { value = limited; }
        else {
            let weight = div(mul(2.0, sub(center, value)), add(add(center, eps), value));
            value = add(mul(weight, value), mul(sub(1.0, weight), limited));
        }
    }
    if value > p.clip { return clamp(value, min(a, b), max(a, b)); }
    return value;
}

fn chroma_tap(base: i32, i: i32, near: i32, far: i32, weight_far: i32, side: i32, down: i32) -> vec2<f32> {
    let a = at(va, base + (i + near) / 2);
    let b = at(va, base + (i - near) / 2);
    let c = at(va, base + (i + far) / 2);
    let weight = div(1.0, add(add(abs(sub(a, b)), abs(sub(a, at(va, base + (i + weight_far) / 2)))), add(abs(sub(b, c)), eps)));
    let value = sub(sub(mul(1.325, a), mul(0.075, at(va, base + (i + down) / 2))),
                    add(mul(0.175, c), mul(0.075, at(va, base + (i + side) / 2))));
    return vec2<f32>(mul(weight, value), weight);
}
fn chroma_interpolate(i: i32, base: i32) -> f32 {
    let nw = chroma_tap(base, i, -ts - 1, -3 * ts - 3, -3 * ts - 3, -ts - 3, -3 * ts - 1);
    let ne = chroma_tap(base, i, -ts + 1, -3 * ts + 3, -3 * ts + 3, -ts + 3, ts + 1);
    let sw = chroma_tap(base, i, ts - 1, 3 * ts - 3, 3 * ts + 3, ts - 3, -ts - 1);
    let se = chroma_tap(base, i, ts + 1, 3 * ts + 3, 3 * ts - 3, ts + 3, 3 * ts + 1);
    let sum = vec2<f32>(add(add(se.x, nw.x), add(sw.x, ne.x)), add(add(se.y, nw.y), add(sw.y, ne.y)));
    return div(sum.x, sum.y);
}
fn output_chroma(i: i32, base: i32, rb_site: bool, rb_odd: bool) -> f32 {
    let sample = at(green, i);
    if rb_site { return sub(sample, at(va, base + i / 2)); }
    let up = (i - ts) / 2; let down = (i + ts) / 2;
    let left = (i - 1) / 2; let right = (i + 1) / 2;
    let u = at(cardinal_weight, up); let d = at(cardinal_weight, down);
    let l = at(cardinal_weight, left); let r = at(cardinal_weight, right);
    let vertical = add(mul(u, at(va, base + up)), mul(d, at(va, base + down)));
    let horizontal = add(mul(sub(l, 1.0), at(va, base + left)), mul(sub(r, 1.0), at(va, base + right)));
    let denom = select(add(add(u, d), sub(sub(2.0, l), r)), sub(add(add(u, d), 2.0), add(r, l)), rb_odd);
    return add(sample, mul(sub(horizontal, vertical), div(1.0, denom)));
}
fn clamp_output(value: f32) -> f32 {
    let bits = bitcast<u32>(value) & 0x7fffffffu;
    if bits == 0x7f800000u { return clamp(value, 0.0, 1.0); }
    if bits > 0x7f800000u { return 0.5; }
    return value;
}

fn texture_bounds() -> vec4<i32> {
    return vec4<i32>(i32(flag(tile_data, 1)), i32(flag(tile_data, 2)),
                     i32(flag(tile_data, 3)), i32(flag(tile_data, 4)));
}

fn previous_weight(plane: i32, row: i32, first: i32, j: i32) -> f32 {
    if row == first { return at(plane, j); }
    return weight_rows[((row + 1) % 2) * (ts / 2) + j % (ts / 2)];
}

// The fill, Nyquist reduction and row recurrences use a single workgroup.
// Independent stages dispatch many workgroups over the tile's sites.
@compute @workgroup_size(16, 10)
fn tile(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lid: u32,
        @builtin(workgroup_id) group: vec3<u32>) {
    p = param_table[group.z];
    lane = lid;
    let col_lane = i32(lid);
    let rows = min(ts, p.height + 16 - p.top);
    let cols = min(ts, p.width + 16 - p.left);
    let row = i32(id.y);
    let col = i32(id.x);
    let i = row * ts + col;
    let total = rows * cols;
    let local_stage = p.phase == 0 || p.phase == 3 || p.phase == 6 || p.phase == 8 || p.phase == 11;

    if local_stage {
        switch p.phase {
            case 0: { // Initialize CFA and preserve halo store order
                let image_top = select(0, 16, p.top < 0);
                let image_left = select(0, 16, p.left < 0);
                let image_bottom = min(rows, p.height - p.top);
                let image_right = min(cols, p.width - p.left);
                let reflected_bottom = image_bottom + select(0, 16, image_bottom < rows);
                let reflected_right = image_right + select(0, 16, image_right < cols);

                for (var j = 3 * ts / 2 + col_lane; j < (ts - 3) * ts / 2; j += group_size) {
                    set_flag(nyquist, j, 0u);
                }
                storageBarrier();
                // The order matters when a strip crosses the scratch row or plane boundary.
                fill_rect(0, image_top, image_left, image_right, false);
                storageBarrier();
                fill_rect(image_top, image_bottom, image_left, image_right, false);
                storageBarrier();
                fill_rect(image_bottom, reflected_bottom, image_left, image_right, false);
                storageBarrier();
                fill_rect(image_top, image_bottom, 0, image_left, false);
                storageBarrier();
                fill_rect(image_top, image_bottom, image_right, reflected_right, false);
                storageBarrier();
                fill_rect(0, image_top, 0, image_left, true);
                storageBarrier();
                fill_rect(image_bottom, reflected_bottom, image_right, reflected_right, true);
                storageBarrier();
                fill_rect(0, image_top, image_right, reflected_right, true);
                storageBarrier();
                fill_rect(image_bottom, reflected_bottom, 0, image_left, true);
            }
            case 3: { // Bound each row and column
                // Horizontal saturation is a recurrence within each row. Vertical
                // saturation is a separate recurrence within each column.
                if group.x == 0u && col_lane >= 4 && col_lane < rows - 4 {
                    var prev = at(hd, col_lane * ts + 2);
                    var next = at(hd, col_lane * ts + 3);
                    for (var col = 4; col < cols - 4; col++) {
                        let i = col_lane * ts + col;
                        let bounded = bound_difference(i, 1, hd, ha, prev, !rb(col_lane, col));
                        put(hd, i, bounded);
                        prev = next;
                        next = bounded;
                    }
                }
                if group.x == 1u && col_lane >= 4 && col_lane < cols - 4 {
                    var prev = at(vd, 2 * ts + col_lane);
                    var next = at(vd, 3 * ts + col_lane);
                    for (var row = 4; row < rows - 4; row++) {
                        let i = row * ts + col_lane;
                        let bounded = bound_difference(i, ts, vd, va, prev, !rb(row, col_lane));
                        put(vd, i, bounded);
                        prev = next;
                        next = bounded;
                    }
                }
            }
            case 6: { // Nyquist bounds and majority
                if lid == 0u {
                    atomicStore(&first_row, ts + 1); atomicStore(&first_col, ts + 1);
                    atomicStore(&last_row, 0); atomicStore(&last_col, 0);
                }
                storageBarrier();
                workgroupBarrier();
                for (var n = col_lane; n < total; n += group_size) {
                    let row = n / cols; let col = n % cols; let i = row * ts + col;
                    if row >= 6 && row < rows - 6 && col >= 6 && col < cols - 6 && rb(row, col) && flag(tile_data, 5 + i / 2) != 0u {
                        atomicMin(&first_row, row); atomicMin(&first_col, col);
                        atomicMax(&last_row, row); atomicMax(&last_col, col);
                    }
                }
                storageBarrier();
                workgroupBarrier();

                let fr = atomicLoad(&first_row); let lr = atomicLoad(&last_row);
                let fc = atomicLoad(&first_col); let lc = atomicLoad(&last_col);
                let textured = fr < lr && fc < lc;
                let bounds = vec4<i32>(max(fr, 8), min(lr + 1, rows - 8), max(fc & ~1, 8), min(lc + 1, cols - 8));
                for (var j = col_lane; j < half_tile; j += group_size) {
                    let bits = flag(squared_diff, j / 4);
                    let clear = textured && j >= 4 * ts / 2 && j < (ts - 4) * ts / 2;
                    var value = select(byte(bits, j % 4), 0u, clear);
                    let row = (2 * j) / ts;
                    let col = (2 * j) % ts + (color(row, 2) & 1);
                    if textured && row >= bounds.x && row < bounds.y && col >= bounds.z && col < bounds.w {
                        value = majority_vote(row * ts + col);
                    }
                    set_flag(majority, j, value);
                }
                storageBarrier();
                if lid == 0u {
                    set_flag(tile_data, 0, u32(textured));
                    set_flag(tile_data, 1, u32(bounds.x));
                    set_flag(tile_data, 2, u32(bounds.y));
                    set_flag(tile_data, 3, u32(bounds.z));
                    set_flag(tile_data, 4, u32(bounds.w));
                }
            }
            case 8: { // Reconstruct green in row order
                // Preferred direction depends on the already updated preceding row.
                // The fixed loop bound keeps the row barriers uniform on WGSL backends.
                for (var row = 8; row < ts - 8; row++) {
                    let col = 2 * col_lane + (color(row, 2) & 1);
                    let pair = col_lane < ts / 2;
                    let plane = cardinal_weight;
                    var weight = 0.0;
                    if pair { weight = at(plane, row * (ts / 2) + col_lane); }
                    if pair && row < rows - 8 && col >= 8 && col < cols - 8 {
                        let i = row * ts + col; let j = i / 2;
                        let preferred = scale_exp(add(add(previous_weight(plane, row, 8, (i - ts - 1) / 2),
                                                   previous_weight(plane, row, 8, (i - ts + 1) / 2)),
                                                  add(at(plane, (i + ts - 1) / 2), at(plane, (i + ts + 1) / 2))), -2);
                        weight = select(weight, preferred, abs(sub(0.5, weight)) < abs(sub(0.5, preferred)));
                        put(plane, j, weight);
                        let h = at(hd, i);
                        let difference = add(h, mul(weight, sub(at(vd, i), h)));
                        let sample = add(at(cfa, i), difference);
                        put(va, j, difference);
                        put(green, i, sample);
                        // Both curvature neighbors are green photosites, so their CFA
                        // values have survived unchanged from the tile fill.
                        var curv = vec2<f32>(0.0);
                        if flag(majority, j) != 0u {
                            curv.x = square(sub(sample, half(add(at(cfa, i - 1), at(cfa, i + 1)))));
                            curv.y = square(sub(sample, half(add(at(cfa, i - ts), at(cfa, i + ts)))));
                        }
                        put(vf, 2 * j, curv.x); put(vf, 2 * j + 1, curv.y);
                    }
                    if pair { weight_rows[(row % 2) * (ts / 2) + col_lane] = weight; }
                    workgroupBarrier();
                }
            }
            case 11: { // Combine diagonal weight in row order
                for (var row = 10; row < ts - 10; row++) {
                    let col = 2 * col_lane + (color(row, 2) & 1);
                    let pair = col_lane < ts / 2;
                    var weight = 0.0;
                    if pair { weight = at(pm_weight, row * (ts / 2) + col_lane); }
                    if pair && row < rows - 10 && col >= 10 && col < cols - 10 {
                        let i = row * ts + col; let j = i / 2;
                        let tl = previous_weight(pm_weight, row, 10, (i - ts - 1) / 2);
                        let tr = previous_weight(pm_weight, row, 10, (i - ts + 1) / 2);
                        let bl = at(pm_weight, (i + ts - 1) / 2); let br = at(pm_weight, (i + ts + 1) / 2);
                        let preferred = scale_exp(add(add(bl, tr), add(br, tl)), -2);
                        weight = select(weight, preferred, abs(sub(0.5, weight)) < abs(sub(0.5, preferred)));
                        put(pm_weight, j, weight);
                        put(red_blue, j, half(add(add(at(cfa, i), mul(at(ip, j), weight)), mul(at(im, j), sub(1.0, weight)))));
                    }
                    if pair { weight_rows[(row % 2) * (ts / 2) + col_lane] = weight; }
                    workgroupBarrier();
                }
            }
            default: {}
        }
    } else {
        if row >= rows || col >= cols { return; }
        switch p.phase {
            case 1: { // Cardinal gradients
                if row >= 2 && row < rows - 2 && col >= 2 && col < cols - 2 {
                    let i = row * ts + col;
                    let h = abs(sub(at(cfa, i + 1), at(cfa, i - 1)));
                    let v = abs(sub(at(cfa, i + ts), at(cfa, i - ts)));
                    put(hw, i, gradient_weight(i, 1, h));
                    put(vw, i, gradient_weight(i, ts, v));
                    put(gradient, i, add(square(h), square(v)));
                }
            }
            case 2: { // Interpolate directional differences
                if row >= 4 && row < rows - 4 && col >= 4 && col < cols - 4 {
                    let i = row * ts + col;
                    let g = !rb(row, col);
                    let vertical = cardinal_estimate(i, ts, vw, g);
                    let horizontal = cardinal_estimate(i, 1, hw, g);
                    let center = at(cfa, i);
                    let near_clip = mul(0.8, p.clip);
                    let highlights = center > near_clip || vertical.x > near_clip || horizontal.x > near_clip;
                    let alt_v = select(sub(vertical.x, center), sub(center, vertical.x), g);
                    let alt_h = select(sub(horizontal.x, center), sub(center, horizontal.x), g);
                    put(va, i, alt_v); put(ha, i, alt_h);
                    put(vd, i, select(vertical.y, alt_v, highlights));
                    put(hd, i, select(horizontal.y, alt_h, highlights));
                    put(vf, i, select(vertical.w, vertical.z, highlights || vertical.z < vertical.w));
                    put(hf, i, select(horizontal.w, horizontal.z, highlights || horizontal.z < horizontal.w));
                }
            }
            case 4: { // Prepare Nyquist score inputs
                if row >= 4 && row < rows - 4 && col >= 4 && col < cols - 4 && rb(row, col) {
                    put(squared_diff, i, square(sub(at(vd, i), at(hd, i))));
                }
                if row >= 6 && row < rows - 6 && col >= 6 && col < cols - 6 && rb(row, col) {
                    put(cardinal_weight, i / 2, direction_weight(i));
                }
            }
            case 5: { // Nyquist score
                if row >= 6 && row < rows - 6 && col >= 6 && col < cols - 6 && rb(row, col) {
                    let positive = nyquist_score(i) > 0.0;
                    set_flag(tile_data, 5 + i / 2, u32(positive));
                    if positive { set_flag(nyquist, i / 2, 1u); }
                }
            }
            case 7: { // Nyquist area and scratch alias
                let textured = flag(tile_data, 0) != 0u;
                let bounds = texture_bounds();
                if textured {
                    for (var j = row * cols + col; j < half_tile / 4; j += rows * cols) {
                        let a = flag(majority, 4 * j);
                        let b = flag(majority, 4 * j + 1);
                        let c = flag(majority, 4 * j + 2);
                        let d = flag(majority, 4 * j + 3);
                        set_flag(squared_diff, j, a | (b << 8u) | (c << 16u) | (d << 24u));
                    }
                    if row >= bounds.x && row < bounds.y && col >= bounds.z && col < bounds.w &&
                       rb(row, col) && flag(majority, i / 2) != 0u {
                        put(cardinal_weight, i / 2, nyquist_area(i));
                    }
                }
            }
            case 9: { // Refine green and compute diagonal gradients
                let textured = flag(tile_data, 0) != 0u;
                let bounds = texture_bounds();
                if textured && row >= bounds.x && row < bounds.y && col >= bounds.z && col < bounds.w &&
                   rb(row, col) && flag(majority, i / 2) != 0u {
                    let h = curvature(i, 0);
                    let v = curvature(i, 1);
                    let difference = div(add(mul(at(hd, i), v), mul(at(vd, i), h)), add(v, h));
                    put(va, i / 2, difference);
                    put(green, i, add(at(cfa, i), difference));
                }
                if row >= 6 && row < rows - 6 && col >= 6 && col < cols - 6 && col % 2 == 0 {
                    let parity = color(row, 2) & 1;
                    let c = i + parity;
                    let g = i + 1 - parity;
                    put(gp, i / 2, abs(sub(at(cfa, c + ts - 1), at(cfa, c - ts + 1))));
                    put(gm, i / 2, abs(sub(at(cfa, c + ts + 1), at(cfa, c - ts - 1))));
                    put(gp2, i / 2, add(square(sub(at(cfa, g), at(cfa, g - ts + 1))), square(sub(at(cfa, g), at(cfa, g + ts - 1)))));
                    put(gm2, i / 2, add(square(sub(at(cfa, g), at(cfa, g - ts - 1))), square(sub(at(cfa, g), at(cfa, g + ts + 1)))));
                }
            }
            case 10: { // Diagonal interpolation
                if row >= 8 && row < rows - 8 && col >= 8 && col < cols - 8 && rb(row, col) {
                    let j = i / 2;
                    put(ip, j, diagonal_blend(i, ts - 1, gp));
                    put(im, j, diagonal_blend(i, ts + 1, gm));
                    let minus = diagonal_variance(gm2, i);
                    let plus = diagonal_variance(gp2, i);
                    let m = add(minus.x, minus.y);
                    put(pm_weight, j, div(m, add(plus.x, add(plus.y, m))));
                }
            }
            case 12: { // Store the written diagonal aliases
                let j = i / 2;
                if row >= 6 && row < rows - 6 && col >= 6 && col < ((cols - 5) / 2) * 2 && col % 2 == 0 {
                    put(squared_diff, j, at(gp, j));
                    put(squared_diff, padded_half + j, at(gm, j));
                }
                if row >= 8 && row < rows - 8 && col >= 8 && col < cols - 8 && rb(row, col) {
                    put(vd, j, at(im, j));
                    put(vd, padded_half + j, at(ip, j));
                    put(gradient, j, at(pm_weight, j));
                }
            }
            case 13: { // Correct green with diagonal interpolation
                let j = i / 2;
                if row >= 10 && row < rows - 10 && col >= 10 && col < cols - 10 && rb(row, col) {
                    put(squared_diff, padded_half + j, at(red_blue, j));
                }
                if row >= 12 && row < rows - 12 && col >= 12 && col < cols - 12 && rb(row, col) {
                    let weight = at(cardinal_weight, j);
                    if !(abs(sub(0.5, at(pm_weight, j))) < abs(sub(0.5, weight))) {
                        let center = at(red_blue, j);
                        let h = diagonal_green(i, 1, hw, center);
                        let v = diagonal_green(i, ts, vw, center);
                        let sample = add(mul(h, sub(1.0, weight)), mul(v, weight));
                        put(green, i, sample);
                        put(va, j, sub(sample, at(cfa, i)));
                    }
                }
            }
            case 14: { // Split chroma by sampled color
                let red_row = select(1, 0, color(0, 0) == 0 || color(0, 1) == 0);
                let red_col = select(1, 0, color(red_row, 0) == 0);
                if row >= 13 - red_row && row < rows - 12 && row % 2 != red_row &&
                   col >= ((13 - red_col) / 2) * 2 && col < ((cols - 12) / 2) * 2 && col % 2 == 0 {
                    let j = (row * ts + col) / 2;
                    put(va, half_tile + j, at(va, j));
                    put(va, j, 0.0);
                }
            }
            case 15: { // Interpolate opposite chroma
                if row >= 14 && row < rows - 14 && col >= 14 && col < cols - 14 && rb(row, col) {
                    let base = (1 - color(row, col) / 2) * half_tile;
                    put(va, base + i / 2, chroma_interpolate(i, base));
                }
            }
            case 16: { // Output
                if row >= 16 && row < rows - 16 && col >= 16 && col < cols - 16 {
                    let c = rb(row, col);
                    let odd = (color(row, 2) & 1) != 0;
                    let r = output_chroma(i, 0, c, odd);
                    let b = output_chroma(i, half_tile, c, odd);
                    let dest = (p.top + row) * p.width + p.left + col;
                    output[dest] = vec4<f32>(clamp_output(r), clamp_output(at(green, i)), clamp_output(b), 0.0);
                }
            }
            default: {}
        }
    }
}
