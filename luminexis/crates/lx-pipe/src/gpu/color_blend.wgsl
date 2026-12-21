// SPDX-License-Identifier: GPL-3.0-or-later
// Lab and display RGB selectors from darktable's blendop.cl.

const tau: f32 = 6.283185307179586;

fn blend_hue(a: f32, b: f32, weight: f32) -> f32 {
    let distance = abs(a - b);
    var step = weight;
    if distance > 0.5 {
        step = -weight * (1.0 - distance) / distance;
    }
    return (a * (1.0 - step) + b * step + 1.0) % 1.0;
}

fn blend_lch(lab: vec3<f32>) -> vec3<f32> {
    let small = min(abs(lab.y), abs(lab.z));
    let large = max(abs(lab.y), abs(lab.z));
    let chroma = select(sqrt(fma(large, large, small * small)), large, small == 0.0);
    return vec3<f32>(lab.x, chroma, lab_hue(lab.y, lab.z));
}

fn blend_hsl(rgb: vec3<f32>) -> vec3<f32> {
    let lo = min(rgb.x, min(rgb.y, rgb.z));
    let hi = max(rgb.x, max(rgb.y, rgb.z));
    let delta = hi - lo;
    let lightness = (hi + lo) / 2.0;
    if abs(hi) <= 1e-6 || abs(delta) <= 1e-6 {
        return vec3<f32>(0.0, 0.0, lightness);
    }
    let saturation = delta / select(2.0 - hi - lo, hi + lo, lightness < 0.5);
    let d = ((vec3<f32>(hi) - rgb) / 6.0 + vec3<f32>(delta / 2.0)) / delta;
    var hue = 2.0 / 3.0 + d.y - d.x;
    if rgb.x == hi {
        hue = d.z - d.y;
    } else if rgb.y == hi {
        hue = 1.0 / 3.0 + d.x - d.z;
    }
    return vec3<f32>(hue - floor(hue), saturation, lightness);
}

fn hue_to_rgb(lo: f32, hi: f32, hue: f32) -> f32 {
    let h = hue - floor(hue);
    if 6.0 * h < 1.0 { return lo + (hi - lo) * 6.0 * h; }
    if 2.0 * h < 1.0 { return hi; }
    if 3.0 * h < 2.0 { return lo + (hi - lo) * (2.0 / 3.0 - h) * 6.0; }
    return lo;
}

fn blend_hsl_to_rgb(hsl: vec3<f32>) -> vec3<f32> {
    let h = hsl.x;
    let s = hsl.y;
    let l = hsl.z;
    if s < 1e-6 { return vec3<f32>(l); }
    let hi = select((l + s) - s * l, l * (1.0 + s), l < 0.5);
    let lo = 2.0 * l - hi;
    return vec3<f32>(
        hue_to_rgb(lo, hi, h + 1.0 / 3.0),
        hue_to_rgb(lo, hi, h),
        hue_to_rgb(lo, hi, h - 1.0 / 3.0),
    );
}

fn blend_hsv(rgb: vec3<f32>) -> vec3<f32> {
    let lo = min(rgb.x, min(rgb.y, rgb.z));
    let hi = max(rgb.x, max(rgb.y, rgb.z));
    let delta = hi - lo;
    if abs(hi) <= 1e-6 || abs(delta) <= 1e-6 {
        return vec3<f32>(0.0, 0.0, hi);
    }
    var hue = 4.0 + (rgb.x - rgb.y) / delta;
    if rgb.x == hi {
        hue = (rgb.y - rgb.z) / delta;
    } else if rgb.y == hi {
        hue = 2.0 + (rgb.z - rgb.x) / delta;
    }
    hue /= 6.0;
    return vec3<f32>(hue - floor(hue), delta / hi, hi);
}

fn blend_hsv_to_rgb(hsv: vec3<f32>) -> vec3<f32> {
    let s = hsv.y;
    let v = hsv.z;
    if abs(s) < 1e-6 { return vec3<f32>(v); }
    let h = 6.0 * hsv.x;
    let sector = floor(h);
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * (h - sector));
    let t = v * (1.0 - s * (1.0 - (h - sector)));
    switch i32(sector) {
        case 0: { return vec3<f32>(v, t, p); }
        case 1: { return vec3<f32>(q, v, p); }
        case 2: { return vec3<f32>(p, v, t); }
        case 3: { return vec3<f32>(p, q, v); }
        case 4: { return vec3<f32>(t, p, v); }
        default: { return vec3<f32>(v, p, q); }
    }
}

fn blend_components(
    mode: u32, a: vec3<f32>, b: vec3<f32>, weight: f32, lab: bool,
) -> vec3<f32> {
    let zero = vec3<f32>(0.0);
    let one = vec3<f32>(1.0);
    if lab {
        let lo = vec3<f32>(0.0, -1.0, -1.0);
        let first = clamp(a, lo, one);
        let second = clamp(b, lo, one);
        if mode == 0x10u {
            return vec3<f32>(clamp(a.x * (1.0 - weight) + b.x * weight, 0.0, 1.0), first.yz);
        }
        let ca = blend_lch(first);
        let cb = blend_lch(second);
        let chroma = select(ca.y * (1.0 - weight) + cb.y * weight, ca.y, mode == 0x12u);
        var hue = ca.z;
        if mode != 0x11u {
            hue = blend_hue(ca.z, cb.z, weight);
        }
        let angle = tau * hue;
        return clamp(vec3<f32>(select(ca.x, cb.x, mode == 0x16u),
            cos(angle) * chroma, sin(angle) * chroma), lo, one);
    }
    if mode == 0x1cu || mode == 0x1du {
        let ha = blend_hsv(a);
        let hb = blend_hsv(b);
        if mode == 0x1cu {
            return blend_hsv_to_rgb(vec3<f32>(ha.xy, ha.z * (1.0 - weight) + hb.z * weight));
        }
        let first = tau * ha.x;
        let second = tau * hb.x;
        let d = ha.y * cos(first) * (1.0 - weight) + hb.y * cos(second) * weight;
        let s = ha.y * sin(first) * (1.0 - weight) + hb.y * sin(second) * weight;
        let magnitude = length(vec2<f32>(s, d));
        var hue = 0.0;
        if magnitude != 0.0 {
            hue = (atan2(s, d) / tau + 1.0) % 1.0;
        }
        return blend_hsv_to_rgb(vec3<f32>(hue, magnitude, ha.z));
    }
    let ha = blend_hsl(clamp(a, zero, one));
    let hb = blend_hsl(clamp(b, zero, one));
    var hsl = ha;
    if mode == 0x10u {
        hsl.z = ha.z * (1.0 - weight) + hb.z * weight;
    }
    if mode == 0x11u || mode == 0x13u || mode == 0x16u {
        hsl.y = ha.y * (1.0 - weight) + hb.y * weight;
    }
    if mode == 0x12u || mode == 0x13u || mode == 0x16u {
        hsl.x = blend_hue(ha.x, hb.x, weight);
    }
    if mode == 0x16u {
        hsl.z = hb.z;
    }
    return clamp(blend_hsl_to_rgb(hsl), zero, one);
}

fn bounded_blend(mode: u32, a: vec3<f32>, b: vec3<f32>, w: f32, lab: bool) -> vec3<f32> {
    let zero = vec3<f32>(0.0);
    let one = vec3<f32>(1.0);
    let lo = select(zero, vec3<f32>(0.0, -1.0, -1.0), lab);
    let base = a * (1.0 - w);
    let mixed = base + b * w;
    if mode == 0x10u || mode == 0x11u || mode == 0x12u || mode == 0x13u || mode == 0x16u {
        return blend_components(mode, a, b, w, lab);
    }
    switch mode {
        case 0x19u: { return clamp(mixed, lo, one); }
        case 0x1au, 0x1eu: { return select(a, vec3<f32>(mixed.x, a.yz), lab); }
        case 0x1bu: { return select(a, vec3<f32>(a.x, mixed.yz), lab); }
        case 0x1fu: { return select(a, vec3<f32>(a.x, mixed.y, a.z), lab); }
        case 0x20u: { return select(a, vec3<f32>(a.xy, mixed.z), lab); }
        case 0x1cu, 0x1du: {
            if lab { return a; }
            return blend_components(mode, a, b, w, false);
        }
        case 0x21u, 0x22u, 0x23u: {
            var color = a;
            if !lab {
                let channel = mode - 0x21u;
                color[channel] = mixed[channel];
            }
            return color;
        }
        default: {}
    }

    let offset = abs(lo);
    let span = one + offset;
    let la = clamp(a + offset, zero, span);
    let lb = clamp(b + offset, zero, span);
    let half = span * 0.5;
    let twice = span * 2.0;
    var op: vec3<f32>;
    var amount = w;
    var color: vec3<f32>;
    switch mode {
        case 2u, 3u: {
            op = select(max(a, b), min(a, b), mode == 3u);
            color = clamp(base + op * w, lo, one);
            if lab {
                let delta = abs(color.x - a.x);
                color = vec3<f32>(color.x,
                    clamp(a.yz * (1.0 - delta) + 0.5 * (a.yz + b.yz) * delta, lo.yz, one.yz));
            }
            return color;
        }
        case 4u: {
            color = clamp(base + a * b * w, lo, one);
        }
        case 5u: { return clamp(base + (a + b) / 2.0 * w, lo, one); }
        case 6u: { return clamp(base + (a + b) * w, lo, one); }
        case 7u: { return clamp(base + (b + a - abs(lo + one)) * w, lo, one); }
        case 8u, 0x17u: {
            if lab && mode == 0x17u {
                let d = abs(a - b) / span;
                return vec3<f32>(clamp(la.x * (1.0 - w) + max(d.x, max(d.y, d.z)) * w, 0.0, 1.0), 0.0, 0.0);
            }
            return clamp(la * (1.0 - w) + abs(la - lb) * w, zero, span) - offset;
        }
        case 9u: {
            op = span - (span - la) * (span - lb);
            color = clamp(la * (1.0 - w) + op * w, zero, span) - offset;
        }
        case 0x0au, 0x0bu, 0x0cu, 0x0du, 0x0eu, 0x0fu: {
            amount = w * w;
            switch mode {
                case 0x0au, 0x0cu: {
                    let control = select(la, lb, mode == 0x0cu);
                    op = select(twice * la * lb,
                        span - (span - twice * (la - half)) * (span - lb), control > half);
                }
                case 0x0bu: {
                    op = select(la * (lb + half), span - (span - la) * (span - (lb - half)), lb > half);
                }
                case 0x0du: {
                    let burn = select(span - (span - la) / (twice * lb), zero, lb <= zero);
                    let dodge = select(la / (twice * (span - lb)), span, lb >= span);
                    op = select(burn, dodge, lb > half);
                }
                case 0x0eu: { op = la + twice * lb - span; }
                default: { op = select(min(la, twice * lb), max(la, twice * (lb - half)), lb > half); }
            }
            color = clamp(la * (1.0 - amount) + op * amount, zero, span) - offset;
        }
        default: { return mixed; }
    }
    if lab {
        if mode == 0x0fu {
            return vec3<f32>(color.x, clamp(a.yz, lo.yz, one.yz));
        }
        let chroma = select(1.0, 0.5, mode == 9u) * (a.yz + b.yz);
        let inverse = mask_div(1.0, max(a.x, 0.01));
        color = vec3<f32>(color.x, clamp(a.yz * (1.0 - amount)
            + ((chroma * color.x) * inverse) * amount, lo.yz, one.yz));
    }
    return color;
}

@compute @workgroup_size(16, 8)
fn lab_display_blend(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) { return; }
    let index = id.y * params.output_stride + id.x;
    let src = input_image[input_index(id.xy)];
    let dst = processed_image[index];
    let reverse = (params.flags & 0x80000000u) != 0u;
    let a = select(src, dst, reverse);
    let b = select(dst.xyz, src.xyz, reverse);
    let weight = input_mask[id.y * params.extent.x + id.x];
    let lab = params.polarities != 0u;
    let scale = select(vec3<f32>(1.0), vec3<f32>(100.0, 128.0, 128.0), lab);
    let inv_scale = select(vec3<f32>(1.0), vec3<f32>(0.01, 1.0 / 128.0, 1.0 / 128.0), lab);
    let color = bounded_blend(params.flags & 0xffu, a.xyz * inv_scale, b * inv_scale, weight, lab) * scale;
    output_image[index] = vec4<f32>(color, select(weight, a.w, params.active_channels != 0u));
}
