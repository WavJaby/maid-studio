// Sun, sky and lamp light, shared by terrain, entities and shafts.

// 1 while the sun is up, 0 at night, eased over the horizon.
fn daylight() -> f32 {
    return smoothstep(-0.08, 0.12, frame.sun_direction.y);
}

// 1 around a low sun (evening, morning), 0 at noon.
fn low_sun() -> f32 {
    return 1.0 - smoothstep(0.12, 0.65, frame.sun_direction.y);
}

// Colour and strength of the direct light: gold at a low sun, near white at noon, dim blue moon.
fn key_color() -> vec3<f32> {
    let sun = mix(vec3<f32>(0.68, 0.64, 0.56), vec3<f32>(1.55, 0.68, 0.18), low_sun());
    // Fade through black while the light swaps from sun to moon.
    let fade = smoothstep(0.0, 0.12, abs(frame.sun_direction.y));
    return mix(vec3<f32>(0.05, 0.08, 0.16), sun, daylight()) * fade * (1.0 - 0.85 * frame.rain);
}

// What the sky adds to surfaces out of the sun, as a factor on vanilla's light.
fn sky_fill() -> vec3<f32> {
    return mix(vec3<f32>(0.70, 0.78, 0.95), vec3<f32>(0.66, 0.52, 0.62), low_sun());
}
