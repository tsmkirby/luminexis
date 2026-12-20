// Guided Laplacian's 3x3 high-frequency guide and chromaticity diffusion.
// Each invocation is independent; every neighbour loop has exactly nine taps.
struct Params { width:u32, height:u32, x:u32, y:u32, step:u32, chroma:u32 }
@group(0) @binding(0) var<storage,read> lf: array<vec4<f32>>;
@group(0) @binding(1) var<storage,read_write> dst: array<vec4<f32>>;
@group(0) @binding(2) var<storage,read> p: Params;
@group(0) @binding(3) var<storage,read> mask: array<vec4<f32>>;
@group(0) @binding(4) var<storage,read> factors: array<f32>;
@group(0) @binding(5) var<storage,read> low: array<vec4<f32>>;
fn av(a:vec4<f32>,b:vec4<f32>)->vec4<f32> { return vec4<f32>(vec4<f64>(a)+vec4<f64>(b)); }
fn sv(a:vec4<f32>,b:vec4<f32>)->vec4<f32> { return vec4<f32>(vec4<f64>(a)-vec4<f64>(b)); }
fn mv(a:vec4<f32>,b:vec4<f32>)->vec4<f32> { return vec4<f32>(vec4<f64>(a)*vec4<f64>(b)); }
fn a(a0:f32,b:f32)->f32 { return f32(f64(a0)+f64(b)); }
fn s(a0:f32,b:f32)->f32 { return f32(f64(a0)-f64(b)); }
fn m(a0:f32,b:f32)->f32 { return f32(f64(a0)*f64(b)); }
fn div(a0:f32,b:f32)->f32 { return f32(f64(a0)/f64(b)); }
fn lane(v:vec4<f32>,c:u32)->f32 {
    if c==0u {return v.x;} if c==1u {return v.y;} if c==2u {return v.z;} return v.w;
}
var<workgroup> high_rows: array<vec4<f32>, 192>;

fn high_at(x:i32,y:i32)->vec4<f32> {
    let xx = u32(clamp(x,0,i32(p.width)-1));
    let yy = u32(clamp(y,0,i32(p.height)-1));
    let pos=yy*p.width+xx;
    return sv(lf[pos],low[pos]);
}
fn tap(x:u32,y:u32,k:u32)->vec4<f32> {
    if p.step <= 16u {
        let lane_x = (x-p.x)%32u;
        let cell = lane_x + (k%3u)*p.step;
        return high_rows[(k/3u)*64u+cell];
    }
    return high_at(i32(x)+(i32(k%3u)-1)*i32(p.step),i32(y)+(i32(k/3u)-1)*i32(p.step));
}
fn positive(v:f32)->f32 { return select(0.0,v,v>0.0); }
fn guide_value(pixel:vec4<f32>,mean:vec4<f32>,cov:vec4<f32>,alpha:vec4<f32>,g:u32,c:u32,inv:f32,scale:f32)->f32 {
    let slope = positive(m(lane(cov,c),inv));
    let weight = m(scale,lane(alpha,c));
    let fit = s(a(lane(mean,c),m(slope,lane(pixel,g))),m(slope,lane(mean,g)));
    return a(m(weight,fit),m(s(1.0,weight),lane(pixel,c)));
}
@compute @workgroup_size(32,1,1)
fn cs(@builtin(global_invocation_id) gid:vec3<u32>, @builtin(local_invocation_id) lid:vec3<u32>) {
    let x=gid.x+p.x; let y=gid.y+p.y;
    // Three rows with a halo on both sides. Each loaded high-frequency
    // sample is reused by the mean, variance and covariance stencils.
    if p.step <= 16u {
        for (var row=0u; row<3u; row++) {
            let xx=i32(x)-i32(p.step);
            let yy=i32(y)+(i32(row)-1)*i32(p.step);
            high_rows[row*64u+lid.x]=high_at(xx,yy);
            high_rows[row*64u+lid.x+32u]=high_at(xx+32,yy);
        }
    }
    workgroupBarrier();
    if x>=p.width || y>=p.height {return;}
    let pos=y*p.width+x;
    var pixel=sv(lf[pos],low[pos]); let alpha=mask[pos];
    if alpha.w>0.0 && (p.chroma&1u)!=0u {
        var lap=vec4<f32>(0.0);
        for (var k=0u;k<9u;k++) {
            var weight=0.25;
            if k%2u==1u {weight=0.5;}
            if k==4u {weight=-3.0;}
            lap=av(lap,mv(tap(x,y,k),vec4<f32>(weight)));
        }
        let correction=mv(mv(alpha,vec4<f32>(factors[2])),sv(lap,mv(vec4<f32>(factors[1]),pixel)));
        pixel=vec4<f32>(av(pixel,correction).xyz,pixel.w);
    } else if alpha.w>0.0 {
        let ninth=0.1111111119389534;
        var mean=vec4<f32>(0.0);
        for (var k=0u;k<9u;k++) {mean=av(mean,tap(x,y,k));}
        mean=mv(mean,vec4<f32>(ninth));
        var variance=vec4<f32>(0.0);
        for (var k=0u;k<9u;k++) {
            let delta=sv(tap(x,y,k),mean);
            variance=av(variance,mv(delta,delta));
        }
        variance=mv(variance,vec4<f32>(ninth));
        var g=3u; var best=0.0;
        if variance.x>best {best=variance.x;g=0u;}
        if variance.y>best {best=variance.y;g=1u;}
        if variance.z>best {g=2u;}
        let inv=div(1.0,lane(variance,g));
        let scale=div(1.0,factors[0]);
        var cov=vec4<f32>(0.0);
        for (var k=0u;k<9u;k++) {
            let delta=sv(tap(x,y,k),mean);
            cov=av(cov,mv(delta,vec4<f32>(m(lane(delta,g),ninth))));
        }
        pixel.x=guide_value(pixel,mean,cov,alpha,g,0u,inv,scale);
        pixel.y=guide_value(pixel,mean,cov,alpha,g,1u,inv,scale);
        pixel.z=guide_value(pixel,mean,cov,alpha,g,2u,inv,scale);
        pixel.w=guide_value(pixel,mean,cov,alpha,g,3u,inv,scale);
    }
    var result=av(select(dst[pos],vec4<f32>(0.0),(p.chroma&4u)!=0u),pixel);
    if (p.chroma&2u)!=0u {
        result=max(av(result,low[pos]),vec4<f32>(0.0));
        if (p.chroma&8u)!=0u {
            let n=f32(sqrt(f64(a(a(m(result.x,result.x),m(result.y,result.y)),m(result.z,result.z)))));
            if (p.chroma&1u)!=0u {
                if alpha.w>0.0 && n>1e-4 {
                    result=vec4<f32>(mv(result,vec4<f32>(div(1.0,n))).xyz,result.w);
                }
                result=vec4<f32>(mv(result,vec4<f32>(result.w)).xyz,result.w);
            } else {
                let norm=max(n,1e-6);
                result=vec4<f32>(mv(result,vec4<f32>(div(1.0,norm))).xyz,norm);
            }
        }
    }
    dst[pos]=result;
}
