//! Nelderâ€“Mead from darktable's ashift_nmsimplex.c.
//!
//! Copyright (C) 2016â€“2020 darktable developers (GPL-3.0-or-later).
//!
//! Original implementation copyright (c) 1997-2011 Michael F. Hutt.
//! Permission is hereby granted, free of charge, to any person obtaining
//! a copy of this software and associated documentation files (the
//! "Software"), to deal in the Software without restriction, including
//! without limitation the rights to use, copy, modify, merge, publish,
//! distribute, sublicense, and/or sell copies of the Software, and to
//! permit persons to whom the Software is furnished to do so, subject to
//! the following conditions:
//!
//! The above copyright notice and this permission notice shall be
//! included in all copies or substantial portions of the Software.
//!
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
//! EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
//! MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
//! NON-INFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS
//! BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN
//! ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
//! CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
//! THE SOFTWARE.

/// Minimize over one to four variables. Return the 1-based iteration at
/// convergence, or `max_iterations + 1` if the iteration limit is exhausted.
pub fn minimize(
    start: &mut [f64],
    epsilon: f64,
    scale: f64,
    max_iterations: usize,
    constrain: Option<fn(&mut [f64])>,
    mut objective: impl FnMut(&[f64]) -> f64,
) -> usize {
    let dimension = start.len();
    assert!((1..=4).contains(&dimension));
    let count = dimension + 1;
    let mut vertices = [[0.0; 4]; 5];
    let mut scores = [0.0; 5];
    let size = dimension as f64;
    let root = (count as f64).sqrt();
    // Folded GCC constant from simplex's initial offset calculation.
    let inverse_sqrt_two = f64::from_bits(0x3fe6_a09e_667f_3bcc);
    let scaled = scale * inverse_sqrt_two;
    let primary = (size - 1.0 + root) * scaled / size;
    let secondary = (root - 1.0) * scaled / size;
    let size_reciprocal = 1.0 / size;
    let count_reciprocal = 1.0 / count as f64;

    vertices[0][..dimension].copy_from_slice(start);
    for (row, vertex) in vertices[..count].iter_mut().enumerate().skip(1) {
        for (axis, value) in start.iter().enumerate() {
            let offset = if row - 1 == axis { primary } else { secondary };
            vertex[axis] = offset + value;
        }
    }
    // The C initialization constrains only its final vertex.
    for (index, vertex) in vertices[..dimension].iter().enumerate() {
        scores[index] = objective(&vertex[..dimension]);
    }
    let mut evaluate = |point: &mut [f64]| {
        if let Some(constrain) = constrain {
            constrain(point);
        }
        objective(point)
    };
    scores[dimension] = evaluate(&mut vertices[dimension][..dimension]);

    let mut iterations = max_iterations + 1;
    for iteration in 1..=max_iterations {
        let (mut best, mut worst) = (0, 0);
        for index in 1..count {
            if scores[index] < scores[best] {
                best = index;
            }
            if scores[index] > scores[worst] {
                worst = index;
            }
        }
        let mut second_worst = best;
        for index in 0..count {
            if scores[index] > scores[second_worst] && scores[index] < scores[worst] {
                second_worst = index;
            }
        }

        let mut center = [0.0; 4];
        for (index, vertex) in vertices[..count].iter().enumerate() {
            if index != worst {
                for axis in 0..dimension {
                    center[axis] += vertex[axis];
                }
            }
        }
        for coordinate in &mut center[..dimension] {
            *coordinate *= size_reciprocal;
        }

        let mut reflected =
            std::array::from_fn(|axis| center[axis] + center[axis] - vertices[worst][axis]);
        let reflection = evaluate(&mut reflected[..dimension]);
        if reflection < scores[second_worst] && reflection >= scores[best] {
            vertices[worst] = reflected;
            scores[worst] = reflection;
        }

        if reflection < scores[best] {
            let mut expanded =
                std::array::from_fn(|axis| center[axis] + 2.0 * (reflected[axis] - center[axis]));
            let expansion = evaluate(&mut expanded[..dimension]);
            if expansion < reflection {
                vertices[worst] = expanded;
                scores[worst] = expansion;
            } else {
                vertices[worst] = reflected;
                scores[worst] = reflection;
            }
        }

        if reflection >= scores[second_worst] {
            let endpoint = if reflection < scores[worst] {
                reflected
            } else {
                vertices[worst]
            };
            let mut contracted =
                std::array::from_fn(|axis| center[axis] + 0.5 * (endpoint[axis] - center[axis]));
            let contraction = evaluate(&mut contracted[..dimension]);
            if contraction < scores[worst] {
                vertices[worst] = contracted;
                scores[worst] = contraction;
            } else {
                let minimum = vertices[best];
                for (index, point) in vertices[..count].iter_mut().enumerate() {
                    if index != best {
                        for axis in 0..dimension {
                            point[axis] = minimum[axis] + (point[axis] - minimum[axis]) * 0.5;
                        }
                    }
                }
                // Only these scores are refreshed, in source order, even when
                // both indices identify the same vertex.
                scores[worst] = evaluate(&mut vertices[worst][..dimension]);
                scores[second_worst] = evaluate(&mut vertices[second_worst][..dimension]);
            }
        }

        let average = reduce(&scores[..count]) * count_reciprocal;
        let mut squared = [0.0; 5];
        for index in 0..count {
            let delta = scores[index] - average;
            squared[index] = delta * delta * size_reciprocal;
        }
        if reduce(&squared[..count]).sqrt() < epsilon {
            iterations = iteration;
            break;
        }
    }

    let mut best = 0;
    for index in 1..count {
        if scores[index] < scores[best] {
            best = index;
        }
    }
    start.copy_from_slice(&vertices[best][..dimension]);
    iterations
}

// The shipped object accumulates pairs in SSE lanes, then sums those lanes
// and, for an odd number of vertices, adds the final scalar element.
fn reduce(values: &[f64]) -> f64 {
    let mut lanes = [0.0, 0.0];
    let pairs = values.chunks_exact(2);
    for pair in pairs.clone() {
        lanes[0] += pair[0];
        lanes[1] += pair[1];
    }
    let sum = lanes[0] + lanes[1];
    match pairs.remainder() {
        [last] => sum + last,
        _ => sum,
    }
}
