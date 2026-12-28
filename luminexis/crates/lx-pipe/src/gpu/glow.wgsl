// SPDX-License-Identifier: GPL-3.0-or-later
// GreyCard scene light model. All four grids stay on the device.
struct Params {
    size:vec4<u32>, // width, height, grid width, grid height
    mode:vec4<u32>, // factor, kind, operation, radius
    light:vec4<f32>, // threshold, amount, alpha, weight
    step:vec4<u32>, // axis, stride, first mixture, prefilter
}
@group(0) @binding(0) var<storage,read_write> frame:array<vec4<f32>>;
@group(0) @binding(1) var<storage,read> src:array<vec4<f32>>;
@group(0) @binding(2) var<storage,read_write> dst:array<vec4<f32>>;
@group(0) @binding(3) var<storage,read_write> grid:array<vec4<f32>>;
@group(0) @binding(4) var<storage,read> p:Params;
fn excess(x:f32)->f32 {
    let t=p.light.x;
    if x<=0.5*t {return 0.;}
    if x>=1.5*t {return x-t;}
    let d=x-t+0.5*t;
    return d*d/(2.*t);
}
fn source(rgb:vec3<f32>)->vec3<f32>{
    let v=clamp(rgb,vec3(0.),vec3(10000.));
    if p.mode.y==1u {return vec3(dot(v,vec3(0.75,0.2,0.05)));}
    if p.light.x==0. {return v;}
    let y=dot(v,vec3(0.2627,0.678,0.0593));
    if y<=0. {return vec3(0.);}
    return v*(excess(y)/y);
}
@compute @workgroup_size(16,16)
fn cs(@builtin(global_invocation_id) id:vec3<u32>){
    let f=p.mode.x;
    let op=p.mode.z;
    let shape=p.size.zw;
    let pos=id.xy;
    let w=shape.x;
    let i=pos.y*w+pos.x;
    if op==3u {
        if any(pos>=p.size.xy){return;}
        let j=pos.y*p.step.y+pos.x;
        let rgb=frame[j].rgb;
        let uv=max((vec2<f32>(pos+p.step.zw)+0.5)*bitcast<f32>(p.mode.w)/f32(f)-0.5,vec2(0.));
        let lo=min(vec2<u32>(uv),shape-1u);
        let hi=min(lo+1u,shape-1u);
        let t=uv-vec2<f32>(lo);
        let a=grid[lo.y*w+lo.x].rgb;
        let b=grid[hi.y*w+lo.x].rgb;
        let top=a+(grid[lo.y*w+hi.x].rgb-a)*t.x;
        let bottom=b+(grid[hi.y*w+hi.x].rgb-b)*t.x;
        let s=top+(bottom-top)*t.y;
        var add:vec3<f32>;
        if p.mode.y==0u {
            let v=s*(3.*p.light.y);
            add=v/(1.+max(dot(v,vec3(0.2627,0.678,0.0593)),0.)/(0.18*p.light.y));
        } else if p.mode.y==1u {
            let r=source(rgb).x;
            let v=7.*p.light.y*s.x/(1.+r*r);
            add=vec3(1.,0.25,0.05)*(min((r+0.03)/0.21,1.)*v/(1.+v/(0.7*p.light.y)));
        } else {add=0.5*p.light.y*(s-source(rgb));}
        frame[j]=vec4(rgb+add,frame[j].a);
        return;
    }
    if any(pos>=shape){return;}
    if op==0u {
        var sum=vec3(0.);
        let start=pos*f;
        let end=min(start+f,p.size.xy);
        for(var y=start.y;y<end.y;y++){for(var x=start.x;x<end.x;x++){
            sum+=source(frame[y*p.step.y+x].rgb);
        }}
        dst[i]=vec4(sum/f32((end.y-start.y)*(end.x-start.x)),0.);
        return;
    }
    let axis=p.step.x;
    let r=p.mode.w;
    let x=pos[axis];
    let n=shape[axis];
    let delta=select(1u,w,axis==1u);
    let left=max(x,r)-r;
    let right=min(x+r+1u,n);
    let base=i-x*delta;
    var sum=vec4(0.);
    var weight=f32(right-left);
    for(var k=left;k<right;k++){sum+=src[base+k*delta];}
    if left>0u {sum+=p.light.z*src[base+(left-1u)*delta];weight+=p.light.z;}
    if right<n {sum+=p.light.z*src[base+right*delta];weight+=p.light.z;}
    var result=sum/weight;
    if op==2u {
        if p.step.w==1u {result=vec4(excess(result.x));}
        else {
            var v=p.light.w*result;
            if p.step.z==0u {v+=grid[i];}
            grid[i]=v;
        }
    }
    dst[i]=result;
}
