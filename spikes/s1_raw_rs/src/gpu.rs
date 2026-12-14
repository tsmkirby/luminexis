//! Offscreen wgpu compute benchmark of the exposure + sigmoid stage on a 1600x1067 linear Rec.2020 f32 image.
use crate::pipeline::*;
use std::time::Instant;
use wgpu::util::DeviceExt;

const WGSL: &str = r#"
struct P { scale: f32, white: f32, paper_exp: f32, fog: f32, film_pow: f32, paper_pow: f32, hue: f32, n: u32 };
@group(0) @binding(0) var<uniform> p: P;
@group(0) @binding(1) var<storage, read> src: array<f32>;
@group(0) @binding(2) var<storage, read_write> dst: array<f32>;

fn ll(v: f32) -> f32 {
  let c = max(v, 0.0);
  let film = pow(p.fog + c, p.film_pow);
  let paper = p.white * pow(film / (p.paper_exp + film), p.paper_pow);
  if (paper != paper) { return p.white; }
  return paper;
}

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
  let i = gid.x;
  if (i >= p.n) { return; }
  let b = i * 3u;
  let v = vec3<f32>(src[b], src[b + 1u], src[b + 2u]) * p.scale;
  let avg = max((v.x + v.y + v.z) / 3.0, 0.0);
  let mn = min(v.x, min(v.y, v.z));
  var sat = 1.0;
  if (mn < 0.0) { sat = -avg / (mn - avg); }
  let r = vec3<f32>(avg) + sat * (v - vec3<f32>(avg));
  let pc = vec3<f32>(ll(r.x), ll(r.y), ll(r.z));
  var mi = 2u; var md = 1u; var ma = 0u;
  if (r.x >= r.y) {
    if (r.y > r.z) { mi = 2u; md = 1u; ma = 0u; }
    else if (r.z > r.x) { mi = 1u; md = 0u; ma = 2u; }
    else if (r.z > r.y) { mi = 1u; md = 2u; ma = 0u; }
    else { mi = 2u; md = 1u; ma = 0u; }
  } else {
    if (r.x >= r.z) { mi = 2u; md = 0u; ma = 1u; }
    else if (r.z > r.y) { mi = 0u; md = 1u; ma = 2u; }
    else { mi = 0u; md = 2u; ma = 1u; }
  }
  var ra = array<f32, 3>(r.x, r.y, r.z);
  var pa = array<f32, 3>(pc.x, pc.y, pc.z);
  var oa = array<f32, 3>(0.0, 0.0, 0.0);
  let h = p.hue;
  let chroma = ra[ma] - ra[mi];
  var midscale = 0.0;
  if (chroma != 0.0) { midscale = (ra[md] - ra[mi]) / chroma; }
  let full = pa[mi] + (pa[ma] - pa[mi]) * midscale;
  let naive_mid = (1.0 - h) * pa[md] + h * full;
  let pc_energy = pa[0] + pa[1] + pa[2];
  let naive_energy = pa[mi] + naive_mid + pa[ma];
  let mm = ra[mi] + ra[md];
  var bf = 0.0;
  if (mm != 0.0) { bf = 2.0 * ra[mi] / mm; }
  let et = bf * pc_energy + (1.0 - bf) * naive_energy;
  if (naive_mid <= pa[md]) {
    let cm = ((1.0 - h) * pa[md] + h * (midscale * pa[ma] + (1.0 - midscale) * (et - pa[ma]))) / (1.0 + h * (1.0 - midscale));
    oa[mi] = et - pa[ma] - cm; oa[md] = cm; oa[ma] = pa[ma];
  } else {
    let cm = ((1.0 - h) * pa[md] + h * (pa[mi] * (1.0 - midscale) + midscale * (et - pa[mi]))) / (1.0 + h * midscale);
    oa[mi] = pa[mi]; oa[md] = cm; oa[ma] = et - pa[mi] - cm;
  }
  dst[b] = oa[0]; dst[b + 1u] = oa[1]; dst[b + 2u] = oa[2];
}
"#;

fn read_npy(path: &str) -> (Vec<usize>, Vec<f32>) {
    let b = std::fs::read(path).unwrap();
    let hl = u16::from_le_bytes([b[8], b[9]]) as usize;
    let hdr = std::str::from_utf8(&b[10..10 + hl]).unwrap();
    let s = hdr.split("shape': (").nth(1).unwrap().split(')').next().unwrap();
    let shape: Vec<usize> = s.split(',').filter_map(|t| t.trim().parse().ok()).collect();
    let data: Vec<f32> = b[10 + hl..].chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    (shape, data)
}

fn pct(v: &mut Vec<f64>, q: f64) -> f64 { v.sort_by(|a, b| a.partial_cmp(b).unwrap()); v[((v.len() - 1) as f64 * q).round() as usize] }

pub fn bench(npy: &str) {
    // input: box-downsample the Leica pre-sigmoid linear Rec.2020 image to 1600x1067
    let (sh, full) = read_npy(npy);
    let (fh, fw) = (sh[0], sh[1]);
    let (tw, th) = (1600usize, 1067usize);
    let mut img = vec![0f32; tw * th * 3];
    for y in 0..th { for x in 0..tw {
        let (x0, x1) = (x * fw / tw, ((x + 1) * fw / tw).max(x * fw / tw + 1));
        let (y0, y1) = (y * fh / th, ((y + 1) * fh / th).max(y * fh / th + 1));
        let mut s = [0f32; 3]; let mut n = 0f32;
        for yy in y0..y1 { for xx in x0..x1 { for k in 0..3 { s[k] += full[(yy * fw + xx) * 3 + k]; } n += 1.0; } }
        for k in 0..3 { img[(y * tw + x) * 3 + k] = s[k] / n; }
    } }
    let npx = tw * th;
    let sg = sigmoid_params(1.5, 0.0, 100.0, 0.0152, 100.0);

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() })).expect("adapter");
    let info = adapter.get_info();
    println!("GPU adapter: {} ({:?}), driver {} {}", info.name, info.backend, info.driver, info.driver_info);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("device");
    let bytes = (npx * 3 * 4) as u64;
    let src = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&img), usage: wgpu::BufferUsages::STORAGE });
    let dst = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: bytes, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: false });
    let stage = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: bytes, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    let ubuf = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 32, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(WGSL.into()) });
    let pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: None, layout: None, module: &module, entry_point: Some("main"), compilation_options: Default::default(), cache: None });
    let bg = device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &pipe.get_bind_group_layout(0), entries: &[
        wgpu::BindGroupEntry { binding: 0, resource: ubuf.as_entire_binding() },
        wgpu::BindGroupEntry { binding: 1, resource: src.as_entire_binding() },
        wgpu::BindGroupEntry { binding: 2, resource: dst.as_entire_binding() } ] });

    let params = |ev: f32| -> [u8; 32] {
        let f = [ev.exp2(), sg.white, sg.paper_exp, sg.fog, sg.film_pow, sg.paper_pow, sg.hue_pres];
        let mut b = [0u8; 32];
        for (i, v) in f.iter().enumerate() { b[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes()); }
        b[28..32].copy_from_slice(&(npx as u32).to_le_bytes());
        b
    };
    let dispatch = |readback: bool| {
        let mut enc = device.create_command_encoder(&Default::default());
        { let mut pass = enc.begin_compute_pass(&Default::default()); pass.set_pipeline(&pipe); pass.set_bind_group(0, &bg, &[]); pass.dispatch_workgroups(((npx + 63) / 64) as u32, 1, 1); }
        if readback { enc.copy_buffer_to_buffer(&dst, 0, &stage, 0, bytes); }
        queue.submit(Some(enc.finish()));
    };
    let wait = || { let _ = device.poll(wgpu::PollType::wait_indefinitely()); };
    let evs: Vec<f32> = (0..200u32).map(|i| { let x = (i.wrapping_mul(2654435761) >> 8) as f32 / (1u32 << 24) as f32; -2.0 + 4.0 * x }).collect();

    for ev in [0.0f32, 0.5] { queue.write_buffer(&ubuf, 0, &params(ev)); dispatch(false); wait(); }

    let mut ta = vec![];
    for &ev in &evs { let t = Instant::now(); queue.write_buffer(&ubuf, 0, &params(ev)); dispatch(false); wait(); ta.push(t.elapsed().as_secs_f64() * 1e3); }
    let mut tb = vec![];
    let mut maxdiff = 0f32; let mut sumdiff = 0f64; let mut cnt = 0usize;
    let mut cpu_out = vec![0f32; npx * 3];
    for (k, &ev) in evs.iter().enumerate() {
        let t = Instant::now();
        queue.write_buffer(&ubuf, 0, &params(ev)); dispatch(true);
        let sl = stage.slice(..); sl.map_async(wgpu::MapMode::Read, |r| r.unwrap()); wait();
        let gpu: Vec<f32> = bytemuck::cast_slice::<u8, f32>(&sl.get_mapped_range().unwrap()).to_vec();
        tb.push(t.elapsed().as_secs_f64() * 1e3);
        stage.unmap();
        if k % 20 == 0 {
            expo_sigmoid_cpu(&img, &mut cpu_out, ev.exp2(), &sg);
            for (a, b) in gpu.iter().zip(cpu_out.iter()) { let d = (a - b).abs(); if d > maxdiff { maxdiff = d; } sumdiff += d as f64; cnt += 1; }
        }
    }
    let mut tc = vec![];
    for &ev in &evs { let t = Instant::now(); expo_sigmoid_cpu(&img, &mut cpu_out, ev.exp2(), &sg); tc.push(t.elapsed().as_secs_f64() * 1e3); }
    println!("threads (rayon): {}", rayon::current_num_threads());
    println!("image {}x{} ({} px), 200 parameter changes (EV in [-2,2])", tw, th, npx);
    println!("GPU compute only (change->result on GPU): p50 {:.3} ms  p95 {:.3} ms  max {:.3} ms", pct(&mut ta.clone(), 0.5), pct(&mut ta.clone(), 0.95), pct(&mut ta, 1.0));
    println!("GPU compute + readback to CPU (20 MB):     p50 {:.3} ms  p95 {:.3} ms  max {:.3} ms", pct(&mut tb.clone(), 0.5), pct(&mut tb.clone(), 0.95), pct(&mut tb, 1.0));
    println!("CPU rayon                                : p50 {:.3} ms  p95 {:.3} ms  max {:.3} ms", pct(&mut tc.clone(), 0.5), pct(&mut tc.clone(), 0.95), pct(&mut tc, 1.0));
    println!("GPU vs CPU over 10 verified changes: max abs diff {:.3e}, mean abs diff {:.3e}", maxdiff, sumdiff / cnt as f64);
}
