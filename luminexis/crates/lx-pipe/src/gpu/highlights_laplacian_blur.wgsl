// Guided Laplacian B-spline, common/bspline.h and the CPU port's two distinct
// sum orders. Each dispatch addresses a bounded tile of independent pixels.
struct Params { width: u32, height: u32, x: u32, y: u32, step: u32, horizontal: u32 }
@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> dst: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> p: Params;

fn add(a: vec4<f32>, b: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(vec4<f64>(a) + vec4<f64>(b));
}
fn mul(a: vec4<f32>, b: f32) -> vec4<f32> {
    return vec4<f32>(vec4<f64>(a) * f64(b));
}
fn at(x: i32, y: i32) -> vec4<f32> {
    let xx = u32(clamp(x, 0, i32(p.width)-1));
    let yy = u32(clamp(y, 0, i32(p.height)-1));
    return src[yy*p.width+xx];
}
@compute @workgroup_size(32,1,1)
fn cs(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = gid.x + p.x;
    let y = gid.y + p.y;
    if x >= p.width || y >= p.height { return; }
    let dx = select(0, i32(p.step), p.horizontal != 0u);
    let dy = select(i32(p.step), 0, p.horizontal != 0u);
    let a = mul(at(i32(x)-2*dx,i32(y)-2*dy),0.0625);
    let b = mul(at(i32(x)-dx,i32(y)-dy),0.25);
    let c = mul(at(i32(x),i32(y)),0.375);
    let d = mul(at(i32(x)+dx,i32(y)+dy),0.25);
    let e = mul(at(i32(x)+2*dx,i32(y)+2*dy),0.0625);
    var result = add(add(add(b,a),e),add(d,c));
    if p.horizontal != 0u { result = add(add(b,a),add(c,add(e,d))); }
    dst[y*p.width+x] = max(result,vec4<f32>(0.0));
}
