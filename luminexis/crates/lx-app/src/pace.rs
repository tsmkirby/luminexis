//! How often the main window looks for finished work.
//!
//! Workers answer through channels that the UI thread reads on a timer. The
//! timer is fast while something is going on and slow when nothing is, so an
//! open window at rest does not keep waking the processor.

use std::time::{Duration, Instant};

pub const ACTIVE: Duration = Duration::from_millis(4);
pub const REST: Duration = Duration::from_millis(33);
/// Longer than every delay the controllers wait for.
const HOLD: Duration = Duration::from_secs(2);

pub struct Pace {
    last: Instant,
}

impl Pace {
    pub fn new(now: Instant) -> Self { Self { last: now } }

    /// Input arrived, a worker answered or work is under way.
    pub fn touch(&mut self, now: Instant) { self.last = now; }

    pub fn interval(&self, now: Instant) -> Duration {
        if now.saturating_duration_since(self.last) < HOLD { ACTIVE } else { REST }
    }
}

#[test]
fn rests_only_after_a_quiet_time() {
    let start = Instant::now();
    let mut pace = Pace::new(start);
    assert_eq!(pace.interval(start + Duration::from_millis(1999)), ACTIVE);
    assert_eq!(pace.interval(start + Duration::from_secs(2)), REST);
    pace.touch(start + Duration::from_secs(9));
    assert_eq!(pace.interval(start + Duration::from_secs(10)), ACTIVE);
    assert_eq!(pace.interval(start), ACTIVE);
}
