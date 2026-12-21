use lx_libraw::lifecycle::{Handle, Stage, Status};
use lx_libraw::processing::ProcessMode;
use std::cell::Cell;
use std::rc::Rc;

struct External(Vec<u8>);

impl Drop for External {
    fn drop(&mut self) {
        println!("destroy external stream");
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let [file, workers]: [_; 2] = std::env::args()
        .skip(1)
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| "expected input and worker count")?;
    let workers = workers.parse()?;
    let external = External(std::fs::read(file)?);
    let bytes = &external.0;
    let cancel_at = Rc::new(Cell::new(None));
    let callback_cancel = cancel_at.clone();
    let mut handle = Handle::default();
    handle.set_progress_handler(move |stage, iteration, expected| {
        println!("callback {:08x} {iteration} {expected}", stage as u32);
        callback_cancel.get() == Some(stage)
    });

    macro_rules! state {
        ($operation:literal, $status:expr) => {{
            let status: Status = $status;
            println!(
                "{} {} {:08x} {:08x} {} {}",
                $operation,
                status as i32,
                handle.progress_flags(),
                handle.process_warnings(),
                u8::from(handle.raw_image().is_some()),
                u8::from(handle.image().is_some()),
            );
        }};
    }
    let mode = ProcessMode::Srgb;
    state!("unpack before open", handle.unpack(workers));
    state!("process before open", handle.process(mode, workers));
    state!("raw2image before open", handle.raw2image(false, workers));
    state!("open external", handle.open_datastream(Some(bytes)));
    handle.recycle_datastream();
    state!("release external stream", Status::Success);
    state!("unpack external", handle.unpack(workers));
    state!("unpack twice", handle.unpack(workers));
    state!("raw2image external", handle.raw2image(false, workers));
    let image = handle.image().ok_or("raw2image returned no bitmap")?;
    print!("raw2image pixels {} {}", image.width, image.height);
    for index in [0, 1, image.width / 2, image.width * image.height - 1] {
        for sample in image.pixels[index] {
            print!(" {sample}");
        }
    }
    println!();
    state!("process external", handle.process(mode, workers));
    handle.set_quality(99);
    state!("process with AHD fallback", handle.process(mode, workers));
    handle.set_quality(-1);
    state!("process again", handle.process(mode, workers));
    state!("open null stream", handle.open_datastream(None));
    state!("reopen as owned buffer", handle.open_buffer(bytes.clone()));
    state!("unpack owned", handle.unpack(workers));
    handle.recycle_datastream();
    state!("release owned stream", Status::Success);
    state!("thumbnail with released stream", handle.unpack_thumbnail());
    handle.recycle();
    state!("recycle", Status::Success);
    state!("open for closed unpack", handle.open_buffer(bytes.clone()));
    handle.recycle_datastream();
    state!("unpack with released stream", handle.unpack(workers));

    cancel_at.set(Some(Stage::PreInterpolate));
    state!(
        "open for callback cancel",
        handle.open_buffer(bytes.clone())
    );
    state!("unpack for callback cancel", handle.unpack(workers));
    state!(
        "process with callback cancel",
        handle.process(mode, workers)
    );
    cancel_at.set(None);
    state!(
        "reopen after callback cancel",
        handle.open_buffer(bytes.clone())
    );
    handle.cancel_flag().set();
    state!("unpack with cancel flag", handle.unpack(workers));
    cancel_at.set(Some(Stage::Identify));
    state!(
        "open with callback cancel",
        handle.open_buffer(bytes.clone())
    );
    cancel_at.set(None);
    state!(
        "reopen after cancel flag",
        handle.open_buffer(bytes.clone())
    );
    state!("unpack after reopen", handle.unpack(workers));
    drop(handle);
    Ok(())
}
