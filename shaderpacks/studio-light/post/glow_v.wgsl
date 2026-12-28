fn post(input: PostInput) -> vec4<f32> {
    return vec4<f32>(blur(glow_b, input.uv, vec2<f32>(0.0, 1.5)), 1.0);
}
