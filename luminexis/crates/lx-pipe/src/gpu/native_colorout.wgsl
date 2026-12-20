// The existing display LUT, separated from byte packing so finalscale can
// precede colorout and the gamma twin can perform the final quantization.
struct Params { width:u32, height:u32, m:array<f32,9>, stride:u32 }
@group(0) @binding(0) var<storage,read> src:array<vec4<f32>>;
@group(0) @binding(1) var<storage,read_write> dst:array<vec4<f32>>;
@group(0) @binding(2) var<storage,read> lut:array<u32>;
@group(0) @binding(3) var<storage,read> p:Params;
fn encoded(v:f32)->f32 {
    let i=min(u32(clamp(v,0.0,1.0)*4096.0+0.5),4096u);
    return f32(lut[i])*(1.0/255.0);
}
@compute @workgroup_size(16,16)
fn cs(@builtin(global_invocation_id) id:vec3<u32>) {
    if (id.x>=p.width || id.y>=p.height) { return; }
    let v=src[id.y*p.stride+id.x]; let m=p.m;
    let r=(m[0]*v.x+m[1]*v.y)+m[2]*v.z;
    let g=(m[3]*v.x+m[4]*v.y)+m[5]*v.z;
    let b=(m[6]*v.x+m[7]*v.y)+m[8]*v.z;
    dst[id.y*p.width+id.x]=vec4<f32>(encoded(r),encoded(g),encoded(b),v.w);
}
