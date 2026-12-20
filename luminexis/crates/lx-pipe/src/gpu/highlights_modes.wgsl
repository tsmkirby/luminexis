// LCh and directional inpaint. Each dispatch covers a bounded tile.
// Workgroup X is 32 and Y is 1, so a local row id is not a sensor row.

struct HlParams {
    op: u32,
    linear: u32,
    width: u32,
    height: u32,
    stride: u32,
    out_w: u32,
    out_h: u32,
    out_stride: u32,
    filters: u32,
    mwidth: u32,
    mheight: u32,
    msize: u32,
    bands: u32,
    per: u32,
    in_x: i32,
    in_y: i32,
    out_x: i32,
    out_y: i32,
    clear_n: u32,
    clear_span: u32,
    passthru: u32,
    pad_u: u32,
    clip0: f32,
    clip1: f32,
    clip2: f32,
    clip3: f32,
    corr0: f32,
    corr1: f32,
    corr2: f32,
    corr3: f32,
    lo0: f32,
    lo1: f32,
    lo2: f32,
    lo3: f32,
    gate: f32,
    pad0: f32,
    pad1: f32,
    pad2: f32,
    pad3: f32,
    pad4: f32,
}

@group(0) @binding(0) var<storage, read> src: array<f32>;
@group(0) @binding(1) var<storage, read_write> dst: array<f32>;
@group(0) @binding(2) var<storage, read> params: HlParams;
@group(0) @binding(3) var<storage, read> xt: array<u32>;
@group(0) @binding(4) var<storage, read_write> scan_state: array<vec4<f32>>;

fn component(v: vec3<f32>, c: u32) -> f32 {
    if c == 0u { return v.r; }
    if c == 1u { return v.g; }
    if c == 2u { return v.b; }
    return 0.0;
}

fn hadd(a: f32, b: f32) -> f32 { return f32(f64(a) + f64(b)); }
fn hsub(a: f32, b: f32) -> f32 { return f32(f64(a) - f64(b)); }
fn hmul(a: f32, b: f32) -> f32 { return f32(f64(a) * f64(b)); }

fn clip_at(c: u32) -> f32 {
    if (c == 0u) { return params.clip0; }
    if (c == 1u) { return params.clip1; }
    if (c == 2u) { return params.clip2; }
    return params.clip3;
}

fn fcol(row: u32, col: u32) -> u32 {
    if (params.filters == 9u) {
        let irow = (row + 600u) % 6u;
        let icol = (col + 600u) % 6u;
        return xt[irow * 6u + icol];
    }
    let r = (row << 1u) & 14u;
    let c = col & 1u;
    return (params.filters >> ((r + c) << 1u)) & 3u;
}

fn lch_reconstruct(rgb: vec3<f32>, original: vec3<f32>) -> vec3<f32> {
    let l = hmul(hadd(hadd(rgb.r, rgb.g), rgb.b), 0.3333333333333333);
    var c = f32(f64(hsub(rgb.r, rgb.g)) * 1.7320508075688772935lf);
    var h = hsub(hsub(hmul(2.0, rgb.b), rgb.g), rgb.r);
    if rgb.r != rgb.g && rgb.g != rgb.b {
        let co = f32(f64(hsub(original.r, original.g)) * 1.7320508075688772935lf);
        let ho = hsub(hsub(hmul(2.0, original.b), original.g), original.r);
        let ratio = sqrt(hadd(hmul(ho, ho), hmul(co, co)) / hadd(hmul(h, h), hmul(c, c)));
        c = hmul(c, ratio);
        h = hmul(h, ratio);
    }
    let base = f64(hsub(l, hmul(h, 0.1666666666666667)));
    let chroma = f64(c) * 0.28867513459481288225lf;
    return vec3<f32>(f32(base + chroma), f32(base - chroma), hadd(l, hmul(h, 0.3333333333333333)));
}

fn lch_at(x: u32, y: u32) {
    if x >= params.out_w || y >= params.out_h { return; }
    let xt_sensor = params.filters == 9u;
    let stride = select(params.out_w, params.stride, xt_sensor);
    let k = y * stride + x;
    let val = src[k];
    let clip = params.clip0;
    let o = y * params.out_stride + x;
    if !xt_sensor {
        if x + 1u == params.out_w || y + 1u == params.out_h {
            dst[o] = min(val, clip);
            return;
        }
        var rgb = vec3<f32>(0.0, -3.402823466e38, 0.0);
        var gmin = 3.402823466e38;
        var clipped = false;
        for (var dy = 0u; dy < 2u; dy++) {
            let j = y + dy;
            for (var dx = 0u; dx < 2u; dx++) {
                let i = x + dx;
                let v = src[j * stride + i];
                clipped = clipped || v > clip;
                let c = fcol(j, i);
                if c == 1u {
                    gmin = min(gmin, v);
                    rgb.g = max(rgb.g, v);
                } else if c == 0u { rgb.r = v; }
                else if c == 2u { rgb.b = v; }
            }
        }
        dst[o] = val;
        if clipped {
            let color = fcol(y, x);
            dst[o] = 0.0;
            if color < 3u {
                dst[o] = component(lch_reconstruct(rgb, min(vec3<f32>(rgb.r, gmin, rgb.b), vec3<f32>(clip))), color);
            }
        }
        return;
    }
    if x < 2u || y < 2u || x + 2u >= params.out_w || y + 2u >= params.out_h {
        dst[o] = min(val, clip);
        return;
    }
    var ring = false;
    for (var dy = 0u; dy < 3u; dy++) {
        let j = y - 1u + dy;
        for (var dx = 0u; dx < 3u; dx++) {
            let i = x - 2u + dx;
            ring = ring || src[j * stride + i] > clip;
        }
    }
    var clipped = ring;
    if val <= clip && ring {
        for (var dy = 0u; dy < 3u; dy++) {
            let top = y - 2u + dy;
            for (var dx = 0u; dx < 3u; dx++) {
                let left = x - 2u + dx;
                var any_clip = false;
                for (var ky = 0u; ky < 3u; ky++) {
                    let j = top + ky;
                    for (var kx = 0u; kx < 3u; kx++) {
                        let i = left + kx;
                        any_clip = any_clip || src[j * stride + i] > clip;
                    }
                }
                clipped = clipped && any_clip;
            }
        }
    }
    if val <= clip && !clipped { dst[o] = val; return; }
    var mean = array<f32, 3>(0.0, 0.0, 0.0);
    var maximum = array<f32, 3>(-3.402823466e38, -3.402823466e38, -3.402823466e38);
    var count = array<f32, 3>(0.0, 0.0, 0.0);
    for (var dy = 0u; dy < 3u; dy++) {
        let j = y - 1u + dy;
        for (var dx = 0u; dx < 3u; dx++) {
            let i = x - 1u + dx;
            let c = fcol(j, i);
            let v = src[j * stride + i];
            if c >= 3u { return; }
            mean[c] = hadd(mean[c], v);
            maximum[c] = max(maximum[c], v);
            count[c] += 1.0;
        }
    }
    let rgb = vec3<f32>(maximum[0], maximum[1], maximum[2]);
    let avg = vec3<f32>(mean[0], mean[1], mean[2]) / vec3<f32>(count[0], count[1], count[2]);
    dst[o] = component(lch_reconstruct(rgb, min(avg, vec3<f32>(clip))), fcol(y,x));
}

// Explicit scalar selection avoids the NVIDIA Vulkan compiler crash from
// dynamically indexing the scan ratio arrays in the bounded inpaint loop.
fn ratio_offset(a: u32, b: u32) -> i32 {
    if a == b { return 0; }
    let magnitude = i32(a + b);
    return select(magnitude, -magnitude, a < b);
}

fn ratio_at(v: vec4<f32>, i: u32) -> f32 {
    if i == 0u { return v.x; }
    if i == 1u { return v.y; }
    if i == 2u { return v.z; }
    return v.w;
}

fn inpaint_line(line: u32, vertical: bool) {
    let lines = select(params.out_h, params.out_w, vertical);
    let length = select(params.out_w, params.out_h, vertical);
    if line >= lines { return; }
    let w = i32(params.out_w);
    let h = i32(params.out_h);
    let xt_sensor = params.filters == 9u;
    let stride = select(w, i32(params.stride), xt_sensor);
    let clip_max = max(max(params.clip0, params.clip1), params.clip2);

    {
        let reverse = params.pad_u;
        let scan_pass = select(0u, 2u, vertical) + reverse;
        let dir = select(1, -1, reverse == 1u);
        let offset = select(dir, dir * w, vertical);
        let cross = select(w, 1, vertical);
        var ratio = 1.0;
        var ratios = vec4<f32>(1.0);
        if params.clear_span != 0u {
            let saved = scan_state[line];
            ratio = saved.x;
            ratios = saved;
        }
        for (var local = 0u; local < 64u; local++) {
            let step = params.clear_span + local;
            if step >= length { break; }
            let k = select(step, length - 1u - step, reverse == 1u);
            let j = i32(select(line, k, vertical));
            let i = i32(select(k, line, vertical));
            let p = j * stride + i;
            let o = u32(j * w + i);
            let value = src[u32(p)];
            if i == 0 || j == 0 || i == w - 1 || j == h - 1 {
                if scan_pass == 3u { dst[o] = select(value, min(value, clip_max), xt_sensor); }
                continue;
            }
            let f0 = fcol(u32(j), u32(i));
            let nd = select(1, dir, xt_sensor);
            let f1 = fcol(u32(j + select(0, nd, vertical)), u32(i + select(nd, 0, vertical)));
            let c0 = clip_at(f0);
            let c1 = clip_at(f1);
            let next = src[u32(p + offset)];
            let unclipped = value < c0 && value > 1e-5 && next < c1 && next > 1e-5;
            var add = 0.0;
            if xt_sensor {
                if f0 >= 3u || f1 >= 3u { return; }
                if f0 != f1 && unclipped {
                    let r = ratio_offset(f0, f1);
                    let idx = u32(abs(r));
                    let sample = select(value / next, next / value, r > 0);
                    let updated = hmul(hadd(hmul(3.0, ratio_at(ratios, idx)), sample), 0.25);
                    if idx == 1u { ratios.y = updated; }
                    else if idx == 2u { ratios.z = updated; }
                    else if idx == 3u { ratios.w = updated; }
                }
                if value >= c0 - 1e-5 {
                    var neighbour = next;
                    var f = f1;
                    if f0 == f1 {
                        let lj = j + select(-1, dir, vertical);
                        let li = i + select(dir, -1, vertical);
                        let fl = fcol(u32(lj), u32(li));
                        if fl != f0 {
                            neighbour = src[u32(p + offset - cross)];
                            f = fl;
                        } else {
                            neighbour = src[u32(p + offset + cross)];
                            f = fcol(u32(j + select(1, dir, vertical)), u32(i + select(dir, 1, vertical)));
                        }
                    }
                    let limit = max(c0, clip_at(f));
                    if f >= 3u { return; }
                    let r = ratio_offset(f0, f);
                    add = limit;
                    if neighbour < clip_at(f) - 1e-5 {
                        if r > 0 { add = min(neighbour / ratio_at(ratios, u32(r)), limit); }
                        else { add = min(hmul(neighbour, ratio_at(ratios, u32(-r))), limit); }
                    }
                }
            } else {
                if unclipped {
                    let sample = select(next / value, value / next, (k & 1u) != 0u);
                    ratio = hmul(hadd(hmul(3.0, ratio), sample), 0.25);
                }
                if value >= c0 - 1e-5 {
                    add = select(next / ratio, hmul(next, ratio), (k & 1u) != 0u);
                    if next >= c1 - 1e-5 { add = max(c0, c1); }
                }
            }
            if value >= c0 - 1e-5 {
                if scan_pass == 0u { dst[o] = add; }
                else if scan_pass == 3u {
                    let avg = hmul(hadd(dst[o], add), 0.25);
                    dst[o] = select(avg, min(avg, clip_max), xt_sensor);
                } else { dst[o] = hadd(dst[o], add); }
            } else if scan_pass == 3u { dst[o] = value; }
        }
        if xt_sensor { scan_state[line] = ratios; }
        else { scan_state[line] = vec4<f32>(ratio); }
    }
}
@compute @workgroup_size(32, 1, 1)
fn lch(@builtin(global_invocation_id) gid: vec3<u32>) {
    lch_at(gid.x + params.clear_n, gid.y + params.clear_span);
}

@compute @workgroup_size(32, 1, 1)
fn inpaint(@builtin(global_invocation_id) gid: vec3<u32>) {
    inpaint_line(gid.x + params.clear_n, params.op == 11u);
}
