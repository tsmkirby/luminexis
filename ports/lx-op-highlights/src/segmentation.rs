// SPDX-License-Identifier: GPL-3.0-or-later
//! Segmentation morphology and scanline flood fill, hlreconstruct/segmentation.c.

use crate::morphology::RINGS;

const ID_MASK: u32 = 0x40000;
const BORDER: usize = 9;

#[derive(Clone, Copy, Default)]
pub(super) struct Segment {
    pub xmin: usize,
    pub xmax: usize,
    pub ymin: usize,
    pub ymax: usize,
    pub candidate: f32,
    pub reference: f32,
}

pub(super) struct Plane {
    pub data: Vec<u32>,
    pub segments: Vec<Segment>,
    pub w: usize,
    pub h: usize,
    slots: usize,
}

impl Plane {
    pub fn new(w: usize, h: usize, slots: usize) -> Self {
        Self { data: vec![0; w*h], segments: vec![Segment::default(); 2], w, h,
            slots: slots.clamp(256, ID_MASK as usize - 2) }
    }

    pub fn id(&self, pos: usize) -> usize {
        let id = (self.data[pos] & (ID_MASK - 1)) as usize;
        if id > 1 && id < self.segments.len() { id } else { 0 }
    }

    fn borderfill(w: usize, h: usize, data: &mut [u32], value: u32) {
        // Preserve the source's bottom start at height-border-1.
        let bottom = (h - BORDER - 1) * w;
        data[..BORDER*w].fill(value);
        data[bottom..bottom+BORDER*w].fill(value);
        for row in BORDER..h-BORDER {
            data[row*w..row*w+BORDER].fill(value);
            data[(row+1)*w-BORDER..(row+1)*w].fill(value);
        }
    }

    pub fn combine(&mut self, radius: i32) {
        let (w,h) = (self.w,self.h);
        Self::borderfill(w,h,&mut self.data,0);
        let mut tmp = vec![0;w*h];
        lx_par::par_bands_mut(&mut tmp[BORDER*w..(h-BORDER)*w],w.max(1),4,|j0,band| for (local,row) in band.chunks_exact_mut(w.max(1)).enumerate() {
            let j=BORDER+j0+local;
            for i in BORDER..w-BORDER {
                row[i] = u32::from(RINGS[..radius.clamp(1,8) as usize].iter().copied().flatten()
                    .any(|&(dy,dx)| self.data[((j as isize+dy) as usize)*w+(i as isize+dx) as usize] != 0));
            }
        });
        if radius > 3 {
            Self::borderfill(w,h,&mut tmp,1);
            lx_par::par_bands_mut(&mut self.data[BORDER*w..(h-BORDER)*w],w.max(1),4,|j0,band| for (local,row) in band.chunks_exact_mut(w.max(1)).enumerate() {
                let j=BORDER+j0+local;
                for i in BORDER..w-BORDER {
                    row[i] = u32::from(RINGS[..(radius-3).clamp(1,5) as usize].iter().copied().flatten()
                        .all(|&(dy,dx)| tmp[((j as isize+dy) as usize)*w+(i as isize+dx) as usize] != 0));
                }
            });
        } else {
            self.data = tmp;
        }
        Self::borderfill(w,h,&mut self.data,0);
    }

    /// Offload the two independent morphology passes; retain source border semantics.
    pub(super) fn combine_with<E>(
        &mut self, radius: i32,
        morph: &mut impl FnMut(&[u32], usize, usize, &[(isize, isize)], bool) -> Result<Vec<u32>, E>,
    ) -> Result<(), E> {
        let (w, h) = (self.w, self.h);
        Self::borderfill(w, h, &mut self.data, 0);
        let offsets = |r: usize| RINGS[..r].iter().copied().flatten().copied().collect::<Vec<_>>();
        let mut tmp = morph(&self.data, w, h, &offsets(radius.clamp(1,8) as usize), false)?;
        if radius > 3 {
            Self::borderfill(w, h, &mut tmp, 1);
            let eroded = morph(&tmp, w, h, &offsets((radius-3).clamp(1,5) as usize), true)?;
            for j in BORDER..h-BORDER {
                let start = j*w+BORDER;
                let end = (j+1)*w-BORDER;
                self.data[start..end].copy_from_slice(&eroded[start..end]);
            }
        } else {
            self.data = tmp;
        }
        Self::borderfill(w, h, &mut self.data, 0);
        Ok(())
    }

    fn mark_border(&mut self, x: usize, y: usize, id: u32, segment: &mut Segment) {
        let p = y*self.w+x;
        if self.data[p] == 0 {
            segment.xmin = segment.xmin.min(x);
            segment.xmax = segment.xmax.max(x);
            segment.ymin = segment.ymin.min(y);
            segment.ymax = segment.ymax.max(y);
            self.data[p] = ID_MASK | id;
        }
    }

    fn flood(&mut self, x: usize, y: usize, id: u32) {
        let mut bounds = Segment { xmin:x,xmax:x,ymin:y,ymax:y,..Segment::default() };
        let (w,h) = (self.w,self.h);
        let capacity = w*h/32;
        let mut stack = Vec::with_capacity(capacity);
        let push = |stack: &mut Vec<(usize,usize)>, pos| {
            if stack.len()+1 < capacity { stack.push(pos); }
        };
        push(&mut stack,(x,y));
        let mut count = 0;
        while let Some((x,y)) = stack.pop() {
            if self.data[y*w+x] != 1 { continue; }
            self.data[y*w+x] = id;
            count += 1;
            let up = y-1;
            let down = y+1;
            let first_up = up >= BORDER && self.data[up*w+x] == 1;
            let first_down = down < h-BORDER && self.data[down*w+x] == 1;
            if first_up { push(&mut stack,(x,up)); }
            else if x > BORDER+1 { self.mark_border(x,up,id,&mut bounds); }
            if first_down { push(&mut stack,(x,down)); }
            else if down < h-BORDER-2 { self.mark_border(x,down,id,&mut bounds); }

            for direction in [1isize,-1] {
                let mut last_up = first_up;
                let mut last_down = first_down;
                let mut col = (x as isize+direction) as usize;
                while col >= BORDER && col < w-BORDER && self.data[y*w+col] == 1 {
                    self.data[y*w+col] = id;
                    count += 1;
                    if up >= BORDER && self.data[up*w+col] == 1 {
                        if !last_up { push(&mut stack,(col,up)); }
                        last_up = true;
                    } else {
                        if up > BORDER+1 { self.mark_border(col,up,id,&mut bounds); }
                        last_up = false;
                    }
                    if down < h-BORDER && self.data[down*w+col] == 1 {
                        if !last_down { push(&mut stack,(col,down)); }
                        last_down = true;
                    } else {
                        if down < h-BORDER-2 { self.mark_border(col,down,id,&mut bounds); }
                        last_down = false;
                    }
                    col = (col as isize + direction) as usize;
                }
                if (direction == 1 && col < w-BORDER-2) || (direction == -1 && col > BORDER+1) {
                    self.mark_border(col,y,id,&mut bounds);
                }
            }
        }
        if count > 3 {
            self.segments.push(bounds);
        } else {
            for row in bounds.ymin..=bounds.ymax {
                for col in bounds.xmin..=bounds.xmax {
                    let v = &mut self.data[row*w+col];
                    if *v == id { *v = 1; }
                    else if *v == (id|ID_MASK) { *v = 0; }
                }
            }
        }
    }

    pub fn segmentize(&mut self) {
        for row in BORDER..self.h-BORDER {
            for col in BORDER..self.w-BORDER {
                let id = self.segments.len();
                if id >= self.slots-2 { return; }
                if self.data[row*self.w+col] == 1 {
                    self.flood(col,row,id as u32);
                }
            }
        }
    }
}
