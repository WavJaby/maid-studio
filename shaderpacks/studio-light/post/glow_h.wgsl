fn post(input: PostInput) -> vec4<f32> {
    return vec4<f32>(blur(glow_a, input.uv, vec2<f32>(1.5, 0.0)), 1.0);
}
