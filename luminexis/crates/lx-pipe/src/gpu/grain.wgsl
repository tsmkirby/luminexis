// SPDX-License-Identifier: GPL-3.0-or-later
// Crystal field from GreyCard viewport by Jess Olmstead and contributors.
struct Settings {
    grain0:vec4<f32>,grain1:vec4<f32>,grain2:vec4<f32>,grain3:vec4<f32>,
    frame:vec4<f32>,phase:vec4<f32>,size:vec4<f32>
}
@group(0) @binding(0) var<storage,read_write> pixels:array<vec4<f32>>;
@group(0) @binding(1) var<storage,read> p:Settings;
@group(0) @binding(2) var<storage,read_write> field:array<vec4<f32>>;
fn grain_hash(x: u32, y: u32, seed: u32) -> u32 {
    var h = (x * 0x8da6b343u) ^ (y * 0xd8163841u) ^ (seed * 0xcb1ab31fu);
    h = h ^ (h >> 15u);
    h = h * 0x2c1b3c6du;
    h = h ^ (h >> 12u);
    h = h * 0x297a2d39u;
    h = h ^ (h >> 15u);
    return h;
}

// Which of a cell's four candidates stands for it one level up.
fn grain_pick(level: u32, cell: vec2<u32>) -> u32 {
    return grain_hash(cell.x, cell.y, 0x100u + level) & 3u;
}

// The clumps' slow value noise, -1 to 1, at a place in cells of its
// lattice, as `clump` in `grain.rs` has it.
fn grain_clump(at: vec2<f32>) -> f32 {
    let c = floor(at);
    let i = u32(c.x);
    let j = u32(c.y);
    let t = at - c;
    let s = t * t * (3.0 - 2.0 * t);
    let h00 = f32(grain_hash(i, j, 0x200u) >> 8u) / 16777215.0 * 2.0 - 1.0;
    let h10 = f32(grain_hash(i + 1u, j, 0x200u) >> 8u) / 16777215.0 * 2.0 - 1.0;
    let h01 = f32(grain_hash(i, j + 1u, 0x200u) >> 8u) / 16777215.0 * 2.0 - 1.0;
    let h11 = f32(grain_hash(i + 1u, j + 1u, 0x200u) >> 8u) / 16777215.0 * 2.0 - 1.0;
    let top = h00 + (h10 - h00) * s.x;
    let bottom = h01 + (h11 - h01) * s.x;
    return top + (bottom - top) * s.y;
}

fn grain_at(uv: vec2<f32>) -> vec3<f32> {
    let x = uv.x;
    let y = uv.y;
    var sum = grain_field(u32(p.grain0.y), p.grain0.z, x, y);
    if (p.grain2.w != 1.0) {
        sum = sum * p.grain2.w;
    }
    return p.grain1.w * sum;
}

// The crystals of the cell holding (x, y), in base cells, and its eight
// neighbors at `level`, `f` of the way through its octave, as the
// Roughness asks (`grain2`, `grain3`): `field` in `grain.rs`.
fn grain_field(level: u32, f: f32, x: f32, y: f32) -> vec3<f32> {
    let even = p.grain2.x;
    let clumped = p.grain3.x;
    let pitch = f32(1u << level);
    let ix = u32(max(floor(x / pitch), 1.0));
    let iy = u32(max(floor(y / pitch), 1.0));
    var fade = (4.0 / (f * f) - 1.0) / 3.0;
    if (even > 0.0) {
        fade = fade * p.grain2.z;
    }
    var sum = vec3<f32>(0.0);
    for (var j = 0u; j < 3u; j = j + 1u) {
        for (var i = 0u; i < 3u; i = i + 1u) {
            let cell = vec2<u32>(ix + i - 1u, iy + j - 1u);
            let kept = grain_pick(level, cell);
            for (var d = 0u; d < 4u; d = d + 1u) {
                // The candidate's home, followed down the levels.
                var home = cell;
                var slot = d;
                if (level > 0u) {
                    home = vec2<u32>(2u * cell.x + (d & 1u), 2u * cell.y + (d >> 1u));
                    var l = level - 1u;
                    for (; l > 0u; l = l - 1u) {
                        let c = grain_pick(l, home);
                        home = vec2<u32>(2u * home.x + (c & 1u), 2u * home.y + (c >> 1u));
                    }
                    slot = grain_pick(0u, home);
                }
                let h = grain_hash(home.x, home.y, slot + 1u);
                var ox = f32(h & 0x3fu) / 63.0;
                var oy = f32((h >> 6u) & 0x3fu) / 63.0;
                var r = f32((h >> 12u) & 0x1fu) / 31.0;
                let amp = f32((h >> 17u) & 0x7fu) / 127.0 * 2.0 - 1.0;
                let t1 = f32((h >> 24u) & 0xfu) / 15.0 * 2.0 - 1.0;
                let t2 = f32((h >> 28u) & 0xfu) / 15.0 * 2.0 - 1.0;
                var strength = p.grain1.y + (1.0 - p.grain1.y) * abs(amp);
                if (even > 0.0) {
                    r = r + even * (0.5 - r);
                    strength = strength + even * (1.0 - strength);
                    // Towards the middle of the quarter of the cell it
                    // stands for, in its home cell's own terms.
                    let half = 0.5 * pitch;
                    let mx = f32(2u * cell.x + (d & 1u)) * half + 0.5 * half - f32(home.x);
                    let my = f32(2u * cell.y + (d >> 1u)) * half + 0.5 * half - f32(home.y);
                    ox = ox + p.grain2.y * (mx - ox);
                    oy = oy + p.grain2.y * (my - oy);
                }
                let radius = (p.grain0.w + p.grain1.x * r) * f * pitch;
                let dx = f32(home.x) + ox - x;
                let dy = f32(home.y) + oy - y;
                let q = (dx * dx + dy * dy) / (radius * radius);
                if (q >= 1.0) { continue; }
                if (clumped > 0.0) {
                    // Where it stands in the clusters: kept by chance,
                    // and stronger in the thick of one.
                    let at = vec2<f32>(f32(home.x) + ox, f32(home.y) + oy) / p.grain3.y;
                    let g = grain_clump(at);
                    let chance = 1.0 - 0.5 * clumped * (1.0 - g) * 0.5;
                    let v = f32(grain_hash(home.x, home.y, 0x300u + slot) >> 8u) / 16777216.0;
                    if (v >= chance) { continue; }
                    strength = strength * (1.0 + 0.4 * clumped * g);
                }
                let bump = (1.0 - q) * (1.0 - q);
                let weight = select(fade, 1.0, d == kept);
                let g = bump * (sign(amp) * strength) * weight;
                sum = sum + g * vec3<f32>(1.0 + p.grain1.z * t1, 1.0 + p.grain1.z * t2, 1.0 - p.grain1.z * t1);
            }
        }
    }
    return sum;
}

// The tonal weighting: peaks at 0.6, in the midtones and upper
// midtones, easing off towards both ends without going under half
// its peak, as `Grain::weight` in `grain.rs` has it (see there for
// why: a scanned negative's grain is flattest in the midtones, not
// the shadows).
fn grain_apply(noise: vec3<f32>, e: vec3<f32>) -> vec3<f32> {
    let luma = clamp(0.2126 * e.x + 0.7152 * e.y + 0.0722 * e.z, 0.0, 1.0);
    let r = luma / 0.6;
    let bump = r * sqrt(r) * ((1.0 - luma) / 0.4);
    let w = 0.12 * 0.8 * (0.55 + 0.45 * bump);
    return clamp(e + noise * w, vec3<f32>(0.0), vec3<f32>(1.0));
}


fn noise(xy:vec2<f32>)->vec3<f32> {
    return grain_at(xy*p.phase.w+p.phase.xy);
}
@compute @workgroup_size(16,16)
fn cs(@builtin(global_invocation_id) id:vec3<u32>) {
    if any(id.xy>=vec2<u32>(p.size.xy)){return;}
    let i=id.y*u32(p.size.x)+id.x;
    if p.size.z>0. {
    let xy=vec2<f32>(id.xy)+p.frame.zw;
    var n:vec3<f32>;
    if p.phase.z>=2. {n=noise(xy+0.5);}
    else {n=(noise(xy+0.25)+noise(xy+vec2(0.75,0.25))+noise(xy+vec2(0.25,0.75))+noise(xy+0.75))*0.25*min(p.phase.z,1.);}
    field[i]=vec4(n,0.);
    }
    let n=field[i].xyz*p.grain0.x;
    let j=id.y*u32(p.size.w)+id.x;
    let c=pixels[j];
    let l=saturate(vec3(dot(c.rgb,vec3(1.660491,-0.5876411,-0.0728499)),dot(c.rgb,vec3(-0.1245505,1.1328999,-0.0083494)),dot(c.rgb,vec3(-0.0181508,-0.1005789,1.1187297))));
    let e=grain_apply(n,select(1.055*pow(l,vec3(1./2.4))-0.055,12.92*l,l<=vec3(0.0031308)));
    let y=select(pow((e+0.055)/1.055,vec3(2.4)),e/12.92,e<=vec3(0.04045));
    pixels[j]=vec4(dot(y,vec3(0.627404,0.329283,0.043313)),dot(y,vec3(0.069097,0.91954,0.011363)),dot(y,vec3(0.016391,0.088013,0.895596)),c.a);
}
