// Filmic highlight reconstruction. Structure: darktable 5.6.2 filmic.cl
// 1035-1223; CPU order: lx-op-filmicrgb/pixels.rs 207-858.
struct ReconParams {
    width:u32, height:u32, stride:u32, step:u32,
    level:u32, scales:u32, variant:u32, distribution:u32,
    normalize:f32, feather:f32, noise:f32, gamma:f32,
    gamma_comp:f32, beta:f32, beta_comp:f32, delta:f32,
}
@group(0) @binding(0) var<storage,read> a:array<vec4<f32>>;
@group(0) @binding(1) var<storage,read> b:array<vec4<f32>>;
@group(0) @binding(2) var<storage,read> c:array<vec4<f32>>;
@group(0) @binding(3) var<storage,read_write> out:array<vec4<f32>>;
@group(0) @binding(4) var<storage,read_write> mask:array<f32>;
@group(0) @binding(5) var<storage,read_write> norms:array<f32>;
@group(0) @binding(6) var<storage,read_write> count:atomic<u32>;
@group(0) @binding(7) var<storage,read> p:ReconParams;
@group(0) @binding(8) var<storage,read> math_table:array<f32>;
const random_size=16777216u;
// Enabled only for the validated SPIR-V variant decorated NoContraction.
const native_rounding = false;
var<workgroup> local_count:atomic<u32>;
fn outside(id:vec3<u32>)->bool {return id.x>=p.width || id.y>=p.height;}
fn index(id:vec3<u32>)->u32 {return id.y*p.stride+id.x;}
fn recover()->bool {return atomicLoad(&count)>9u;}
var<workgroup> recon_round: array<atomic<u32>, 256>;
var<private> recon_lane: u32;
fn recon_pin(v: f32) -> f32 {
    if native_rounding { return v; }
    let i = recon_lane & 255u;
    atomicStore(&recon_round[i], bitcast<u32>(v));
    return bitcast<f32>(atomicLoad(&recon_round[i]));
}
fn add(a0:f32,b0:f32)->f32 {if native_rounding {return a0+b0;} return ieee_add(a0,b0);}
fn mul(a0:f32,b0:f32)->f32 {if native_rounding {return a0*b0;} return ieee_mul(a0,b0);}
fn div(a0:f32,b0:f32)->f32 {
    if native_rounding { return a0 / b0; }
    return ieee_div(a0, b0);
}
fn add4(a0:vec4<f32>,b0:vec4<f32>)->vec4<f32> {if native_rounding {return a0+b0;} return vec4<f32>(ieee_add(a0.x,b0.x), ieee_add(a0.y,b0.y), ieee_add(a0.z,b0.z), ieee_add(a0.w,b0.w));}
fn mul4(a0:vec4<f32>,b0:vec4<f32>)->vec4<f32> {if native_rounding {return a0*b0;} return vec4<f32>(ieee_mul(a0.x,b0.x), ieee_mul(a0.y,b0.y), ieee_mul(a0.z,b0.z), ieee_mul(a0.w,b0.w));}
fn scale4(a0:vec4<f32>,b0:f32)->vec4<f32> {return mul4(a0,vec4<f32>(b0));}
fn sum3(x:vec3<f32>)->f32 {return add(add(x.x,x.y),x.z);}
fn recon_sqrt(x:f32)->f32 {
    if native_rounding { return sqrt(x); }
    if x<=0.0 {return x;}
    // df64 sqrt rounded to f32 is correctly rounded, matching CPU sqrtss.
    return df_to_f32(df_sqrt64(df_from(x)));
}
fn recon_exp2(x:f32)->f32 {
    if native_rounding { return exp2(x); }
    if x != x { return x; }
    if x >= 128.0 { return bitcast<f32>(0x7f800000u); }
    if x <= -150.0 { return 0.0; }
    // exp2(x) = exp(x * ln2). ln2 is the df64 pair used by the UCRT pow twin.
    let y = df_to_f32(df_mul(df_from(x), vec2<f32>(0.6931471824645996, -1.9046542121259336e-09)));
    return ucrt_exp(y);
}
fn norm(x:vec3<f32>)->f32 {
    let sum=add(add(mul(x.x,x.x),mul(x.y,x.y)),mul(x.z,x.z));
    return recon_sqrt(sum);
}
@compute @workgroup_size(16,16)
fn clipped_mask(@builtin(global_invocation_id) id:vec3<u32>, @builtin(local_invocation_index) lane:u32) {
    recon_lane = lane;
    ieee_lane = lane;
    if lane==0u {atomicStore(&local_count,0u);}
    workgroupBarrier();
    if !outside(id) {
        let i=index(id);
        let arg=add(mul(-norm(a[i].xyz),p.normalize),p.feather);
        let scaled=arg*1048576.0;
        if arg<= -24.0 {mask[i]=1.0;}
        else if arg<=16.0 && scaled==round(scaled) {
            // The f32 spacing on [-24,-16) is 2^-19; odd 2^-20 grid
            // indices are impossible. The remaining interval uses 2^-20.
            let k=i32(scaled);
            let offset=select(4194304u+u32(k+16777216),u32(k+25165824)/2u,arg< -16.0);
            mask[i]=math_table[3u*random_size+offset];
        } else {mask[i]=div(1.0,add(1.0,recon_exp2(arg)));}
        if arg<4.0 {atomicAdd(&local_count,1u);}
    }
    workgroupBarrier();
    if lane==0u {atomicAdd(&count,atomicLoad(&local_count));}
}
// 64-bit multiply modulo 2^64 using WGSL u32 limbs. Splitmix is seeded
// with ROI-local coordinates and the same constants as the CPU port.
fn mul_hi(a0:u32,b0:u32)->u32 {
    let al=a0&65535u; let ah=a0>>16u;
    let bl=b0&65535u; let bh=b0>>16u;
    let w0=al*bl;
    let t=ah*bl+(w0>>16u);
    let w1=(t&65535u)+al*bh;
    return ah*bh+(t>>16u)+(w1>>16u);
}
fn mul64(a0:vec2<u32>,b0:vec2<u32>)->vec2<u32> {
    return vec2<u32>(a0.x*b0.x,mul_hi(a0.x,b0.x)+a0.x*b0.y+a0.y*b0.x);
}
fn splitmix(seed:u32)->u32 {
    var r=mul64(vec2<u32>(seed,0u),vec2<u32>(0x799705f5u,0x62a9d9edu));
    r=r^vec2<u32>((r.x>>28u)|(r.y<<4u),r.y>>28u);
    return mul64(r,vec2<u32>(0xc88c35b3u,0xcb24d0a5u)).y;
}
fn random(state:ptr<function,vec4<u32>>)->f32 {
    var s=*state;
    let result=s.x+s.w;
    let t=s.y<<9u;
    s.z^=s.x; s.w^=s.y; s.y^=s.z; s.x^=s.w; s.z^=t;
    s.w=(s.w<<11u)|(s.w>>21u);
    *state=s;
    return f32(result>>8u)*0.000000059604644775390625;
}
fn noise(mu:vec4<f32>,sigma:vec4<f32>,state:ptr<function,vec4<u32>>)->vec4<f32> {
    if p.distribution==0u {
        let r=vec4<f32>(random(state),random(state),random(state),0.0);
        return add4(mu,mul4(scale4(r-0.5,2.0),sigma));
    }
    var u=vec3<f32>(0.0); var v=vec3<f32>(0.0);
    if p.distribution==1u {
        for(var k=0u;k<3u;k++){u[k]=max(random(state),1.17549435e-38);}
        for(var k=0u;k<3u;k++){v[k]=random(state);}
    } else {
        for(var k=0u;k<3u;k++){u[k]=max(random(state),1.17549435e-38);v[k]=random(state);}
    }
        let ui=vec3<u32>(u*16777216.0);
    let vi=vec3<u32>(v*16777216.0);
    let n=vec4<f32>(mul(math_table[ui.x],math_table[random_size+vi.x]),
        mul(math_table[ui.y],math_table[2u*random_size+vi.y]),
        mul(math_table[ui.z],math_table[random_size+vi.z]),0.0);
    if p.distribution==1u {return add4(mul4(n,sigma),mu);}
    let root=vec4<f32>(recon_sqrt(max(mu.x+0.375,0.0)),recon_sqrt(max(mu.y+0.375,0.0)),recon_sqrt(max(mu.z+0.375,0.0)),0.0);
    let r=add4(mul4(n,sigma),scale4(root,2.0));
    return add4(scale4(add4(mul4(r,r),scale4(mul4(sigma,sigma),-1.0)),0.25),vec4<f32>(-0.375));
}
@compute @workgroup_size(16,16)
fn inpaint(@builtin(global_invocation_id) id:vec3<u32>, @builtin(local_invocation_index) lane:u32) {
    recon_lane = lane;
    ieee_lane = lane;
    if outside(id){return;}
    let i=index(id);
    let x=a[i];
    if !recover(){out[i]=x;return;}
    var state=vec4<u32>(splitmix(id.x+1u),splitmix((id.x+1u)*(id.y+3u)),splitmix(1337u),splitmix(666u));
    for(var k=0u;k<4u;k++){_ = random(&state);}
    let w=mask[i];
    out[i]=max(add4(scale4(x,1.0-w),scale4(noise(x,scale4(x,p.noise),&state),w)),vec4<f32>(0.0));
}
@compute @workgroup_size(16,16)
fn init(@builtin(global_invocation_id) id:vec3<u32>, @builtin(local_invocation_index) lane:u32) {
    recon_lane = lane;
    ieee_lane = lane;
    if outside(id){return;}
    let i=index(id);
    if !recover(){if p.variant==0u {out[i]=a[i];}return;}
    out[i]=max(scale4(a[i],1.0-mask[i]),vec4<f32>(0.0));
}
fn tap(id:vec3<u32>,k:i32,vertical:bool)->vec4<f32> {
    let d=k*i32(p.step);
    let x=clamp(i32(id.x)+select(d,0,vertical),0,i32(p.width)-1);
    let y=clamp(i32(id.y)+select(0,d,vertical),0,i32(p.height)-1);
    return a[u32(y)*p.stride+u32(x)];
}
@compute @workgroup_size(16,16)
fn blur_v(@builtin(global_invocation_id) id:vec3<u32>, @builtin(local_invocation_index) lane:u32) {
    recon_lane = lane;
    ieee_lane = lane;
    if outside(id)||!recover(){return;}
    let e0=scale4(tap(id,-2,true),0.0625);
    let n0=scale4(tap(id,-1,true),0.25);
    let m=scale4(tap(id,0,true),0.375);
    let n1=scale4(tap(id,1,true),0.25);
    let e1=scale4(tap(id,2,true),0.0625);
    out[index(id)]=max(add4(add4(add4(n0,e0),e1),add4(n1,m)),vec4<f32>(0.0));
}
@compute @workgroup_size(16,16)
fn blur_h(@builtin(global_invocation_id) id:vec3<u32>, @builtin(local_invocation_index) lane:u32) {
    recon_lane = lane;
    ieee_lane = lane;
    if outside(id)||!recover(){return;}
    let e0=scale4(tap(id,-2,false),0.0625);
    let n0=scale4(tap(id,-1,false),0.25);
    let m=scale4(tap(id,0,false),0.375);
    let n1=scale4(tap(id,1,false),0.25);
    let e1=scale4(tap(id,2,false),0.0625);
    out[index(id)]=max(add4(add4(add4(e1,n1),m),add4(n0,e0)),vec4<f32>(0.0));
}
@compute @workgroup_size(16,16)
fn subtract(@builtin(global_invocation_id) id:vec3<u32>, @builtin(local_invocation_index) lane:u32) {
    recon_lane = lane;
    ieee_lane = lane;
    if outside(id)||!recover(){return;}
    let i=index(id);out[i]=add4(a[i],scale4(b[i],-1.0));
}
@compute @workgroup_size(16,16)
fn subtract_in_place(@builtin(global_invocation_id) id:vec3<u32>, @builtin(local_invocation_index) lane:u32) {
    recon_lane = lane;
    ieee_lane = lane;
    if outside(id)||!recover(){return;}
    let i=index(id);out[i]=add4(out[i],scale4(b[i],-1.0));
}
fn maxabs(x:f32,y:f32)->f32 {return select(y,x,abs(x)>abs(y));}
@compute @workgroup_size(16,16)
fn accumulate(@builtin(global_invocation_id) id:vec3<u32>, @builtin(local_invocation_index) lane:u32) {
    recon_lane = lane;
    ieee_lane = lane;
    if outside(id)||!recover(){return;}
    let i=index(id);
    let hf=a[i]; let lf=b[i]; let texture=c[i];
    let grey_texture=maxabs(maxabs(texture.x,texture.y),texture.z);
    var details=vec4<f32>(0.0);var residual=vec4<f32>(0.0);
    if p.variant==0u {
        let grey_details=mul(add(add(hf.y,hf.x),hf.z),mul(p.gamma_comp,0.3333333333333333));
        let grey_hf=mul(add(grey_details,mul(p.gamma,grey_texture)),p.beta_comp);
        details=add4(scale4(add4(scale4(texture,p.gamma),scale4(hf,p.gamma_comp)),p.beta),vec4<f32>(grey_hf));
        if p.level==p.scales-1u {residual=add4(vec4<f32>(mul(sum3(lf.xyz),mul(p.beta_comp,0.3333333333333333))),scale4(lf,p.beta));}
    } else {
        let grey_details=mul(add(hf.z,add(hf.x,hf.y)),mul(0.3333333333333333,p.gamma_comp));
        let grey_hf=add(grey_details,mul(p.gamma,grey_texture));
        details=scale4(add4(add4(scale4(hf,p.gamma_comp),scale4(texture,p.gamma)),vec4<f32>(grey_hf)),0.5);
        if p.level==p.scales-1u {residual=lf;}
    }
    out[i]=add4(scale4(add4(scale4(details,p.delta),residual),mask[i]),out[i]);
}
@compute @workgroup_size(16,16)
fn ratios(@builtin(global_invocation_id) id:vec3<u32>, @builtin(local_invocation_index) lane:u32) {
    recon_lane = lane;
    ieee_lane = lane;
    if outside(id)||!recover(){return;}
    let i=index(id);
    let n=max(norm(a[i].xyz),0.0000152587890625);
    norms[i]=n;out[i]=scale4(a[i],div(1.0,n));
}
@compute @workgroup_size(16,16)
fn restore(@builtin(global_invocation_id) id:vec3<u32>, @builtin(local_invocation_index) lane:u32) {
    recon_lane = lane;
    ieee_lane = lane;
    if outside(id)||!recover(){return;}
    let i=index(id);out[i]=scale4(clamp(out[i],vec4<f32>(0.0),vec4<f32>(1.0)),norms[i]);
}



