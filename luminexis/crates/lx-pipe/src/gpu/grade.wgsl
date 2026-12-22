// Native display-referred OKLab grade.
// DX12 has no SPIR-V NoContraction, so f32 mul/add/sub that must match the CPU go through pin().
struct Params {
    width: u32, height: u32, stride: u32, identity: u32,
    pivots: array<f32,3>, offsets: array<f32,9>,
    row_start: u32, row_count: u32,
    knots: array<f32,1440>,
}
@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> dst: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> p: Params;

const native_rounding = false;
var<workgroup> rounded: array<atomic<u32>, 256>;
var<private> rounding_lane: u32;
fn pin(v: f32) -> f32 {
    if (native_rounding) { return v; }
    atomicStore(&rounded[rounding_lane], bitcast<u32>(v));
    return bitcast<f32>(atomicLoad(&rounded[rounding_lane]));
}
fn padd(a: f32, b: f32) -> f32 { return pin(a + b); }
fn psub(a: f32, b: f32) -> f32 { return pin(a - b); }
fn pmul(a: f32, b: f32) -> f32 { return pin(a * b); }
fn pdiv(a: f32, b: f32) -> f32 { return pin(a / b); }

fn grade_dot(a: vec3<f32>, b: vec3<f32>) -> f32 {
    return padd(padd(pmul(a.x, b.x), pmul(a.y, b.y)), pmul(a.z, b.z));
}
fn cube_root(x: f32) -> f32 {
    if x == 0.0 { return x; }
    let r = pmul(sign(x), pow(abs(x), 1.0/3.0));
    let square = pmul(r, r);
    let error = fma(-r, r, square);
    let residual = padd(fma(-square, r, x), pmul(error, r));
    return padd(r, pdiv(residual, pmul(3.0, square)));
}
fn to_lms(v: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(grade_dot(vec3<f32>(0.6167389255, 0.3601543979, 0.0230383550), v), grade_dot(vec3<f32>(0.2651619013, 0.6358482354, 0.0990090098), v), grade_dot(vec3<f32>(0.1001588437, 0.2040016768, 0.6961754436), v));
}
fn to_lab(v: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(grade_dot(vec3<f32>(0.2104542553, 0.7936177850, -0.0040720468), v), grade_dot(vec3<f32>(1.9779984951, -2.4285922050, 0.4505937099), v), grade_dot(vec3<f32>(0.0259040371, 0.7827717662, -0.8086757660), v));
}
fn from_lab(v: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(grade_dot(vec3<f32>(0.9999999985, 0.3963377922, 0.2158037581), v), grade_dot(vec3<f32>(1.0000000089, -0.1055613423, -0.0638541748), v), grade_dot(vec3<f32>(1.0000000547, -0.0894841821, -1.2914855379), v));
}
fn to_rec(v: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(grade_dot(vec3<f32>(2.1399652277, -1.2462539288, 0.1064230138), v), grade_dot(vec3<f32>(-0.8848439323, 2.1632007850, -0.2783652035), v), grade_dot(vec3<f32>(-0.0485894715, -0.4545883337, 1.5026783433), v));
}
fn to_srgb(v: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(grade_dot(vec3<f32>(4.0765379653, -3.3070961345, 0.2308224557), v), grade_dot(vec3<f32>(-1.2686058017, 2.6097474109, -0.3411636310), v), grade_dot(vec3<f32>(-0.0041975494, -0.7035684926, 1.7072056662), v));
}

fn lab_lms(lab: vec3<f32>) -> vec3<f32> {
    let v=from_lab(lab);
    return vec3<f32>(pmul(pmul(v.x, v.x), v.x), pmul(pmul(v.y, v.y), v.y), pmul(pmul(v.z, v.z), v.z));
}
fn in_gamut(lab: vec3<f32>) -> bool {
    let rgb=to_srgb(lab_lms(lab));
    return all(rgb>=vec3<f32>(0.0)) && all(rgb<=vec3<f32>(1.0));
}
fn ray(lab: vec3<f32>, scale: f32) -> vec3<f32> {
    return vec3<f32>(lab.x, pmul(lab.y, scale), pmul(lab.z, scale));
}
fn compress(lab: vec3<f32>) -> vec3<f32> {
    if in_gamut(ray(lab,1.1111111)) { return lab; }
    var low=0.0;
    var high=1.1111111;
    for(var i=0u;i<20u;i++) {
        let middle=pmul(padd(low, high), 0.5);
        if in_gamut(ray(lab,middle)) { low=middle; } else { high=middle; }
    }
    let knee=pmul(0.9, low);
    let span=pmul(0.1, low);
    let excess=psub(1.0, knee);
    return ray(lab, padd(knee, pdiv(pmul(span, excess), padd(span, excess))));
}
fn grade_smooth(lo: f32,hi: f32,x: f32) -> f32 {
    let t=clamp(pdiv(psub(x, lo), psub(hi, lo)),0.0,1.0);
    return pmul(pmul(t, t), psub(3.0, pmul(2.0, t)));
}
fn wrap_degrees(angle: f32) -> f32 {
    return psub(angle, pmul(floor(pdiv(angle, 360.0)), 360.0));
}
fn knot_base(i: u32) -> f32 {
    if i == 1440u { return padd(p.knots[0], 360.0); }
    return p.knots[i];
}
fn knot_ramp(i: u32) -> f32 {
    if i == 1440u { return 0.0; }
    return pmul(f32(i), 1e-9);
}
fn chroma_of(a: f32, b: f32) -> f32 {
    return sqrt(padd(pmul(a, a), pmul(b, b)));
}
fn oklab_to_wheel(hue: f32) -> f32 {
    var h = wrap_degrees(hue);
    if h < p.knots[0] { h = padd(h, 360.0); }
    var lo = 0u;
    var hi = 1440u;
    // Compare the small fold ramp separately rather than rounding it away.
    for (var i = 0u; i < 11u; i++) {
        if hi - lo <= 1u { break; }
        let mid = (lo + hi) / 2u;
        if psub(h, knot_base(mid)) >= knot_ramp(mid) { lo = mid; }
        else { hi = mid; }
    }
    let span = padd(psub(knot_base(hi), knot_base(lo)), psub(knot_ramp(hi), knot_ramp(lo)));
    return pmul(padd(f32(lo), pdiv(psub(psub(h, knot_base(lo)), knot_ramp(lo)), span)), 0.25);
}
fn wheel_to_oklab(angle: f32) -> f32 {
    let w = pmul(wrap_degrees(angle), 4.0);
    let lo = min(u32(w), 1439u);
    let hi = lo + 1u;
    let t = psub(w, f32(lo));
    return padd(padd(knot_base(lo), pmul(t, psub(knot_base(hi), knot_base(lo)))),
        padd(knot_ramp(lo), pmul(t, psub(knot_ramp(hi), knot_ramp(lo)))));
}
fn grade_pixel(px: vec4<f32>) -> vec4<f32> {
    if p.identity!=0u { return px; }
    let lms=to_lms(px.rgb);
    var lab=to_lab(vec3<f32>(cube_root(lms.x),cube_root(lms.y),cube_root(lms.z)));
    let l=lab.x;
    if !(l>=0.0 && l<1.0) { return px; }
    let tone=cube_root(max(grade_dot(vec3<f32>(0.2627002,0.6779981,0.0593017),px.rgb),0.0));
    let w=p.pivots[2];
    let s=psub(1.0, grade_smooth(psub(p.pivots[0], w), padd(p.pivots[0], w), tone));
    let h=grade_smooth(psub(p.pivots[1], w), padd(p.pivots[1], w), tone);
    let m=psub(psub(1.0, s), h);
    let delta=vec3<f32>(
        padd(padd(pmul(s, p.offsets[0]), pmul(m, p.offsets[3])), pmul(h, p.offsets[6])),
        padd(padd(pmul(s, p.offsets[1]), pmul(m, p.offsets[4])), pmul(h, p.offsets[7])),
        padd(padd(pmul(s, p.offsets[2]), pmul(m, p.offsets[5])), pmul(h, p.offsets[8])),
    );
    let fade=pmul(grade_smooth(0.0,0.15,l), grade_smooth(0.0,0.15,psub(1.0, l)));
    if all(delta==vec3<f32>(0.0)) || fade==0.0 { return px; }
    lab.x=clamp(padd(l, pmul(delta.z, fade)),0.0,1.0);
    if any(delta.xy != vec2<f32>(0.0)) {
        let chroma = chroma_of(lab.y, lab.z);
        var point = vec2<f32>(pmul(delta.x, fade), pmul(delta.y, fade));
        if chroma > 0.0 {
            // lx-chroma's hue_deg divides by the rounded f32 PI, which
            // differs by one ULP from converting with mathematical PI.
            let wheel = pmul(oklab_to_wheel(pmul(atan2(lab.z,lab.y), 57.2957763671875)), 0.0174532925199433);
            point = vec2<f32>(
                padd(point.x, pmul(chroma, cos(wheel))),
                padd(point.y, pmul(chroma, sin(wheel))),
            );
        }
        let target_chroma = chroma_of(point.x, point.y);
        lab.y = 0.0;
        lab.z = 0.0;
        if target_chroma > 0.0 {
            let hue = pmul(wheel_to_oklab(pmul(atan2(point.y,point.x), 57.295779513)), 0.0174532925199433);
            lab.y = pmul(target_chroma, cos(hue));
            lab.z = pmul(target_chroma, sin(hue));
        }
    }
    let compressed=compress(lab);
    lab.y = padd(lab.y, pmul(psub(compressed.y, lab.y), fade));
    lab.z = padd(lab.z, pmul(psub(compressed.z, lab.z), fade));
    return vec4<f32>(to_rec(lab_lms(lab)),px.a);
}

@compute @workgroup_size(16,16)
fn live_grade(@builtin(global_invocation_id) id: vec3<u32>,
              @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    if id.x>=p.width || id.y>=p.height { return; }
    let i=id.y*p.stride+id.x;
    dst[i]=grade_pixel(src[i]);
}
@compute @workgroup_size(16,1)
fn grade_in_place(@builtin(global_invocation_id) id: vec3<u32>,
                  @builtin(local_invocation_index) lane: u32) {
    rounding_lane = lane;
    if id.x>=p.width || id.y>=p.row_count || id.y+p.row_start>=p.height { return; }
    let i=(id.y+p.row_start)*p.stride+id.x;
    dst[i]=grade_pixel(dst[i]);
}
