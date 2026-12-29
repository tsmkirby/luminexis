// GPL-3.0-or-later. Offsets from lx-op-hotpixels, in mosaic samples.
struct Params {
    w: u32, h: u32, threshold: f32, required: u32,
    delta: array<vec4<i32>,36>
}
@group(0) @binding(0) var<storage,read> p: Params;
@group(0) @binding(1) var<storage,read> src: array<f32>;
@group(0) @binding(2) var<storage,read_write> dst: array<f32>;
@compute @workgroup_size(16,16)
fn cs(@builtin(global_invocation_id) g: vec3<u32>) {
    if g.x >= p.w || g.y >= p.h { return; }
    let i = g.y*p.w + g.x;
    var v = src[i];
    if v > p.threshold && g.x >= 2u && g.y >= 2u && g.x+2u < p.w && g.y+2u < p.h {
        let offsets = p.delta[(g.y%6u)*6u + g.x%6u];
        var n = 0u;
        var best = 0.0;
        for (var j=0u; j<4u; j++) {
            let other = src[u32(i32(i)+offsets[j])];
            if v*0.125 > other {
                n++;
                if other > best { best = other; }
            }
        }
        if n >= p.required { v = best; }
    }
    dst[i] = v;
}
