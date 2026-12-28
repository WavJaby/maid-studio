// The world's picture plus shafts and glow, with a soft shoulder instead of a clip at white.
override shaft_strength: f32 = 1.0;
override glow_strength: f32 = 1.0;

// The four quarter-size texels around the pixel, weighted by how near their depth is to the pixel's,
// so lit air does not bleed across an edge.
fn upsample_shafts(uv: vec2<f32>, far: f32) -> vec3<f32> {
    let size = vec2<i32>(textureDimensions(shafts));
    let at = uv * vec2<f32>(size) - 0.5;
    let base = vec2<i32>(floor(at));
    let part = at - floor(at);
    var sum = vec3<f32>(0.0);
    var total = 0.0;
    for (var i = 0; i < 4; i++) {
        let o = vec2<i32>(i & 1, i >> 1);
        let s = textureLoad(shafts, clamp(base + o, vec2<i32>(0), size - 1), 0);
        let w = mix(1.0 - part, part, vec2<f32>(o));
        let weight = (w.x * w.y + 0.01) / (0.05 + abs(s.a - far) / max(far, 1.0));
        sum += s.rgb * weight;
        total += weight;
    }
    return sum / total;
}

fn post(input: PostInput) -> vec4<f32> {
    var color = textureSampleLevel(scene_color, nearest_sampler, input.uv, 0.0).rgb;
    if shaft_strength > 0.0 {
        let far = min(length(view_position(input.uv, max(input.depth, 0.0005))), 28.0);
        color += upsample_shafts(input.uv, far);
    }
    if glow_strength > 0.0 {
        color += textureSampleLevel(glow_a, linear_sampler, input.uv, 0.0).rgb * 0.9 * glow_strength;
    }
    // A warmer picture around a low sun.
    color *= mix(vec3<f32>(1.0), vec3<f32>(1.14, 0.99, 0.82), low_sun() * daylight());
    // Linear up to 0.8, then eases toward 1.
    let over = max(color - vec3<f32>(0.8), vec3<f32>(0.0));
    color = min(color, vec3<f32>(0.8)) + 0.2 * (1.0 - exp(-over / 0.2));
    return vec4<f32>(color, 1.0);
}
