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
pub fn debug_front_stages(px: &[f32], params: &Params, profile: &WorkProfile) -> [Pix;14] {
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
    let chroma_boost=d.chroma_global+((op[0]*d.chroma[0]+op[2]*d.chroma[2])+op[1]*d.chroma[1]);
    let vibrance=d.vibrance*(1.0-rotated[1].powf(d.vibrance.abs()));
    rotated[1]*=maxf(1.0+(vibrance+chroma_boost),0.0);
    gamut_check_yrg(&mut rotated);
    let yrg2=ych_to_yrg(rotated);
    let lms2=yrg_to_lms(yrg2);
    let mut stages=[[0.0;4];14];
    stages[0]=lms; stages[1]=yrg; stages[2]=ych; stages[3]=op; stages[4]=rotated;
    stages[5]=yrg2; stages[6]=lms2; stages[7]=lms_to_grading_rgb(lms2);
    let front=pixel_front(px,&pipe);
    stages[8]=front.xyz;
    let post=debug_perceptual_stages(front.xyz,front.opacities,&pipe);
    stages[9..14].copy_from_slice(&post);
    stages
}
"""
# Derive the post-front Rust probe from the actual implementation so its expressions stay identical.
source_lib = original[lib].decode().replace("\r\n", "\n")
fn_start = source_lib.index("fn pixel_perceptual(")
start = source_lib.rfind("#[inline]", 0, fn_start)
end = source_lib.index("fn pixel_project", fn_start)
end = source_lib.rfind("#[inline(always)]", fn_start, end)
perceptual = source_lib[start:end]
perceptual = perceptual.replace("fn pixel_perceptual(mut xyz_d65: Pix, opacities: Pix, pipe: &Pipe<'_>) -> Pix",
                              "fn debug_perceptual_stages(mut xyz_d65: Pix, opacities: Pix, pipe: &Pipe<'_>) -> [Pix;5]")
perceptual = perceptual.replace("    let d = pipe.d;", "    let d = pipe.d;\n    let mut stages = [[0.0; 4]; 5];", 1)
perceptual = perceptual.replace("        jc[1] = maxf(so0 * sin_t + so1 * cos_t, 0.0);",
                              "        jc[1] = maxf(so0 * sin_t + so1 * cos_t, 0.0);\n        stages[0] = [jc[0], jc[1], h, 0.0];", 1)
perceptual = perceptual.replace("        let jab_out = [jc[0], max_c * cos_hh, max_c * sin_hh, 0.0];",
                              "        stages[1] = [jc[0], max_c * cos_hh, max_c * sin_hh, 0.0];\n        let jab_out = [jc[0], max_c * cos_hh, max_c * sin_hh, 0.0];", 1)
perceptual = perceptual.replace("        hcb[2] = maxf((-sin_t) * p_prime + cos_t * w_prime, 0.0);",
                              "        hcb[2] = maxf((-sin_t) * p_prime + cos_t * w_prime, 0.0);\n        stages[0] = hcb;", 1)
perceptual = perceptual.replace("        jch = dt_ucs_hsb_to_jch(hsb);", "        jch = dt_ucs_hsb_to_jch(hsb);\n        stages[1] = jch;", 1)
perceptual = perceptual.replace("        let radius = fast_hypot(hcb[1], hcb[2]);", "        stages[4] = [hcb[0], hcb[1], hcb[2], pipe.l_white];\n        let radius = fast_hypot(hcb[1], hcb[2]);", 1)
perceptual = perceptual.replace("    xyz_d65\n}",
                              "    stages[2] = xyz_d65;\n    stages[3] = apply_transposed(xyz_d65, pipe.output_t);\n    stages\n}", 1)
probe += "\n" + perceptual + "\n"
test_probe = r"""
#[test]
fn sol_debug_stages() {
    for (name,pixel) in [("all-wheels-and-zones",729),("ucs-rec709-gamut",12),("ucs-rec709-gamut",13),("white-ev-low",12),("ucs-saturation-limits",4),("ucs-saturation-limits",7),("ucs-signed-hdr-alpha",12),("white-ev-high",11),("jz-rec709-gamut",5)] {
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
