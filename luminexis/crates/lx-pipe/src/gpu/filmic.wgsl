// Filmic rgb pointwise stage, following filmicrgb.c:936-1024,1391-2004
// and the CPU port's emitted operation order.
struct Params {
    width: u32, height: u32, stride: u32, version: u32,
    method: u32, toe: u32, shoulder: u32, lutsize: u32,
    grey: f32, black: f32, range: f32, saturation: f32,
    power: f32, sigma_toe: f32, sigma_shoulder: f32, inv_range_packed: f32,
    inv_grey: f32, inv_range: f32, norm_min: f32, norm_max: f32,
    display_black: f32, display_white: f32, latitude_min: f32, latitude_max: f32,
    sat2: f32, export_profile: u32, log_base: u32, log_count: u32,
    pow_base: u32, pow_count: u32, padding0: u32, padding1: u32,
    m1: vec4<f32>, m2: vec4<f32>, m3: vec4<f32>, m4: vec4<f32>, m5: vec4<f32>,
    luma: vec4<f32>, trc_coeff: array<vec4<f32>, 3>,
    input_matrix: mat4x4<f32>, output_matrix: mat4x4<f32>,
    gamut_input: mat4x4<f32>, gamut_output: mat4x4<f32>, gamut_rows: mat4x4<f32>,
}
@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> dst: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> p: Params;
@group(0) @binding(3) var<storage, read> trc: array<f32>;
var<workgroup> round_bits: array<atomic<u32>, 768>;
var<private> lane: u32;
fn pin(x:f32)->f32 {
    atomicStore(&round_bits[lane],bitcast<u32>(x));
    return bitcast<f32>(atomicLoad(&round_bits[lane]));
}
fn pin3(x:vec3<f32>)->vec3<f32> {
    atomicStore(&round_bits[lane],bitcast<u32>(x.x));
    atomicStore(&round_bits[lane+256u],bitcast<u32>(x.y));
    atomicStore(&round_bits[lane+512u],bitcast<u32>(x.z));
    return vec3<f32>(bitcast<f32>(atomicLoad(&round_bits[lane])),bitcast<f32>(atomicLoad(&round_bits[lane+256u])),bitcast<f32>(atomicLoad(&round_bits[lane+512u])));
}
fn rcp(x:f32)->f32 {
    let b=bitcast<u32>(x);
    let e=i32((b>>23u)&255u);
    let idx=(b&0x7fffffu)>>12u;
    let r=bitcast<f32>(bitcast<u32>(trc[idx])|(u32(253-e)<<23u)|(b&0x80000000u));
    return sub(add(r,r),mul(mul(x,r),r));
}
// Enabled only for the validated SPIR-V variant decorated NoContraction.
const native_rounding = false;
const norm_floor = 0.0000152587890625;
const largest = 3.402823466e38;
fn mul(a:f32,b:f32)->f32 {if native_rounding {return a*b;} return pin(a*b);}
fn add(a:f32,b:f32)->f32 {if native_rounding {return a+b;} return pin(a+b);}
fn sub(a:f32,b:f32)->f32 {if native_rounding {return a-b;} return pin(a-b);}
fn div(a:f32,b:f32)->f32 {
    if native_rounding {return div_corrected(a,b);}
    return pin(div_corrected(a,b));
}
fn div_corrected(a:f32,b:f32)->f32 {
    let r=1.0/b;
    let q=a*r;
    // The fused residual corrects the reciprocal's rounding error.
    if abs(q)<1.17549435e-38 || abs(q)>3.402823466e38 || !(abs(r)>=1.17549435e-38 && abs(r)<=3.402823466e38) {
        return pin(a/b);
    }
    return fma(fma(-q,b,a),r,q);
}
fn filmic_split(a: f32) -> vec2<f32> {
    let c = pin(4097.0 * a);
    let hi = pin(c - pin(c - a));
    return vec2<f32>(hi, pin(a - hi));
}
fn filmic_two_prod(a: f32, b: f32) -> vec2<f32> {
    let p = pin(a * b);
    let as_ = filmic_split(a);
    let bs = filmic_split(b);
    var t = pin(-p + pin(as_.x * bs.x));
    t = pin(t + pin(as_.x * bs.y));
    t = pin(t + pin(as_.y * bs.x));
    return vec2<f32>(p, pin(t + pin(as_.y * bs.y)));
}
fn filmic_two_sum(a: f32, b: f32) -> vec2<f32> {
    let s = pin(a + b);
    let bb = pin(s - a);
    return vec2<f32>(s, pin(pin(a - pin(s - bb)) + pin(b - bb)));
}
fn filmic_df_add(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let s = filmic_two_sum(a.x, b.x);
    return filmic_two_sum(s.x, pin(pin(s.y + a.y) + b.y));
}
fn filmic_df_mul(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let p = filmic_two_prod(a.x, b.x);
    return filmic_two_sum(p.x, pin(pin(p.y + pin(a.x * b.y)) + pin(a.y * b.x)));
}
fn filmic_df_from(x: f32) -> vec2<f32> { return vec2<f32>(x, 0.0); }
fn filmic_df_pair(hi: f32, lo: f32) -> vec2<f32> { return vec2<f32>(hi, lo); }
fn filmic_df_to(a: vec2<f32>) -> f32 { return pin(a.x + a.y); }
fn filmic_df_mul_f(a: vec2<f32>, b: f32) -> vec2<f32> {
    return filmic_df_mul(a, filmic_df_from(b));
}
fn filmic_df_div(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let q1 = div_corrected(a.x, b.x);
    let r = filmic_df_add(a, filmic_df_mul_f(b, -q1));
    let q2 = div_corrected(r.x, b.x);
    return filmic_two_sum(q1, q2);
}
fn filmic_df_sqrt64(a: vec2<f32>) -> vec2<f32> {
    if a.x <= 0.0 { return filmic_df_from(a.x); }
    var y = filmic_df_from(sqrt(a.x));
    y = filmic_df_mul_f(filmic_df_add(y, filmic_df_div(a, y)), 0.5);
    y = filmic_df_mul_f(filmic_df_add(y, filmic_df_div(a, y)), 0.5);
    return y;
}
fn filmic_sqrt(x: f32) -> f32 {
    if native_rounding { return sqrt(x); }
    if x <= 0.0 { return x; }
    // df64 Newton rounded to f32 matches CPU sqrtss on DX12.
    return filmic_df_to(filmic_df_sqrt64(filmic_df_from(x)));
}
fn mx(a: f32,b: f32)->f32 { return select(b,a,a>b); }
fn mn(a: f32,b: f32)->f32 { return select(b,a,a<b); }
fn clip(x:f32)->f32 { if (bitcast<u32>(x)&0x7fffffffu)>0x7f800000u {return 0.0;} return mn(mx(x,0.0),1.0); }
fn max3(x:vec3<f32>)->f32 { return mx(mx(x.x,x.y),x.z); }
fn min3(x:vec3<f32>)->f32 { return mn(mn(x.x,x.y),x.z); }
fn sum3(x:vec3<f32>)->f32 { return add(add(x.x,x.y),x.z); }
fn vector_pow(x:f32)->f32 {
    let bits=bitcast<u32>(x);
    let m=bitcast<f32>((bits & 0x007fffffu)|0x3f800000u);
    let e=f32(i32((bits & 0x7f800000u)>>23u)-127);
        var l=sub(mul(0.0596515482674575,m),0.465725644288845);
    l=add(mul(l,m),1.48116647521213);
    l=sub(mul(l,m),2.52074962577807);
    l=add(mul(l,m),2.88827045481648);
    l=add(mul(l,sub(m,1.0)),e);
    let v=clamp(mul(l,p.power),-126.99999,129.0);
    let i=round(v-0.5);
    let f=v-i;
        var ef=add(mul(0.013534167,f),0.052011464);
    ef=add(mul(ef,f),0.24144275);
    ef=add(mul(ef,f),0.69300383);
    ef=add(mul(ef,f),1.0000026);
    return bitcast<f32>(u32(127+i32(i))<<23u)*ef;
}
fn linearize(x:f32,c:u32)->f32 {
    if p.lutsize==0u { return x; }
    let offset=2048u+c*p.lutsize;
    if trc[offset]<0.0 { return x; }
    if x<1.0 {
        let ft=clamp(x*f32(p.lutsize-1u),0.0,f32(p.lutsize-1u));
        let i=u32(min(ft,f32(p.lutsize-2u)));
        return trc[offset+i]*(f32(i)+(1.0-ft))+trc[offset+i+1u]*(ft-f32(i));
    }
    let co=p.trc_coeff[c];
    return co.y*pow(x*co.x,co.z);
}
fn luminance(x:vec3<f32>)->f32 {
    return sum3(vec3<f32>(linearize(x.x,0u),linearize(x.y,1u),linearize(x.z,2u))*p.luma.xyz);
}
fn norm(x:vec3<f32>, method:u32)->f32 {
    switch method {
        case 1u: {return max3(x);}
        case 3u: {let a=abs(x); let s=a*a; return sum3(s*a)/max(sum3(s),1e-12);}
        case 4u: {return sqrt(sum3(x*x));}
        case 5u: {return sqrt(sum3(x*x))*0.5773502691896258;}
        default: {return luminance(x);}
    }
}
fn spline_channel(x:f32, channel:u32)->f32 {
    var c=2u;
    var kind=0u;
    var xi=0.0;
    if x<p.latitude_min {c=0u;kind=p.toe;xi=p.latitude_min-x;}
    else if x>p.latitude_max {c=1u;kind=p.shoulder;xi=x-p.latitude_max;}
    else {return add(p.m1.z,mul(x,p.m2.z));}
    if kind==2u {
        let rat=xi*(pin(xi*p.m2[c])+1.0);
        var delta=div(pin(p.m1[c]*rat),rat+p.m3[c]);
        if c==0u && p.shoulder==0u && channel<2u {delta=pin(p.m1[c]*rat)*rcp(rat+p.m3[c]);}
        return p.m4[c]+select(delta,-delta,c==0u);
    }
    var tail=p.m4[c];
    if kind==0u {tail=add(tail,mul(x,p.m5[c]));}
    return add(p.m1[c],mul(x,add(p.m2[c],mul(x,add(p.m3[c],mul(x,tail))))));
}
// Scalar UCRT log2f approximation using f64 range reduction and a small
// log1p series. Sensitive shoulder inputs use exact CRT samples.
fn spline(x:f32)->f32 {return spline_channel(x,3u);}
fn log64(x:f32)->vec2<f32> {
    let b=bitcast<u32>(x);
    if (b&0x7fffffffu)==0u {return filmic_df_from(bitcast<f32>(0xff800000u));}
    if (b&0x80000000u)!=0u || (b&0x7fffffffu)>0x7f800000u {return filmic_df_from(bitcast<f32>(0x7fc00000u));}
    if b==0x7f800000u {return filmic_df_from(x); }
    let e=i32((b>>23u)&255u)-127;
    let f=bitcast<f32>((b&0x7fffffu)|0x3f800000u);
    // Reduce the mantissa using 128 exact binary anchors. The table holds
    // double-precision log2(anchor) and 1/anchor as pairs of f32 values.
    let j=(b&0x7fffffu)>>16u;
    let offset=2048u+3u*p.lutsize+p.padding1+p.pow_count+4u*j;
    let anchor=1.0+f32(j)*0.0078125;
    let base=vec2<f32>(trc[offset], trc[offset+1u]);
    let inv=vec2<f32>(trc[offset+2u], trc[offset+3u]);
    let r=filmic_df_mul(filmic_df_add(filmic_df_from(f), filmic_df_from(-anchor)), inv);
    // log1p Taylor series, 0 <= r < 1/128. Degree seven bounds
    // the omitted term by (1/128)^8 / 8.
    var q=filmic_df_pair(0.1428571492433548, -6.38621200366174e-09);
    q=filmic_df_add(filmic_df_pair(-0.1666666716337204, 4.967053879312289e-09), filmic_df_mul(r,q));
    q=filmic_df_add(filmic_df_pair(0.20000000298023224, -2.9802322831784522e-09), filmic_df_mul(r,q));
    q=filmic_df_add(filmic_df_pair(-0.25, 0.0), filmic_df_mul(r,q));
    q=filmic_df_add(filmic_df_pair(0.3333333432674408, -9.934107758624577e-09), filmic_df_mul(r,q));
    q=filmic_df_add(filmic_df_pair(-0.5, 0.0), filmic_df_mul(r,q));
    q=filmic_df_add(filmic_df_pair(1.0, 0.0), filmic_df_mul(r,q));
    let rq=filmic_df_mul(r,q);
    return filmic_df_add(filmic_df_add(filmic_df_from(f32(e)), base), filmic_df_mul(rq, filmic_df_pair(1.4426950216293335, 1.925963033500011e-08)));
}
fn log_matched(x:f32)->f32 {
    let b=bitcast<u32>(x);
    if b>=p.log_base && b-p.log_base<p.log_count {
        return trc[2048u+3u*p.lutsize+p.padding0+b-p.log_base];
    }
    return filmic_df_to(log64(x));
}
fn scalar_pow(x:f32,y:f32)->f32 {
    let bits=bitcast<u32>(x);
    if y==p.power && bits>=p.pow_base && bits-p.pow_base<p.pow_count {
        return trc[2048u+3u*p.lutsize+p.padding1+bits-p.pow_base];
    }
    if x==0.0 {return select(0.0,1.0,y==0.0);}
    if y==1.0 {return x;}
        let v=filmic_df_mul(log64(x), filmic_df_from(y));
    let n=i32(floor(filmic_df_to(v)));
    if n< -126 {return 0.0;}
    if n>127 {return bitcast<f32>(0x7f800000u);}
    let r=filmic_df_mul(filmic_df_add(v, filmic_df_from(-f32(n))), filmic_df_pair(0.6931471824645996, -1.9046542121259336e-09));
    // Horner evaluation of the same degree-16 exponential series,
    // with reciprocal factorials folded to avoid per-pixel f64 division.
    var total=filmic_df_pair(4.7794772561329454e-14, 7.62544404448643e-22);
    total=filmic_df_add(filmic_df_pair(7.647163609812713e-13, 1.2200710471178288e-20), filmic_df_mul(r,total));
    total=filmic_df_add(filmic_df_pair(1.147074536050896e-11, 2.372207689231238e-19), filmic_df_mul(r,total));
    total=filmic_df_add(filmic_df_pair(1.6059044372074283e-10, -5.352526511562726e-18), filmic_df_mul(r,total));
    total=filmic_df_add(filmic_df_pair(2.0876755879584152e-09, 1.1082839809204342e-16), filmic_df_mul(r,total));
    total=filmic_df_add(filmic_df_pair(2.5052107943679403e-08, 4.4176230446483665e-16), filmic_df_mul(r,total));
    total=filmic_df_add(filmic_df_pair(2.755731998149713e-07, -7.575112209051195e-15), filmic_df_mul(r,total));
    total=filmic_df_add(filmic_df_pair(2.7557318844628753e-06, 3.793571224297229e-14), filmic_df_mul(r,total));
    total=filmic_df_add(filmic_df_pair(2.4801587642286904e-05, -3.40699609366682e-13), filmic_df_mul(r,total));
    total=filmic_df_add(filmic_df_pair(0.00019841270113829523, -2.725596874933456e-12), filmic_df_mul(r,total));
    total=filmic_df_add(filmic_df_pair(0.0013888889225199819, -3.3631094437103215e-11), filmic_df_mul(r,total));
    total=filmic_df_add(filmic_df_pair(0.008333333767950535, -4.34617203337595e-10), filmic_df_mul(r,total));
    total=filmic_df_add(filmic_df_pair(0.0416666679084301, -1.2417634698280722e-09), filmic_df_mul(r,total));
    total=filmic_df_add(filmic_df_pair(0.1666666716337204, -4.967053879312289e-09), filmic_df_mul(r,total));
    total=filmic_df_add(filmic_df_pair(0.5, 0.0), filmic_df_mul(r,total));
    total=filmic_df_add(filmic_df_pair(1.0, 0.0), filmic_df_mul(r,total));
    total=filmic_df_add(filmic_df_pair(1.0, 0.0), filmic_df_mul(r,total));
    return filmic_df_to(filmic_df_mul(total, filmic_df_from(bitcast<f32>(u32(n+127)<<23u))));
}
fn logmap(x:f32)->f32 {
    if !(x>0.0) {return 0.0;}
    return clip(mul(sub(log_matched(mul(x,p.inv_grey)),p.black),p.inv_range));
}
fn lognorm(x:f32)->f32 {
    return clip(div(log_matched(div(x,p.grey))-p.black,p.range));
}
fn desaturate(x:f32)->f32 {
    let r=1.0-x;
    if p.version==0u {
        return 1.0-clip((exp((-0.5*x)*x/p.sigma_toe)+exp((-0.5*r)*r/p.sigma_shoulder))/p.saturation);
    }
    return (1.0-(exp(-(x*x)/p.sigma_toe*p.sat2)+exp(-(r*r)/p.sigma_shoulder*p.sat2)))*p.saturation;
}
fn legacy(x:vec3<f32>)->vec3<f32> {
    if p.method==0u {
        var t=vec3<f32>(logmap(x.x),logmap(x.y),logmap(x.z));
        var lum=luminance(t);
        if p.version==0u {
            let raw=vec3<f32>(log_matched(max(x.x,norm_floor)*p.inv_grey),log_matched(max(x.y,norm_floor)*p.inv_grey),log_matched(max(x.z,norm_floor)*p.inv_grey))-p.black;
            t=clamp(raw*vec3<f32>(p.inv_range_packed,p.inv_range_packed,p.inv_range),vec3<f32>(norm_floor),vec3<f32>(1.0));
            lum=luminance(t);
            if p.lutsize==0u {
                let red=clamp(raw.x*p.inv_range,norm_floor,1.0);
                lum=(p.luma.x*red+p.luma.z*t.z)+p.luma.y*t.y;
            }
        }
        let sat=desaturate(lum);
        t=vec3<f32>(lum)+sat*(t-lum);
        return vec3<f32>(vector_pow(clip(spline_channel(t.x,0u))),vector_pow(clip(spline_channel(t.y,1u))),vector_pow(clip(spline_channel(t.z,2u))));
    }
    var n=mx(norm(x,p.method),norm_floor);
    var ratios=x*(div(1.0,n));
    ratios-=min(min3(ratios),0.0);
    n=lognorm(n);
    if p.version==0u {
        n=max(n,norm_floor);
        ratios*=n;
        let lum=luminance(ratios);
        ratios=(vec3<f32>(lum)+desaturate(n)*(ratios-lum))*(div(1.0,n));
        return ratios*scalar_pow(clip(spline(n)),p.power);
    }
    let sat=desaturate(n);
    n=scalar_pow(clip(spline(n)),p.power);
    ratios=max(ratios+(1.0-ratios)*(1.0-sat),vec3<f32>(0.0));
    if p.version==2u {n/=mx(norm(ratios,p.method),norm_floor);}
    var out=ratios*n;
    let peak=max3(out);
    if peak>1.0 {out=clamp(max(ratios+(1.0-peak),vec3<f32>(0.0))*n,vec3<f32>(0.0),vec3<f32>(1.0));}
    return out;
}
fn apply(m:mat4x4<f32>,x:vec3<f32>)->vec3<f32> {return vec3<f32>(add(add(mul(m[0].x,x.x),mul(m[1].x,x.y)),mul(m[2].x,x.z)),add(add(mul(m[0].y,x.x),mul(m[1].y,x.y)),mul(m[2].y,x.z)),add(add(mul(m[0].z,x.x),mul(m[1].z,x.y)),mul(m[2].z,x.z)));}
fn y_of(l:vec3<f32>)->f32 {return add(mul(0.68990272,l.x),mul(0.34832189,l.y));}
fn to_ych_impl(x:vec3<f32>,m:mat4x4<f32>,scalar:bool)->vec4<f32> {
    let l=apply(m,x);
    let a=sum3(l);
    var n=vec3<f32>(0.0);
    if a!=0.0 && a==a {n=l*(div(1.0,a));}
    let r=sub(add(sub(mul(1.08771930,n.x),mul(0.66666667,n.y)),mul(0.02061856,n.z)),0.21902143);
    let g=sub(sub(add(mul(-0.0877193,n.x),mul(1.66666667,n.y)),mul(0.05154639,n.z)),0.54371398);
    let c=filmic_sqrt(add(mul(g,g),mul(r,r)));
    var h=vec2<f32>(1.0,0.0);
    if c>0.0 {h=select(vec2<f32>(r,g)*rcp(c),vec2<f32>(div(r,c),div(g,c)),scalar);}
    return vec4<f32>(y_of(l),c,h);
}
fn to_ych(x:vec3<f32>,m:mat4x4<f32>)->vec4<f32> {return to_ych_impl(x,m,false);}
fn from_ych(x:vec4<f32>,m:mat4x4<f32>)->vec3<f32> {
    let r=add(mul(x.y,x.z),0.21902143);
    let g=add(mul(x.y,x.w),0.54371398);
    let b=sub(1.0,add(r,g));
    let l=vec3<f32>(add(mul(0.95,r),mul(0.38,g)),add(add(mul(0.05,r),mul(0.62,g)),mul(0.03,b)),mul(0.97,b));
    let d=y_of(l);
    return apply(m,l*select(div(x.x,d),0.0,d==0.0));
}
fn denom(co:vec3<f32>,h:vec2<f32>)->f32 {
    return sub(add(mul(co.x,add(mul(0.979381443298969,h.x),mul(0.391752577319588,h.y))),mul(co.y,add(mul(0.0206185567010309,h.x),mul(0.608247422680412,h.y)))),mul(co.z,add(h.x,h.y)));
}
fn weighted(co:vec3<f32>)->f32 {return add(add(mul(0.856492345150334,co.y),mul(0.554995960637719,co.z)),co.x);}
fn white_raw(co:vec3<f32>,y:f32,h:vec2<f32>)->f32 {
    let d=denom(co,h);
    let t=mul(p.display_white,add(mul(0.68285981628866,h.x),mul(0.482137060515464,h.y)));
    if d==0.0 || y<=div(t,d) {return largest;}
    return div(mul(-0.427506877216495,sub(mul(y,weighted(co)),mul(0.988237752433297,p.display_white))),sub(mul(y,d),t));
}
fn chroma_limit(co:vec3<f32>,y:f32,h:vec2<f32>)->f32 {
    let max_y=1.05785528*p.display_white;
    let dy=max(max_y-y,0.0);
    var w=white_raw(co,y,h);
    if dy<0.001 {w=mul(div(mul(dy,999.99993896484375),max_y),white_raw(co,mul(0.999,max_y),h));}
    let d=denom(co,h);
    var b=largest;
    if d!=0.0 {b=div(mul(-0.427506877216495,weighted(co)),d);}
    return min(select(largest,w,w>=0.0),select(largest,b,b>=0.0));
}
fn gamut(orig:vec4<f32>,mapped:vec4<f32>,sat:f32,scalar_hue:vec2<f32>)->vec3<f32> {
    var f=vec4<f32>(clamp(mapped.x,1.05785528*p.display_black,1.05785528*p.display_white),mapped.y,orig.zw);
    let oc=mul(orig.x,orig.y);
    var fc=mul(f.x,f.y);
    if f.x>orig.x && oc<fc {fc=mul(add(oc,fc),0.5);}
    else if (sat>0.0 && oc>fc)||sat<0.0 {fc=add(fc,mul(sat,sub(oc,fc)));}
    f.y=mx(div(fc,f.x),0.0);
    let rg=vec2<f32>(mul(f.y,scalar_hue.x),mul(f.y,scalar_hue.y));
    if rg.x< -0.21902143 {f.y=mn(div(-0.21902143,f.z),f.y);}
    if rg.y< -0.54371398 {f.y=mn(div(-0.54371398,f.w),f.y);}
    if rg.x+rg.y>0.23726457357406616 {f.y=mn(div(0.23726457357406616,add(scalar_hue.x,scalar_hue.y)),f.y);}
    var bright=from_ych(f,p.gamut_output);
    bright+=mx(-min3(bright),0.0);
    f.x=clamp(mul(add(f.x,y_of(apply(p.gamut_input,bright))),0.5),1.05785528*p.display_black,1.05785528*p.display_white);
    for(var i=0u;i<3u;i++){f.y=mn(f.y,chroma_limit(p.gamut_rows[i].xyz,f.x,f.zw));}
    var out=from_ych(f,p.gamut_output);
    out=vec3<f32>(mn(mx(out.x,0.0),p.display_white),mn(mx(out.y,0.0),p.display_white),mn(mx(out.z,0.0),p.display_white));
    if p.export_profile!=0u {out=apply(p.output_matrix,apply(p.gamut_input,out));}
    return out;
}
fn naive(x:vec3<f32>)->vec3<f32> {
    let t=vec3<f32>(logmap(x.x),logmap(x.y),logmap(x.z));
    return vec3<f32>(vector_pow(clamp(spline_channel(t.x,0u),0.0,p.display_white)),vector_pow(clamp(spline_channel(t.y,1u),0.0,p.display_white)),vector_pow(clamp(spline_channel(t.z,2u),0.0,p.display_white)));
}
fn norm_map(x:vec3<f32>,method:u32)->vec3<f32> {
    let n=mn(mx(norm(x,method),p.norm_min),p.norm_max);
    let mapped=spline(lognorm(n));
    let bounded=select(clamp(mapped,p.display_black,p.display_white),p.display_white,(bitcast<u32>(mapped)&0x7fffffffu)>0x7f800000u);
    let scale=scalar_pow(bounded,p.power); let inv=div(1.0,n); return vec3<f32>(mul(mul(x.x,inv),scale),mul(mul(x.y,inv),scale),mul(mul(x.z,inv),scale));
}
fn modern(x:vec3<f32>)->vec3<f32> {
    // The CPU unordered hue branch fixes hue to (1,0). Nonfinite RGB then
    // resolves at the gamut clamp to black, white, or zero for NaN input.
    let bits=bitcast<vec3<u32>>(x);
    let mags=bits&vec3<u32>(0x7fffffffu);
    if any(mags>vec3<u32>(0x7f800000u)) {return vec3<f32>(0.0);}
    if any(mags==vec3<u32>(0x7f800000u)) {
        let y=select(p.display_black,p.display_white,any(bits==vec3<u32>(0x7f800000u)));
        var rgb=clamp(from_ych(vec4<f32>(1.05785528*y,0.0,1.0,0.0),p.gamut_output),vec3<f32>(0.0),vec3<f32>(p.display_white));
        if p.export_profile!=0u {rgb=apply(p.output_matrix,apply(p.gamut_input,rgb));}
        return rgb;
    }
    // With zero source grey, norm ratios have an unordered lane whenever a channel is zero. The CPU gamut RGB clamp maps those lanes to zero.
    if p.grey == 0.0 && (x.x == 0.0 || x.y == 0.0 || x.z == 0.0) {return vec3<f32>(0.0);}

    var mapped=vec3<f32>(0.0);
    var sat=p.saturation;
    if p.version==4u {let a=norm_map(x,1u); let b=naive(x); let ca=add(0.5,sat); let cb=sub(0.5,sat); mapped=vec3<f32>(add(mul(ca,a.x),mul(cb,b.x)),add(mul(ca,a.y),mul(cb,b.y)),add(mul(ca,a.z),mul(cb,b.z)));sat=0.0;}
    else if p.method==0u {mapped=naive(x);}
    else {mapped=norm_map(x,p.method);}
    let orig=to_ych(x,p.input_matrix);
    var fin=to_ych(mapped,p.input_matrix);
    if p.version==4u || p.method==0u {fin.y=mn(orig.y,fin.y);}
    return gamut(orig,fin,sat,to_ych_impl(x,p.input_matrix,true).zw);
}
@compute @workgroup_size(16,16)
fn legacy_cs(@builtin(global_invocation_id) id:vec3<u32>) {
    if id.x>=p.width || id.y>=p.height {return;}
    lane=(id.y%16u)*16u+id.x%16u;
    let i=id.y*p.stride+id.x;
    let x=src[i];
    dst[i]=vec4<f32>(legacy(x.xyz),x.w);
}
@compute @workgroup_size(16,16)
fn modern_cs(@builtin(global_invocation_id) id:vec3<u32>) {
    if id.x>=p.width || id.y>=p.height {return;}
    lane=(id.y%16u)*16u+id.x%16u;
    let i=id.y*p.stride+id.x;
    let x=src[i];
    dst[i]=vec4<f32>(modern(x.xyz),x.w);
}
