use lx_op_exposure::{commit_params, process, ImageBias, Params};
use std::{fs, path::{Path, PathBuf}};

const FIXTURES: &str = r"C:\Dev\LUMINEXIS\ports\fixtures\exposure";

#[test]
fn fixture_cases_match_darktable() {
    let dir=PathBuf::from(FIXTURES);
    let mut cases=fs::read_dir(&dir).expect("fixture directory").map(|e|e.unwrap().path())
        .filter(|p|p.extension().and_then(|x|x.to_str())==Some("json")).collect::<Vec<_>>();
    cases.sort();
    assert!(!cases.is_empty(),"no exposure oracle fixtures");
    let mut failed=Vec::new();
    for meta in cases {
        let stem=meta.file_stem().unwrap().to_string_lossy();
        let base=stem.strip_suffix(".json").unwrap_or(&stem);
        let (image,case)=base.split_once("__").unwrap_or((base,""));
        let json=fs::read_to_string(&meta).unwrap();
        let width=usizeval(&json,&["w","width"]).unwrap();
        let height=usizeval(&json,&["h","height"]).unwrap();
        let p=find_value(&json,"params").unwrap();
        let params=Params {
            mode:fval(p,&["mode"]).unwrap() as i32,
            black:fnum(p,"black").unwrap(), exposure:fnum(p,"exposure").unwrap(),
            deflicker_percentile:fval(p,&["deflicker_percentile"]).unwrap(),
            deflicker_target_level:fval(p,&["deflicker_target_level"]).unwrap(),
            compensate_exposure_bias:fval(p,&["compensate_exposure_bias"]).unwrap()!=0.0,
            compensate_hilite_pres:fval(p,&["compensate_hilite_pres"]).unwrap()!=0.0,
        };
        let image_bias=ImageBias { exposure_bias:fnum(&json,"image_exif_exposure_bias"),
            highlight_preservation:fnum(&json,"image_exif_highlight_preservation").unwrap_or(0.0) };
        // Oracle cases are manual-mode float buffers, never raw u16 deflicker inputs.
        let d=commit_params(&params,image_bias,false,4,false);
        let input=read_f32(&dir.join(format!("{base}.in.f32")));
        let expected=read_f32(&dir.join(format!("{base}.out.f32")));
        assert_eq!(input.len(),width*height*4,"{stem} input size");
        assert_eq!(expected.len(),input.len(),"{stem} output size");
        let mut actual=vec![f32::NAN;input.len()];
        process(&d,&input,width*height,4,&mut actual);
        // CPU source loops over ch*npixels, so alpha is transformed too.
        let(mut max,mut maxulp,mut worst)=(0.0f32,0u64,0usize);
        for(i,(&a,&b))in actual.iter().zip(&expected).enumerate(){
            let e=(a-b).abs(); if e>max {max=e;worst=i;}
            let ua=ordered(a); let ub=ordered(b); maxulp=maxulp.max(u64::from(ua.abs_diff(ub)));
        }
        eprintln!("{image}__{case} max_abs={max:.9e} max_ulp={maxulp} worst_pixel={} channel={} expected={} actual={}",worst/4,worst%4,expected[worst],actual[worst]);
        if max != 0.0 || maxulp != 0 { failed.push(format!("{stem}: max_abs={max:.3e}, max_ulp={maxulp}")); }
    }
    assert!(failed.is_empty(),"non-bit-exact oracle cases: {failed:?}");
}

fn ordered(x:f32)->u32 { let b=x.to_bits(); if b&0x8000_0000!=0 {!b} else {b|0x8000_0000} }
fn find_value<'a>(s:&'a str,key:&str)->Option<&'a str>{let needle=format!("\"{key}\"");let i=s.find(&needle)?+needle.len();let t=&s[i..];Some(&t[t.find(':')?+1..])}
fn token<'a>(s:&'a str,key:&str)->Option<&'a str>{let v=find_value(s,key)?.trim_start();let end=v.find(|c:char|!(c.is_ascii_digit()||matches!(c,'-'|'+'|'.'|'e'|'E'))).unwrap_or(v.len());if end==0{None}else{Some(&v[..end])}}
fn fval(s:&str,keys:&[&str])->Option<f32>{keys.iter().find_map(|k|token(s,k)?.parse().ok())}
fn usizeval(s:&str,keys:&[&str])->Option<usize>{keys.iter().find_map(|k|token(s,k)?.parse().ok())}
/// Read exact float bits when fixture JSON provides `{v,bits}`.
fn fnum(s:&str,key:&str)->Option<f32>{let v=find_value(s,key)?.trim_start();if v.starts_with('{'){let b=find_value(v,"bits")?.trim_start().trim_start_matches('"');let hex=b.strip_prefix("0x")?;let end=hex.find('"')?;return u32::from_str_radix(&hex[..end],16).ok().map(f32::from_bits);}fval(s,&[key])}
fn read_f32(path:&Path)->Vec<f32>{let b=fs::read(path).unwrap_or_else(|e|panic!("{}: {e}",path.display()));assert_eq!(b.len()%4,0);b.chunks_exact(4).map(|x|f32::from_le_bytes([x[0],x[1],x[2],x[3]])).collect()}
