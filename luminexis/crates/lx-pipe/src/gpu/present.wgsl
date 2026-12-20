@group(0) @binding(0) var<storage, read> pixels: array<u32>;
@group(0) @binding(1) var canvas: texture_storage_2d<rgba8unorm, write>;

@compute @workgroup_size(16, 16)
fn cs(@builtin(global_invocation_id) gid: vec3<u32>) {
    let size = textureDimensions(canvas);
    if (gid.x >= size.x || gid.y >= size.y) { return; }
    let packed = pixels[gid.y * size.x + gid.x];
    textureStore(canvas, vec2<i32>(gid.xy), unpack4x8unorm(packed));
}
