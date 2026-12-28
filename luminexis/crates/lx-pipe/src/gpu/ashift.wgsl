// darktable ashift, bicubic warp preference. Coordinates are absolute until sampling.
struct Params {
    size: vec2<i32>, output_size: vec2<u32>,
    origin: vec2<i32>, dest: vec2<i32>,
    input_scale: f32, scale: f32, offset: vec2<f32>,
    m: array<f32, 9>,
}
@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> dst: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> p: Params;

// Correct a device reciprocal with its fused residual before selecting taps.
fn divide(a: vec2<f32>, b: f32) -> vec2<f32> {
    let r = vec2<f32>(1.0/b);
    let q = a*r;
    return fma(fma(-q,vec2<f32>(b),a),r,q);
}
fn project_row(i: u32, xy: vec2<f32>) -> f32 {
    return p.m[i]*xy.x + (p.m[i+1u]*xy.y + p.m[i+2u]);
}
fn weights(x: f32) -> vec4<f32> {
    let t = vec4<f32>(x - (floor(x) - 1.0)) - vec4<f32>(0.,1.,2.,3.);
    let a = abs(t);
    let sq = t*t;
    return select((a*((5.*a-sq)-8.)+4.)*0.5, ((3.*sq-5.*a)*a+2.)*0.5, a <= vec4<f32>(1.));
}
fn taps(base: i32, n: i32) -> vec4<i32> {
    let ix = abs(vec4<i32>(base)+vec4<i32>(-1,0,1,2));
    return max(vec4<i32>(0), min(ix, vec4<i32>(2*(n-1))-ix));
}
@compute @workgroup_size(16,16)
fn cs(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= p.output_size) { return; }
    let pos = id.y*p.output_size.x + id.x;
    let xy = divide(vec2<f32>(p.dest) + vec2<f32>(id.xy) + p.offset, p.scale);
    let uv = divide(vec2<f32>(project_row(0u,xy),project_row(3u,xy)),project_row(6u,xy))
        * p.input_scale - vec2<f32>(p.origin);
    let base = vec2<i32>(uv);
    if any(base < vec2<i32>(0)) || any(base >= p.size) {
        dst[pos] = vec4<f32>(0.);
        return;
    }
    let cols = taps(base.x,p.size.x);
    let rows = taps(base.y,p.size.y)*p.size.x;
    let wx = weights(uv.x);
    let wy = weights(uv.y);
    var result = vec4<f32>(0.);
    for (var i=0; i<4; i++) {
        var row = vec4<f32>(0.);
        for (var j=0; j<4; j++) {
            row += wx[j]*src[rows[i]+cols[j]];
        }
        result += wy[i]*row;
    }
    dst[pos] = result;
}
