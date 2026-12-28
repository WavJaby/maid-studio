// Vanilla's sky, warmed around a low sun.
fn sky(input: SkyInput) -> vec4<f32> {
    let sun = frame.sun_direction;
    let low = smoothstep(-0.1, 0.05, sun.y) * (1.0 - smoothstep(0.15, 0.55, sun.y));
    let near = pow(max(dot(input.direction, sun), 0.0), 6.0);
    return vec4<f32>(input.color.rgb + vec3<f32>(0.55, 0.24, 0.07) * near * low * (1.0 - frame.rain), 1.0);
}
