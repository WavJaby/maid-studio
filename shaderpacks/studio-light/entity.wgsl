override lamp_strength: f32 = 1.0;

fn entity(input: EntityInput) -> Surface {
    let base = input.albedo.rgb * input.tint.rgb * input.shade;
    let flashed = mix(base, input.overlay.rgb, input.overlay.a);
    let sky = input.light.y;
    let fill = input.lightmap * mix(vec3<f32>(1.0), sky_fill(), sky);
    var vis = 1.0;
    // Entities are no pixel grid: the map's own filtered edge. The hand and particles are not placed for it.
    if frame.has_shadow == 1u && input.kind < 3u {
        let p = shadow_position(input.position + input.normal * 0.08 + frame.light_direction * 0.04);
        vis = textureSampleCompareLevel(shadow_map, shadow_sampler, p.xy, p.z);
    }
    let facing = max(dot(input.normal, frame.light_direction), 0.0);
    let direct = key_color() * (0.3 + 0.7 * facing) * vis * smoothstep(0.05, 0.6, sky);
    let lamp = vec3<f32>(0.75, 0.40, 0.14) * pow(input.light.x, 3.0) * (1.0 - 0.8 * daylight() * sky) * lamp_strength;
    var color = flashed * (fill + direct + lamp);
    if input.full_light && sky < 0.99 { color = flashed; }
    return Surface(vec4<f32>(color, input.albedo.a * input.tint.a));
}
