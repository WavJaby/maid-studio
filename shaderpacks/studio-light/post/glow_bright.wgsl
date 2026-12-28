// What is brighter than lit white, averaged over the 4x4 full-size pixels of one quarter-size pixel.
fn post(input: PostInput) -> vec4<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(scene_color));
    var sum = vec3<f32>(0.0);
    for (var i = 0u; i < 4u; i++) {
        let offset = vec2<f32>(f32(i & 1u), f32(i >> 1u)) * 2.0 - 1.0;
        let c = textureSampleLevel(scene_color, linear_sampler, input.uv + offset * texel, 0.0).rgb;
        sum += max(c - vec3<f32>(0.9), vec3<f32>(0.0));
    }
    return vec4<f32>(sum * 0.25, 1.0);
}
