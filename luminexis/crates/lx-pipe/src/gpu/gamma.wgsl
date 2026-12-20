struct Params {
    width: u32,
    height: u32,
    flags: u32,
    false_color: u32,
    mix: f32,
    canary: u32,
    stride: u32,
    rgba_order: u32,
}
@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> dst: array<u32>;
@group(0) @binding(2) var<storage, read> p: Params;
fn quantize(v: f32) -> u32 {
    if (!(v > 0.0)) { return 0u; }
    if (v >= 1.0) { return 255u; }
    let scaled = 255.0 * v;
    return u32(scaled + bitcast<f32>(0x3effffffu));
}
fn transfer(x: f32) -> f32 {
    if (x <= 0.0031308) { return 12.92 * x; }
    return 1.055 * pow(x, 1.0 / 2.4) - 0.055;
}
fn encode(x: f32, a: f32, yellow: f32) -> u32 {
    let mixed = transfer(x) * (1.0 - a) + yellow * a;
    return quantize(mixed);
}
fn normalized(v: vec3<f32>) -> vec3<f32> {
    return v * (0.75 / max(max(v.x,v.y),v.z));
}
fn lab_inv(x: f32) -> f32 {
    if (x > 0.20689655) { return x*x*x; }
    return (116.0*x-16.0)/(24389.0/27.0);
}
fn lab_rgb(lab: vec3<f32>) -> vec3<f32> {
    let y = (lab.x+16.0)*(1.0/116.0);
    let x = 0.9642*lab_inv(lab.y*(1.0/500.0)+y);
    let z = 0.8249*lab_inv(lab.z*(-1.0/200.0)+y);
    let yy = lab_inv(y);
    return normalized(vec3<f32>(3.1338561,-0.9787684,0.0719453)*x + vec3<f32>(-1.6168667,1.9161415,-0.2289914)*yy + vec3<f32>(-0.4906146,0.0334540,1.4052427)*z);
}
fn hue_rgb(hue: f32) -> vec3<f32> {
    let h = hue*6.0;
    let i = floor(h);
    let f = (h-i)*0.5;
    let inc = f+0.25;
    let dec = 0.75-f;
    switch i32(i) {
        case 0: { return vec3<f32>(0.75,inc,0.25); }
        case 1: { return vec3<f32>(dec,0.75,0.25); }
        case 2: { return vec3<f32>(0.25,0.75,inc); }
        case 3: { return vec3<f32>(0.25,dec,0.75); }
        case 4: { return vec3<f32>(inc,0.25,0.75); }
        default: { return vec3<f32>(0.75,0.25,dec); }
    }
}
fn jz_rgb(hue: f32) -> vec3<f32> {
    let h = 6.283185307179586*hue;
    var iz = 0.011 + 1.6295499532821566e-11;
    iz = max(iz/(1.0-0.56+0.56*iz),0.0);
    var lms = vec3<f32>(iz) + vec3<f32>(0.1386050432715393,-0.1386050432715393,-0.0960192420263190)*(cos(h)*0.01) + vec3<f32>(0.0580473161561189,-0.0580473161561189,-0.8118918960560390)*(sin(h)*0.01);
    lms = pow(max(lms,vec3<f32>(0.0)),vec3<f32>(1.0/134.034375));
    lms = (vec3<f32>(0.8359375)-lms)/(18.6875*lms-vec3<f32>(18.851563));
    lms = 10000.0*pow(max(lms,vec3<f32>(0.0)),vec3<f32>(1.0/0.159301758));
    let xyz = vec3<f32>(1.9242264357876067,0.3503167620949991,-0.0909828109828475)*lms.x + vec3<f32>(-1.0047923125953657,0.7264811939316552,-0.3127282905230739)*lms.y + vec3<f32>(0.0376514040306180,-0.0653844229480850,1.5227665613052603)*lms.z;
    let x = (xyz.x+(1.15-1.0)*xyz.z)/1.15;
    let y = (xyz.y+(0.66-1.0)*x)/0.66;
    return normalized(vec3<f32>(3.2404542,-0.9692660,0.0556434)*x + vec3<f32>(-1.5371385,1.8760108,-0.2040259)*y + vec3<f32>(-0.4985314,0.0415560,1.0572252)*xyz.z);
}
fn false_rgb(v: f32) -> vec3<f32> {
    switch (p.flags & 1016u) >> 3u {
        case 2u: { let q = clamp(v*256.0-128.0,-56.0,56.0); return lab_rgb(vec3<f32>(79.0-q*(11.0/56.0),q,0.0)); }
        case 3u: { let q = clamp(v*256.0-128.0,-65.0,65.0); return lab_rgb(vec3<f32>(60.0+q*(2.0/65.0),0.0,q)); }
        case 4u: { return vec3<f32>(v,0.0,0.0); }
        case 5u: { return vec3<f32>(0.0,v,0.0); }
        case 6u: { return vec3<f32>(0.0,0.0,v); }
        case 8u, 11u, 14u: { return vec3<f32>(0.5,0.5*(1.0-v),0.5); }
        case 9u: { let h = 6.283185307179586*v; return lab_rgb(vec3<f32>(65.0,cos(h)*37.0,sin(h)*37.0)); }
        case 10u: { return hue_rgb(v); }
        case 15u: { return jz_rgb(v); }
        default: { return vec3<f32>(v); }
    }
}
@compute @workgroup_size(16,16)
fn cs(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= p.width || id.y >= p.height) { return; }
    let i = id.y*p.width+id.x;
    let px = src[id.y*p.stride+id.x];
    var rgb = vec3<u32>(quantize(px.x),quantize(px.y),quantize(px.z));
    let channel = (p.flags & 2u) != 0u && (p.flags & 1020u) != 0u;
    let mask = (p.flags & 1u) != 0u;
    if (channel || mask) {
        var v = vec3<f32>(px.y);
        if (channel && p.false_color != 0u) { v = false_rgb(px.y); }
        if (!channel) {
            let gray = 0.3*px.x+0.59*px.y+0.11*px.z;
            v = vec3<f32>(p.mix*(px.w-gray)+gray);
        }
        let alpha_bits=bitcast<u32>(px.w)&0x7fffffffu;
        if (alpha_bits>0x7f800000u || (!mask && alpha_bits==0x7f800000u)) {
            rgb=vec3<u32>(0u);
        } else {
            let a=px.w*select(0.0,1.0,mask);
            rgb=vec3<u32>(encode(v.x,a,1.0),encode(v.y,a,1.0),encode(v.z,a,0.0));
        }
    }
    if ((p.rgba_order & 1u) != 0u) { rgb = rgb.zyx; }
    var alpha=p.canary;
    if ((p.rgba_order & 2u) != 0u) { alpha=dst[i]>>24u; }
    dst[i] = rgb.z | (rgb.y<<8u) | (rgb.x<<16u) | (alpha<<24u);
}
