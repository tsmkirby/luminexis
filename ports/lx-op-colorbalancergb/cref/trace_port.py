"""Replay the Rust stage probe, restoring all edited files even on failure."""
from pathlib import Path
import subprocess
import os

crate = Path(__file__).resolve().parents[1]
lib = crate / "src/lib.rs"
test = crate / "tests/oracle.rs"
color = crate / "src/color.rs"
original = {p: p.read_bytes() for p in (lib, test, color)}
probe = r"""
#[doc(hidden)]
pub fn debug_front_stages(px: &[f32], params: &Params, profile: &WorkProfile) -> [Pix;9] {
    let d=commit_params(params,profile);
    let pipe=pipe_from(&d,profile);
    let mut rgb=[px[0],px[1],px[2],px[3]];
    clipneg(&mut rgb);
    let lms=apply_transposed(rgb,pipe.input_t);
    let yrg=lms_to_yrg(lms);
    let ych=yrg_to_ych(yrg);
    let (op,_)=opacity_masks(maxf(ych[0],0.0).powf(MASK_GAMMA),d.shadows_weight,d.highlights_weight,d.midtones_weight,d.mask_grey_fulcrum);
    let mut rotated=ych;
    rotated[0]=maxf(rotated[0],0.0);
    rotated[2]=pipe.hue_r00*ych[2]+pipe.hue_r01*ych[3];
    rotated[3]=pipe.hue_r10*ych[2]+pipe.hue_r11*ych[3];
    let chroma_boost=d.chroma_global+scalar_product(op,d.chroma);
    let vibrance=d.vibrance*(1.0-rotated[1].powf(d.vibrance.abs()));
    rotated[1]*=maxf(1.0+chroma_boost+vibrance,0.0);
    gamut_check_yrg(&mut rotated);
    let yrg2=ych_to_yrg(rotated);
    let lms2=yrg_to_lms(yrg2);
    [lms,yrg,ych,op,rotated,yrg2,lms2,lms_to_grading_rgb(lms2),pixel_front(px,&pipe).xyz]
}
"""
test_probe = r"""
#[test]
fn sol_debug_stages() {
    for (name,pixel) in [("all-wheels-and-zones",729),("ucs-saturation-limits",11),("ucs-rec709-gamut",12),("white-ev-low",12),("jz-rec709-gamut",12),("jz-saturation-limits",12),("jz-signed-hdr-alpha",12)] {
        let case=Path::new(P462).join(name);
        let input=read_f32(&case.join("in.f32"));
        let params=params_from_blob(&fs::read(case.join("params.bin")).unwrap());
        let piece=fs::read(case.join("piece.bin")).unwrap();
        let profile=WorkProfile{matrix_in:matrix9_at(&piece,2268,16),matrix_out:matrix9_at(&piece,2332,16)};
        let stages=lx_op_colorbalancergb::debug_front_stages(&input[pixel*4..pixel*4+4],&params,&profile);
        let trace=read_f32(&Path::new("cref").join(format!("{name}.traced.trace")));
        for (s,v) in stages.iter().enumerate() {
            let c=&trace[s*input.len()+pixel*4..s*input.len()+pixel*4+4];
            println!("{name} stage {s}: C {:08x?} Rust {:08x?}",c.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),v.map(f32::to_bits));
        }
    }
}
"""
try:
    lib.write_bytes(original[lib] + probe.encode())
    test.write_bytes(original[test] + test_probe.encode())
    # Undo precisely the two Step 6 numerical changes for the baseline.
    baseline = original[color].replace(b"let reciprocal = if a == 0.0 { 0.0 } else { 1.0 / a };", b"")
    baseline = baseline.replace(b"lms[c] * reciprocal", b"lms[c] / a").replace(b"1.0 - (r + g)", b"1.0 - r - g")
    for label, content in (("before", baseline), ("after", original[color])):
        color.write_bytes(content)
        result = subprocess.run(["cargo", "test", "--release", "--offline", "sol_debug_stages", "--", "--nocapture"], cwd=crate, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=dict(os.environ,LX_THREADS="1"))
        (crate/"cref"/f"stages-{label}.log").write_bytes(result.stdout)
        result.check_returncode()
finally:
    for p, data in original.items():
        p.write_bytes(data)
