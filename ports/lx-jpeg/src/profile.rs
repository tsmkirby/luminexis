//! Timing counters used by the release benchmark examples with the stage-profile feature.
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

thread_local! {
    static STAGES: RefCell<[Duration; 7]> = const { RefCell::new([Duration::ZERO; 7]) };
}

#[derive(Clone, Copy)]
pub(crate) enum Stage {
    Entropy,
    Transform,
    Color,
    Sampling,
    SamplePreparation,
    PixelAllocation,
    PixelCopy,
}

pub(crate) struct Timer {
    stage: Stage,
    start: Instant,
}

impl Timer {
    pub(crate) fn start(stage: Stage) -> Self {
        Self {
            stage,
            start: Instant::now(),
        }
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        let elapsed = self.start.elapsed();
        STAGES.with_borrow_mut(|times| times[self.stage as usize] += elapsed);
    }
}

pub fn report(repeats: u32, elapsed: Duration) {
    let mut stages = STAGES.with_borrow_mut(std::mem::take);
    // During encoding the complete block-building phase also times each
    // transform. Remove the nested transform durations from sample preparation.
    let transform = stages[Stage::Transform as usize];
    let preparation = &mut stages[Stage::SamplePreparation as usize];
    *preparation = preparation.saturating_sub(transform);
    let unit = 1000.0 / f64::from(repeats);
    let names = [
        "entropy and scan setup",
        "DCT and (de)quantization, including coefficient/plane traffic",
        "color conversion",
        "upsampling",
        "sample preparation (including downsampling and edge extension)",
        "pixel buffer allocation and zeroing",
        "writing scanlines to the output image",
    ];
    for (name, time) in names.into_iter().zip(stages) {
        if !time.is_zero() {
            println!("  {name}: {:.3} ms", time.as_secs_f64() * unit);
        }
    }
    let other = elapsed.saturating_sub(stages.into_iter().sum());
    println!("  unclassified: {:.3} ms", other.as_secs_f64() * unit);
}
