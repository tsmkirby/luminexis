// IEEE f32 rounding and Dekker df64 for adapters without SHADER_F64.
// Workgroup atomics keep DXC from contracting or reassociating the rounded bits.
// Including shaders must set `ieee_lane` from `local_invocation_index` in each entry.

var<workgroup> ieee_round: array<atomic<u32>, 256>;
var<private> ieee_lane: u32;

fn ieee_pin(v: f32) -> f32 {
    let i = ieee_lane & 255u;
    atomicStore(&ieee_round[i], bitcast<u32>(v));
    return bitcast<f32>(atomicLoad(&ieee_round[i]));
}

fn ieee_add(a: f32, b: f32) -> f32 { return ieee_pin(a + b); }
fn ieee_sub(a: f32, b: f32) -> f32 { return ieee_pin(a - b); }
fn ieee_mul(a: f32, b: f32) -> f32 { return ieee_pin(a * b); }

fn ieee_div(a: f32, b: f32) -> f32 {
    let q = ieee_pin(a / b);
    let inv = ieee_pin(1.0 / b);
    if (abs(b) >= 1.17549435e-38 && abs(b) <= 3.40282347e38
        && abs(inv) >= 1.17549435e-38 && abs(q) <= 3.40282347e38) {
        return ieee_pin(fma(ieee_pin(fma(-q, b, a)), inv, q));
    }
    return q;
}

fn ieee_sqrt(x: f32) -> f32 {
    if (x <= 0.0) { return x; }
    var y = df_from(ieee_pin(sqrt(x)));
    let a = df_from(x);
    y = df_mul_f(df_add(y, df_div(a, y)), 0.5);
    y = df_mul_f(df_add(y, df_div(a, y)), 0.5);
    return df_to_f32(y);
}

fn ieee_split(a: f32) -> vec2<f32> {
    let c = ieee_pin(4097.0 * a);
    let hi = ieee_pin(c - ieee_pin(c - a));
    return vec2<f32>(hi, ieee_pin(a - hi));
}

fn ieee_two_prod(a: f32, b: f32) -> vec2<f32> {
    let p = ieee_pin(a * b);
    let as_ = ieee_split(a);
    let bs = ieee_split(b);
    var t = ieee_pin(-p + ieee_pin(as_.x * bs.x));
    t = ieee_pin(t + ieee_pin(as_.x * bs.y));
    t = ieee_pin(t + ieee_pin(as_.y * bs.x));
    return vec2<f32>(p, ieee_pin(t + ieee_pin(as_.y * bs.y)));
}

fn ieee_two_sum(a: f32, b: f32) -> vec2<f32> {
    let s = ieee_pin(a + b);
    let bb = ieee_pin(s - a);
    return vec2<f32>(s, ieee_pin(ieee_pin(a - ieee_pin(s - bb)) + ieee_pin(b - bb)));
}

fn df_from(x: f32) -> vec2<f32> { return vec2<f32>(x, 0.0); }
fn df_hi(a: vec2<f32>) -> f32 { return a.x; }
fn df_to_f32(a: vec2<f32>) -> f32 { return ieee_add(a.x, a.y); }

fn df_add(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let s = ieee_two_sum(a.x, b.x);
    return ieee_two_sum(s.x, ieee_add(ieee_add(s.y, a.y), b.y));
}
fn df_neg(a: vec2<f32>) -> vec2<f32> { return vec2<f32>(-a.x, -a.y); }
fn df_sub(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> { return df_add(a, df_neg(b)); }
fn df_mul(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let p = ieee_two_prod(a.x, b.x);
    return ieee_two_sum(p.x, ieee_add(ieee_add(p.y, ieee_mul(a.x, b.y)), ieee_mul(a.y, b.x)));
}
fn df_mul_f(a: vec2<f32>, b: f32) -> vec2<f32> {
    let p = ieee_two_prod(a.x, b);
    return ieee_two_sum(p.x, ieee_add(p.y, ieee_mul(a.y, b)));
}
fn df_div(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let q1 = ieee_div(a.x, b.x);
    let r = df_sub(a, df_mul_f(b, q1));
    let q2 = ieee_div(r.x, b.x);
    return ieee_two_sum(q1, q2);
}
fn df_abs(a: vec2<f32>) -> vec2<f32> {
    if (a.x < 0.0 || (a.x == 0.0 && a.y < 0.0)) { return df_neg(a); }
    return a;
}
fn df_lt(a: vec2<f32>, b: vec2<f32>) -> bool {
    return a.x < b.x || (a.x == b.x && a.y < b.y);
}

fn df_ln(x: f32) -> vec2<f32> {
    if (!(x > 0.0)) { return df_from(log(x)); }
    let bits = bitcast<u32>(x);
    var e = i32((bits >> 23u) & 0xffu) - 127;
    var f = bitcast<f32>((bits & 0x007fffffu) | 0x3f800000u);
    if (f > bitcast<f32>(0x3fb504f3u)) { f = ieee_mul(f, 0.5); e = e + 1; }
    let s = ieee_sub(f, 1.0);
    var term = vec2<f32>(s, 0.0);
    var sum = term;
    var sign = -1.0;
    for (var n = 2; n < 16; n = n + 1) {
        term = df_mul(term, vec2<f32>(s, 0.0));
        sum = df_add(sum, df_mul_f(term, sign / f32(n)));
        sign = -sign;
    }
    return df_add(df_mul_f(vec2<f32>(bitcast<f32>(0x3f317218u), bitcast<f32>(0xb102e308u)), f32(e)), sum);
}

fn df_exp(a: vec2<f32>) -> f32 {
    let ln2 = bitcast<f32>(0x3f317218u);
    let q = ieee_pin(a.x * ieee_pin(1.0 / ln2));
    let nf = ieee_pin(select(ceil(ieee_pin(q - 0.5)), floor(ieee_pin(q + 0.5)), q >= 0.0));
    let nh = ieee_two_prod(nf, ln2);
    var r = df_add(a, vec2<f32>(-nh.x, -nh.y));
    r = df_add(r, vec2<f32>(-nf * bitcast<f32>(0xb102e308u), 0.0));
    var term = r;
    var sum = df_add(df_from(1.0), r);
    for (var k = 2; k < 12; k = k + 1) {
        term = df_mul_f(df_mul(term, r), 1.0 / f32(k));
        sum = df_add(sum, term);
    }
    let n = i32(nf);
    if (n >= 128) { return bitcast<f32>(0x7f800000u); }
    if (n <= -127) { return 0.0; }
    let scale = bitcast<f32>(u32(n + 127) << 23u);
    return ieee_pin(fma(sum.x, scale, ieee_pin(sum.y * scale)));
}

fn df_pow(x: f32, y: f32) -> f32 {
    if (!(x > 0.0)) {
        if (x == 0.0 && y > 0.0) { return 0.0; }
        if (x == 0.0 && y == 0.0) { return 1.0; }
        return pow(x, y);
    }
    if (y == 1.0) { return x; }
    if (y == 0.0) { return 1.0; }
    let lg = df_mul(df_ln(x), vec2<f32>(bitcast<f32>(0x3fb8aa3bu), bitcast<f32>(0x32a57060u)));
    let prod = df_mul_f(lg, y);
    let ln2 = bitcast<f32>(0x3f317218u);
    let a = df_mul(prod, vec2<f32>(ln2, bitcast<f32>(0xb102e308u)));
    return df_exp(a);
}

fn df_sqrt_f32(x: f32) -> f32 {
    return ieee_sqrt(x);
}

fn df_from_i32(v: i32) -> vec2<f32> { return df_from(f32(v)); }
fn df_round_even_pair(a: vec2<f32>) -> vec2<f32> { return df_from(df_round_even(a)); }
fn df_to_i32(a: vec2<f32>) -> i32 { return i32(df_round_even(a)); }
fn df_pair(hi: f32, lo: f32) -> vec2<f32> { return vec2<f32>(hi, lo); }
fn df_gt(a: vec2<f32>, b: vec2<f32>) -> bool {
    return a.x > b.x || (a.x == b.x && a.y > b.y);
}
fn df_round_even(a: vec2<f32>) -> f32 { return round(ieee_add(a.x, a.y)); }

fn df_sqrt64(a: vec2<f32>) -> vec2<f32> {
    if (a.x < 0.0 || (a.x == 0.0 && a.y < 0.0)) { return df_from(bitcast<f32>(0x7fc00000u)); }
    if (a.x == 0.0 && a.y == 0.0) { return a; }
    var y = df_from(ieee_sqrt(abs(a.x)));
    y = df_mul_f(df_add(y, df_div(a, y)), 0.5);
    y = df_mul_f(df_add(y, df_div(a, y)), 0.5);
    return y;
}

fn df_nearby_i(a: vec2<f32>) -> i32 {
    return i32(round(ieee_add(a.x, a.y)));
}

fn df_pow2_i(n: i32) -> vec2<f32> {
    if (n >= 128) { return df_from(bitcast<f32>(0x7f800000u)); }
    if (n <= -150) { return df_from(0.0); }
    if (n >= -126) {
        return df_from(bitcast<f32>(u32(n + 127) << 23u));
    }
    let shift = u32(-n - 126);
    return df_from(bitcast<f32>(0x00800000u >> shift));
}

// Cody-Waite log/exp matching the original f64 twins, evaluated in df64.
fn df_ln_cw(x: vec2<f32>) -> vec2<f32> {
    let ln2_hi = df_pair(0.6931471824645996, -2.0954757928848267e-09);
    let ln2_lo = df_pair(1.9082149749216626e-10, -4.5651076438745094e-18);
    let p64 = 65536.0 * 65536.0 * 65536.0 * 65536.0;
    let p32 = 65536.0 * 65536.0;
    let p16 = 65536.0;
    var f = x;
    var e: i32 = 0;
    if (f.x >= p64) { f = df_mul_f(f, 1.0 / p64); e = e + 64; }
    if (f.x >= p32) { f = df_mul_f(f, 1.0 / p32); e = e + 32; }
    if (f.x >= p16) { f = df_mul_f(f, 1.0 / p16); e = e + 16; }
    if (f.x >= 256.0) { f = df_mul_f(f, 1.0 / 256.0); e = e + 8; }
    if (f.x >= 16.0) { f = df_mul_f(f, 0.0625); e = e + 4; }
    if (f.x >= 4.0) { f = df_mul_f(f, 0.25); e = e + 2; }
    if (f.x >= 2.0) { f = df_mul_f(f, 0.5); e = e + 1; }
    if (f.x < 1.0) {
        if (f.x < 1.0 / p64) { f = df_mul_f(f, p64); e = e - 64; }
        if (f.x < 1.0 / p32) { f = df_mul_f(f, p32); e = e - 32; }
        if (f.x < 1.0 / p16) { f = df_mul_f(f, p16); e = e - 16; }
        if (f.x < 1.0 / 256.0) { f = df_mul_f(f, 256.0); e = e - 8; }
        if (f.x < 1.0 / 16.0) { f = df_mul_f(f, 16.0); e = e - 4; }
        if (f.x < 0.25) { f = df_mul_f(f, 4.0); e = e - 2; }
        if (f.x < 1.0) { f = df_mul_f(f, 2.0); e = e - 1; }
    }
    if (f.x > 1.4142135623730951) { f = df_mul_f(f, 0.5); e = e + 1; }
    let s = df_div(df_sub(f, df_from(1.0)), df_add(f, df_from(1.0)));
    let s2 = df_mul(s, s);
    var term = s;
    var acc = df_from(0.0);
    for (var n = 0; n < 20; n = n + 1) {
        acc = df_add(acc, df_div(term, df_from(f32(2 * n + 1))));
        term = df_mul(term, s2);
    }
    let ee = f32(e);
    return df_add(df_add(df_mul_f(acc, 2.0), df_mul_f(ln2_hi, ee)), df_mul_f(ln2_lo, ee));
}

fn df_exp_cw(a: vec2<f32>) -> vec2<f32> {
    let ln2_hi = df_pair(0.6931471824645996, -2.0954757928848267e-09);
    let ln2_lo = df_pair(1.9082149749216626e-10, -4.5651076438745094e-18);
    let inv_ln2 = 1.4426950408889634;
    let n = df_nearby_i(df_mul_f(a, inv_ln2));
    let nf = f32(n);
    var r = df_sub(a, df_mul_f(ln2_hi, nf));
    r = df_sub(r, df_mul_f(ln2_lo, nf));
    var term = df_from(1.0);
    var acc = df_from(1.0);
    for (var k = 1; k < 20; k = k + 1) {
        term = df_div(df_mul(term, r), df_from(f32(k)));
        acc = df_add(acc, term);
    }
    return df_mul(acc, df_pow2_i(n));
}

fn df_pow_cw(base: f32, expn: f32) -> f32 {
    if (!(base > 0.0)) {
        if (base == 0.0 && expn > 0.0) { return 0.0; }
        if (base == 0.0 && expn == 0.0) { return 1.0; }
        return bitcast<f32>(0x7fc00000u);
    }
    return df_to_f32(df_exp_cw(df_mul_f(df_ln_cw(df_from(base)), expn)));
}

fn df_log2_cw(x: f32) -> f32 {
    if (!(x > 0.0)) { return bitcast<f32>(0xff800000u); }
    let bits = bitcast<u32>(x);
    let exp = i32((bits >> 23u) & 0xffu) - 127;
    let mant = bitcast<f32>((bits & 0x7fffffu) | 0x3f800000u);
    let ln2 = df_pair(0.6931471824645996, -1.9046542121259336e-09);
    return df_to_f32(df_add(df_div(df_ln_cw(df_from(mant)), ln2), df_from(f32(exp))));
}

// Candidate weight from the shipped 21-sample mean and variance lowering.
struct Params { width:u32,height:u32,x:u32,y:u32,clip_bits:u32,unused:u32 }
@group(0) @binding(0) var<storage,read> src:array<f32>;
@group(0) @binding(1) var<storage,read_write> dst:array<f32>;
@group(0) @binding(2) var<storage,read> p:Params;
@group(0) @binding(3) var<storage,read> labels:array<u32>;
fn a(x:f32,y:f32)->f32 {return ieee_add(x, y);}
fn s(x:f32,y:f32)->f32 {return ieee_sub(x, y);}
fn m(x:f32,y:f32)->f32 {return ieee_mul(x, y);}
fn at(x:u32,y:u32,dy:i32,dx:i32)->f32 {return src[u32(i32(y)+dy)*p.width+u32(i32(x)+dx)];}
fn square(x:f32,mean:f32)->f32 {let d=s(x,mean);return m(d,d);}
@compute @workgroup_size(32,1,1)
fn cs(@builtin(global_invocation_id) gid:vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    let x=gid.x+p.x;let y=gid.y+p.y;
    if x>=p.width || y>=p.height {return;}
    let pos=y*p.width+x;
    let clip=bitcast<f32>(p.clip_bits);
    if x<11u || y<11u || x+11u>=p.width || y+11u>=p.height || (labels[pos]&0x3ffffu)<2u || src[pos]>=clip {
        dst[pos]=0.0;return;
    }
    let p0=at(x,y,-2,-1);let p1=at(x,y,-2,0);let p2=at(x,y,-2,1);
    let p3=at(x,y,-1,-2);let p4=at(x,y,-1,-1);let p5=at(x,y,-1,0);let p6=at(x,y,-1,1);let p7=at(x,y,-1,2);
    let p8=at(x,y,0,-2);let p9=at(x,y,0,-1);let p10=at(x,y,0,0);let p11=at(x,y,0,1);let p12=at(x,y,0,2);
    let p13=at(x,y,1,-2);let p14=at(x,y,1,-1);let p15=at(x,y,1,0);let p16=at(x,y,1,1);let p17=at(x,y,1,2);
    let p18=at(x,y,2,-1);let p19=at(x,y,2,0);let p20=at(x,y,2,1);
    let b=a(a(a(a(p1,p2),p8),p13),p17);
    let c=a(a(a(a(p3,p4),p9),p14),p18);
    let d=a(a(a(a(p5,p6),p11),p15),p19);
    let aa=a(a(a(a(a(p10,p0),p7),p12),p16),p20);
    let mean=m(a(a(aa,d),a(b,c)),1.0f/21.0f);
    let q0=square(p0,mean);let q1=square(p1,mean);let q2=square(p2,mean);let q3=square(p3,mean);let q4=square(p4,mean);
    let q5=square(p5,mean);let q6=square(p6,mean);let q7=square(p7,mean);let q8=square(p8,mean);let q9=square(p9,mean);
    let q10=square(p10,mean);let q11=square(p11,mean);let q12=square(p12,mean);let q13=square(p13,mean);let q14=square(p14,mean);
    let q15=square(p15,mean);let q16=square(p16,mean);let q17=square(p17,mean);let q18=square(p18,mean);let q19=square(p19,mean);let q20=square(p20,mean);
    let v0=a(a(q8,q12),a(a(q16,q20),q4));
    let v1=a(a(q7,q11),a(a(q15,q19),q3));
    let v2=a(a(q6,q10),a(a(q14,q18),q2));
    let v3=a(a(q5,q9),a(a(q13,q17),q1));
    let variance=m(a(q0,a(a(v0,v2),a(v1,v3))),1.0f/21.0f);
    let smoothness=max(s(1.0,m(10.0,ieee_sqrt(ieee_sqrt(variance)))),0.0);
    let val=m(a(a(a(p9,p11),p16),a(a(a(p10,p4),p14),a(p15,a(p5,p6)))),1.0f/9.0f);
    let scaled=m(min(val,clip),ieee_div(1.0, clip));
    dst[pos]=m(m(smoothness,max(m(scaled,scaled),1.0)),select(0.75,1.0,(labels[pos]&0x40000u)!=0u));
}
