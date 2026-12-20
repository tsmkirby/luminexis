// SPDX-License-Identifier: GPL-3.0-or-later
//! common/gaussian.c:90–128 and 514–585 single-channel fast blur.
pub(super) fn coefficients(sigma: f32) -> [f32;25] {
    let mut kernel=[[0.0;9];9];
    let mut sum=0.0;
    let inv=(1.0/(sigma*sigma))*-0.5;
    for y in -4i32..=4 {
        for x in -4i32..=4 {
            let r=(x*x+y*y) as f32;
            if r<=20.25 {
                let val=(inv*r).exp();
                kernel[(y+4) as usize][(x+4) as usize]=val;
            }
        }
    }
    for y in -4i32..=4 {
        let r=&kernel[(y+4) as usize];
        if y*y+16<=20 {sum+=r[0];}
        if y*y+9<=20 {sum+=r[1];}
        sum=(r[4]+sum)+2.0*(r[3]+r[2]);
        if y*y+9<=20 {sum+=r[7];}
        if y*y+16<=20 {sum+=r[8];}
    }
    let scale=1.0/sum;
    core::array::from_fn(|i| kernel[4+i/5][4+i%5]*scale)
}

pub(super) fn blur(input: &[f32],w: usize,h: usize) -> Vec<f32> {
    let k=coefficients(1.2);
    let mut out=vec![0.0;w*h];
    lx_par::par_bands_mut(&mut out,w.max(1),4,|y0,band| for (local,row) in band.chunks_exact_mut(w.max(1)).enumerate() {
        let y=y0+local;
        for x in 0..w {
            let at=|dy:isize,dx:isize| input[((y as isize+dy) as usize)*w+(x as isize+dx) as usize];
            let val=if y>=4 && x>=4 && y+4<h && x+4<w {
                let axis=|a:isize| (at(-a,0)+at(0,-a))+(at(0,a)+at(a,0));
                let diag=|a:isize| (at(-a,-a)+at(-a,a))+(at(a,-a)+at(a,a));
                let mixed=|a:isize,b:isize| ((at(-a,-b)+at(-a,b))+(at(-b,-a)+at(-b,a)))
                    +((at(b,-a)+at(b,a))+(at(a,-b)+at(a,b)));
                // GIMPLE 6090–6393: pairwise symmetric tap groups and
                // reassociated sum of the 13 weighted terms.
                let t0=k[14]*mixed(4,2);
                let t1=k[9]*mixed(4,1);
                let t2=k[4]*axis(4);
                let t3=k[18]*diag(3);
                let t4=k[13]*mixed(3,2);
                let t5=k[8]*mixed(3,1);
                let t6=k[3]*axis(3);
                let t7=k[12]*diag(2);
                let t8=k[7]*mixed(2,1);
                let t9=k[2]*axis(2);
                let t10=k[6]*diag(1);
                let t11=k[1]*axis(1);
                let t12=k[0]*at(0,0);
                (t10+(t4+(t12+(t2+t6))))+(((t1+(t9+t11))+t5)+(t8+(t0+(t3+t7))))
            } else {
                let mut v=0.0;
                for yy in y.saturating_sub(4)..=(y+4).min(h-1) {
                    for xx in x.saturating_sub(4)..=(x+4).min(w-1) {
                        v+=input[yy*w+xx]*k[5*y.abs_diff(yy)+x.abs_diff(xx)];
                    }
                }
                v
            };
            row[x]=val.clamp(0.0,20.0);
        }
    });
    out
}
