@group(0) @binding(0) var<storage, read> samples: array<vec2<u32>>;
@group(0) @binding(1) var output: texture_storage_2d<rgba8unorm, write>;

@compute @workgroup_size(8, 8)
fn render(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(output);
    if any(id.xy >= size) { return; }
    let sample = samples[id.y * size.x + id.x];
    let photo = unpack4x8unorm(sample.x);
    let tint = vec3<f32>(239.0, 72.0, 101.0) / 255.0;
    let alpha = bitcast<f32>(sample.y) * (154.0 / 255.0);
    textureStore(output, vec2<i32>(id.xy), vec4<f32>(mix(photo.rgb, tint, alpha), 1.0));
}
