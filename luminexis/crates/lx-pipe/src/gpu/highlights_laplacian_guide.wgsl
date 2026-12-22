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

// Guided Laplacian's 3x3 high-frequency guide and chromaticity diffusion.
// Each invocation is independent; every neighbour loop has exactly nine taps.
struct Params { width:u32, height:u32, x:u32, y:u32, step:u32, chroma:u32 }
@group(0) @binding(0) var<storage,read> lf: array<vec4<f32>>;
@group(0) @binding(1) var<storage,read_write> dst: array<vec4<f32>>;
@group(0) @binding(2) var<storage,read> p: Params;
@group(0) @binding(3) var<storage,read> mask: array<vec4<f32>>;
@group(0) @binding(4) var<storage,read> factors: array<f32>;
@group(0) @binding(5) var<storage,read> low: array<vec4<f32>>;
fn av(a:vec4<f32>,b:vec4<f32>)->vec4<f32> { return vec4<f32>(ieee_add(a.x,b.x),ieee_add(a.y,b.y),ieee_add(a.z,b.z),ieee_add(a.w,b.w)); }
fn sv(a:vec4<f32>,b:vec4<f32>)->vec4<f32> { return vec4<f32>(ieee_sub(a.x,b.x),ieee_sub(a.y,b.y),ieee_sub(a.z,b.z),ieee_sub(a.w,b.w)); }
fn mv(a:vec4<f32>,b:vec4<f32>)->vec4<f32> { return vec4<f32>(ieee_mul(a.x,b.x),ieee_mul(a.y,b.y),ieee_mul(a.z,b.z),ieee_mul(a.w,b.w)); }
fn a(a0:f32,b:f32)->f32 { return ieee_add(a0, b); }
fn s(a0:f32,b:f32)->f32 { return ieee_sub(a0, b); }
fn m(a0:f32,b:f32)->f32 { return ieee_mul(a0, b); }
fn div(a0:f32,b:f32)->f32 { return ieee_div(a0, b); }
fn lane(v:vec4<f32>,c:u32)->f32 {
    if c==0u {return v.x;} if c==1u {return v.y;} if c==2u {return v.z;} return v.w;
}
var<workgroup> high_rows: array<vec4<f32>, 192>;

fn high_at(x:i32,y:i32)->vec4<f32> {
    let xx = u32(clamp(x,0,i32(p.width)-1));
    let yy = u32(clamp(y,0,i32(p.height)-1));
    let pos=yy*p.width+xx;
    return sv(lf[pos],low[pos]);
}
fn tap(x:u32,y:u32,k:u32)->vec4<f32> {
    if p.step <= 16u {
        let lane_x = (x-p.x)%32u;
        let cell = lane_x + (k%3u)*p.step;
        return high_rows[(k/3u)*64u+cell];
    }
    return high_at(i32(x)+(i32(k%3u)-1)*i32(p.step),i32(y)+(i32(k/3u)-1)*i32(p.step));
}
fn positive(v:f32)->f32 { return select(0.0,v,v>0.0); }
fn guide_value(pixel:vec4<f32>,mean:vec4<f32>,cov:vec4<f32>,alpha:vec4<f32>,g:u32,c:u32,inv:f32,scale:f32)->f32 {
    let slope = positive(m(lane(cov,c),inv));
    let weight = m(scale,lane(alpha,c));
    let fit = s(a(lane(mean,c),m(slope,lane(pixel,g))),m(slope,lane(mean,g)));
    return a(m(weight,fit),m(s(1.0,weight),lane(pixel,c)));
}
fn mul_hi(x:u32,y:u32)->u32 {
    let x0=x&65535u;let x1=x>>16u;let y0=y&65535u;let y1=y>>16u;
    let t=x1*y0+((x0*y0)>>16u);
    let u=x0*y1+(t&65535u);
    return x1*y1+(t>>16u)+(u>>16u);
}
fn mul64(x:vec2<u32>,y:vec2<u32>)->vec2<u32>{
    return vec2<u32>(x.x*y.x,mul_hi(x.x,y.x)+x.x*y.y+x.y*y.x);
}
fn splitmix(seed:vec2<u32>)->u32 {
    var x=mul64(seed^vec2<u32>(seed.y>>1u,0u),vec2<u32>(0x799705f5u,0x62a9d9edu));
    x=mul64(x^vec2<u32>((x.x>>28u)|(x.y<<4u),x.y>>28u),vec2<u32>(0xc88c35b3u,0xcb24d0a5u));
    return x.y;
}
fn random(state:ptr<function,vec4<u32>>)->f32{
    let r=(*state).x+(*state).w;
    let t=(*state).y<<9u;
    (*state).z^=(*state).x;(*state).w^=(*state).y;
    (*state).y^=(*state).z;(*state).x^=(*state).w;
    (*state).z^=t;(*state).w=((*state).w<<11u)|((*state).w>>21u);
    return f32(r>>8u)*(1.0/16777216.0);
}
// Evaluate the transcendentals in double precision before rounding to the
// reference float. Random uniforms have at most 24 significant bits.
fn precise_log(v:f32)->f32 {
    return df_to_f32(df_ln(v));
}
fn precise_trig(v:f32, cosine:bool)->f32 {
    if cosine { return cos(v); }
    return sin(v);
}
fn normal(state:ptr<function,vec4<u32>>, flip:bool)->f32{
    let u1=max(random(state),1.1754943508222875e-38);
    let u2=random(state);
    let theta=m(6.2831854820251465,u2);
    let root=ieee_sqrt(m(-2.0,precise_log(u1)));
    return m(root,precise_trig(theta,flip));
}
fn salt_noise(result:vec4<f32>,alpha:f32,x:u32,y:u32)->vec4<f32>{
    var noise=vec4<f32>(0.0);
    if factors[3]!=0.0 {
        var state=vec4<u32>(splitmix(vec2<u32>(x+1u,0u)),
            splitmix(vec2<u32>((x+1u)*(y+3u),mul_hi(x+1u,y+3u))),
            splitmix(vec2<u32>(1337u,0u)),splitmix(vec2<u32>(666u,0u)));
        for(var k=0u;k<4u;k++){let unused=random(&state);}
        noise.x=normal(&state,true);
        noise.y=normal(&state,false);
        noise.z=normal(&state,true);
    }
    let sigma=mv(result,vec4<f32>(factors[3]));
    let hi=max(av(result,vec4<f32>(0.375)),vec4<f32>(0.0)); let root=vec4<f32>(ieee_sqrt(hi.x),ieee_sqrt(hi.y),ieee_sqrt(hi.z),ieee_sqrt(hi.w));
    let r=av(mv(noise,sigma),mv(root,vec4<f32>(2.0)));
    let n=sv(mv(sv(mv(r,r),mv(sigma,sigma)),vec4<f32>(0.25)),vec4<f32>(0.375));
    let bright=av(result,abs(sv(n,result)));
    return vec4<f32>(max(av(mv(bright,vec4<f32>(alpha)),mv(result,vec4<f32>(s(1.0,alpha)))),vec4<f32>(0.0)).xyz,result.w);
}
@compute @workgroup_size(32,1,1)
fn cs(@builtin(global_invocation_id) gid:vec3<u32>, @builtin(local_invocation_id) lid:vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32) {
    ieee_lane = ieee_lid;
    let x=gid.x+p.x; let y=gid.y+p.y;
    // Three rows with a halo on both sides. Each loaded high-frequency
    // sample is reused by the mean, variance and covariance stencils.
    if p.step <= 16u {
        for (var row=0u; row<3u; row++) {
            let xx=i32(x)-i32(p.step);
            let yy=i32(y)+(i32(row)-1)*i32(p.step);
            high_rows[row*64u+lid.x]=high_at(xx,yy);
            high_rows[row*64u+lid.x+32u]=high_at(xx+32,yy);
        }
    }
    workgroupBarrier();
    if x>=p.width || y>=p.height {return;}
    let pos=y*p.width+x;
    var pixel=sv(lf[pos],low[pos]); let alpha=mask[pos];
    if alpha.w>0.0 && (p.chroma&1u)!=0u {
        var lap=vec4<f32>(0.0);
        for (var k=0u;k<9u;k++) {
            var weight=0.25;
            if k%2u==1u {weight=0.5;}
            if k==4u {weight=-3.0;}
            lap=av(lap,mv(tap(x,y,k),vec4<f32>(weight)));
        }
        let correction=mv(mv(alpha,vec4<f32>(factors[2])),sv(lap,mv(vec4<f32>(factors[1]),pixel)));
        pixel=vec4<f32>(av(pixel,correction).xyz,pixel.w);
    } else if alpha.w>0.0 {
        let ninth=0.1111111119389534;
        var mean=vec4<f32>(0.0);
        for (var k=0u;k<9u;k++) {mean=av(mean,tap(x,y,k));}
        mean=mv(mean,vec4<f32>(ninth));
        var variance=vec4<f32>(0.0);
        for (var k=0u;k<9u;k++) {
            let delta=sv(tap(x,y,k),mean);
            variance=av(variance,mv(delta,delta));
        }
        variance=mv(variance,vec4<f32>(ninth));
        var g=3u; var best=0.0;
        if variance.x>best {best=variance.x;g=0u;}
        if variance.y>best {best=variance.y;g=1u;}
        if variance.z>best {g=2u;}
        let inv=div(1.0,lane(variance,g));
        let scale=div(1.0,factors[0]);
        var cov=vec4<f32>(0.0);
        for (var k=0u;k<9u;k++) {
            let delta=sv(tap(x,y,k),mean);
            cov=av(cov,mv(delta,vec4<f32>(m(lane(delta,g),ninth))));
        }
        pixel.x=guide_value(pixel,mean,cov,alpha,g,0u,inv,scale);
        pixel.y=guide_value(pixel,mean,cov,alpha,g,1u,inv,scale);
        pixel.z=guide_value(pixel,mean,cov,alpha,g,2u,inv,scale);
        pixel.w=guide_value(pixel,mean,cov,alpha,g,3u,inv,scale);
    }
    var result=av(select(dst[pos],vec4<f32>(0.0),(p.chroma&4u)!=0u),pixel);
    if (p.chroma&2u)!=0u {
        result=max(av(result,low[pos]),vec4<f32>(0.0));
        if (p.chroma&8u)!=0u {
            if (p.chroma&16u)!=0u && alpha.w>0.0 {
                result=salt_noise(result,alpha.w,x,y);
            }
            let n=ieee_sqrt(a(a(m(result.x,result.x),m(result.y,result.y)),m(result.z,result.z)));
            if (p.chroma&1u)!=0u {
                if alpha.w>0.0 && n>1e-4 {
                    result=vec4<f32>(mv(result,vec4<f32>(div(1.0,n))).xyz,result.w);
                }
                result=vec4<f32>(mv(result,vec4<f32>(result.w)).xyz,result.w);
            } else {
                let norm=max(n,1e-6);
                result=vec4<f32>(mv(result,vec4<f32>(div(1.0,norm))).xyz,norm);
            }
        }
    }
    dst[pos]=result;
}
