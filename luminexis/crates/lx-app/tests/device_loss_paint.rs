use slint::wgpu_30::wgpu;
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
    // Keep the card busy: the device-lost callback then arrives late, and the
    // loss must still be seen before the next paint.
    let busy = h.core.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("busy"),
        size: 256 << 20,
        usage: wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = h.core.device.create_command_encoder(&Default::default());
    for _ in 0..200 { encoder.clear_buffer(&busy, 0, None); }
    h.core.queue.submit([encoder.finish()]);
    h.core.device.destroy();
    assert!(lx_app::software_present::lost(), "loss seen before the next paint");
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
