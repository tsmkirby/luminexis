use lx_app::{ExportState, controller::control_index, headless::GpuHeadless};
use lx_semantic::ControlId;
use slint::{ComponentHandle, Model};
use std::{path::Path, time::Duration};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    let photo = Path::new(&args[1]);
    let app = GpuHeadless::new()?;
    let timeout = Duration::from_secs(90);
    app.ui.set_reduce_motion(true);
    app.load_and_wait(photo, timeout)?;
    for (control, value) in [(ControlId::Contrast, 12.0), (ControlId::Saturation, 14.0),
                             (ControlId::Highlights, -18.0)] {
        app.ctrl.control_commit(control_index(control), value);
        app.wait(timeout, |a| a.ctrl.settled())?;
    }
    app.ui.set_masks_open(true);
    app.ui.invoke_mask_action("new".into(), 0);
    app.ui.invoke_mask_action("add".into(), 4);
    app.ui.invoke_mask_pointer(0, 0.25, 0.32);
    app.ui.invoke_mask_pointer(2, 0.69, 0.70);
    app.ui.invoke_mask_value("exposure".into(), 0.4, true);
    app.wait(timeout, |a| a.ctrl.settled())?;
    app.repaint()?;
    assert_eq!(app.ctrl.state().mask_layers.len(), 1);
    let pixels = app.capture_rgb()?;
    assert!(pixels.windows(2).any(|p| p[0] != p[1]));
    let info = app.ctrl.last_frame_info();
    println!("MASK_PAINT fit hash={} gpu={} route={}", blake3::hash(&pixels), info.gpu, info.path.label());

    let (x, y) = (app.ui.get_loupe_stage_w()*0.45, app.ui.get_loupe_stage_h()*0.45);
    app.ui.invoke_zoom_to(1.0, x, y);
    app.wait(timeout, |a| a.ui.get_zoom_ready() && a.ctrl.settled())?;
    app.repaint()?;
    let pixels = app.capture_rgb()?;
    assert!(pixels.windows(2).any(|p| p[0] != p[1]));
    let info = app.ctrl.last_frame_info();
    println!("MASK_PAINT zoom hash={} gpu={} route={}", blake3::hash(&pixels), info.gpu, info.path.label());
    let view = app.ui.global::<ExportState>();
    view.invoke_open(0);
    view.set_destination(args[2].as_str().into());
    view.set_size(0);
    view.set_format(2);
    view.set_compression(1);
    view.invoke_enqueue(false);
    assert_eq!(view.get_rows().row_count(), 1, "{}", view.get_message());
    app.wait(timeout, |_| view.get_rows().row_data(0).is_some_and(|row| !row.active))?;
    let row = view.get_rows().row_data(0).unwrap();
    println!("MASK_PAINT export {}", row.status);
    if !row.status.starts_with("Saved") {
        return Err(row.status.to_string().into());
    }
    Ok(())
}
