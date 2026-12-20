//! Optional pass timings for the CPU benchmark.
pub(crate) struct Pass {
    name: &'static str,
    start: Option<std::time::Instant>,
}
impl Pass {
    pub(crate) fn new(name: &'static str) -> Self {
        Self {
            name,
            start: std::env::var_os("LX_TONEEQUAL_PROFILE").map(|_| std::time::Instant::now()),
        }
    }
}
impl Drop for Pass {
    fn drop(&mut self) {
        if let Some(start) = self.start {
            eprintln!(
                "pass {} {:.3} ms",
                self.name,
                start.elapsed().as_secs_f64() * 1000.0
            );
        }
    }
}
