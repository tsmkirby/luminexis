// SPDX-License-Identifier: GPL-3.0-or-later
//! common/distance_transform.c, including the popped-envelope reassociation.
pub(super) const MAX_DISTANCE: f32 = 1e20;

fn transform_line(f: &[f32], z: &mut [f32], v: &mut [usize], d: &mut [f32]) {
    let mut k=0;
    v[0]=0;
    z[0]=-MAX_DISTANCE;
    z[1]=MAX_DISTANCE;
    for q in 1..f.len() {
        let x=q as f32;
        let fq=f[q]+x*x;
        let mut vk=v[k] as f32;
        let mut s=fq-(f[v[k]]+vk*vk);
        while s<=z[k]*(2*(q-v[k])) as f32 {
            k-=1;
            vk=v[k] as f32;
            // distance_transform.gimple:173–195, reassociated inside pop loop.
            s=(fq-vk*vk)-f[v[k]];
        }
        s/=(2*(q-v[k])) as f32;
        k+=1;
        v[k]=q;
        z[k]=s;
        z[k+1]=MAX_DISTANCE;
    }
    k=0;
    for q in 0..f.len() {
        while z[k+1]<q as f32 {k+=1;}
        let delta=(q as isize-v[k] as isize) as f32;
        d[q]=delta*delta+f[v[k]];
    }
}

pub(super) fn transform(data: &mut [f32], w: usize, h: usize) -> f32 {
    let n=w.max(h);
    let mut columns=vec![0.0;w*h];
    for x in 0..w {for y in 0..h {columns[x*h+y]=data[y*w+x];}}
    lx_par::par_bands_mut(&mut columns,h.max(1),4,|x0,band| {
        for col in band.chunks_exact_mut(h.max(1)) {
            let _=x0;
            let mut d=vec![0.0;n]; let mut z=vec![0.0;n+1]; let mut v=vec![0;n];
            transform_line(col,&mut z,&mut v,&mut d);
            col.copy_from_slice(&d[..h]);
        }
    });
    for x in 0..w {for y in 0..h {data[y*w+x]=columns[x*h+y];}}
    // Rows are independent after the column pass. Keep the maximum fold in row-major order.
    let mut max=0.0f32;
    lx_par::par_bands_mut(data,w.max(1),4,|_r0,rows| {
        for row in rows.chunks_exact_mut(w.max(1)) {
            let mut d=vec![0.0;n]; let mut z=vec![0.0;n+1]; let mut v=vec![0;n];
            transform_line(row,&mut z,&mut v,&mut d);
            for (out,&value) in row.iter_mut().zip(&d) { *out=value.sqrt(); }
        }
    });
    for &value in data.iter() {max=max.max(value);}
    max
}
