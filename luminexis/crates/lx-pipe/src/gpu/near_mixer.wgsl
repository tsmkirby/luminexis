// Mixer for a zoomed drag with Clarity. Three walks around the ordinary
// Mixer: reduce the photo, cut out the near part, and put both results back.

struct Params {
    full: vec4<u32>,   // width, height, stride, reduction
    small: vec4<u32>,  // width, height, stride
    cut: vec4<u32>,    // x, y, width, height of the near plane
    keep: vec4<u32>,   // the part of it that replaces the photo
    near: vec4<u32>,   // stride of the near plane
}

@group(0) @binding(0) var<storage, read_write> image: array<vec4<f32>>;
@group(0) @binding(1) var<storage, read_write> before: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> after: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> near: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read> params: Params;

@compute @workgroup_size(16, 16)
fn reduce(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= params.small.x || id.y >= params.small.y { return; }
    let k = params.full.w;
    var sum = vec4<f32>(0.0);
    for (var j = 0u; j < k; j++) {
        let row = min(id.y * k + j, params.full.y - 1u) * params.full.z;
        for (var i = 0u; i < k; i++) {
            sum += image[row + min(id.x * k + i, params.full.x - 1u)];
        }
    }
    let mean = sum / f32(k * k);
    let at = id.y * params.small.z + id.x;
    before[at] = mean;
    after[at] = mean;
}

@compute @workgroup_size(16, 16)
fn cut(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= params.cut.z || id.y >= params.cut.w { return; }
    near[id.y * params.near.x + id.x] = image[(params.cut.y + id.y) * params.full.z + params.cut.x + id.x];
}

fn change(x: u32, y: u32) -> vec3<f32> {
    let at = y * params.small.z + x;
    return after[at].xyz - before[at].xyz;
}

@compute @workgroup_size(16, 16)
fn spread(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= params.full.x || id.y >= params.full.y { return; }
    let at = id.y * params.full.z + id.x;
    if all(id.xy >= params.keep.xy) && all(id.xy < params.keep.xy + params.keep.zw) {
        let p = id.xy - params.cut.xy;
        image[at] = near[p.y * params.near.x + p.x];
        return;
    }
    let last = params.small.xy - 1u;
    let p = clamp((vec2<f32>(id.xy) + 0.5) / f32(params.full.w) - 0.5, vec2<f32>(0.0), vec2<f32>(last));
    let a = vec2<u32>(p);
    let b = min(a + 1u, last);
    let t = p - vec2<f32>(a);
    let top = mix(change(a.x, a.y), change(b.x, a.y), t.x);
    let bottom = mix(change(a.x, b.y), change(b.x, b.y), t.x);
    image[at] = vec4<f32>(image[at].xyz + mix(top, bottom, t.y), image[at].w);
}
