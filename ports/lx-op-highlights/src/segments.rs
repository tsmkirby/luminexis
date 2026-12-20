// SPDX-License-Identifier: GPL-3.0-or-later
//! Candidate and gradient recovery from hlreconstruct/segbased.c.
use crate::{copy_image_roi, fc, fcol, round_size, Ctx, Data, Error, Roi};
use crate::opposed::{process_opposed, OpposedCache};
use crate::segmentation::Plane;

const BORDER: usize = 8;

fn extend_border(plane: &mut [f32], w: usize, h: usize, border: usize) {
    for row in border..h-border {
        let left=plane[row*w+border];
        let right=plane[(row+1)*w-border-1];
        plane[row*w..row*w+border].fill(left);
        plane[(row+1)*w-border..(row+1)*w].fill(right);
    }
    for col in 0..w {
        let x=col.clamp(border,w-border-1);
        let top=plane[border*w+x];
        let bottom=plane[(h-border-1)*w+x];
        for row in 0..border {
            plane[row*w+col]=top;
            plane[(h-1-row)*w+col]=bottom;
        }
    }
}

fn weight(plane: &[f32], w: usize, pos: usize, clip: f32) -> f32 {
    let mut p=[0.0;21];
    let mut n=0;
    for dy in -2isize..=2 {
        let radius=if dy.abs()==2 {1} else {2};
        for dx in -radius..=radius {
            p[n]=plane[(pos as isize+dy*w as isize+dx) as usize];
            n+=1;
        }
    }
    // GIMPLE 10381–10471 and the packed variance reduction.
    let b=(((p[1]+p[2])+p[8])+p[13])+p[17];
    let c=(((p[3]+p[4])+p[9])+p[14])+p[18];
    let d=(((p[5]+p[6])+p[11])+p[15])+p[19];
    // The shipped mean's last two terms belong to the first and fourth accumulators.
    let a=(((p[10]+p[0])+p[7])+p[12])+p[16]+p[20];
    let mean=((a+d)+(b+c))*(1.0/21.0);
    let sq=p.map(|x| {let v=x-mean; v*v});
    let lanes= [
        (sq[8]+sq[12])+((sq[16]+sq[20])+sq[4]),
        (sq[7]+sq[11])+((sq[15]+sq[19])+sq[3]),
        (sq[6]+sq[10])+((sq[14]+sq[18])+sq[2]),
        (sq[5]+sq[9])+((sq[13]+sq[17])+sq[1]),
    ];
    let var=(sq[0]+((lanes[0]+lanes[2])+(lanes[1]+lanes[3])))*(1.0/21.0);
    let smooth=(1.0-10.0*var.sqrt().sqrt()).max(0.0);
    let val=(((p[9]+p[11])+p[16])+(((p[10]+p[4])+p[14])+(p[15]+(p[5]+p[6]))))*(1.0/9.0);
    let scaled=val.min(clip)*(1.0/clip);
    smooth*(scaled*scaled).max(1.0)
}

fn candidates(plane: &[f32], refs: &[f32], seg: &mut Plane, clip: f32, badlevel: f32,
    accelerated_weights: Option<&[f32]>) {
    let (w,h)=(seg.w,seg.h);
    let weights=[1.0,4.0,6.0,4.0,1.0];
    let data=&seg.data;
    lx_par::par_bands_mut(&mut seg.segments[2..],1,4,|id0,band| for (local,s) in band.iter_mut().enumerate() {
        let id=id0+local+2;
        let bounds=*s;
        if bounds.ymax-bounds.ymin<=2 || bounds.xmax-bounds.xmin<=2 {continue;}
        let mut best=0.0;
        let mut loc=0;
        for j in (BORDER+3).max(bounds.ymin.saturating_sub(2))..(h-BORDER-3).min(bounds.ymax+3) {
            for i in (BORDER+3).max(bounds.xmin.saturating_sub(2))..(w-BORDER-3).min(bounds.xmax+3) {
                let p=j*w+i;
                let found=(data[p]&0x3ffff) as usize;
                if found==id && plane[p]<clip {
                    let v=if let Some(values) = accelerated_weights {values[p]} else {
                        weight(plane,w,p,clip)*if data[p]&0x40000!=0 {1.0} else {0.75}
                    };
                    if v>best {best=v;loc=p;}
                }
            }
        }
        if loc!=0 && best>1.0-badlevel {
            let mut sum=0.0;
            let mut pix=0.0f32;
            for y in 0..5 {
                for x in 0..5 {
                    let p=(loc as isize+(y as isize-2)*w as isize+x as isize-2) as usize;
                    if plane[p]<clip {
                        let wt=weights[y]*weights[x];
                        sum+=plane[p]*wt;
                        pix+=wt;
                    }
                }
            }
            let av=sum/pix.max(1.0);
            if av>0.125*clip {
                s.candidate=av.min(clip);
                s.reference=refs[loc];
            }
        }
    });
}

fn cube_means(ctx: &Ctx, input: &[f32], roi: &Roi, row: usize, col: usize, clamp: bool) -> [f32;4] {
    let w=roi.width as usize;
    let h=roi.height as usize;
    let correction=ctx.correction();
    let mut sum=[0.0;4];
    let mut count=[0.0;4];
    let end_y=if clamp {(row+2).min(h-1)} else {row+2};
    let end_x=if clamp {(col+2).min(w-1)} else {col+2};
    for j in row-1..end_y {
        for i in col-1..end_x {
            let c=fcol(ctx.filters,&ctx.xtrans,j as i64,i as i64);
            let v=input[j*w+i];
            sum[c]+=if clamp {v.max(0.0)} else {v};
            count[c]+=1.0;
        }
    }
    core::array::from_fn(|c| if count[c]>0.0 {(correction[c]*sum[c]/count[c]).cbrt()} else {0.0})
}

fn refs(m: [f32;4]) -> [f32;3] {
    [0.5*(m[1]+m[2]),0.5*(m[0]+m[2]),0.5*(m[0]+m[1])]
}

pub(crate) fn process(d: &Data, ctx: &Ctx, cache: &mut OpposedCache, roi: &Roi, input: &[f32],
    out_roi: &Roi, output: &mut [f32], clipper: f32) -> Result<(),Error> {
    process_with_combine(d,ctx,cache,roi,input,out_roi,output,clipper,
        None,
        |seg, radius| { seg.combine(radius); Ok(()) },
        |_, _, _, _, _| Ok(None),
        |input,w,h| Ok(crate::fast_gaussian::blur(input,w,h)))
}

pub(super) fn process_with_combine<E: From<Error>>(
    d: &Data, ctx: &Ctx, cache: &mut OpposedCache, roi: &Roi, input: &[f32],
    out_roi: &Roi, output: &mut [f32], clipper: f32,
    keep: Option<Vec<f32>>,
    mut combine: impl FnMut(&mut Plane, i32) -> Result<(), E>,
    mut weight_map: impl FnMut(&[f32], &[u32], usize, usize, f32) -> Result<Option<Vec<f32>>, E>,
    mut gaussian: impl FnMut(&[f32], usize, usize) -> Result<Vec<f32>, E>,
) -> Result<(), E> {
    let mut tmp=if let Some(keep) = keep {
        copy_image_roi(&keep,roi,output,out_roi)?;
        keep
    } else {
        process_opposed(ctx,cache,roi,input,out_roi,output,true,true,clipper)?.expect("keep buffer")
    };
    let (w,h)=(roi.width as usize,roi.height as usize);
    let pw=round_size(w/3,2)+2*BORDER;
    let ph=round_size(h/3,2)+2*BORDER;
    let mut seg: [Plane;4]=core::array::from_fn(|_| Plane::new(pw,ph,w*h/4000));
    let mut plane: [Vec<f32>;3]=core::array::from_fn(|_| vec![0.0;pw*ph]);
    let mut reference=plane.clone();
    let clips: [f32;3]=core::array::from_fn(|c| clipper.max(0.1)*ctx.temperature_coeffs[c]);
    let cube=clips.map(f32::cbrt);
    let ppos=|j:usize,i:usize| (BORDER+j/3)*pw+BORDER+i/3;
    let xshift=if ctx.filters!=9 && fc(ctx.filters,0,0)==1 {1}else{2};
    let mut any=0;
    let mut all=false;
    for j in (1..h.saturating_sub(1)).step_by(3) {
        for i in (xshift..w.saturating_sub(1)).step_by(3) {
            let m=cube_means(ctx,&tmp,roi,j,i,false);
            let r=refs(m);
            let p=ppos(j,i);
            let mut clipped=0;
            for c in 0..3 {
                plane[c][p]=m[c];
                reference[c][p]=r[c];
                if m[c]>cube[c] {seg[c].data[p]=1;clipped+=1;}
            }
            seg[3].data[p]=u32::from(clipped==3);
            all|=clipped==3;
            any+=clipped;
        }
    }
    if any<20 {return Ok(());}

    for c in 0..3 {
        extend_border(&mut plane[c],pw,ph,BORDER);
        combine(&mut seg[c], d.params.combine as i32)?;
        seg[c].segmentize();
        let weights = weight_map(&plane[c], &seg[c].data, pw, ph, cube[c])?;
        candidates(&plane[c],&reference[c],&mut seg[c],cube[c],d.params.candidating,weights.as_deref());
    }
    for j in 1..h-1 {
        for i in 1..w-1 {
            let k=j*w+i;
            let val=input[k].max(0.0);
            let c=fcol(ctx.filters,&ctx.xtrans,j as i64,i as i64);
            if c<3 && val>clips[c] {
                let p=ppos(j,i);
                let id=seg[c].id(p);
                if id!=0 {
                    let s=seg[c].segments[id];
                    if s.candidate!=0.0 {
                        let r=refs(cube_means(ctx,input,roi,j,i,true))[c];
                        let v=(r+s.candidate)-s.reference;
                        tmp[k]=val.max(v*v*v);
                        plane[c][p]=tmp[k];
                    }
                }
            }
        }
    }
    if d.params.recovery!=0 && all && d.params.strength>0.0 {
        recover(d,ctx,roi,input,&mut tmp,&plane,&reference[2],&mut seg[3],clips,&mut combine,&mut gaussian)?;
    }
    Ok(copy_image_roi(&tmp,roi,output,out_roi)?)
}

pub(super) fn splitmix(seed: u64) -> u32 {
    let x=(seed^(seed>>33)).wrapping_mul(0x62a9d9ed799705f5);
    let x=(x^(x>>28)).wrapping_mul(0xcb24d0a5c88c35b3);
    (x>>32) as u32
}

pub(super) fn random(state: &mut [u32;4]) -> f32 {
    let r=state[0].wrapping_add(state[3]);
    let t=state[1]<<9;
    state[2]^=state[0];
    state[3]^=state[1];
    state[1]^=state[2];
    state[0]^=state[3];
    state[2]^=t;
    state[3]=state[3].rotate_left(11);
    (r>>8) as f32*(1.0/16777216.0)
}

fn noise(value: f32,sigma: f32,flip: bool,state: &mut [u32;4]) -> f32 {
    let u1=random(state).max(f32::MIN_POSITIVE);
    let u2=random(state);
    let theta=2.0*std::f32::consts::PI*u2;
    let n=(-2.0*u1.ln()).sqrt()*if flip {theta.cos()} else {theta.sin()};
    let r=n*sigma+2.0*(value*sigma+0.375).max(0.0).sqrt();
    (r*r-sigma*sigma)*0.25-0.375
}

fn recover<E>(d: &Data,ctx: &Ctx,roi: &Roi,input: &[f32],tmpout: &mut [f32],
    plane: &[Vec<f32>;3],refblue:&[f32],seg: &mut Plane,clips:[f32;3],
    combine: &mut impl FnMut(&mut Plane, i32) -> Result<(), E>,
    gaussian: &mut impl FnMut(&[f32], usize, usize) -> Result<Vec<f32>, E>) -> Result<(), E> {
    let mode=d.params.recovery.clamp(0,6) as usize;
    let closing=[0,0,0,2,2,0,2][mode];
    let (w,h)=(seg.w,seg.h);
    let b=BORDER+1;
    combine(seg, closing)?;
    let mut distance=vec![0.0;w*h];
    let mut lum=vec![0.0;w*h];
    lx_par::par_bands_mut(&mut lum,w.max(1),4,|j0,band| for (local,row) in band.chunks_exact_mut(w.max(1)).enumerate() {
        let j=j0+local;
        for i in b..w-b {
            let p=j*w+i;
            row[i]=((plane[0][p]*ctx.temperature_coeffs[0]+plane[1][p]*ctx.temperature_coeffs[1])
                +plane[2][p]*ctx.temperature_coeffs[2])*(1.0/3.0);
        }
    });
    for p in 0..w*h { if seg.data[p]==1 { distance[p]=crate::distance::MAX_DISTANCE; } }
    extend_border(&mut lum,w,h,b);
    trace("lum_input",&lum);
    let lum=gaussian(&lum,w,h)?;
    trace("luminance",&lum);
    let max=crate::distance::transform(&mut distance,w,h);
    trace("distance",&distance);
    if max<=3.0 {return Ok(());}
    seg.segmentize();
    let mut recovered=refblue.to_vec();
    let gradient_start=BORDER+2;
    lx_par::par_bands_mut(&mut recovered[gradient_start*w..(h-BORDER-2)*w],w.max(1),4,|j0,band| for (local,row) in band.chunks_exact_mut(w.max(1)).enumerate() {
        let j=gradient_start+j0+local;
        for i in BORDER+2..w-BORDER-2 {
            let p=j*w+i;
            row[i]=if distance[p]>0.0 && distance[p]<2.0 {
                let tl=lum[p-w-1];let tr=lum[p-w+1];
                let bl=lum[p+w-1];let br=lum[p+w+1];
                let gx=((tl+bl)-(tr+br))*(47.0/255.0)+(lum[p-1]-lum[p+1])*(162.0/255.0);
                let gy=((tl+tr)-(bl+br))*(47.0/255.0)+(lum[p-w]-lum[p+w])*(162.0/255.0);
                4.0*gx.hypot(gy)
            } else {0.0};
        }
    });
    extend_border(&mut recovered,w,h,b);
    trace("initial_gradient",&recovered);
    let mut max_distance=vec![0.0f32;seg.segments.len()];
    for id in 2..seg.segments.len() {
        let s=seg.segments[id];
        let ymin=b.max(s.ymin.saturating_sub(2));let ymax=(h-b).min(s.ymax+3);
        let xmin=b.max(s.xmin.saturating_sub(2));let xmax=(w-b).min(s.xmax+3);
        for j in ymin..ymax {
            for i in xmin..xmax {
                let p=j*w+i;
                if seg.data[p]==id as u32 {max_distance[id]=max_distance[id].max(distance[p]);}
            }
        }
        if max_distance[id]<=2.0 {continue;}
        let att=if mode<5 {[0.0,1.7,1.0,1.7,1.0][mode]} else {(0.9+3.0/max_distance[id].max(1.0)).min(1.7)};
        let strength=att-0.1*closing as f32;
        let ymin=b.max(s.ymin.saturating_sub(1));let ymax=(h-b).min(s.ymax+2);
        let xmin=b.max(s.xmin.saturating_sub(1));let xmax=(w-b).min(s.xmax+2);
        let mut ring=1.5;
        while ring<max_distance[id] {
            for j in ymin..ymax {
                for i in xmin..xmax {
                    let p=j*w+i;
                    let v=distance[p];
                    if v>=ring && v<ring+1.5 && seg.data[p]==id as u32 {
                        let mut sum=0.0;
                        let mut count=0.0;
                        for y in j-2..=j+2 {
                            for x in i-2..=i+2 {
                                let q=y*w+x;
                                if distance[q]>=ring-1.5 && distance[q]<ring {
                                    count+=1.0;
                                    sum+=recovered[q];
                                }
                            }
                        }
                        if count>0.0 {
                            let mean=sum/count;
                            recovered[p]=(mean*v.powf(-att)+mean).min(1.5);
                        }
                    }
                }
            }
            ring+=1.5;
        }
        trace(if id==2 {"ring2"} else {"ring"},&recovered);
        if ring>4.0 {
            let rw=xmax-xmin;
            let rh=ymax-ymin;
            let mut region=Vec::with_capacity(rw*rh);
            for j in ymin..ymax {region.extend_from_slice(&recovered[j*w+xmin..j*w+xmax]);}
            crate::boxfilter::box_mean(&mut region,rh,rw,1,(ring as usize).min(15),2);
            trace(if id==2 {"box2"} else {"box"},&region);
            for j in ymin..ymax {
                for i in xmin..xmax {
                    let p=j*w+i;
                    if seg.data[p]==id as u32 {recovered[p]=region[(j-ymin)*rw+i-xmin];}
                }
            }
        }
        for j in ymin..ymax {
            for i in xmin..xmax {
                let p=j*w+i;
                if seg.data[p]==id as u32 {recovered[p]*=strength;}
            }
        }
    }
    trace("recovered",&recovered);
    let mut gradient=gaussian(&recovered,w,h)?;
    trace("gradient",&gradient);
    if d.params.noise_level>0.0 {
        for id in 2..seg.segments.len() {
            if max_distance[id]<=3.0 {continue;}
            let s=seg.segments[id];
            let ymin=b.max(s.ymin);let ymax=(h-b).min(s.ymax+1);
            let xmin=b.max(s.xmin);let xmax=(w-b).min(s.xmax+1);
            let mut state=[splitmix(ymin as u64),splitmix(xmin as u64),splitmix(1337),splitmix(666)];
            for _ in 0..4 {random(&mut state);}
            for j in ymin..ymax {
                for i in xmin..xmax {
                    let p=j*w+i;
                    if seg.data[p]==id as u32 {
                        gradient[p]+=noise(gradient[p],d.params.noise_level,i&1!=0,&mut state);
                    }
                }
            }
        }
    }
    let shift=2.0+closing as f32;
    let (iw,ih)=(roi.width as usize,roi.height as usize);
    lx_par::par_bands_mut(&mut tmpout[iw..(ih-1)*iw],iw.max(1),4,|j0,band| for (local,row) in band.chunks_exact_mut(iw.max(1)).enumerate() {
        let j=1+j0+local;
        for i in 1..iw-1 {
            let p=j*iw+i;
            let c=fcol(ctx.filters,&ctx.xtrans,j as i64,i as i64);
            if c<3 && input[p].max(0.0)>clips[c] {
                let q=(BORDER+j/3)*w+BORDER+i/3;
                let effect=d.params.strength/(1.0+(-(distance[q]-shift)).exp());
                row[i]+=(gradient[q]*effect).max(0.0);
            }
        }
    });
    Ok(())
}

fn trace(name:&str,p:&[f32]) {
    if let Ok(dir)=std::env::var("LX_TRACE_DIR") {
        let data:Vec<u8>=p.iter().flat_map(|x| x.to_le_bytes()).collect();
        std::fs::write(std::path::Path::new(&dir).join(format!("{name}.rust.f32")),data).unwrap();
    }
}
