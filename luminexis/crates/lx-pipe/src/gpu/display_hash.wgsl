@group(0) @binding(0) var<storage, read> src: array<u32>;
@group(0) @binding(1) var<storage, read_write> acc: array<atomic<u32>>;

fn mix_bits(x: u32) -> u32 {
    var h = x;
    h ^= h >> 16u;
    h *= 0x7feb352du;
    h ^= h >> 15u;
    h *= 0x846ca68bu;
    h ^= h >> 16u;
    return h;
}

@compute @workgroup_size(256)
fn cs(@builtin(global_invocation_id) gid: vec3<u32>,
      @builtin(num_workgroups) groups: vec3<u32>) {
    // Accumulate locally before contending for the two global words.
    var bits = 0u;
    var sum = 0u;
    for (var i = gid.x; i < arrayLength(&src); i += groups.x * 256u) {
        let h = mix_bits(src[i] ^ (i * 0x9e3779b9u));
        bits ^= h;
        sum += h;
    }
    atomicXor(&acc[0], bits);
    atomicAdd(&acc[1], sum);
}
