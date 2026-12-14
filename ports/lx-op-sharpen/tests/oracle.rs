use lx_op_sharpen::{commit, process, Params};
use std::{fs, path::{Path, PathBuf}};

const FIXTURES: &str = r"C:\Dev\LUMINEXIS\ports\fixtures\sharpen";
const TOLERANCE: f32 = 1.0e-5;

#[test]
fn fixture_cases_match_darktable() {
    let dir=PathBuf::from(FIXTURES);
    if !dir.exists() { eprintln!("skipping sharpen oracle: fixture folder missing ({})",dir.display()); return; }
    let mut cases=fs::read_dir(&dir).expect("fixture directory").map(|e|e.unwrap().path())
        .filter(|p|p.extension().and_then(|x|x.to_str())==Some("json")).collect::<Vec<_>>();
    cases.sort();
    if cases.is_empty() { eprintln!("skipping sharpen oracle: no .json cases in {}",dir.display()); return; }
    let mut failed=Vec::new();
    for meta in cases {
        let stem=meta.file_stem().expect("fixture stem").to_string_lossy();
        let base=stem.strip_suffix(".json").unwrap_or(&stem);
        let (image,case)=base.split_once("__").unwrap_or((base,""));
        let json=fs::read_to_string(&meta).expect("fixture json");
        let width=usizeval(&json,&["width","w"]).unwrap_or_else(||panic!("{stem}: missing width/w"));
        let height=usizeval(&json,&["height","h"]).unwrap_or_else(||panic!("{stem}: missing height/h"));
        let pj=find_value(&json,"params").unwrap_or_else(||panic!("{stem}: missing params"));
        let params=Params { radius: fval(pj,&["radius"]).unwrap_or_else(||panic!("{stem}: missing radius")),
            amount:fval(pj,&["amount"]).unwrap_or_else(||panic!("{stem}: missing amount")),
            threshold:fval(pj,&["threshold"]).unwrap_or_else(||panic!("{stem}: missing threshold")) };
        let roi_scale=fnum(&json,"roi_scale").unwrap_or_else(||panic!("{stem}: missing roi_scale/scale"));
        let iscale=fnum(&json,"iscale").unwrap_or_else(||panic!("{stem}: missing iscale"));
        let input=read_f32(&dir.join(format!("{base}.in.f32")));
        let expected=read_f32(&dir.join(format!("{base}.out.f32")));
        assert_eq!(input.len(),width*height*4,"{stem} input size");
        assert_eq!(expected.len(),input.len(),"{stem} output size");
        let mut actual=vec![f32::NAN;input.len()]; process(&commit(&params),&input,width,height,roi_scale,iscale,&mut actual);
        let (mut max,mut sum,mut n,mut worst,mut maxulp)=(0.0f32,0.0f64,0usize,0usize,0i64);
        for (i,(&a,&b)) in actual.iter().zip(&expected).enumerate() {
            if i%4==3 {continue;} let e=(a-b).abs(); if e>max {max=e; worst=i;} sum+=e as f64; n+=1;
            let u=(a.to_bits() as i32 as i64-b.to_bits() as i32 as i64).abs(); if a.signum()==b.signum() && u>maxulp {maxulp=u;}
        }
        eprintln!("{image}__{case} max={max:.9e} mean={:.9e} worst exp={} got={} max_ulp={maxulp}",sum/n.max(1) as f64,expected[worst],actual[worst]);
        if max>TOLERANCE {failed.push(format!("{stem} max {max:.3e}"));}
    }
    assert!(failed.is_empty(),"cases over tolerance {TOLERANCE}: {failed:?}");
}

fn find_value<'a>(s:&'a str,key:&str)->Option<&'a str>{
    let needle=format!("\"{key}\""); let i=s.find(&needle)?+needle.len();
    let t=&s[i..]; Some(&t[t.find(':')?+1..])
}
fn token<'a>(s:&'a str,key:&str)->Option<&'a str>{
    let v=find_value(s,key)?.trim_start();
    let end=v.find(|c:char| !(c.is_ascii_digit()||matches!(c,'-'|'+'|'.'|'e'|'E'))).unwrap_or(v.len());
    if end==0 {None}else{Some(&v[..end])}
}
fn fval(s:&str,keys:&[&str])->Option<f32>{keys.iter().find_map(|k|token(s,k)?.parse().ok())}
fn usizeval(s:&str,keys:&[&str])->Option<usize>{keys.iter().find_map(|k|token(s,k)?.parse().ok())}
fn read_f32(path:&Path)->Vec<f32>{
    let b=fs::read(path).unwrap_or_else(|e|panic!("{}: {e}",path.display())); assert_eq!(b.len()%4,0);
    b.chunks_exact(4).map(|x|f32::from_le_bytes([x[0],x[1],x[2],x[3]])).collect()
}

/// Exact fixture float: prefers the hex bit pattern in `{"v":..,"bits":"0x.."}`, else a plain number.
fn fnum(s:&str,key:&str)->Option<f32>{
    let v=find_value(s,key)?.trim_start();
    if v.starts_with('{') {
        let b=find_value(v,"bits")?.trim_start().trim_start_matches('"');
        let hex=b.strip_prefix("0x")?; let end=hex.find('"')?;
        return u32::from_str_radix(&hex[..end],16).ok().map(f32::from_bits);
    }
    fval(s,&[key])
}
