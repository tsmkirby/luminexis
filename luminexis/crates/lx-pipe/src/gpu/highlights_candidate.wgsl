// Candidate weight from the shipped 21-sample mean and variance lowering.
struct Params { width:u32,height:u32,x:u32,y:u32,clip_bits:u32,unused:u32 }
@group(0) @binding(0) var<storage,read> src:array<f32>;
@group(0) @binding(1) var<storage,read_write> dst:array<f32>;
@group(0) @binding(2) var<storage,read> p:Params;
@group(0) @binding(3) var<storage,read> labels:array<u32>;
fn a(x:f32,y:f32)->f32 {return f32(f64(x)+f64(y));}
fn s(x:f32,y:f32)->f32 {return f32(f64(x)-f64(y));}
fn m(x:f32,y:f32)->f32 {return f32(f64(x)*f64(y));}
fn at(x:u32,y:u32,dy:i32,dx:i32)->f32 {return src[u32(i32(y)+dy)*p.width+u32(i32(x)+dx)];}
fn square(x:f32,mean:f32)->f32 {let d=s(x,mean);return m(d,d);}
@compute @workgroup_size(32,1,1)
fn cs(@builtin(global_invocation_id) gid:vec3<u32>) {
    let x=gid.x+p.x;let y=gid.y+p.y;
    if x>=p.width || y>=p.height {return;}
    let pos=y*p.width+x;
    let clip=bitcast<f32>(p.clip_bits);
    if x<11u || y<11u || x+11u>=p.width || y+11u>=p.height || (labels[pos]&0x3ffffu)<2u || src[pos]>=clip {
        dst[pos]=0.0;return;
    }
    let p0=at(x,y,-2,-1);let p1=at(x,y,-2,0);let p2=at(x,y,-2,1);
    let p3=at(x,y,-1,-2);let p4=at(x,y,-1,-1);let p5=at(x,y,-1,0);let p6=at(x,y,-1,1);let p7=at(x,y,-1,2);
    let p8=at(x,y,0,-2);let p9=at(x,y,0,-1);let p10=at(x,y,0,0);let p11=at(x,y,0,1);let p12=at(x,y,0,2);
    let p13=at(x,y,1,-2);let p14=at(x,y,1,-1);let p15=at(x,y,1,0);let p16=at(x,y,1,1);let p17=at(x,y,1,2);
    let p18=at(x,y,2,-1);let p19=at(x,y,2,0);let p20=at(x,y,2,1);
    let b=a(a(a(a(p1,p2),p8),p13),p17);
    let c=a(a(a(a(p3,p4),p9),p14),p18);
    let d=a(a(a(a(p5,p6),p11),p15),p19);
    let aa=a(a(a(a(a(p10,p0),p7),p12),p16),p20);
    let mean=m(a(a(aa,d),a(b,c)),1.0f/21.0f);
    let q0=square(p0,mean);let q1=square(p1,mean);let q2=square(p2,mean);let q3=square(p3,mean);let q4=square(p4,mean);
    let q5=square(p5,mean);let q6=square(p6,mean);let q7=square(p7,mean);let q8=square(p8,mean);let q9=square(p9,mean);
    let q10=square(p10,mean);let q11=square(p11,mean);let q12=square(p12,mean);let q13=square(p13,mean);let q14=square(p14,mean);
    let q15=square(p15,mean);let q16=square(p16,mean);let q17=square(p17,mean);let q18=square(p18,mean);let q19=square(p19,mean);let q20=square(p20,mean);
    let v0=a(a(q8,q12),a(a(q16,q20),q4));
    let v1=a(a(q7,q11),a(a(q15,q19),q3));
    let v2=a(a(q6,q10),a(a(q14,q18),q2));
    let v3=a(a(q5,q9),a(a(q13,q17),q1));
    let variance=m(a(q0,a(a(v0,v2),a(v1,v3))),1.0f/21.0f);
    let smoothness=max(s(1.0,m(10.0,f32(sqrt(f64(f32(sqrt(f64(variance)))))))),0.0);
    let val=m(a(a(a(p9,p11),p16),a(a(a(p10,p4),p14),a(p15,a(p5,p6)))),1.0f/9.0f);
    let scaled=m(min(val,clip),f32(f64(1.0)/f64(clip)));
    dst[pos]=m(m(smoothness,max(m(scaled,scaled),1.0)),select(0.75,1.0,(labels[pos]&0x40000u)!=0u));
}
