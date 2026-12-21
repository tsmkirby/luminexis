struct Parameters {
    srgb_to_xyz: array<f32, 9>,
    chromatic: f32,
    coverage_floor: f32,
    deviation_scale: f32,
    decode: array<f32, 256>,
    knots: array<f32, 1440>,
    // Base-rotation distances and nearest nodes, from lx-chroma.
    geometry: array<u32, 2160>,
}

@group(0) @binding(0) var<storage, read> pixels: array<u32>;
@group(0) @binding(1) var<storage, read> params: Parameters;
@group(0) @binding(2) var<storage, read_write> bins: array<atomic<u32>>;
@group(0) @binding(3) var<storage, read_write> scores: array<f32>;
@group(0) @binding(4) var<storage, read> selected: array<u32>;

fn row_product(row: vec3<f32>, v: vec3<f32>) -> f32 {
    return fma(row.z, v.z, fma(row.y, v.y, row.x * v.x));
}

fn cube_root(x: f32) -> f32 {
    if x == 0.0 { return x; }
    let r = sign(x) * pow(abs(x), 1.0 / 3.0);
    let r2 = r * r;
    return r + (fma(-r2, r, x) + fma(-r, r, r2) * r) / (3.0 * r2);
}

fn oklab_ab(packed: u32) -> vec2<f32> {
    let rgb = vec3<f32>(params.decode[packed & 255u], params.decode[(packed >> 8u) & 255u],
        params.decode[(packed >> 16u) & 255u]);
    let m = params.srgb_to_xyz;
    let xyz = vec3<f32>(row_product(vec3<f32>(m[0], m[1], m[2]), rgb),
        row_product(vec3<f32>(m[3], m[4], m[5]), rgb),
        row_product(vec3<f32>(m[6], m[7], m[8]), rgb));
    let lms = vec3<f32>(
        cube_root(row_product(vec3<f32>(0.8189330101, 0.3618667424, -0.1288597137), xyz)),
        cube_root(row_product(vec3<f32>(0.0329845436, 0.9293118715, 0.0361456387), xyz)),
        cube_root(row_product(vec3<f32>(0.0482003018, 0.2643662691, 0.6338517070), xyz)));
    return vec2<f32>(
        row_product(vec3<f32>(1.9779984951, -2.4285922050, 0.4505937099), lms),
        row_product(vec3<f32>(0.0259040371, 0.7827717662, -0.8086757660), lms));
}

fn wheel_bin(ab: vec2<f32>) -> u32 {
    let hue = atan2(ab.y, ab.x) * 57.2957763671875;
    var wrapped = hue - floor(hue / 360.0) * 360.0;
    if wrapped < params.knots[0] { wrapped += 360.0; }
    // We only need integer wheel bins, so search the knots at whole degrees.
    var lo = 0u;
    var hi = 360u;
    for (var i = 0u; i < 9u && hi - lo > 1u; i++) {
        let mid = (lo + hi) / 2u;
        let knot = mid * 4u;
        if wrapped - params.knots[knot] >= f32(knot) * 1e-9 { lo = mid; }
        else { hi = mid; }
    }
    return lo;
}

@compute @workgroup_size(128)
fn histogram(@builtin(global_invocation_id) id: vec3<u32>) {
    let len = arrayLength(&pixels);
    let i = id.x * max(len / 8192u, 1u);
    if i >= len { return; }
    let ab = oklab_ab(pixels[i]);
    let c = length(ab);
    if c >= params.chromatic {
        let bin = wheel_bin(ab);
        // Each candidate has at most 16383 samples. Even at chroma 1,
        // a single bin can accumulate every sample without overflow.
        atomicAdd(&bins[bin], u32(round(c * 131072.0)));
        atomicAdd(&bins[360u + bin], 1u);
    }
}

var<workgroup> histogram_weights: array<u32, 360>;
var<workgroup> totals: array<u32, 128>;
var<workgroup> maxima: array<f32, 128>;

@compute @workgroup_size(128)
fn fit(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    evaluate_fit(group.x, lane);
}

@compute @workgroup_size(128)
fn fit_selected(@builtin(local_invocation_index) lane: u32) {
    evaluate_fit(selected[0], lane);
}

fn evaluate_fit(relationship: u32, lane: u32) {
    var sum = 0u;
    for (var i = lane; i < 360u; i += 128u) {
        let weight = atomicLoad(&bins[i]);
        histogram_weights[i] = weight;
        sum += weight;
    }
    totals[lane] = sum;
    workgroupBarrier();
    for (var stride = 64u; stride > 0u; stride /= 2u) {
        if lane < stride { totals[lane] += totals[lane + stride]; }
        workgroupBarrier();
    }
    let total = max(f32(totals[0]), 1.0);
    let nodes = array<u32, 6>(2u, 3u, 3u, 3u, 4u, 4u)[relationship];
    var best = 0.0;
    for (var rotation = lane; rotation < 360u; rotation += 128u) {
        var shares = vec4<u32>(0u);
        var deviation = 0.0;
        for (var i = 0u; i < 360u; i++) {
            let weight = histogram_weights[(i + rotation) % 360u];
            let packed = params.geometry[relationship * 360u + i];
            let outside = packed >> 2u;
            if outside == 0u {
                let node = vec4<u32>(packed & 3u);
                shares += select(vec4<u32>(0u), vec4<u32>(weight), node == vec4<u32>(0u, 1u, 2u, 3u));
            }
            deviation += f32(weight) * f32(outside);
        }
        let coverage = min(vec4<f32>(shares) / (params.coverage_floor * total), vec4<f32>(1.0));
        var factor = (coverage.x + coverage.y + coverage.z + coverage.w) / f32(nodes);
        if relationship == 1u {
            factor = select(0.0, 1.0, any(shares != vec4<u32>(0u)));
        }
        let score = 100.0 * (1.0 - min(deviation / (total * params.deviation_scale), 1.0)) * factor;
        best = max(best, score);
    }
    maxima[lane] = best;
    workgroupBarrier();
    for (var stride = 64u; stride > 0u; stride /= 2u) {
        if lane < stride { maxima[lane] = max(maxima[lane], maxima[lane + stride]); }
        workgroupBarrier();
    }
    if lane == 0u { scores[relationship] = maxima[0]; }
}
