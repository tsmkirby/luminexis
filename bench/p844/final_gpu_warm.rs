fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::{path::PathBuf, thread, time::{Duration, Instant}};
    let stop = PathBuf::from(std::env::args_os().nth(1).ok_or("missing stop path")?);
    let mut pipe = lx_pipe::gpu::GpuPipe::new()?;
    let mosaic = vec![0.25; 256 * 256];
    let start = Instant::now();
    pipe.eval_rcd(&mosaic, 256, 256, 0x94949494, 1.0)?;
    println!("P845_WARM_READY");
    while !stop.exists() && start.elapsed() < Duration::from_secs(30 * 60) {
        thread::sleep(Duration::from_millis(15));
        pipe.eval_rcd(&mosaic, 256, 256, 0x94949494, 1.0)?;
    }
    Ok(())
}
