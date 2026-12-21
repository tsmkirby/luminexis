//! Timing counters used by the release benchmark examples with the stage-profile feature.
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

#[cfg(target_arch = "x86_64")]
const STAGE_COUNT: usize = 9;
#[cfg(not(target_arch = "x86_64"))]
const STAGE_COUNT: usize = 8;

#[derive(Clone, Copy, Default)]
struct Counter {
    elapsed: Duration,
    calls: u32,
}

thread_local! {
    static STAGES: RefCell<[Counter; STAGE_COUNT]> =
        const { RefCell::new([Counter { elapsed: Duration::ZERO, calls: 0 }; STAGE_COUNT]) };
    static CLOCK_OVERHEAD: Duration = {
        const REPEATS: u32 = 1_000;
        (0..100)
            .map(|_| (0..REPEATS).map(|_| Instant::now().elapsed()).sum::<Duration>() / REPEATS)
            .min()
            .unwrap()
    };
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
    Downsample,
    #[cfg(target_arch = "x86_64")]
    DecodeOutput,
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
        STAGES.with_borrow_mut(|times| {
            let counter = &mut times[self.stage as usize];
            counter.elapsed += elapsed;
            counter.calls += 1;
        });
    }
}

/// Take and reset the counters, correcting for the clock reads.
pub fn take_stages() -> [Duration; STAGE_COUNT] {
    let mut stages = STAGES.with_borrow_mut(std::mem::take);
    // The enclosing sample preparation timer includes transform and downsample
    // time. Subtract their raw intervals before adjusting the clock overhead.
    let nested =
        stages[Stage::Transform as usize].elapsed + stages[Stage::Downsample as usize].elapsed;
    let preparation = &mut stages[Stage::SamplePreparation as usize];
    preparation.elapsed = preparation.elapsed.saturating_sub(nested);
    #[cfg(target_arch = "x86_64")]
    {
        // In single-pass decode, output rows are produced inside the scan.
        // Move that time out of the outer entropy interval before reporting.
        let output = std::mem::take(&mut stages[Stage::DecodeOutput as usize]);
        let entropy = &mut stages[Stage::Entropy as usize];
        entropy.elapsed = entropy.elapsed.saturating_sub(output.elapsed);
    }
    CLOCK_OVERHEAD.with(|overhead| {
        stages.map(|counter| counter.elapsed.saturating_sub(*overhead * counter.calls))
    })
}

pub fn report(repeats: u32, elapsed: Duration) {
    let stages = take_stages();
    let unit = 1000.0 / f64::from(repeats);
    let names = [
        "entropy and scan setup",
        "DCT and (de)quantization, including coefficient/plane traffic",
        "color conversion",
        "upsampling",
        "remaining sample preparation and edge extension",
        "pixel buffer allocation and zeroing",
        "writing scanlines to the output image",
        "downsampling",
    ];
    for (name, time) in names.into_iter().zip(stages) {
        if !time.is_zero() {
            println!("  {name}: {:.3} ms", time.as_secs_f64() * unit);
        }
    }
    let other = elapsed.saturating_sub(stages.into_iter().sum());
    println!("  unclassified: {:.3} ms", other.as_secs_f64() * unit);
}
