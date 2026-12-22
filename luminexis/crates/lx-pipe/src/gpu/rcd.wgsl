// CPU RCD geometry: 112x112 tiles overlap by 20 pixels, with 92 valid
// pixels per axis and a 9-pixel outside margin. Each pass works on a
// bounded batch of independent tiles. Scratch planes are kept separate.
struct Params { width:u32, height:u32, filters:u32, scale:f32, inv_scale:f32, tiles_x:u32, tiles_y:u32, first:u32, count:u32, step:u32 }
@group(0) @binding(0) var<storage,read> raw:array<f32>;
@group(0) @binding(1) var<storage,read_write> output:array<vec4<f32>>;
@group(0) @binding(2) var<storage,read_write> work:array<f32>;
@group(0) @binding(3) var<storage,read> p:Params;
@group(0) @binding(4) var<storage,read> rcp:array<u32>;
// Native SPIR-V has NoContraction. On a WGSL-only device, a per-invocation
// atomic round-trip preserves the separately rounded products without f64.
const native_rounding = false;
var<workgroup> rounded: array<atomic<u32>,256>;
var<private> lane:u32;
fn pin(v:f32)->f32 {
    if (native_rounding) { return v; }
    atomicStore(&rounded[lane],bitcast<u32>(v));
    return bitcast<f32>(atomicLoad(&rounded[lane]));
}
fn add(a:f32,b:f32)->f32 { return pin(a+b); }
fn sub(a:f32,b:f32)->f32 { return pin(a-b); }
fn mul(a:f32,b:f32)->f32 { return pin(a*b); }
const W:i32=112;
const N:i32=12544;
const EPS:f32=1e-5;
const ESQ:f32=1e-10;
const lmmse_border_step = 7u;
const CFA:i32=0; const R:i32=1; const G:i32=2; const B:i32=3; const VH:i32=4; const LP:i32=5; const PH:i32=6; const QH:i32=7; const PQ:i32=8;
fn fc(y:i32,x:i32)->i32 { return i32((p.filters >> u32((((y<<1)&14)+(x&1))<<1))&3u); }
fn at(base:i32,plane:i32,i:i32)->f32 { return work[u32(base+plane*N+i)]; }
fn put(base:i32,plane:i32,i:i32,v:f32) { work[u32(base+plane*N+i)]=v; }
// Correct the hardware quotient with its fused residual. Native division may
// be a reciprocal approximation, and PPG's diagonal tie is discontinuous.
fn divide(a:f32,b:f32)->f32 {
    let q=pin(a/b);
    if (b==0.0 || !(abs(q)<3.402823466e38)) { return q; }
    return pin(fma(pin(fma(-q,b,a)),pin(1.0/b),q));
}
fn ratio(a:f32,b:f32)->f32 {
    let bits=bitcast<u32>(b); let exp=bits>>23u;
    if (exp>=253u) { return 0.0; }
    let r=bitcast<f32>(rcp[(bits>>12u)&2047u] | ((253u-exp)<<23u));
    return mul(a,sub(add(r,r),mul(mul(b,r),r)));
}
fn hp(base:i32,i:i32,d:i32,lane:i32)->f32 {
    let m3=at(base,CFA,i-3*d); let m2=at(base,CFA,i-2*d); let m1=at(base,CFA,i-d);
    let c=at(base,CFA,i); let p1=at(base,CFA,i+d); let p2=at(base,CFA,i+2*d); let p3=at(base,CFA,i+3*d);
    var v:f32;
    switch lane {
        case 0: { v=add(sub(sub(p3,p1),add(m1,mul(add(p2,m2),3.0))),add(m3,mul(c,6.0))); }
        case 1: { v=add(sub(sub(mul(c,6.0),p1),m1),sub(add(m3,p3),mul(add(m2,p2),3.0))); }
        case 2: { v=sub(add(mul(c,6.0),add(m3,p3)),add(add(p1,m1),mul(add(m2,p2),3.0))); }
        case 4: { v=add(sub(add(m3,p3),m1),sub(sub(mul(c,6.0),p1),mul(add(m2,p2),3.0))); }
        default: { v=add(sub(add(m3,p3),p1),sub(sub(mul(c,6.0),m1),mul(add(p2,m2),3.0))); }
    }
    return mul(v,v);
}
fn h_lane(x:i32,tw:i32)->i32 {
    let body=select(0,4*((tw-11)/4+1),tw>10);
    let off=x-3;
    if (off<body) { return off&3; }
    if (off==body) { return 2; }
    if (off==body+1) { return 4; }
    return 3;
}
fn grad4(t1:f32,t2:f32,t3:f32,t4:f32)->f32 { return add(add(add(abs(t3),abs(t2)),add(abs(t4),abs(t1))),EPS); }
fn grad3(t1:f32,t2:f32,t3:f32,kind:i32)->f32 {
    if (kind==1) { return add(add(abs(t3),add(abs(t1),EPS)),abs(t2)); }
    if (kind==2) { return add(add(abs(t2),add(abs(t1),EPS)),abs(t3)); }
    return add(add(abs(t3),abs(t2)),add(abs(t1),EPS));
}
fn disc(center:f32,nb:f32)->f32 { return clamp(select(center,nb,abs(sub(0.5,center))<abs(sub(0.5,nb))),0.0,1.0); }
fn vh_disc(base:i32,i:i32)->f32 {
    let nb=mul(add(add(at(base,VH,i-W-1),at(base,VH,i-W+1)),add(at(base,VH,i+W+1),at(base,VH,i+W-1))),0.25);
    return disc(at(base,VH,i),nb);
}
fn cgrad(base:i32,i:i32,d:i32)->f32 {
    let c=at(base,CFA,i); let n=at(base,CFA,i+d);
    return grad4(sub(n,at(base,CFA,i-d)),sub(c,at(base,CFA,i+2*d)),sub(n,at(base,CFA,i+3*d)),sub(at(base,CFA,i+2*d),at(base,CFA,i+4*d)));
}
fn green(base:i32,i:i32)->f32 {
    let ng=cgrad(base,i,-W); let sg=cgrad(base,i,W); let wg=cgrad(base,i,-1); let eg=cgrad(base,i,1);
    let lp=at(base,LP,i/2); let twice=add(lp,lp); let le=add(lp,EPS);
    let ne=divide(mul(at(base,CFA,i-W),twice),add(le,at(base,LP,i/2-W)));
    let se=divide(mul(at(base,CFA,i+W),twice),add(at(base,LP,i/2+W),le));
    let we=divide(mul(at(base,CFA,i-1),twice),add(at(base,LP,i/2-1),le));
    let ee=divide(mul(at(base,CFA,i+1),twice),add(at(base,LP,i/2+1),le));
    let ve=divide(add(mul(sg,ne),mul(ng,se)),add(ng,sg)); let he=divide(add(mul(wg,ee),mul(eg,we)),add(eg,wg));
    return add(mul(vh_disc(base,i),sub(he,ve)),ve);
}
fn opposite(base:i32,i:i32,ch:i32)->f32 {
    let pu=(i-W-1)/2; let pd=(i+W-1)/2;
    let nb=mul(add(add(at(base,PQ,pu+1),at(base,PQ,pu)),add(at(base,PQ,pd+1),at(base,PQ,pd))),0.25);
    let direction=disc(at(base,PQ,i/2),nb);
    let nw=i-W-1; let ne=i-W+1; let sw=i+W-1; let se=i+W+1;
    let nc=at(base,ch,nw); let ec=at(base,ch,ne); let wc=at(base,ch,sw); let sc=at(base,ch,se); let g=at(base,G,i);
    let ng=grad3(sub(nc,sc),sub(nc,at(base,ch,i-3*W-3)),sub(g,at(base,G,i-2*W-2)),1);
    let eg=grad3(sub(ec,wc),sub(ec,at(base,ch,i-3*W+3)),sub(g,at(base,G,i-2*W+2)),0);
    let wg=grad3(sub(ec,wc),sub(wc,at(base,ch,i+3*W-3)),sub(g,at(base,G,i+2*W-2)),1);
    let sg=grad3(sub(nc,sc),sub(sc,at(base,ch,i+3*W+3)),sub(g,at(base,G,i+2*W+2)),0);
    let pe=divide(add(mul(ng,sub(sc,at(base,G,se))),mul(sg,sub(nc,at(base,G,nw)))),add(ng,sg));
    let qe=divide(add(mul(eg,sub(wc,at(base,G,sw))),mul(wg,sub(ec,at(base,G,ne)))),add(eg,wg));
    return add(g,add(mul(direction,sub(qe,pe)),pe));
}
fn at_green(base:i32,i:i32,ch:i32)->f32 {
    let g=at(base,G,i);
    let nc=at(base,ch,i-W); let sc=at(base,ch,i+W); let wc=at(base,ch,i-1); let ec=at(base,ch,i+1);
    let ng=grad3(sub(g,at(base,G,i-2*W)),sub(nc,sc),sub(nc,at(base,ch,i-3*W)),0);
    let sg=grad3(sub(g,at(base,G,i+2*W)),sub(nc,sc),sub(sc,at(base,ch,i+3*W)),0);
    let wg=grad3(sub(g,at(base,G,i-2)),sub(wc,ec),sub(wc,at(base,ch,i-3)),2);
    let eg=grad3(sub(g,at(base,G,i+2)),sub(wc,ec),sub(ec,at(base,ch,i+3)),0);
    let ve=divide(add(mul(ng,sub(sc,at(base,G,i+W))),mul(sg,sub(nc,at(base,G,i-W)))),add(ng,sg));
    let he=divide(add(mul(eg,sub(wc,at(base,G,i-1))),mul(wg,sub(ec,at(base,G,i+1)))),add(eg,wg));
    return add(g,add(mul(vh_disc(base,i),sub(he,ve)),ve));
}
fn inside(x:i32,y:i32,tw:i32,th:i32,n:i32)->bool { return x>=n && x<tw-n && y>=n && y<th-n; }
@compute @workgroup_size(16,16)
fn tiles(@builtin(global_invocation_id) id:vec3<u32>, @builtin(local_invocation_index) lid:u32) {
    lane=lid;
    let tile=id.x/112u;
    if (tile>=p.count) { return; }
    let t=p.first+tile; let tx=i32(t%p.tiles_x); let ty=i32(t/p.tiles_x);
    let sx=tx*92; let sy=ty*92; let tw=min(112,i32(p.width)-sx); let th=min(112,i32(p.height)-sy);
    let x=i32(id.x%112u); let y=i32(id.y); let i=y*W+x; let base=i32(tile)*9*N;
    let c=fc(y,x); let valid=x<tw && y<th;
    if (p.step==0u) {
        var v=0.0;
        if (valid) { v=max(0.0,raw[u32((sy+y)*i32(p.width)+sx+x)])*p.inv_scale; }
        for (var q=0; q<9; q++) { put(base,q,i,0.0); }
        put(base,CFA,i,v); put(base,1+min(fc(y,0),2),i,v); put(base,1+min(fc(y,1),2),i,v);
        return;
    }
    if (!valid) { return; }
    if (p.step==1u) {
        if (inside(x,y,tw,th,4)) {
            let vs=max(ESQ,add(hp(base,i+W,W,3),add(hp(base,i,W,3),hp(base,i-W,W,3))));
            let hs=max(ESQ,add(hp(base,i+1,1,h_lane(x+1,tw)),add(hp(base,i,1,h_lane(x,tw)),hp(base,i-1,1,h_lane(x-1,tw)))));
            put(base,VH,i,ratio(vs,add(vs,hs)));
        }
        if (inside(x,y,tw,th,2) && (c&1)==0) {
            let n=tw-(2+(fc(y,0)&1)+3); let cells=(n>>1)+1; let body=4*(n>>3); let cell=(x-2-(fc(y,0)&1))/2;
            let near=mul(add(add(at(base,CFA,i+W),at(base,CFA,i-W)),add(at(base,CFA,i+1),at(base,CFA,i-1))),0.5);
            var lp:f32;
            if (cells-body>=2 && cell>=body && cell<body+2) {
                let far=mul(add(add(at(base,CFA,i-W-1),at(base,CFA,i+W-1)),add(at(base,CFA,i+W+1),at(base,CFA,i-W+1))),0.25);
                lp=add(add(near,at(base,CFA,i)),far);
            } else {
                let far=mul(add(add(at(base,CFA,i-W+1),at(base,CFA,i-W-1)),add(at(base,CFA,i+W+1),at(base,CFA,i+W-1))),0.25);
                lp=add(add(far,near),at(base,CFA,i));
            }
            put(base,LP,i/2,lp);
        }
        if (inside(x,y,tw,th,3) && (x&1)==1) {
            put(base,PH,i/2,hp(base,i,W+1,3)); put(base,QH,i/2,hp(base,i,W-1,3));
        }
    } else if (p.step==2u && inside(x,y,tw,th,4) && (c&1)==0) {
        put(base,G,i,green(base,i));
        let pu=(i-W-1)/2; let pd=(i+W-1)/2;
        let ps=max(ESQ,add(add(at(base,PH,pu),at(base,PH,i/2)),at(base,PH,pd+1)));
        let start=4+(fc(y,0)&1); let body=4*((((tw-start-5)>>1)+1)>>2); let cell=(x-start)/2;
        let q0=at(base,QH,pu+1); let q1=at(base,QH,i/2); let q2=at(base,QH,pd);
        let qs=max(ESQ,select(add(q0,add(q2,q1)),add(add(q0,q1),q2),cell<body));
        put(base,PQ,i/2,ratio(ps,add(ps,qs)));
    } else if (p.step==3u && inside(x,y,tw,th,4) && (c&1)==0) {
        let ch=3-c; put(base,ch,i,opposite(base,i,ch));
    } else if (p.step==4u && inside(x,y,tw,th,4) && (c&1)==1) {
        put(base,R,i,at_green(base,i,R)); put(base,B,i,at_green(base,i,B));
    } else if (p.step==5u) {
        let left=select(10,9,tx==0); let right=select(10,9,tx+1==i32(p.tiles_x));
        let top=select(10,9,ty==0); let bottom=select(10,9,ty+1==i32(p.tiles_y));
        if (x>=left && x<tw-right && y>=top && y<th-bottom) {
            output[u32((sy+y)*i32(p.width)+sx+x)]=vec4<f32>(p.scale*max(0.0,at(base,R,i)),p.scale*max(0.0,at(base,G,i)),p.scale*max(0.0,at(base,B,i)),0.0);
        }
    }
}
fn value(x:i32,y:i32)->f32 { return raw[u32(y*i32(p.width)+x)]; }
fn ppg_value(x:i32,y:i32)->f32 {
    if p.step==1u && p.scale>0.0 { return at(0,0,y*i32(p.width)+x); }
    return value(x,y);
}

// Darktable basics.c pre_median_b, as used by standalone PPG.
@compute @workgroup_size(16,16)
fn ppg_median(@builtin(global_invocation_id) id:vec3<u32>) {
    let x=i32(id.x); let y=i32(id.y); let w=i32(p.width); let h=i32(p.height);
    if (!inside(x,y,w,h,0)) { return; }
    var center=value(x,y);
    if (inside(x,y,w,h,3) && (fc(y,x)&1)==1) {
        var samples:array<f32,9>;
        var count=0;
        var k=0;
        for (var dy=-2; dy<=2; dy++) {
            let radius=2-abs(dy);
            for (var dx=-radius; dx<=radius; dx+=2) {
                let tap=value(x+dx,y+dy);
                if (abs(tap-center)<p.scale) {
                    count++;
                    samples[k]=tap;
                } else {
                    samples[k]=64.0+tap;
                }
                k++;
            }
        }
        for (var i=0; i<8; i++) {
            for (var j=i+1; j<9; j++) {
                if (samples[i]>samples[j]) {
                    let tap=samples[i];
                    samples[i]=samples[j];
                    samples[j]=tap;
                }
            }
        }
        center=select(samples[(count-1)/2],samples[4]-64.0,count==1);
    }
    put(0,0,y*w+x,center);
}

fn ppg_axis(x:i32,y:i32,dx:i32,dy:i32,pc:f32)->vec2<f32> {
    let m1=ppg_value(x-dx,y-dy); let p1=ppg_value(x+dx,y+dy);
    let m2=ppg_value(x-2*dx,y-2*dy); let p2=ppg_value(x+2*dx,y+2*dy);
    let m3=ppg_value(x-3*dx,y-3*dy); let p3=ppg_value(x+3*dx,y+3*dy);
    var middle=add(p1,add(m1,pc));
    if (dy!=0 && p.step==0u && y+13<i32(p.height)) { middle=add(pc,add(m1,p1)); }
    if (dy!=0 && p.step==lmmse_border_step && y+7<i32(p.height)) { middle=add(pc,add(m1,p1)); }
    let guess=sub(mul(middle,2.0),add(p2,m2));
    let diff=add(mul(add(abs(sub(m3,m1)),abs(sub(p3,p1))),2.0),mul(add(abs(sub(m1,p1)),add(abs(sub(p2,pc)),abs(sub(m2,pc)))),3.0));
    return vec2<f32>(clamp(guess*0.25,min(m1,p1),max(m1,p1)),diff);
}
fn ppg_border_channel(pc:f32,sum:f32,count:f32,interpolate:bool)->f32 {
    return max(0.0,select(pc,divide(sum,count),interpolate && count>0.0));
}
fn ppg_seed(x:i32,y:i32)->vec3<f32> {
    let w=i32(p.width); let h=i32(p.height); let c=fc(y,x);
    if (x<3 || x>=w-3 || y<3 || y>=h-3) {
        var sums=vec3<f32>(0.0); var counts=vec3<f32>(0.0);
        // Fixed 3x3 bounds and static lane writes keep FXC from having to
        // unroll dynamically indexed assignments. Keep row-major sum order.
        for (var dy=-1; dy<=1; dy++) {
            for (var dx=-1; dx<=1; dx++) {
                let xx=x+dx; let yy=y+dy;
                if (!inside(xx,yy,w,h,0)) { continue; }
                let sample=value(xx,yy);
                switch fc(yy,xx) {
                    case 0: { sums.x+=sample; counts.x+=1.0; }
                    case 1: { sums.y+=sample; counts.y+=1.0; }
                    case 2: { sums.z+=sample; counts.z+=1.0; }
                    default: {}
                }
            }
        }
        let pc=value(x,y);
        return vec3<f32>(ppg_border_channel(pc,sums.x,counts.x,c!=0),
                         ppg_border_channel(pc,sums.y,counts.y,c!=1),
                         ppg_border_channel(pc,sums.z,counts.z,c!=2));
    }
    if (p.step==lmmse_border_step && inside(x,y,w,h,7)) { return vec3<f32>(0.0); }
    let pc=ppg_value(x,y);
    var result=vec3<f32>(0.0);
    if ((c&1)==1) { result.y=max(0.0,pc); }
    else {
        if (c==0) { result.x=max(0.0,pc); }
        else { result.z=max(0.0,pc); }
        let gx=ppg_axis(x,y,1,0,pc); let gy=ppg_axis(x,y,0,1,pc);
        result.y=max(0.0,select(gx.x,gy.x,gx.y>gy.y));
    }
    return result;
}
fn ppg_guess(a:vec3<f32>,b:vec3<f32>,g:f32,c:i32)->f32 { return sub(add(add(a[c],b[c]),mul(2.0,g)),add(a.y,b.y)); }
fn ppg_diff(a:vec3<f32>,b:vec3<f32>,g:f32,c:i32)->f32 { return add(abs(sub(a[c],b[c])),add(abs(sub(a.y,g)),abs(sub(b.y,g)))); }
var<workgroup> ppg_seeds:array<vec3<f32>,324>;

fn ppg_neighbor(x:i32,y:i32,center:i32,shared_seeds:bool,dx:i32,dy:i32)->vec3<f32> {
    if (shared_seeds) { return ppg_seeds[center+dy*18+dx]; }
    return ppg_seed(x+dx,y+dy);
}

fn ppg_finish(x:i32,y:i32,w:i32,h:i32,center:i32,shared_seeds:bool) {
    var rgb=ppg_neighbor(x,y,center,shared_seeds,0,0); let c=fc(y,x); let g=rgb.y;
    let skip_chroma = p.step==lmmse_border_step && inside(x,y,w,h,4);
    if (inside(x,y,w,h,1) && !skip_chroma) {
        if ((c&1)==1) {
            let hc=fc(y,x+1); let vc=2-hc;
            let horizontal=ppg_guess(ppg_neighbor(x,y,center,shared_seeds,-1,0),ppg_neighbor(x,y,center,shared_seeds,1,0),g,hc)*0.5;
            let vertical=ppg_guess(ppg_neighbor(x,y,center,shared_seeds,0,-1),ppg_neighbor(x,y,center,shared_seeds,0,1),g,vc)*0.5;
            rgb=vec3<f32>(select(vertical,horizontal,hc==0),g,select(horizontal,vertical,hc==0));
        } else {
            let ch=2-c;
            let nw=ppg_neighbor(x,y,center,shared_seeds,-1,-1); let se=ppg_neighbor(x,y,center,shared_seeds,1,1);
            let ne=ppg_neighbor(x,y,center,shared_seeds,1,-1); let sw=ppg_neighbor(x,y,center,shared_seeds,-1,1);
            let d1=ppg_diff(nw,se,g,ch); let d2=ppg_diff(ne,sw,g,ch);
            let q1=ppg_guess(nw,se,g,ch); let q2=ppg_guess(ne,sw,g,ch);
            let opposite=select(select(mul(add(q1,q2),0.25),q1*0.5,d1<d2),q2*0.5,d1>d2);
            if (ch==0) { rgb.x=opposite; }
            else { rgb.z=opposite; }
        }
    }
    output[u32(y*w+x)]=vec4<f32>(max(rgb,vec3<f32>(0.0)),0.0);
}

fn ppg_tile(group: vec3<u32>, local: vec3<u32>, lid: u32, border_only: bool) {
    lane=lid;
    let origin=vec2<i32>(group.xy*16u);
    let w=i32(p.width); let h=i32(p.height);
    let has_interior=border_only && w>=20 && h>=20;
    if (has_interior && inside(origin.x,origin.y,w,h,9) && inside(origin.x+15,origin.y+15,w,h,9)) {
        return;
    }
    // Share green reconstruction, including the halo used by border pixels.
    for (var i=lid; i<324u; i+=256u) {
        let at=origin+vec2<i32>(i32(i%18u)-1,i32(i/18u)-1);
        if (inside(at.x,at.y,w,h,0)) {
            ppg_seeds[i]=ppg_seed(at.x,at.y);
        }
    }
    workgroupBarrier();
    let at=origin+vec2<i32>(local.xy);
    if (inside(at.x,at.y,w,h,0) && !(has_interior && inside(at.x,at.y,w,h,9))) {
        ppg_finish(at.x,at.y,w,h,i32((local.y+1u)*18u+local.x+1u),true);
    }
}

@compute @workgroup_size(16,16)
fn border(
    @builtin(workgroup_id) group:vec3<u32>,
    @builtin(local_invocation_id) local:vec3<u32>,
    @builtin(local_invocation_index) lid:u32
) {
    ppg_tile(group,local,lid,true);
}

@compute @workgroup_size(16,16)
fn ppg_render(
    @builtin(workgroup_id) group:vec3<u32>,
    @builtin(local_invocation_id) local:vec3<u32>,
    @builtin(local_invocation_index) lid:u32
) {
    ppg_tile(group,local,lid,false);
}
