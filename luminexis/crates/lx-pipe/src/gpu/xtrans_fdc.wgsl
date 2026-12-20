// GPL-3.0-or-later. Frequency domain chroma from darktable xtrans.c.
// The CPU carries the ordered homogeneity scratch between tiles. This shader
// convolves each prepared tile and reconstructs the output independently.
@group(0) @binding(0) var<storage, read> prepared: array<u32>;
@group(0) @binding(1) var<storage, read_write> output: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> params: array<i32>;
@group(0) @binding(3) var<storage, read_write> chroma: array<vec2<f32>>;
@group(0) @binding(4) var<storage, read> tables: array<f32>;

const native_rounding = false;
var<workgroup> rounding: array<atomic<u32>, 256>;
var<private> rounding_lane: u32;

fn pin(v: f32) -> f32 {
    if native_rounding { return v; }
    atomicStore(&rounding[rounding_lane], bitcast<u32>(v));
    return bitcast<f32>(atomicLoad(&rounding[rounding_lane]));
}

fn pin4(v: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(pin(v.x), pin(v.y), pin(v.z), pin(v.w));
}

fn add(a: f32, b: f32) -> f32 { return pin(a + b); }
fn sub(a: f32, b: f32) -> f32 { return pin(a - b); }
fn mul(a: f32, b: f32) -> f32 { return pin(a * b); }

const TILE = 122;
const PAD = 13;
const STRIDE = TILE - 2 * PAD;
const N = TILE * TILE;
const TILE_WORDS = 2 + 5 * N;

fn raw(base: i32, p: i32) -> f32 { return bitcast<f32>(prepared[base + 2 + p]); }

fn score(base: i32, p: i32) -> u32 {
    let word = prepared[base + 2 + N + p / 4];
    return (word >> u32(8 * (p % 4))) & 255u;
}

fn weight(base: i32, p: i32) -> f32 {
    let scores = vec4<u32>(score(base, p), score(base, N + p),
                          score(base, 2 * N + p), score(base, 3 * N + p));
    let peak = max(max(scores.x, scores.y), max(scores.z, scores.w));
    let m = select(vec4<u32>(0u), vec4<u32>(1u), scores >= vec4<u32>(peak - peak / 8u));
    let twice_weight = 2u * m.x + m.z + m.w;
    let count = m.x + m.y + m.z + m.w;
    // The non-power-of-two denominator only occurs for three accepted
    // directions. Materialize those three ratios without device division.
    if count == 3u {
        return select(select(2.0 / 3.0, 0.5, twice_weight == 3u), 1.0 / 3.0, twice_weight == 2u);
    }
    return f32(twice_weight) * select(select(0.125, 0.25, count == 2u), 0.5, count == 1u);
}

fn product(base: i32, p: i32, row: i32, col: i32, pair: i32) -> vec4<f32> {
    let k = (row * 13 + col) * 8 + pair;
    let s = raw(base, p + row * TILE + col);
    return pin4(s * vec4<f32>(tables[k], tables[k + 1], tables[k + 2], tables[k + 3]));
}

fn convolution(base: i32, p: i32, pair: i32) -> vec4<f32> {
    let start = p - 6 * (TILE + 1);
    var sum = vec4<f32>(0.0);
    for (var row = 0; row < 13; row++) {
        let a = pin4(pin4(pin4(product(base, start, row, 0, pair) + product(base, start, row, 1, pair))
            + product(base, start, row, 6, pair)) + product(base, start, row, 9, pair))
            + product(base, start, row, 12, pair);
        let b = pin4(pin4(product(base, start, row, 2, pair) + product(base, start, row, 3, pair))
            + product(base, start, row, 7, pair)) + product(base, start, row, 10, pair);
        let c = pin4(pin4(product(base, start, row, 4, pair) + product(base, start, row, 5, pair))
            + product(base, start, row, 8, pair)) + product(base, start, row, 11, pair);
        sum = pin4(sum + pin4(pin4(a) + pin4(pin4(b) + pin4(c))));
    }
    return sum;
}

fn modulation(phase: i32, i: i32) -> vec2<f32> {
    let p = 13 * 13 * 8 + phase * 16 + i * 2;
    return vec2<f32>(tables[p], tables[p + 1]);
}

fn frequency_chroma(c25: vec4<f32>, c710: vec4<f32>, sample: f32, phase: i32, w: f32) -> vec2<f32> {
    let m0 = modulation(phase, 0);
    let m1 = modulation(phase, 1);
    let m2 = modulation(phase, 2);
    let m3 = modulation(phase, 3);
    let m4 = modulation(phase, 4);
    let m5 = modulation(phase, 5);
    let m6 = modulation(phase, 6);
    let m7 = modulation(phase, 7);
    let c10r = mul(w, c710.z);
    let c10i = mul(w, c710.w);
    let c2r = mul(sub(1.0, w), c25.x);
    let c2i = mul(sub(1.0, w), c25.y);
    let c5r = c25.z;
    let c5i = c25.w;
    let c7r = c710.x;
    let c7i = c710.y;

    let q4r = add(sub(mul(c2i, m1.y), mul(c2r, m1.x)), sub(mul(c10r, m0.x), mul(c10i, m0.y)));
    let q4i_a = add(mul(c10r, m0.y), mul(c10i, m0.x));
    let q4i_b = add(mul(c2i, m1.x), mul(c2r, m1.y));
    let q4i = sub(q4i_a, q4i_b);
    let q6i = sub(q4i_b, q4i_a);
    let q1r = sub(mul(m6.x, c5r), mul(m6.y, c5i));
    let q1i = add(mul(m6.y, c5r), mul(m6.x, c5i));
    let q2r = mul(-0.5, q1r);
    let q5i = mul(-0.5, q1i);
    let q7i = -q1i;
    let q3_re_a = mul(c7r, m7.x);
    let q3_re_b = mul(c7i, m7.y);
    let q3r = sub(q3_re_a, q3_re_b);
    let c2_real_a = mul(sub(m0.x, m1.x), q4r);
    let c2_real_b = mul(sub(m1.y, m0.y), q4i);
    let c3_real_a = mul(sub(m2.x, m3.x), q4r);
    let c3_real_b = mul(sub(m2.y, m3.y), q6i);
    let c6_negative = sub(mul(add(m5.y, m4.y), q5i), mul(add(m5.x, m4.x), q2r));
    let c18_negative = sub(mul(q7i, m6.y), mul(m6.x, q1r));
    let low = add(sub(add(mul(2.0, c6_negative), sample), c2_real_a), c2_real_b);
    let high = sub(add(c18_negative, c3_real_b), add(add(mul(2.0, c7r), c5r), c3_real_a));
    let luma = add(low, high);

    let rq1 = mul(q1r, 0.25);
    let iq1 = mul(q1i, -0.4330127);
    let rq2 = mul(q2r, -0.25);
    let iq5 = mul(q5i, 0.4330127);
    let common_rb = add(add(sub(rq2, iq1), luma), add(sub(rq1, iq5), sub(q3_re_b, q3_re_a)));
    let rq4 = mul(q4r, 0.75);
    let iq4 = mul(q4i, -1.299038);
    let iq6 = mul(q6i, 1.299038);
    let rb_pair = sub(add(rq1, rq2), add(mul(q7i, 0.4330127), iq5));
    let r = sub(add(add(mul(2.0, rq4), rb_pair), common_rb), add(iq6, iq4));
    let iq1g = mul(q1i, 0.3464102);
    let green_pair = add(mul(q4r, 0.0), add(mul(q1r, -0.2), mul(q2r, 0.2)));
    let g = add(sub(luma, mul(2.0, iq1g)), sub(add(mul(2.0, green_pair), mul(q3r, 0.8)), iq1g));
    let b = add(sub(add(rb_pair, iq4), rq4), add(common_rb, sub(iq6, rq4)));
    let y = add(mul(0.6780, g), add(mul(0.2627, r), mul(0.0593, b)));
    return vec2<f32>(mul(sub(b, y), 0.56433), mul(sub(r, y), 0.67815));
}

@compute @workgroup_size(16, 16)
fn fdc_convolve(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let tile = i32(id.y / 128u);
    if tile >= params[3] { return; }
    let x = i32(id.x);
    let y = i32(id.y % 128u);
    let base = tile * TILE_WORDS;
    let end_x = i32(prepared[base]) - PAD;
    let end_y = i32(prepared[base + 1]) - PAD;
    if y < PAD - 1 || y > end_y { return; }
    let halo = y == PAD - 1 || y == end_y;
    if x < select(PAD - 1, PAD, halo) || x >= select(end_x + 1, end_x, halo) { return; }
    let p = y * TILE + x;
    let phase = ((y + params[4]) % 6) * 6 + (x + params[5]) % 6;
    chroma[tile * N + p] = frequency_chroma(convolution(base, p, 0), convolution(base, p, 4),
                                            raw(base, p), phase, weight(base, p));
}

fn compare_cross(v: ptr<function, array<vec2<f32>, 5>>, a: i32, b: i32) {
    let left = (*v)[a];
    let right = (*v)[b];
    (*v)[a] = min(left, right);
    (*v)[b] = max(left, right);
}

@compute @workgroup_size(16, 16)
fn fdc_finish(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    let tile = i32(id.y / 128u);
    if tile >= params[3] { return; }
    let x = i32(id.x);
    let y = i32(id.y % 128u);
    let base = tile * TILE_WORDS;
    if x < PAD || y < PAD || x >= i32(prepared[base]) - PAD || y >= i32(prepared[base + 1]) - PAD { return; }
    let p = y * TILE + x;
    let c = tile * N + p;
    var taps = array<vec2<f32>, 5>(chroma[c - TILE], chroma[c - 1], chroma[c], chroma[c + 1], chroma[c + TILE]);
    compare_cross(&taps, 0, 1);
    compare_cross(&taps, 3, 4);
    compare_cross(&taps, 0, 3);
    compare_cross(&taps, 1, 4);
    compare_cross(&taps, 1, 2);
    compare_cross(&taps, 2, 3);
    compare_cross(&taps, 1, 2);
    let uf = taps[2].x;
    let vf = taps[2].y;
    let yuv = base + 2 + 2 * N + p * 3;
    let luma = bitcast<f32>(prepared[yuv]);
    let um = bitcast<f32>(prepared[yuv + 1]);
    let vm = bitcast<f32>(prepared[yuv + 2]);
    let limit = mul(1.02, abs(vm));
    let u = select(um, uf, params[6] != 0 || (abs(uf) < abs(um) && abs(vf) < limit));
    let v = select(vm, vf, params[6] != 0 || (abs(vf) < abs(vm) && abs(uf) < limit));
    let rgb = vec3<f32>(add(luma, mul(1.474600014746, v)),
                        sub(sub(luma, mul(0.15498578286403, u)), mul(0.571353132557189, v)),
                        add(luma, mul(1.77201282937288, u)));
    let row = y + params[1];
    let col = x + params[2] + tile * STRIDE;
    output[row * params[0] + col] = vec4<f32>(max(rgb, vec3<f32>(0.0)), 0.0);
}
