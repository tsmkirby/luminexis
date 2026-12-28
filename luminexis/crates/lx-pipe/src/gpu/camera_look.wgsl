// In-place point operation, immediately after the resident adaptation.
@group(0) @binding(0) var<storage,read_write> pixels: array<vec4<f32>>;
@group(0) @binding(1) var<storage,read> p: array<f32>;
@group(0) @binding(2) var<storage,read> cells: array<f32>;

fn clean(a:vec3<f32>)->vec3<f32>{
    return select(a,vec3<f32>(0), (bitcast<vec3<u32>>(a)&vec3<u32>(0x7f800000u))==vec3<u32>(0x7f800000u));
}
fn row(i:u32,x:vec3<f32>)->f32{return x.x*p[i]+x.y*p[i+1]+x.z*p[i+2];}
fn transform(i:u32,x:vec3<f32>)->vec3<f32>{
    return vec3(row(i,x),row(i+3,x),row(i+6,x));
}
fn cell(i:u32)->vec3<f32>{return vec3(cells[i],cells[i+1],cells[i+2]);}
fn blend(a:vec3<f32>,b:vec3<f32>,t:f32)->vec3<f32>{return a+(b-a)*t;}
fn plane(a:u32,b:u32,t:vec3<f32>)->vec3<f32>{
    return blend(blend(cell(a),cell(b),t.x),blend(cell(a+3),cell(b+3),t.x),t.y);
}
fn sample_map(offset:u32,n:vec3<u32>,hsv:vec3<f32>)->vec3<f32>{
    let q=hsv*vec3(f32(n.x)/6.,f32(n.y-1),f32(n.z-1));
    let lo=min(vec3<u32>(q),vec3(n.x-1,n.y-2,max(n.z,2u)-2));
    let t=q-vec3<f32>(lo);
    let step=n.x*n.y*3;
    let base=offset+step*lo.z+3*lo.y;
    let a=base+3*lo.x*n.y;
    let b=base+3*((lo.x+1)%n.x)*n.y;
    let low=plane(a,b,t);
    if n.z==1 {return low;}
    return blend(low,plane(a+step,b+step,t),t.z);
}
fn encode(v:f32)->f32{return select(pow(max(v,0.0031308),1./2.4)*1.055-0.055,v*12.92,v<=0.0031308);}
fn decode(v:f32)->f32{return select(pow((max(v,0.04045)+0.055)/1.055,2.4),v/12.92,v<=0.04045);}
fn table(x:vec3<f32>,i:u32,offset:u32,dual:bool)->vec3<f32>{
    let n=vec3<u32>(u32(p[i]),u32(p[i+1]),u32(p[i+2]));
    let rgb=max(clean(x),vec3<f32>(0));
    let v=max(rgb.r,max(rgb.g,rgb.b));
    let gap=v-min(rgb.r,min(rgb.g,rgb.b));
    let d=max(gap,1.17549435e-38);
    var h=select(select((rgb.r-rgb.g)/d+4.,(rgb.b-rgb.r)/d+2.,v==rgb.g),(rgb.g-rgb.b)/d,v==rgb.r);
    if h<0. {h+=6.;}
    let s=gap/max(v,1.17549435e-38);
    var index=min(v,1.);
    let encoded=p[i+3]==1. && n.z>1;
    if encoded {index=encode(index);}
    let hsv=vec3(h,s,clamp(index,0.,1.));
    var adj=sample_map(offset,n,hsv);
    if dual {adj=blend(adj,sample_map(n.x*n.y*n.z*3,n,hsv),p[4]);}
    let hue=vec3<f32>(h+adj.x/60.)+vec3(0.,4.,2.);
    let wrapped=hue-floor(hue/6.)*6.;
    let ramp=clamp(vec3<f32>(2.)-abs(wrapped-vec3<f32>(3.)),vec3<f32>(0),vec3<f32>(1));
    // An encoded value axis is also the domain the value scale works in.
    var value=max(0.,v*adj.z);
    if encoded {value=decode(max(0.,encode(v)*adj.z));}
    return value*(vec3<f32>(1.)-clamp(s*adj.y,0.,1.)*ramp);
}
@compute @workgroup_size(16,16)
fn cs(@builtin(global_invocation_id) gid:vec3<u32>){
    if gid.x>=u32(p[0]) || gid.y>=u32(p[1]) {return;}
    let i=gid.y*u32(p[2])+gid.x;
    let px=pixels[i];
    var result=px.rgb;
    if (u32(p[38]) & 1u) != 0u {
        var rgb=transform(5,clean(px.rgb));
        if p[23]>0. {rgb=table(rgb,23,0,p[31]>0.);}
        rgb*=p[3];
        if p[27]>0. {rgb=table(rgb,27,u32(p[23]*p[24]*p[25]*3.*(1.+p[31])),false);}
        if p[32]>0. {rgb=blend(rgb,table(rgb,32,u32(p[37]),false),p[36]);}
        result=clean(transform(14,rgb));
    }
    if p[38]>=2. {
        result=transform(39,vec3(result.r-result.b,result.g-result.b,result.b));
    }
    pixels[i]=vec4(result,px.a);
}
