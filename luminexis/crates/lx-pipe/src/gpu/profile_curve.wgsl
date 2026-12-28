// Linear Rec.2020 to linear ProPhoto, DNG RGB tone, then back.
@group(0) @binding(0) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> dst: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> size: vec4<u32>;
@group(0) @binding(3) var<storage, read> t: array<f32>;

fn row(i:u32, v:vec3<f32>) -> f32 {
    return v.x*t[i] + v.y*t[i+1u] + v.z*t[i+2u];
}
fn transform(i:u32, v:vec3<f32>) -> vec3<f32> {
    return vec3<f32>(row(i,v),row(i+3u,v),row(i+6u,v));
}
fn curve(x:f32) -> f32 {
    if x > t[18] { return 1.0-t[19]/(1.0+(x-t[18])*t[20]); }
    let u = max(0.0,x)*4096.0;
    let i = min(4095u,u32(u));
    return t[21u+i]+(t[22u+i]-t[21u+i])*(u-f32(i));
}
@compute @workgroup_size(16,16,1)
fn cs(@builtin(global_invocation_id) gid:vec3<u32>) {
    if gid.x >= size.x || gid.y >= size.y { return; }
    let i = gid.y*size.z+gid.x;
    let p = src[i];
    let clean = select(vec3<f32>(0.0),p.xyz,abs(p.xyz)<=vec3<f32>(3.402823466e38));
    let v = transform(0u,clean);
    let lo = min(v.x,min(v.y,v.z));
    let hi = max(v.x,max(v.y,v.z));
    let y = curve(lo);
    let scale = (curve(hi)-y)/select(hi-lo,1.0,hi==lo);
    dst[i] = vec4<f32>(transform(9u,vec3<f32>(y)+(v-vec3<f32>(lo))*scale),p.w);
}
