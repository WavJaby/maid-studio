// Nine-tap gaussian as five bilinear reads, on a quarter-size target.
fn blur(image: texture_2d<f32>, uv: vec2<f32>, direction: vec2<f32>) -> vec3<f32> {
    let step_uv = direction / vec2<f32>(textureDimensions(image));
    var sum = textureSampleLevel(image, linear_sampler, uv, 0.0).rgb * 0.227;
    sum += (textureSampleLevel(image, linear_sampler, uv + step_uv * 1.385, 0.0).rgb
        + textureSampleLevel(image, linear_sampler, uv - step_uv * 1.385, 0.0).rgb) * 0.316;
    sum += (textureSampleLevel(image, linear_sampler, uv + step_uv * 3.231, 0.0).rgb
        + textureSampleLevel(image, linear_sampler, uv - step_uv * 3.231, 0.0).rgb) * 0.070;
    return sum;
}
