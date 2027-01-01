// One workgroup per nonempty row span. Later overlapping patches have
// already sampled their parents, so only the last writer publishes each pixel.
@group(0) @binding(0) var<storage,read_write> camera: array<vec4<u32>>;
@group(0) @binding(1) var<storage,read> spans: array<vec4<u32>>;
@compute @workgroup_size(64)
fn cs(@builtin(workgroup_id) group:vec3<u32>, @builtin(local_invocation_index) lane:u32) {
    let i = group.x + group.y * 65535u;
    if i >= spans[0].x { return; }
    let run = spans[i+1u];
    for (var x=lane; x<run.y; x+=64u) {
        let dst = run.x+x;
        var visible = true;
        for (var j=i+1u; j<run.w; j++) {
            let next = spans[j+1u];
            if dst>=next.x && dst<next.x+next.y { visible=false; break; }
        }
        if visible { camera[dst]=spans[run.z+x]; }
    }
}
