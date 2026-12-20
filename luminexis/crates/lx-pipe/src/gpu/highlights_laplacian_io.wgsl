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
fn a(x:vec4<f32>,y:vec4<f32>)->vec4<f32>{return vec4<f32>(vec4<f64>(x)+vec4<f64>(y));}
fn s(x:vec4<f32>,y:vec4<f32>)->vec4<f32>{return vec4<f32>(vec4<f64>(x)-vec4<f64>(y));}
fn m(x:vec4<f32>,y:f32)->vec4<f32>{return vec4<f32>(vec4<f64>(x)*f64(y));}
fn lane(v:vec4<f32>,c:u32)->f32{if c==0u{return v.x;}if c==1u{return v.y;}if c==2u{return v.z;}return v.w;}
fn fc(x:u32,y:u32)->u32{return (g.filters>>((((y<<1u)&14u)+(x&1u))<<1u))&3u;}
fn norm(v:vec4<f32>)->f32{
    let q=vec4<f32>(vec4<f64>(v)*vec4<f64>(v));
    return f32(sqrt(f64(f32(f64(f32(f64(q.x)+f64(q.y)))+f64(q.z)))));
}
@compute @workgroup_size(32,1,1)
fn interpolate(@builtin(global_invocation_id) id:vec3<u32>){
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
        let sum=f32(f64(f32(f64(v.x)+f64(v.y)))+f64(f32(f64(v.z)+f64(v.w))));
        let mean=sum*0.25;
        let flag=f32(any(v>vec4<f32>(lane(g.clips,select(c,color,border)))));
        if c==0u {values.x=mean;flags.x=flag;}else if c==1u{values.y=mean;flags.y=flag;}else{values.z=mean;flags.z=flag;}
    }
    values.w=norm(values);flags.w=f32(any(flags.xyz>vec3<f32>(0.0)));
    rgb[pos]=max(vec4<f32>(vec4<f64>(values)/vec4<f64>(g.wb)),vec4<f32>(0.0));
    mask[pos]=flags;
}
@compute @workgroup_size(32,1,1)
fn horizontal(@builtin(global_invocation_id) id:vec3<u32>){
    let x=id.x+p.x;let y=id.y+p.y;if x>=g.w||y>=g.h{return;}
    let lo=u32(max(0,i32(x)-2));let hi=min(x+2u,g.w-1u);
    var sum=vec4<f32>(0.0);
    for(var k=0u;k<5u;k++){if lo+k<=hi{sum+=mask[y*g.w+lo+k];}}
    aux[y*g.w+x]=m(sum,f32(1.0/f64(hi-lo+1u)));
}
// Each column carries the reference running sum across bounded 64-row chunks.
@compute @workgroup_size(32,1,1)
fn vertical(@builtin(global_invocation_id) id:vec3<u32>){
    let x=id.x+p.x;if x>=g.w{return;}
    var sum=vec4<f32>(0.0);
    if p.y==0u {for(var k=0u;k<2u;k++){if k<g.h{sum+=aux[k*g.w+x];}}}
    else{sum=rgb[g.w*g.h+x];}
    for(var k=0u;k<64u;k++){
        let y=p.y+k;if y>=g.h{break;}
        if y>2u{sum-=aux[(y-3u)*g.w+x];}
        if y+2u<g.h{sum+=aux[(y+2u)*g.w+x];}
        let hits=min(y+2u,g.h-1u)-u32(max(0,i32(y)-2))+1u;
        mask[y*g.w+x]=m(sum,f32(1.0/f64(hits)));
    }
    rgb[g.w*g.h+x]=sum;
}
fn blend(v00:vec4<f32>,v01:vec4<f32>,v10:vec4<f32>,v11:vec4<f32>,xx:f32,yy:f32,xn:u32,yn:u32)->vec4<f32>{
    let dx=f32(xn)-xx;let ex=(xx+1.0)-f32(xn);let dy=f32(yn)-yy;let ey=(yy+1.0)-f32(yn);
    return a(m(a(m(v10,dx),m(v11,ex)),ey),m(a(m(v00,dx),m(v01,ex)),dy));
}
@compute @workgroup_size(32,1,1)
fn downsample(@builtin(global_invocation_id) id:vec3<u32>){
    let x=id.x+p.x;let y=id.y+p.y;if x>=g.dw||y>=g.dh{return;}
    let xx=f32(x)*g.down.x;let yy=f32(y)*g.down.y;
    let xp=min(u32(xx),g.w-1u);let xn=min(u32(xx)+1u,g.w-1u);
    let yp=min(u32(yy),g.h-1u);let yn=min(u32(yy)+1u,g.h-1u);
    let i=yp*g.w+xp;let j=yp*g.w+xn;let k=yn*g.w+xp;let l=yn*g.w+xn;
    if p.flag==0u{aux[y*g.dw+x]=blend(rgb[i],rgb[j],rgb[k],rgb[l],xx,yy,xn,yn);}
    else{aux[y*g.dw+x]=blend(mask[i],mask[j],mask[k],mask[l],xx,yy,xn,yn);}
}
@compute @workgroup_size(32,1,1)
fn remosaic(@builtin(global_invocation_id) id:vec3<u32>){
    let x=id.x+p.x;let y=id.y+p.y;if x>=p.width||y>=p.height{return;}
    let ox=x+g.ox;let oy=y+g.oy;let dst=y*p.width+x;
    if ox>=g.w||oy>=g.h{out[dst]=0.0;return;}
    let xx=f32(ox)*g.up.x;let yy=f32(oy)*g.up.y;
    let xp=min(u32(xx),g.dw-1u);let xn=min(u32(xx)+1u,g.dw-1u);
    let yp=min(u32(yy),g.dh-1u);let yn=min(u32(yy)+1u,g.dh-1u);
    let v=blend(rgb[yp*g.dw+xp],rgb[yp*g.dw+xn],rgb[yn*g.dw+xp],rgb[yn*g.dw+xn],xx,yy,xn,yn);
    let c=fc(ox,oy);let pos=oy*g.w+ox;let alpha=clamp(mask[pos].w,0.0,1.0);
    let val=max(f32(f64(lane(v,c))*f64(lane(g.wb,c))),0.0);
    out[dst]=f32(f64(f32(f64(alpha)*f64(val)))+f64(f32(f64(1.0-alpha)*f64(raw[pos]))));
}
