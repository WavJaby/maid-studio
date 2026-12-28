override lamp_strength: f32 = 1.0;
override shadows: bool = true;

// The centre of the 1/16 block cell of a face pixel, so one pixel reads the shadow map at one point
// and is all light or all shadow. Along the normal of an axis face the point stays where it is.
// Block-relative (`camera_fraction`) for precision far from the origin.
fn pixel_centre(position: vec3<f32>, normal: vec3<f32>) -> vec3<f32> {
    let r = position + frame.camera_fraction;
    let cell = (floor(r * 16.0) + 0.5) / 16.0;
    return mix(cell, r, step(vec3<f32>(0.999), abs(normal))) - frame.camera_fraction;
}

// 1 lit, 0 shadowed.
fn sun_visible(position: vec3<f32>, normal: vec3<f32>) -> f32 {
    if !shadows || frame.has_shadow == 0u { return 1.0; }
    let toward = frame.light_direction;
    let facing = dot(normal, toward);
    let axis = max(abs(normal.x), max(abs(normal.y), abs(normal.z))) > 0.999;
    // Cross-shaped plants have slanted normals that turn to the camera, so only cube faces self-shade.
    if axis && facing <= 0.001 { return 0.0; }
    var at = pixel_centre(position, normal);
    let clip = frame.shadow_view_proj * vec4<f32>(at, 1.0);
    // Ground one texel covers here, from the engine's distortion; the bias grows with it.
    let k = frame.shadow_distortion;
    let spread = length(clip.xy) * k + 1.0 - k;
    let texel = 2.0 * frame.shadow_distance / frame.shadow_resolution * spread * spread / (1.0 - k);
    let push = min(texel * (0.8 + 1.2 * (1.0 - max(facing, 0.0))), 0.18);
    at += normal * push + toward * 0.02;
    let p = shadow_position(at);
    // Outside the map nothing is known: lit.
    if any(abs((frame.shadow_view_proj * vec4<f32>(at, 1.0)).xy) >= vec2<f32>(1.0)) { return 1.0; }
    return step(0.5, textureSampleCompareLevel(shadow_map, shadow_sampler, p.xy, p.z));
}

fn material(input: MaterialInput) -> Surface {
    let base = input.albedo.rgb * input.shaded_tint.rgb;
    let sky = input.light.y;
    let outside = daylight() * sky;
    // Vanilla's light, cooled and dimmed where the sky is what lights it, to leave room for the sun.
    let fill = input.lightmap * mix(vec3<f32>(1.0), sky_fill(), sky);
    var direct = vec3<f32>(0.0);
    if sky > 0.05 {
        let facing = max(dot(input.normal, frame.light_direction), 0.0);
        let axis = max(abs(input.normal.x), max(abs(input.normal.y), abs(input.normal.z))) > 0.999;
        let lit = select(0.6, 0.35 + 0.65 * facing, axis);
        direct = key_color() * lit * sun_visible(input.position, input.normal) * smoothstep(0.05, 0.6, sky);
    }
    let lamp = vec3<f32>(0.75, 0.40, 0.14) * pow(input.light.x, 3.0) * (1.0 - 0.8 * outside) * lamp_strength;
    var color = base * (fill + direct + lamp);
    // A lamp's own bright pixels shine; its dark frame does not.
    let shine = input.emission * smoothstep(0.15, 0.55, dot(input.albedo.rgb, frame.luminance));
    color = mix(color, input.albedo.rgb * 2.6, shine * step(0.7, input.emission));
    return Surface(vec4<f32>(color, input.albedo.a * input.shaded_tint.a));
}
