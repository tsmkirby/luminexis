use lx_app::headless::{EXPO, GpuHeadless};
use std::time::{Duration, Instant};
mod common;
#[path = "../../../test-support/mod.rs"]
mod test_support;

#[test]
fn paint_through_loss_and_subsequent_edits() {
    if test_support::run_isolated() { return; }
    let raw = common::CopiedRaw::new(lx_app::DEFAULT_RAW);
    let h = GpuHeadless::new().unwrap();
    h.load_and_wait(raw.path(), test_support::COMPLETION).unwrap();
    h.ui.set_reduce_motion(true);
    h.repaint().unwrap();
    h.core.device.destroy();
    // GpuHeadless::wait intentionally rejects a failed device. Pump the
    // controller and keep painting here, including before CPU replay lands.
    let mut previous = h.ctrl.last_hash();
    for committed in [false, true] {
        if committed {
            h.ctrl.control_commit(EXPO, -1.0);
        } else {
            h.ctrl.control_live(EXPO, 1.0);
        }
        let start = Instant::now();
        loop {
            h.ctrl.pump();
            h.repaint().unwrap();
            if h.ctrl.settled() && !h.ctrl.last_frame_info().gpu && h.ctrl.last_hash() != previous {
                break;
            }
            assert!(start.elapsed() < test_support::COMPLETION, "{}", h.ctrl.settle_debug());
            std::thread::sleep(Duration::from_millis(5));
        }
        previous = h.ctrl.last_hash();
        let rgb = h.capture_rgb().unwrap();
        assert!(rgb.windows(2).any(|pair| pair[0] != pair[1]));
    }
}
