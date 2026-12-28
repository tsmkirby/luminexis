// Appended to camera_look.wgsl to share transforms, transfer and HSV sampling.
@group(0) @binding(3) var<storage,read> dims: vec4<u32>;
fn transfer(x:f32,inv:bool,g:f32)->f32{
    if g==0. {return x;}
    if g==1. {if inv{return decode(x);}return encode(x);}
    if g==4. {
        if inv {if x<0.018053969*4.5{return x/4.5;}return pow((x+1.0992968-1.)/1.0992968,1./0.45);}
        if x<0.018053969{return x*4.5;}return 1.0992968*pow(x,0.45)-(1.0992968-1.);
    }
    let e=select(2.2,1.8,g==2.);
    return pow(max(x,0.),select(1./e,e,inv));
}
fn tr(x:vec3<f32>,inv:bool,g:f32)->vec3<f32>{
    return vec3(transfer(x.r,inv,g),transfer(x.g,inv,g),transfer(x.b,inv,g));
}
fn line(k:u32,x:vec3<f32>,n:u32)->vec3<f32>{
    var y=x;
    for(var c=0u;c<3;c++){
        let i=min(u32(x[c]),n-2);
        let a=k+3*i+c;
        y[c]=cells[a]+(cells[a+3]-cells[a])*(x[c]-f32(i));
    }
    return y;
}
fn lattice(x:vec3<f32>)->vec3<f32>{
    let n=u32(p[8]);
    let k=u32(p[10]);
    let low=vec3(p[11],p[12],p[13]);
    let span=max(vec3(p[14],p[15],p[16])-low,vec3(1.e-8));
    let q=saturate((x-low)/span)*f32(n-1);
    if p[9]>0. {return line(k,q,n);}
    let i=min(vec3<u32>(q),vec3(n-2));
    let f=q-vec3<f32>(i);
    var r=0u;var g=1u;var b=2u;
    if f[r]<f[g]{let t=r;r=g;g=t;}
    if f[g]<f[b]{let t=g;g=b;b=t;}
    if f[r]<f[g]{let t=r;r=g;g=t;}
    let steps=vec3(3u,3*n,3*n*n);
    let j=k+3*(i.x+n*(i.y+n*i.z));
    let v0=cell(j);
    let v1=cell(j+steps[r]);
    let v2=cell(j+steps[r]+steps[g]);
    let v3=cell(j+3*(1+n+n*n));
    return v0+f[r]*(v1-v0)+f[g]*(v2-v1)+f[b]*(v3-v2);
}
fn gray(y:vec3<f32>)->vec3<f32>{
    let v=max(y.r,max(y.g,y.b));
    let gap=v-min(y.r,min(y.g,y.b));
    let d=max(gap,1.17549435e-38);
    var h=select(select((y.r-y.g)/d+4.,(y.b-y.r)/d+2.,v==y.g),(y.g-y.b)/d,v==y.r);
    if h<0.{h+=6.;}
    let t=select(select(select(h+2.,5.+(h-4.)*2.,h<5.),h+1.,h<4.),h*2.,h<1.);
    let i=min(u32(t),7u);
    let gain=p[20+i]+(p[20+(i+1)%8]-p[20+i])*(t-f32(i));
    return vec3((y.r*0.2126+y.g*0.7152+y.b*0.0722)*(1.+gap/max(v,1.17549435e-38)*gain/100.));
}
@compute @workgroup_size(16,16)
fn creative(@builtin(global_invocation_id) gid:vec3<u32>){
    if gid.x>=dims.x || gid.y>=dims.y || p[0]==0. {return;}
    let i=gid.y*dims.z+gid.x;
    let px=pixels[i];
    var x=px.rgb;
    if p[4]>0.{x=transform(55,table(transform(46,x),4,0,false));}
    if p[8]>0. {
        let e=tr(transform(28,x),false,p[3]);
        let y=blend(e,lattice(e),select(p[2],p[0],p[1]>0.));
        x=transform(37,tr(saturate(y),true,p[3]));
    }
    if p[17]>0. || p[19]>0. {
        var y=saturate(tr(transform(64,x),false,1.));
        if p[17]>0.{y=line(u32(p[18]),y*4080.,4081);}
        if p[19]>0.{y=gray(y);}
        x=transform(73,tr(saturate(y),true,1.));
    }
    if p[1]==0.{x=saturate(blend(px.rgb,x,p[0]));}
    pixels[i]=vec4(x,px.a);
}
