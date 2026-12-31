// SPDX-License-Identifier: GPL-3.0-or-later
// GreyCard 0.14.1, Jess Olmstead and contributors. See lx-gc-structure.
struct Params {
    w:u32, h:u32, stride:u32, op:u32,
    step:u32, r:u32, cw:u32, ch:u32,
    eps:f32, amount:f32, gain:f32, fw:u32, fh:u32, left:u32, top:u32, input:f32,
}
@group(0) @binding(0) var<storage,read> p:Params;
@group(0) @binding(1) var<storage,read_write> rgb:array<vec4f>;
@group(0) @binding(2) var<storage,read_write> plane:array<f32>;
@group(0) @binding(3) var<storage,read_write> tmp:array<f32>;
@group(0) @binding(4) var<storage,read_write> a:array<vec4f>;
@group(0) @binding(5) var<storage,read_write> b:array<vec4f>;

fn center(i:u32, n:u32)->f32 {
    return f32(i*p.step)+0.5*f32(min(p.step,n-i*p.step)-1u);
}
fn taps(x:u32,n:u32,count:u32)->vec3f {
    var i=x/p.step;
    if i>0u && f32(x)<center(i,n) { i-=1u; }
    let j=min(i+1u,count-1u);
    var t=0.;
    if i!=j { t=clamp((f32(x)-center(i,n))/(center(j,n)-center(i,n)),0.,1.); }
    return vec3f(f32(i),f32(j),t);
}
fn sample_grid(x:u32,y:u32)->vec2f {
    let u=taps(x+p.left,p.fw,p.cw);
    let v=taps(y+p.top,p.fh,p.ch);
    let i=u32(u.x); let j=u32(u.y);
    let k=u32(v.x)*p.cw; let l=u32(v.y)*p.cw;
    let left=a[k+i].xy+v.z*(a[l+i].xy-a[k+i].xy);
    let right=a[k+j].xy+v.z*(a[l+j].xy-a[k+j].xy);
    return left+u.z*(right-left);
}
@compute @workgroup_size(16,16)
fn cs(@builtin(global_invocation_id) id:vec3u) {
    let x=id.x; let y=id.y;
    if x>=p.w || y>=p.h {return;}
    let n=y*p.w+x; let at=y*p.stride+x;
    if p.op==0u {
        plane[n]=log2(max(dot(rgb[at].rgb,vec3f(0.2627,0.678,0.0593))/p.input,1e-6)/0.18);
        return;
    }
    if p.op<=2u {
        let vert=p.op==2u;
        let pos=select(x,y,vert);
        let stride=select(1u,p.w,vert);
        let lo=max(pos,p.r)-p.r;
        let hi=min(pos+p.r,select(p.w,p.h,vert)-1u);
        var sum=0.;
        for(var i=lo;i<=hi;i++){
            let ndx=n+(i-pos)*stride;
            if vert {sum+=tmp[ndx];} else {sum+=plane[ndx];}
        }
        if vert {plane[n]=sum/f32(hi-lo+1u);} else {tmp[n]=sum/f32(hi-lo+1u);}
        return;
    }
    if p.op>=9u {
        let ab=sample_grid(x,y);
        let top=plane[n]; let base=ab.y*top+ab.x;
        if p.op==9u {plane[n]=base;return;}
        let weight=smoothstep(-8.,-5.5,base)*(1.-smoothstep(1.5,2.5,base));
        let band=0.3*tanh(clamp(weight*(top-base)/0.3,-9.,9.));
        let c=rgb[at];
        let fade=1.-smoothstep(0.75,1.,max(max(c.r,c.g),c.b)/p.input);
        rgb[at]=vec4f(c.rgb*(exp2(fade*(p.amount*1.5)*band)*p.gain),c.a);
        return;
    }
    if x>=p.cw || y>=p.ch {return;}
    let k=y*p.cw+x;
    if p.op==3u {
        var m=vec3f(0.);
        for(var j=y*p.step;j<min(p.h,(y+1u)*p.step);j++){
            for(var i=x*p.step;i<min(p.w,(x+1u)*p.step);i++){
                let v=plane[j*p.w+i]; m+=vec3f(v,v*v,1.);
            }
        }
        a[k]=vec4f(m/f32(p.step*p.step),0.);
        return;
    }
    if p.op==6u {
        let s=a[k]; let m=s.x/s.z;
        let variance=max(0.,s.y/s.z-m*m);
        let slope=variance/(variance+p.eps);
        let share=f32(min(p.step,p.w-x*p.step)*min(p.step,p.h-y*p.step))/f32(p.step*p.step);
        a[k]=vec4f((m-slope*m)*share,slope*share,share,0.);
        return;
    }
    let vertical=p.op==5u || p.op==8u;
    let pos=select(x,y,vertical);
    let stride=select(1u,p.cw,vertical);
    let lo=max(pos,p.r)-p.r;
    let hi=min(pos+p.r,select(p.cw,p.ch,vertical)-1u);
    var sum=vec4f(0.);
    for(var i=lo;i<=hi;i++){
        let ndx=k+(i-pos)*stride;
        if vertical {sum+=b[ndx];} else {sum+=a[ndx];}
    }
    let avg=sum/f32(hi-lo+1u);
    if vertical {
        if p.op==8u {a[k]=avg/avg.z;} else {a[k]=avg;}
    } else {b[k]=avg;}
}
