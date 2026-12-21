use std::{
    env, fs,
    io::{self, BufRead},
};

use lx_jpeg::{
    turbojpeg::{Handle, PackedImage},
    ColorSpace,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().collect();
    let mut h = match Handle::new_version(args[1].parse()?, args[2].parse()?) {
        Ok(handle) => handle,
        Err(_) => {
            println!("INIT {}", Handle::global_error_str());
            return Ok(());
        }
    };
    for command in io::stdin().lock().lines() {
        let command = command?;
        let fields: Vec<_> = command.split_whitespace().collect();
        let int = |i: usize| fields[i].parse::<i32>().unwrap();
        match fields[0] {
            "alloc" => {
                let size = fields[1].parse::<usize>()?;
                if let Some(mut buffer) = lx_jpeg::turbojpeg::alloc(size) {
                    for (index, byte) in buffer.iter_mut().enumerate() {
                        *byte = index.wrapping_mul(13) as u8;
                    }
                    let sum: u64 = buffer.iter().map(|&byte| u64::from(byte)).sum();
                    println!("{} {}", buffer.len(), sum);
                } else {
                    println!("NULL");
                }
            }
            "get" => println!("{}", h.get(int(1))),
            "error" => println!("{:?}", h.error_str()),
            "code" => println!("{}", h.error_code()),
            "profile" => println!("{}", h.icc_profile().map_or(0, <[u8]>::len)),
            "set" => println!("{}", status(h.set(int(1), int(2)))),
            "scale" => println!("{}", status(h.set_scaling_factor(int(1), int(2)))),
            "crop" => println!(
                "{}",
                status(h.set_cropping_region([int(1), int(2), int(3), int(4)]))
            ),
            "header" => println!("{}", status(h.decompress_header(&fs::read(fields[1])?))),
            "decode" => {
                let mut data = vec![0; int(3) as usize * int(4) as usize * 3];
                let result = h.decompress8(&fs::read(fields[1])?, &mut data, 0, ColorSpace::Rgb);
                if result.is_ok() {
                    fs::write(fields[2], data)?;
                }
                println!("{}", status(result));
            }
            "encode" => {
                let samples = fs::read(fields[1])?;
                let image = PackedImage {
                    samples: &samples,
                    width: int(3) as usize,
                    height: int(4) as usize,
                    pitch: 0,
                    color: ColorSpace::Rgb,
                };
                let result = h.compress8(image);
                if let Ok(data) = &result {
                    fs::write(fields[2], data)?;
                }
                println!("{}", status(result));
            }
            _ => panic!("unknown oracle command {command}"),
        }
    }
    Ok(())
}

fn status<T>(result: Result<T, lx_jpeg::turbojpeg::HandleError>) -> i32 {
    if result.is_ok() {
        0
    } else {
        -1
    }
}
