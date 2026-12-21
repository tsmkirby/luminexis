#![allow(dead_code)]

use lx_op_rotatepixels::{commit_params, reload_defaults, Committed, Interpolator, Params, Roi};
use std::{fs, path::PathBuf};

pub const SYNTHETIC: [&str; 6] = ["full", "tile", "scaled", "edge", "identity", "disabled"];
pub const CORPUS: [&str; 2] = ["finepix-s2pro", "finepix-s5000"];

pub fn directory() -> PathBuf {
    std::env::var_os("LX_ROTATEPIXELS_CAPTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .ancestors()
                .find(|p| p.join("docs/PORTING.md").is_file())
                .expect("workspace root")
                .join("target/p704")
        })
}

struct Words<'a>(&'a [u8]);
impl Words<'_> {
    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.take(4).try_into().unwrap())
    }
    fn floats(&mut self, count: usize) -> Vec<f32> {
        (0..count).map(|_| f32::from_bits(self.u32())).collect()
    }
    fn points(&mut self, count: usize) -> Vec<[f32; 2]> {
        (0..count)
            .map(|_| std::array::from_fn(|_| f32::from_bits(self.u32())))
            .collect()
    }
    fn take(&mut self, count: usize) -> &[u8] {
        let (head, tail) = self.0.split_at(count);
        self.0 = tail;
        head
    }
    fn params(&mut self) -> Params {
        Params::from_bytes(self.take(12).try_into().unwrap())
    }
    fn roi(&mut self) -> Roi {
        let [x, y, width, height, scale] = std::array::from_fn(|_| self.u32());
        Roi::new(
            x as i32,
            y as i32,
            width as i32,
            height as i32,
            f32::from_bits(scale),
        )
    }
}

pub struct Capture {
    pub name: String,
    pub defaults: Params,
    pub default_enabled: bool,
    pub committed: Committed,
    pub oracle_defaults: Params,
    pub oracle_flags: [u32; 5],
    pub oracle_data: [u32; 6],
    pub oracle_full_out: Roi,
    pub oracle_required: Roi,
    pub iscale: f32,
    pub full_in: Roi,
    pub roi_in: Roi,
    pub roi_out: Roi,
    pub filter: Interpolator,
    pub points: Vec<[f32; 2]>,
    pub forward: Vec<[f32; 2]>,
    pub backward: Vec<[f32; 2]>,
    pub mask: Vec<f32>,
    pub input: Vec<f32>,
    pub output: Vec<f32>,
}

fn read(name: &str, suffix: &str) -> Vec<u8> {
    let path = directory().join(format!("{name}.{suffix}"));
    fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

pub fn load(case: &str, filter: Interpolator, workers: usize) -> Capture {
    let name = format!("{case}-{}", filter.name());
    let input = read(&name, "in");
    let oracle = read(&name, &format!("{workers}.out"));
    let mut input = Words(&input);
    let mut oracle = Words(&oracle);
    let (defaults, default_enabled) = reload_defaults(input.u32());
    let _aspect = input.u32();
    let iscale = f32::from_bits(input.u32());
    let full_in = input.roi();
    let mut roi_in = input.roi();
    let mut roi_out = input.roi();
    let explicit = input.params();
    let params = if input.u32() != 0 { explicit } else { defaults };
    let committed = commit_params(params, input.u32() != 0);
    let points_count = input.u32() as usize;
    let points = input.points(points_count);
    let oracle_defaults = oracle.params();
    let oracle_flags = std::array::from_fn(|_| oracle.u32());
    let oracle_data = std::array::from_fn(|_| oracle.u32());
    let oracle_full_out = oracle.roi();
    let oracle_required = oracle.roi();
    if roi_in.width == 0 {
        roi_in = oracle_required;
    }
    if roi_out.width == 0 {
        roi_out = oracle_full_out;
    }
    let area = roi_out.width as usize * roi_out.height as usize;
    let forward = oracle.points(points_count);
    let backward = oracle.points(points_count);
    let mask = oracle.floats(area);
    let output = oracle.floats(area * 4);
    let input_pixels = input.floats(roi_in.width as usize * roi_in.height as usize * 4);
    assert!(
        input.0.is_empty() && oracle.0.is_empty(),
        "trailing fixture data {name}"
    );
    Capture {
        name,
        defaults,
        default_enabled,
        committed,
        oracle_defaults,
        oracle_flags,
        oracle_data,
        oracle_full_out,
        oracle_required,
        iscale,
        full_in,
        roi_in,
        roi_out,
        filter,
        points,
        forward,
        backward,
        mask,
        input: input_pixels,
        output,
    }
}
