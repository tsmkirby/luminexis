"""Run from the repo with the path to GreyCard's src/crates as the argument."""
import os
from pathlib import Path
import subprocess
import sys

here = Path(__file__).resolve().parent
gc = Path(sys.argv[1])
edit = gc / "greycard-edit/src"
core = gc / "greycard-core/src/develop"
out = Path(os.environ["CARGO_TARGET_DIR"]).resolve() / "p888-oracle"
(out / "src").mkdir(parents=True, exist_ok=True)


def lines(source, start, end):
    return "".join(source.read_text(encoding="utf8").splitlines(True)[start-1:end])


# The checkout used for P5-35. Omit metadata, local masks and custom hue.
grain = lines(edit/"grain.rs", 1, 104) + lines(edit/"grain.rs", 203, 609)
grain = "".join(line for line in grain.splitlines(True)
                if "use serde" not in line and "#[serde" not in line)
grain = grain.replace(", Serialize, Deserialize", "")
glow = lines(core/"effects.rs", 1, 224) + lines(core/"effects.rs", 243, 775)
luma = next(line for line in (core/"local_contrast.rs").read_text(encoding="utf8").splitlines()
            if "const LUMA:" in line)
source = """
#![allow(dead_code)]
mod image { pub struct WorkingImage { pub width:usize, pub height:usize, pub data:Vec<f32> } }
mod local_contrast { pub const LUMA:""" + luma.split("const LUMA:")[1] + "}\n"
source += "mod dehaze {\n" + lines(core/"dehaze.rs", 457, 474) + "}\n"
source += "mod grain {\n" + grain + "}\nmod glow {\n" + glow + "}\n"
source += "mod vignette {\n" + lines(edit/"mask.rs", 1535, 1541)
source += """pub struct Vignette {
    pub center:[f32;2],pub roundness:f32,pub midpoint:f32,pub feather:f32,
}
impl Vignette {
""" + lines(edit/"vignette.rs", 120, 137) + "}}\n"
source += (here/"compare.rs").read_text(encoding="utf8")
(out/"src/main.rs").write_text(source, encoding="utf8")
port = (here.parents[1]/"ports/lx-gc-effects").as_posix()
(out/"Cargo.toml").write_text(f"""[package]
name="p888-oracle"
version="0.1.0"
edition="2024"
[workspace]
[dependencies]
rayon="1"
lx-gc-effects={{path="{port}"}}
""", encoding="utf8")
for workers in ("1", "8"):
    subprocess.run(["cargo", "run", "--offline", "--release"], cwd=out, check=True,
                   env=dict(os.environ, LX_THREADS=workers, RAYON_NUM_THREADS=workers))
