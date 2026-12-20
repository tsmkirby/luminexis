// Native display-referred OKLab grade.
struct Params {
    width: u32, height: u32, stride: u32, identity: u32,
    pivots: array<f32,3>, offsets: array<f32,9>,
    row_start: u32, row_count: u32,
    knots: array<f32,1440>,
}
@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> dst: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> p: Params;
fn grade_dot(a: vec3<f32>, b: vec3<f32>) -> f32 {
    return a.x*b.x + a.y*b.y + a.z*b.z;
}
fn cube_root(x: f32) -> f32 {
    if x == 0.0 { return x; }
    let r = sign(x) * pow(abs(x), 1.0/3.0);
    let square = r*r;
    let error = fma(-r,r,square);
    let residual = fma(-square,r,x) + error*r;
    return r + residual/(3.0*square);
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
    return v*v*v;
}
fn in_gamut(lab: vec3<f32>) -> bool {
    let rgb=to_srgb(lab_lms(lab));
    return all(rgb>=vec3<f32>(0.0)) && all(rgb<=vec3<f32>(1.0));
}
fn ray(lab: vec3<f32>, scale: f32) -> vec3<f32> {
    return vec3<f32>(lab.x,lab.yz*scale);
}
fn compress(lab: vec3<f32>) -> vec3<f32> {
    if in_gamut(ray(lab,1.1111111)) { return lab; }
    var low=0.0;
    var high=1.1111111;
    for(var i=0u;i<20u;i++) {
        let middle=(low+high)*0.5;
        if in_gamut(ray(lab,middle)) { low=middle; } else { high=middle; }
    }
    let knee=0.9*low;
    let span=0.1*low;
    let excess=1.0-knee;
    return ray(lab,knee+span*excess/(span+excess));
}
fn grade_smooth(lo: f32,hi: f32,x: f32) -> f32 {
    let t=clamp((x-lo)/(hi-lo),0.0,1.0);
    return t*t*(3.0-2.0*t);
}
fn wrap_degrees(angle: f32) -> f32 {
    return angle - floor(angle / 360.0) * 360.0;
}
fn knot_base(i: u32) -> f32 {
    if i == 1440u { return p.knots[0] + 360.0; }
    return p.knots[i];
}
fn knot_ramp(i: u32) -> f32 {
    if i == 1440u { return 0.0; }
    return f32(i) * 1e-9;
}
fn oklab_to_wheel(hue: f32) -> f32 {
    var h = wrap_degrees(hue);
    if h < p.knots[0] { h += 360.0; }
    var lo = 0u;
    var hi = 1440u;
    // Compare the small fold ramp separately rather than rounding it away.
    for (var i = 0u; i < 11u; i++) {
        if hi - lo <= 1u { break; }
        let mid = (lo + hi) / 2u;
        if h - knot_base(mid) >= knot_ramp(mid) { lo = mid; }
        else { hi = mid; }
    }
    let span = (knot_base(hi) - knot_base(lo)) + (knot_ramp(hi) - knot_ramp(lo));
    return (f32(lo) + (h - knot_base(lo) - knot_ramp(lo)) / span) * 0.25;
}
fn wheel_to_oklab(angle: f32) -> f32 {
    let w = wrap_degrees(angle) * 4.0;
    let lo = min(u32(w), 1439u);
    let hi = lo + 1u;
    let t = w - f32(lo);
    return knot_base(lo) + t * (knot_base(hi) - knot_base(lo))
        + mix(knot_ramp(lo), knot_ramp(hi), t);
}
fn grade_pixel(px: vec4<f32>) -> vec4<f32> {
    if p.identity!=0u { return px; }
    let lms=to_lms(px.rgb);
    var lab=to_lab(vec3<f32>(cube_root(lms.x),cube_root(lms.y),cube_root(lms.z)));
    let l=lab.x;
    if !(l>=0.0 && l<1.0) { return px; }
    let tone=cube_root(max(grade_dot(vec3<f32>(0.2627002,0.6779981,0.0593017),px.rgb),0.0));
    let w=p.pivots[2];
    let s=1.0-grade_smooth(p.pivots[0]-w,p.pivots[0]+w,tone);
    let h=grade_smooth(p.pivots[1]-w,p.pivots[1]+w,tone);
    let m=1.0-s-h;
    let delta=s*vec3<f32>(p.offsets[0],p.offsets[1],p.offsets[2])+m*vec3<f32>(p.offsets[3],p.offsets[4],p.offsets[5])+h*vec3<f32>(p.offsets[6],p.offsets[7],p.offsets[8]);
    let fade=grade_smooth(0.0,0.15,l)*grade_smooth(0.0,0.15,1.0-l);
    if all(delta==vec3<f32>(0.0)) || fade==0.0 { return px; }
    lab.x=clamp(l+delta.z*fade,0.0,1.0);
    if any(delta.xy != vec2<f32>(0.0)) {
        let chroma = length(lab.yz);
        var point = delta.xy * fade;
        if chroma > 0.0 {
            // lx-chroma's hue_deg divides by the rounded f32 PI, which
            // differs by one ULP from converting with mathematical PI.
            let wheel = oklab_to_wheel(atan2(lab.z,lab.y)*57.2957763671875) * 0.0174532925199433;
            point += chroma * vec2<f32>(cos(wheel),sin(wheel));
        }
        let target_chroma = length(point);
        lab.y = 0.0;
        lab.z = 0.0;
        if target_chroma > 0.0 {
            let hue = wheel_to_oklab(atan2(point.y,point.x)*57.295779513) * 0.0174532925199433;
            lab = vec3<f32>(lab.x, target_chroma*vec2<f32>(cos(hue),sin(hue)));
        }
    }
    let compressed=compress(lab);
    lab=vec3<f32>(lab.x, lab.yz+(compressed.yz-lab.yz)*fade);
    return vec4<f32>(to_rec(lab_lms(lab)),px.a);
}

@compute @workgroup_size(16,16)
fn live_grade(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x>=p.width || id.y>=p.height { return; }
    let i=id.y*p.stride+id.x;
    dst[i]=grade_pixel(src[i]);
}
@compute @workgroup_size(16,1)
fn grade_in_place(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x>=p.width || id.y>=p.row_count || id.y+p.row_start>=p.height { return; }
    let i=(id.y+p.row_start)*p.stride+id.x;
    dst[i]=grade_pixel(dst[i]);
}

