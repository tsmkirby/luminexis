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

struct Tile { width:u32, height:u32, x:u32, y:u32, amount:u32, flag:u32 }
struct Geometry { w:u32, h:u32, dw:u32, dh:u32, filters:u32, ox:u32, oy:u32, pad:u32,
    clips:vec4<f32>, wb:vec4<f32>, down:vec2<f32>, up:vec2<f32> }
@group(0) @binding(0) var<storage,read> raw:array<f32>;
@group(0) @binding(1) var<storage,read_write> rgb:array<vec4<f32>>;
@group(0) @binding(2) var<storage,read> p:Tile;
@group(0) @binding(3) var<storage,read> g:Geometry;
@group(0) @binding(4) var<storage,read_write> mask:array<vec4<f32>>;
@group(0) @binding(5) var<storage,read_write> aux:array<vec4<f32>>;
@group(0) @binding(6) var<storage,read_write> out:array<f32>;
fn a(x:vec4<f32>,y:vec4<f32>)->vec4<f32>{return vec4<f32>(ieee_add(x.x,y.x),ieee_add(x.y,y.y),ieee_add(x.z,y.z),ieee_add(x.w,y.w));}
fn s(x:vec4<f32>,y:vec4<f32>)->vec4<f32>{return vec4<f32>(ieee_sub(x.x,y.x),ieee_sub(x.y,y.y),ieee_sub(x.z,y.z),ieee_sub(x.w,y.w));}
fn m(x:vec4<f32>,y:f32)->vec4<f32>{return vec4<f32>(ieee_mul(x.x,y),ieee_mul(x.y,y),ieee_mul(x.z,y),ieee_mul(x.w,y));}
fn lane(v:vec4<f32>,c:u32)->f32{if c==0u{return v.x;}if c==1u{return v.y;}if c==2u{return v.z;}return v.w;}
fn fc(x:u32,y:u32)->u32{return (g.filters>>((((y<<1u)&14u)+(x&1u))<<1u))&3u;}
fn norm(v:vec4<f32>)->f32{
    let q=vec4<f32>(ieee_mul(v.x,v.x),ieee_mul(v.y,v.y),ieee_mul(v.z,v.z),ieee_mul(v.w,v.w));
    return ieee_sqrt(ieee_add(ieee_add(q.x,q.y),q.z));
}
@compute @workgroup_size(32,1,1)
fn interpolate(@builtin(global_invocation_id) id:vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32){
    ieee_lane = ieee_lid;
    let x=id.x+p.x;let y=id.y+p.y;
    if x>=g.w||y>=g.h{return;}
    let pos=y*g.w+x;let center=raw[pos];let color=fc(x,y);
    let border=x==0u||y==0u||x+1u==g.w||y+1u==g.h;
    var values=vec4<f32>(0.0);var flags=vec4<f32>(0.0);
    for(var c=0u;c<3u;c++){
        var v=vec4<f32>(center);
        if !border&&color!=c {
            if c==1u {v=vec4<f32>(raw[pos-g.w],raw[pos+g.w],raw[pos+1u],raw[pos-1u]);}
            else if fc(x,y-1u)==c {v=vec4<f32>(raw[pos-g.w],raw[pos+g.w],raw[pos-g.w],raw[pos+g.w]);}
            else if fc(x-1u,y)==c {v=vec4<f32>(raw[pos-1u],raw[pos+1u],raw[pos-1u],raw[pos+1u]);}
            else {v=vec4<f32>(raw[pos-g.w-1u],raw[pos-g.w+1u],raw[pos+g.w+1u],raw[pos+g.w-1u]);}
        }
        let sum=ieee_add(ieee_add(v.x,v.y),ieee_add(v.z,v.w));
        let mean=ieee_mul(sum,0.25);
        let flag=f32(any(v>vec4<f32>(lane(g.clips,select(c,color,border)))));
        if c==0u {values.x=mean;flags.x=flag;}else if c==1u{values.y=mean;flags.y=flag;}else{values.z=mean;flags.z=flag;}
    }
    values.w=norm(values);flags.w=f32(any(flags.xyz>vec3<f32>(0.0)));
    rgb[pos]=max(vec4<f32>(ieee_div(values.x,g.wb.x),ieee_div(values.y,g.wb.y),ieee_div(values.z,g.wb.z),ieee_div(values.w,g.wb.w)),vec4<f32>(0.0));
    mask[pos]=flags;
}
@compute @workgroup_size(32,1,1)
fn horizontal(@builtin(global_invocation_id) id:vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32){
    ieee_lane = ieee_lid;
    let x=id.x+p.x;let y=id.y+p.y;if x>=g.w||y>=g.h{return;}
    let lo=u32(max(0,i32(x)-2));let hi=min(x+2u,g.w-1u);
    var sum=vec4<f32>(0.0);
    for(var k=0u;k<5u;k++){if lo+k<=hi{sum=a(sum,mask[y*g.w+lo+k]);}}
    aux[y*g.w+x]=m(sum,ieee_div(1.0,f32(hi-lo+1u)));
}
// Each column carries the reference running sum across bounded 64-row chunks.
@compute @workgroup_size(32,1,1)
fn vertical(@builtin(global_invocation_id) id:vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32){
    ieee_lane = ieee_lid;
    let x=id.x+p.x;if x>=g.w{return;}
    var sum=vec4<f32>(0.0);
    if p.y==0u {for(var k=0u;k<2u;k++){if k<g.h{sum=a(sum,aux[k*g.w+x]);}}}
    else{sum=rgb[g.w*g.h+x];}
    for(var k=0u;k<64u;k++){
        let y=p.y+k;if y>=g.h{break;}
        if y>2u{sum=s(sum,aux[(y-3u)*g.w+x]);}
        if y+2u<g.h{sum=a(sum,aux[(y+2u)*g.w+x]);}
        let hits=min(y+2u,g.h-1u)-u32(max(0,i32(y)-2))+1u;
        mask[y*g.w+x]=m(sum,ieee_div(1.0,f32(hits)));
    }
    rgb[g.w*g.h+x]=sum;
}
fn blend(v00:vec4<f32>,v01:vec4<f32>,v10:vec4<f32>,v11:vec4<f32>,xx:f32,yy:f32,xn:u32,yn:u32)->vec4<f32>{
    let dx=ieee_sub(f32(xn),xx);let ex=ieee_sub(ieee_add(xx,1.0),f32(xn));let dy=ieee_sub(f32(yn),yy);let ey=ieee_sub(ieee_add(yy,1.0),f32(yn));
    return a(m(a(m(v10,dx),m(v11,ex)),ey),m(a(m(v00,dx),m(v01,ex)),dy));
}
@compute @workgroup_size(32,1,1)
fn downsample(@builtin(global_invocation_id) id:vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32){
    ieee_lane = ieee_lid;
    let x=id.x+p.x;let y=id.y+p.y;if x>=g.dw||y>=g.dh{return;}
    let xx=ieee_mul(f32(x),g.down.x);let yy=ieee_mul(f32(y),g.down.y);
    let xp=min(u32(xx),g.w-1u);let xn=min(u32(xx)+1u,g.w-1u);
    let yp=min(u32(yy),g.h-1u);let yn=min(u32(yy)+1u,g.h-1u);
    let i=yp*g.w+xp;let j=yp*g.w+xn;let k=yn*g.w+xp;let l=yn*g.w+xn;
    if p.flag==0u{aux[y*g.dw+x]=blend(rgb[i],rgb[j],rgb[k],rgb[l],xx,yy,xn,yn);}
    else{aux[y*g.dw+x]=blend(mask[i],mask[j],mask[k],mask[l],xx,yy,xn,yn);}
}
@compute @workgroup_size(32,1,1)
fn remosaic(@builtin(global_invocation_id) id:vec3<u32>, @builtin(local_invocation_index) ieee_lid: u32){
    ieee_lane = ieee_lid;
    let x=id.x+p.x;let y=id.y+p.y;if x>=p.width||y>=p.height{return;}
    let ox=x+g.ox;let oy=y+g.oy;let dst=y*p.width+x;
    if ox>=g.w||oy>=g.h{out[dst]=0.0;return;}
    let xx=ieee_mul(f32(ox),g.up.x);let yy=ieee_mul(f32(oy),g.up.y);
    let xp=min(u32(xx),g.dw-1u);let xn=min(u32(xx)+1u,g.dw-1u);
    let yp=min(u32(yy),g.dh-1u);let yn=min(u32(yy)+1u,g.dh-1u);
    let v=blend(rgb[yp*g.dw+xp],rgb[yp*g.dw+xn],rgb[yn*g.dw+xp],rgb[yn*g.dw+xn],xx,yy,xn,yn);
    let c=fc(ox,oy);let pos=oy*g.w+ox;let alpha=clamp(mask[pos].w,0.0,1.0);
    let val=max(ieee_mul(lane(v,c),lane(g.wb,c)),0.0);
    out[dst]=ieee_add(ieee_mul(alpha,val),ieee_mul(1.0-alpha,raw[pos]));
}
