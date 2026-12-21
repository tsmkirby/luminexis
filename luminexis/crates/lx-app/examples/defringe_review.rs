//! Capture Develop's 100% viewport without opening a native window.

use lx_app::headless::GpuHeadless;
use slint::{LogicalPosition, platform::WindowEvent};
use std::{path::Path, time::Duration};

fn capture(
    source: &Path,
    review: &Path,
    center: [f32; 2],
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let data = lx_app::data_dir();
    std::fs::create_dir_all(&data)?;
    std::fs::create_dir_all(review)?;
    let scratch = tempfile::tempdir_in(&data)?;
    let copy = scratch
        .path()
        .join(source.file_name().ok_or("missing source name")?);
    std::fs::copy(source, &copy)?;
    let h = GpuHeadless::new()?;
    h.ui.set_reduce_motion(true);
    h.ui.set_optics_open(true);
    let timeout = Duration::from_secs(120);
    h.load_and_wait(&copy, timeout)?;
    h.ui.invoke_restore_view(
        1.0,
        center[0],
        center[1],
        h.ui.get_detail_width(),
        h.ui.get_detail_height(),
    );
    h.ui.invoke_zoom_update();
    h.wait(timeout, |h| h.ui.get_zoom_ready())?;
    h.repaint()?;
    h.dispatch_input(WindowEvent::PointerScrolled {
        position: LogicalPosition::new(1860.0, 850.0),
        delta_x: 0.0,
        delta_y: -1400.0,
    });
    let name = source
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("missing source stem")?;
    let before = h.ui.get_zoom_image();
    h.screenshot(&review.join(format!("{name}-develop-before-100.png")))?;
    h.ui.invoke_defringe_commit(0, 100.0);
    h.ui.invoke_defringe_commit(3, 100.0);
    h.wait(timeout, |h| {
        h.ctrl.settled() && h.ui.get_zoom_ready() && h.ui.get_zoom_image() != before
    })?;
    h.screenshot(&review.join(format!("{name}-develop-after-100.png")))?;
    eprintln!(
        "100% Develop viewport {}×{} at [{:.3}, {:.3}]",
        h.ui.get_detail_width(),
        h.ui.get_detail_height(),
        center[0],
        center[1]
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() != 5 {
        return Err("usage: defringe_review RAW REVIEW NORMALIZED_X NORMALIZED_Y".into());
    }
    let source = Path::new(&args[1]);
    let before = lx_library::hash_file(source)?;
    let result = capture(
        source,
        Path::new(&args[2]),
        [args[3].parse()?, args[4].parse()?],
    );
    assert_eq!(lx_library::hash_file(source)?, before, "source RAW changed");
    result
}
