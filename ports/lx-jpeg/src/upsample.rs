// Derived from libjpeg-turbo 3.2.1 jdsample.c.
// See LICENSE.md and README.ijg.

#[cfg(target_arch = "x86_64")]
mod x86_64;
#[cfg(target_arch = "x86_64")]
pub(crate) use x86_64::fancy_byte_row;

pub(crate) struct Plane {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) samples: Vec<u16>,
    pub(crate) horizontal: usize,
    pub(crate) vertical: usize,
    pub(crate) fancy: bool,
}

impl Plane {
    pub(crate) fn row(&self, y: usize) -> &[u16] {
        &self.samples[y * self.width..(y + 1) * self.width]
    }

    pub(crate) fn output_row<'a>(&'a self, y: usize, scratch: &'a mut [u16]) -> &'a [u16] {
        let sy = y / self.vertical;
        let near = self.row(sy);
        if !self.fancy {
            if self.horizontal == 1 {
                return &near[..scratch.len()];
            }
            #[cfg(target_arch = "x86_64")]
            if self.horizontal == 2 {
                x86_64::box_2x(near, scratch);
                return scratch;
            }
            for (out, &sample) in scratch.chunks_mut(self.horizontal).zip(near) {
                out.fill(sample);
            }
            return scratch;
        }

        if self.vertical == 1 {
            fancy_2x1(near, scratch);
        } else {
            let other = if y.is_multiple_of(2) {
                sy.saturating_sub(1)
            } else {
                (sy + 1).min(self.height - 1)
            };
            let far = self.row(other);
            if self.horizontal == 1 {
                let bias = 1 + (y % 2) as u16;
                for ((sample, &near), &far) in scratch.iter_mut().zip(near).zip(far) {
                    *sample = (3 * near + far + bias) >> 2;
                }
            } else {
                fancy_2x2(near, far, scratch);
            }
        }
        scratch
    }
}

fn fancy_2x1(near: &[u16], output: &mut [u16]) {
    let write_pair = |x: usize, pair: &mut [u16]| {
        let value = 3 * near[x];
        pair[0] = (value + near[x.saturating_sub(1)] + 1) >> 2;
        if pair.len() == 2 {
            pair[1] = (value + near[(x + 1).min(near.len() - 1)] + 2) >> 2;
        }
    };
    #[allow(unused_mut)]
    let mut start = 0;
    #[cfg(target_arch = "x86_64")]
    if near.len() >= 10 && output.len() >= 18 {
        write_pair(0, &mut output[..2]);
        start = x86_64::fancy_2x1_interior(near, output);
    }
    for (x, pair) in output.chunks_mut(2).enumerate().skip(start) {
        write_pair(x, pair);
    }
}

fn fancy_2x2(near: &[u16], far: &[u16], output: &mut [u16]) {
    let mixed = |x| 3 * near[x] + far[x];
    let write_pair = |x: usize, pair: &mut [u16]| {
        let value = 3 * mixed(x);
        pair[0] = (value + mixed(x.saturating_sub(1)) + 8) >> 4;
        if pair.len() == 2 {
            pair[1] = (value + mixed((x + 1).min(near.len() - 1)) + 7) >> 4;
        }
    };
    #[allow(unused_mut)]
    let mut start = 0;
    #[cfg(target_arch = "x86_64")]
    if near.len() >= 10 && output.len() >= 18 {
        write_pair(0, &mut output[..2]);
        start = x86_64::fancy_2x2_interior(near, far, output);
    }
    for (x, pair) in output.chunks_mut(2).enumerate().skip(start) {
        write_pair(x, pair);
    }
}
