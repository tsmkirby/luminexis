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

// The shipped OpenCL kernel lowers its Lab atan2 to this rational polynomial.
// Keep its explicit fused operations distinct from the blend's rounded products.
fn blend_lab_hue(a: f32, b: f32) -> f32 {
    let x = abs(a);
    let y = abs(b);
    if y == 0.0 {
        return select(1.0, 0.5, (bitcast<u32>(a) >> 31u) != 0u);
    }
    let t = min(x, y) * (1.0 / max(x, y));
    let squared = t * t;
    let numerator = fma(fma(squared, bitcast<f32>(0xbf52c7eau), bitcast<f32>(0xc0b59883u)),
        squared, bitcast<f32>(0xc0d21907u));
    let denominator = fma(fma(squared + bitcast<f32>(0x41355dc0u), squared,
        bitcast<f32>(0x41e6bd60u)), squared, bitcast<f32>(0x419d92c8u));
    var angle = fma(t * (squared * numerator), 1.0 / denominator, t);
    angle = select(angle, tau * 0.25 - angle, y > x);
    angle = select(angle, tau * 0.5 - angle, (bitcast<u32>(a) >> 31u) != 0u);
    let inverse_tau = bitcast<f32>(0x3e22f983u);
    // The OpenCL backend contracts the multiply from division by -tau
    // with the add for the negative-angle branch.
    return select(angle * inverse_tau, fma(-angle, inverse_tau, 1.0), b < 0.0);
}

// The Lab-to-LCh hue is in turns and its reconstruction needs only a
// small-angle reduction. Coefficients are from the shipped OpenCL PTX.
fn blend_lab_trig(angle: f32, cosine: bool) -> f32 {
    let quadrant = round(angle * bitcast<f32>(0x3f22f983u));
    let r = fma(quadrant, bitcast<f32>(0xa7c234c5u),
        fma(quadrant, bitcast<f32>(0xb3a22168u),
            fma(quadrant, bitcast<f32>(0xbfc90fdau), angle)));
    let phase = i32(quadrant) + i32(cosine);
    let odd = (phase & 1) != 0;
    let r2 = r * r;
    let leading = select(r, 1.0, odd);
    let c = select(bitcast<f32>(0xb94d4153u),
        fma(bitcast<f32>(0x37cbac00u), r2, bitcast<f32>(0xbab607edu)), odd);
    let p = fma(fma(c, r2, select(bitcast<f32>(0x3c0885e4u), bitcast<f32>(0x3d2aaabbu), odd)),
        r2, select(bitcast<f32>(0xbe2aaaa8u), bitcast<f32>(0xbeffffffu), odd));
    let value = fma(p, r2 * leading, leading);
    return select(value, -value, (phase & 2) != 0);
}

fn blend_lch(lab: vec3<f32>) -> vec3<f32> {
    let small = min(abs(lab.y), abs(lab.z));
    let large = max(abs(lab.y), abs(lab.z));
    let chroma = select(sqrt(fma(large, large, small * small)), large, small == 0.0);
    return vec3<f32>(lab.x, chroma, blend_lab_hue(lab.y, lab.z));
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
            let distance = abs(ca.z - cb.z);
            var step = weight;
            if distance > 0.5 {
                step = (-weight * (1.0 - distance)) * (1.0 / distance);
            }
            hue = (ca.z * (1.0 - step) + cb.z * step + 1.0) % 1.0;
        }
        let angle = tau * hue;
        return clamp(vec3<f32>(select(ca.x, cb.x, mode == 0x16u),
            blend_lab_trig(angle, true) * chroma,
            blend_lab_trig(angle, false) * chroma), lo, one);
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
                    let burn_denominator = twice * lb;
                    var burn_value = span - (span - la) / burn_denominator;
                    if lab {
                        // As with the hue normalization, the OpenCL backend
                        // fuses the reciprocal product with the subtraction.
                        burn_value = fma(la - span, one / burn_denominator, span);
                    }
                    let burn = select(burn_value, zero, lb <= zero);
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
        let numerator = chroma * color.x;
        var contribution = numerator * 100.0;
        if a.x > 0.01 {
            contribution = numerator / vec2<f32>(a.x);
        }
        color = vec3<f32>(color.x, clamp(a.yz * (1.0 - amount)
            + contribution * amount, lo.yz, one.yz));
    }
    return color;
}

@compute @workgroup_size(16, 8)
fn lab_display_blend(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) { return; }
    let index = id.y * params.output_stride + id.x;
    let src = input_image[input_index(id.xy)];
    let dst = processed_image[index];
    let weight = input_mask[id.y * params.extent.x + id.x];
    output_image[index] = lab_display_color(src, dst, weight, params.flags,
        params.polarities != 0u, params.active_channels != 0u);
}

fn lab_display_color(src: vec4<f32>, dst: vec4<f32>, weight: f32, mode: u32,
    lab: bool, inherit: bool) -> vec4<f32> {
    let reverse = (mode & 0x80000000u) != 0u;
    let a = select(src, dst, reverse);
    let b = select(dst.xyz, src.xyz, reverse);
    let scale = select(vec3<f32>(1.0), vec3<f32>(100.0, 128.0, 128.0), lab);
    let inv_scale = select(vec3<f32>(1.0), vec3<f32>(0.01, 1.0 / 128.0, 1.0 / 128.0), lab);
    let color = bounded_blend(mode & 0xffu, a.xyz * inv_scale, b * inv_scale, weight, lab) * scale;
    return vec4<f32>(color, select(weight, a.w, inherit));
}

@compute @workgroup_size(16, 8)
fn color_mask_blend(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) { return; }
    let index = id.y * params.output_stride + id.x;
    let src = input_image[input_index(id.xy)];
    let dst = processed_image[index];
    let form = input_mask[id.y * params.extent.x + id.x];
    let inherit = (params.blend_flags & 1u) != 0u;
    if (params.blend_flags & 2u) != 0u {
        let weight = lab_coverage(form, src.xyz, dst.xyz);
        output_image[index] = lab_display_color(src, dst, weight, params.blend_mode, true, inherit);
        return;
    }
    let weight = rgb_coverage(form, src.xyz, dst.xyz);
    if (params.flags & 8u) != 0u {
        output_image[index] = scene_color(src, dst, weight, params.blend_mode, inherit);
    } else {
        output_image[index] = lab_display_color(src, dst, weight, params.blend_mode, false, inherit);
    }
}

@compute @workgroup_size(32, 4)
fn display_normal_form(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= params.extent) { return; }
    let index = id.y * params.output_stride + id.x;
    let form = input_mask[id.y * params.extent.x + id.x];
    let weight = params.opacity * select(form, 1.0 - form, (params.flags & 4u) != 0u);
    let src = input_image[input_index(id.xy)];
    let dst = processed_image[index];
    let reverse = (params.blend_mode & 0x80000000u) != 0u;
    let a = select(src, dst, reverse);
    let b = select(dst.xyz, src.xyz, reverse);
    output_image[index] = vec4<f32>(a.xyz * (1.0 - weight) + b * weight,
        select(weight, a.w, (params.blend_flags & 1u) != 0u));
}
