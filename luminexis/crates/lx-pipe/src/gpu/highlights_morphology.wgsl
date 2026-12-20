// Segmentation morphology, exact generated radius offsets from morphology.rs.
// Border fill and flood fill are host-side. A tile uses at most 257 taps/site.
struct Params { width: u32, height: u32, x: u32, y: u32, count: u32, erode: u32 }
@group(0) @binding(0) var<storage, read> src: array<u32>;
@group(0) @binding(1) var<storage, read_write> dst: array<u32>;
@group(0) @binding(2) var<storage, read> p: Params;
@group(0) @binding(3) var<storage, read> offsets: array<vec2<i32>>;
@compute @workgroup_size(32,1,1)
fn cs(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = gid.x + p.x;
    let y = gid.y + p.y;
    if x >= p.width || y >= p.height { return; }
    let pos = y*p.width+x;
    if x < 9u || y < 9u || x+9u >= p.width || y+9u >= p.height {
        dst[pos] = 0u;
        return;
    }
    var result = p.erode;
    for (var k = 0u; k < 257u; k++) {
        if k >= p.count { break; }
        let delta = offsets[k];
        let value = src[u32(i32(y)+delta.x)*p.width+u32(i32(x)+delta.y)];
        if p.erode == 0u && value != 0u { result = 1u; break; }
        if p.erode != 0u && value == 0u { result = 0u; break; }
    }
    dst[pos] = result;
}
