// Mean squared Oklab chroma deviation of a whole picture, for Defringe.
// A workgroup loads a tile with the support of the blur, blurs it along the
// rows and then along the columns, and writes one sum. No picture-sized plane
// is written. Kernel, edge clamp and colour matrices are lx-gc-defringe's.

const LOADED = 2025u; // 45 x 45, a 15 pixel core at the largest blur
const ROWS = 1408u;   // 32 x 44, a 32 pixel core at the default blur
const LANES = 256u;

struct Params {
    image: vec4<u32>, // width, height, stride, 1 for Lab input
    tile: vec4<u32>,  // core side, blur radius, first tile row, tile columns
    to_rgb: array<vec4<f32>, 3>,
    to_lms: array<vec4<f32>, 3>,
    to_ab: array<vec4<f32>, 2>,
    kernel: array<vec4<f32>, 4>,
}

@group(0) @binding(0) var<storage, read> picture: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> sums: array<f32>;
@group(0) @binding(2) var<storage, read> p: Params;

var<workgroup> loaded: array<vec2<f32>, LOADED>;
var<workgroup> rows: array<vec2<f32>, ROWS>;
var<workgroup> parts: array<f32, LANES>;

fn lab_inverse(x: f32) -> f32 {
    return select((116.0 * x - 16.0) * (27.0 / 24389.0), x * x * x, x > 6.0 / 29.0);
}

fn rec2020(v: vec3<f32>) -> vec3<f32> {
    if p.image.w == 0u { return v; }
    let fy = (v.x + 16.0) / 116.0;
    let xyz = vec3<f32>(lab_inverse(fy + v.y / 500.0), lab_inverse(fy), lab_inverse(fy - v.z / 200.0))
        * vec3<f32>(0.9642, 1.0, 0.8249);
    return vec3<f32>(dot(p.to_rgb[0].xyz, xyz), dot(p.to_rgb[1].xyz, xyz), dot(p.to_rgb[2].xyz, xyz));
}

fn root(v: f32) -> f32 {
    let x = abs(v);
    if x < 1e-30 { return 0.0; }
    let r = pow(x, 1.0 / 3.0);
    return sign(v) * (r - (r * r * r - x) / (3.0 * r * r));
}

fn chroma(x: i32, y: i32) -> vec2<f32> {
    let at = clamp(vec2<i32>(x, y), vec2<i32>(0), vec2<i32>(p.image.xy) - 1);
    let c = rec2020(picture[u32(at.y) * p.image.z + u32(at.x)].xyz);
    let lms = vec3<f32>(root(dot(p.to_lms[0].xyz, c)), root(dot(p.to_lms[1].xyz, c)), root(dot(p.to_lms[2].xyz, c)));
    return vec2<f32>(dot(p.to_ab[0].xyz, lms), dot(p.to_ab[1].xyz, lms));
}

fn tap(i: u32) -> f32 { return p.kernel[i / 4u][i % 4u]; }

@compute @workgroup_size(256)
fn chroma_mean(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    let core = p.tile.x;
    let r = p.tile.y;
    let side = core + 2u * r;
    let tile = vec2<u32>(group.x, group.y + p.tile.z);
    let origin = vec2<i32>(tile * core) - i32(r);
    for (var i = lane; i < side * side; i += LANES) {
        loaded[i] = chroma(origin.x + i32(i % side), origin.y + i32(i / side));
    }
    workgroupBarrier();
    for (var i = lane; i < core * side; i += LANES) {
        let at = (i / core) * side + i % core + r;
        var sum = tap(0u) * loaded[at];
        for (var k = 1u; k <= r; k++) { sum += tap(k) * (loaded[at - k] + loaded[at + k]); }
        rows[i] = sum;
    }
    workgroupBarrier();
    var total = 0.0;
    for (var i = lane; i < core * core; i += LANES) {
        let x = i % core;
        let y = i / core;
        // The last tiles reach past the picture.
        if any(tile * core + vec2<u32>(x, y) >= p.image.xy) { continue; }
        let at = (y + r) * core + x;
        var mean = tap(0u) * rows[at];
        for (var k = 1u; k <= r; k++) { mean += tap(k) * (rows[at - k * core] + rows[at + k * core]); }
        let d = loaded[(y + r) * side + x + r] - mean;
        total += dot(d, d);
    }
    parts[lane] = total;
    workgroupBarrier();
    if lane == 0u {
        var sum = 0.0;
        for (var i = 0u; i < LANES; i++) { sum += parts[i]; }
        sums[tile.y * p.tile.w + tile.x] = sum;
    }
}
