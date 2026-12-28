@group(0) @binding(0) var<storage,read_write> pixels:array<vec4<f32>>;
@group(0) @binding(1) var<storage,read> p:array<f32>;
@group(0) @binding(2) var<storage,read> dims:vec4<u32>;
@compute @workgroup_size(16,16)
fn cs(@builtin(global_invocation_id) id:vec3<u32>) {
    if id.x>=dims.x || id.y>=dims.y {return;}
    let i=id.y*dims.z+id.x;
    var xy=abs(2.*((vec2<f32>(id.xy)+vec2(p[2],p[3])+0.5)/vec2(p[0],p[1])-0.5));
    if p[0]>=p[1] {xy.y/=p[4];} else {xy.x/=p[4];}
    let n=p[5];
    var d=length(xy);
    if n!=2. { d=pow(pow(xy.x,n)+pow(xy.y,n),1./n); }
    d/=1.41421356237;
    var a=step(p[7],d);
    if p[7]-p[6]>=1e-6 {a=smoothstep(p[6],p[7],d);}
    a*=p[8];
    if a==0. {return;}
    let px=pixels[i];
    if p[10]==2. {
        pixels[i]=vec4(px.rgb+(select(0.,1.,a>0.)-px.rgb)*abs(a),px.a);
        return;
    }
    var stops=2.*a;
    if a<0. && p[9]>0. {
        let l=dot(px.rgb,vec3(0.2627,0.678,0.0593));
        stops*=1.-p[9]*select(smoothstep(0.35,1.,l),smoothstep(0.18,2.,l),p[10]==0.);
    }
    var gain=exp2(stops);
    if p[10]==1. && a>0. {
        let k=exp2(-stops);
        gain=1./(k+saturate(max(max(px.r,px.g),px.b))*(1.-k));
    }
    pixels[i]=vec4(px.rgb*gain,px.a);
}
