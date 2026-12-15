#[cfg(target_arch = "x86_64")]
use core::arch::x86_64::*;

fn main() {
    let x: f32 = 3.0;
    let r = unsafe { _mm_cvtss_f32(_mm_rcp_ss(_mm_set_ss(x))) };
    println!("{r}");
}
