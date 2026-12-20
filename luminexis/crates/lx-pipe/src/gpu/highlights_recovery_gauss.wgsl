// Single-channel fast Gaussian recovery, symmetric 13-term lowering.
struct Params { width:u32,height:u32,x:u32,y:u32,unused0:u32,unused1:u32 }
@group(0) @binding(0) var<storage,read> src:array<f32>;
@group(0) @binding(1) var<storage,read_write> dst:array<f32>;
@group(0) @binding(2) var<storage,read> p:Params;
@group(0) @binding(3) var<storage,read> k:array<f32>;
fn a(x:f32,y:f32)->f32 {return f32(f64(x)+f64(y));}
fn m(x:f32,y:f32)->f32 {return f32(f64(x)*f64(y));}
fn at(x:u32,y:u32,dy:i32,dx:i32)->f32 {return src[u32(i32(y)+dy)*p.width+u32(i32(x)+dx)];}
fn axis(x:u32,y:u32,r:i32)->f32 {return a(a(at(x,y,-r,0),at(x,y,0,-r)),a(at(x,y,0,r),at(x,y,r,0)));}
fn diag(x:u32,y:u32,r:i32)->f32 {return a(a(at(x,y,-r,-r),at(x,y,-r,r)),a(at(x,y,r,-r),at(x,y,r,r)));}
fn mixed(x:u32,y:u32,r:i32,s:i32)->f32 {
    return a(a(a(at(x,y,-r,-s),at(x,y,-r,s)),a(at(x,y,-s,-r),at(x,y,-s,r))),
        a(a(at(x,y,s,-r),at(x,y,s,r)),a(at(x,y,r,-s),at(x,y,r,s))));
}
@compute @workgroup_size(32,1,1)
fn cs(@builtin(global_invocation_id) gid:vec3<u32>) {
    let x=gid.x+p.x;let y=gid.y+p.y;
    if x>=p.width || y>=p.height {return;}
    var value=0.0;
    if x>=4u && y>=4u && x+4u<p.width && y+4u<p.height {
        let t0=m(k[14],mixed(x,y,4,2));let t1=m(k[9],mixed(x,y,4,1));let t2=m(k[4],axis(x,y,4));
        let t3=m(k[18],diag(x,y,3));let t4=m(k[13],mixed(x,y,3,2));let t5=m(k[8],mixed(x,y,3,1));
        let t6=m(k[3],axis(x,y,3));let t7=m(k[12],diag(x,y,2));let t8=m(k[7],mixed(x,y,2,1));
        let t9=m(k[2],axis(x,y,2));let t10=m(k[6],diag(x,y,1));let t11=m(k[1],axis(x,y,1));let t12=m(k[0],at(x,y,0,0));
        value=a(a(t10,a(t4,a(t12,a(t2,t6)))),a(a(a(t1,a(t9,t11)),t5),a(t8,a(t0,a(t3,t7)))));
    } else {
        for (var dy=-4;dy<=4;dy++) {
            let yy=i32(y)+dy;
            if yy<0 || yy>=i32(p.height) {continue;}
            for (var dx=-4;dx<=4;dx++) {
                let xx=i32(x)+dx;
                if xx<0 || xx>=i32(p.width) {continue;}
                value=a(value,m(at(x,y,dy,dx),k[u32(5*abs(dy)+abs(dx))]));
            }
        }
    }
    dst[y*p.width+x]=clamp(value,0.0,20.0);
}
