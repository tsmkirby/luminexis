"""Run GreyCard's unmodified module against the RGBA port in a scratch crate."""
import os, sys, subprocess
from pathlib import Path

port = Path(__file__).resolve().parent
oracle = Path(sys.argv[1]).resolve(strict=True)
root = Path(os.environ['CARGO_TARGET_DIR']) / 'structure-oracle'
(root/'src').mkdir(exist_ok=True, parents=True)
(root/'Cargo.toml').write_text(f"""[package]
name="structure-oracle"
version="0.1.0"
edition="2024"
[dependencies]
rayon="1"
lx-gc-structure={{path="{port.as_posix()}"}}
""")
(root/'src/main.rs').write_text(f'#[path="{oracle.as_posix()}"] mod reference;\n'+"""
mod image {
    pub struct WorkingImage { pub width:usize, pub height:usize, pub data:Vec<f32> }
}
fn main() {
    for (w,h) in [(137,89),(1200,24),(2601,59),(4097,67)] {
        let rgb: Vec<_>=(0..w*h*3).map(|i| ((i as u32).wrapping_mul(2654435761)>>12) as f32/1048576.).collect();
        let rgba: Vec<_>=rgb.chunks_exact(3).flat_map(|p| [p[0],p[1],p[2],0.75]).collect();
        let bases=lx_gc_structure::Bases::new(&rgba,w,h);
        for amount in [-1.,0.6,1.] {
            let mut im=image::WorkingImage{width:w,height:h,data:rgb.clone()};
            reference::local_contrast(&mut im,&reference::LocalContrastOptions{structure:amount,..Default::default()},1.);
            let mut out=rgba.clone();
            bases.apply(&mut out,amount,1.);
            for (p,q) in out.chunks_exact(4).zip(im.data.chunks_exact(3)) {
                assert_eq!(p[3],0.75);
                for c in 0..3 { assert_eq!(p[c].to_bits(),q[c].to_bits()); }
            }
            println!("{w}x{h} {amount} exact");
        }
    }
}
""")
subprocess.run(['cargo','run','--release','--offline'],cwd=root,check=True)
