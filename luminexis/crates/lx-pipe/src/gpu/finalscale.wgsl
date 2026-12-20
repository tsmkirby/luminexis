struct Params {
    in_width: u32,
    in_height: u32,
    out_width: u32,
    out_height: u32,
    channels: u32,
    vertical: u32,
    row_offset: u32,
    rows: u32,
}
@group(0) @binding(0) var<storage, read> src: array<f32>;
@group(0) @binding(1) var<storage, read_write> dst: array<f32>;
@group(0) @binding(2) var<storage, read> p: Params;
// First two words per output coordinate: offset and count. Tap pairs follow.
@group(0) @binding(3) var<storage, read> plan: array<u32>;
fn flush(x: f32) -> f32 {
    let b = bitcast<u32>(x);
    if ((b & 0x7f800000u) == 0u) { return bitcast<f32>(b & 0x80000000u); }
    return x;
}
// SSE arithmetic's defined finite results and quiet NaN propagation on the
// captured x86 CPU. Handle invalid infinity operations explicitly.
fn add_exact(a: f32, b: f32) -> f32 {
    let aa = bitcast<u32>(a);
    let bb = bitcast<u32>(b);
    let ab = aa & 0x7fffffffu;
    let ba = bb & 0x7fffffffu;
    if (ab > 0x7f800000u) { return bitcast<f32>(aa | 0x00400000u); }
    if (ba > 0x7f800000u) { return bitcast<f32>(bb | 0x00400000u); }
    if (ab == 0x7f800000u && ba == 0x7f800000u && aa != bb) { return bitcast<f32>(0xffc00000u); }
    return flush(a+b);
}
fn mul_exact(a: f32, b: f32) -> f32 {
    let aa = bitcast<u32>(a);
    let bb = bitcast<u32>(b);
    let ab = aa & 0x7fffffffu;
    let ba = bb & 0x7fffffffu;
    if (ab > 0x7f800000u) { return bitcast<f32>(aa | 0x00400000u); }
    if (ba > 0x7f800000u) { return bitcast<f32>(bb | 0x00400000u); }
    if ((ab == 0x7f800000u && ba == 0u) || (ba == 0x7f800000u && ab == 0u)) { return bitcast<f32>(0xffc00000u); }
    return flush(a*b);
}
fn tap(i: u32) -> f32 { return bitcast<f32>(plan[i+1u]); }
@compute @workgroup_size(16,16)
fn cs(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.y>=p.rows) { return; }
    let id=vec3<u32>(gid.x,gid.y+p.row_offset,gid.z);
    if (id.x >= p.out_width || id.y >= p.out_height) { return; }
    let coord = select(id.x,id.y,p.vertical != 0u);
    let offset = plan[2u*coord];
    let count = plan[2u*coord+1u];
    let dest = (id.y*p.out_width+id.x)*p.channels;
    if (p.channels == 1u && p.vertical == 0u) {
        var lanes = vec4<f32>(0.0);
        let base = id.y*p.in_width;
        let bulk = count - count%4u;
        for (var j = 0u; j < bulk; j += 4u) {
            for (var c = 0u; c < 4u; c++) {
                let k = offset+2u*(j+c);
                lanes[c] = add_exact(lanes[c],mul_exact(src[base+plan[k]],tap(k)));
            }
        }
        var sum = add_exact(add_exact(lanes.x,lanes.z),add_exact(lanes.y,lanes.w));
        for (var j = bulk; j < count; j++) {
            let k = offset+2u*j;
            sum = add_exact(sum,mul_exact(src[base+plan[k]],tap(k)));
        }
        dst[dest] = sum;
        return;
    }
    for (var c = 0u; c < p.channels; c++) {
        var sum = 0.0;
        for (var j = 0u; j < count; j++) {
            let k = offset+2u*j;
            let x = select(plan[k],id.x,p.vertical != 0u);
            let y = select(id.y,plan[k],p.vertical != 0u);
            sum = add_exact(sum,mul_exact(src[(y*p.in_width+x)*p.channels+c],tap(k)));
        }
        if (p.channels == 1u && p.vertical != 0u) {
            if ((bitcast<u32>(sum)&0x7fffffffu)>0x7f800000u || sum<0.0) { sum=0.0; }
            else if (sum>1.0) { sum=1.0; }
        }
        dst[dest+c] = sum;
    }
}
