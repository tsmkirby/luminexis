//! Hardware-defined SSE arithmetic from the oracle Intel CPU and virtual OpenMP chunks.

// Capture team width: the outlined OpenMP loops distribute the remainder to
// the first workers. The last odd lane uses scalar SSE, independent of LX_THREADS.
pub(crate) fn oracle_chunks(n: usize) -> impl Iterator<Item = std::ops::Range<usize>> {
    (0..32).map(move |worker| {
        let start = worker * (n / 32) + worker.min(n % 32);
        let end = start + n / 32 + usize::from(worker < n % 32);
        start..end
    })
}

// Shipped object 33d9–33ef: mask zero estimate, x*r, r*(x*r),
// then multiply the two Newton factors with separately rounded operations.
#[path = "../../lx-op-filmicrgb/src/rsqrt_table.rs"]
mod rsqrt_table;

pub(crate) fn packed_sqrt(x: f32) -> f32 {
    let r = if x == 0.0 { 0.0 } else { rsqrt_table::rsqrt(x) };
    let xr = x * r;
    (r * xr + -3.0) * (xr * -0.5)
}

// The shared table also exposes a positive-only helper used by Filmic.
#[allow(dead_code)]
#[path = "../../lx-op-filmicrgb/src/rcp_table.rs"]
mod rcp_table;

pub(crate) fn packed_div(x: f32, d: f32) -> f32 {
    x * rcp_table::newton(d, rcp_table::rcpss(d))
}
