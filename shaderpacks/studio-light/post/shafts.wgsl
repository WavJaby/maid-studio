// Sunlit air between the camera and the scene, from the shadow map, at quarter size.
// Alpha keeps the distance marched to, for the upsample.
override shaft_strength: f32 = 1.0;

const STEPS: i32 = 14;
const REACH: f32 = 28.0;

fn post(input: PostInput) -> vec4<f32> {
    // A point at a finite depth for the sky, whose depth 0 is at infinity.
    let at = view_position(input.uv, max(input.depth, 0.0005));
    let far = length(at);
    let ray = at / max(far, 0.001);
    let len = min(far, REACH);
    if frame.has_shadow == 0u || frame.eye_in != 0u { return vec4<f32>(0.0, 0.0, 0.0, len); }
    // Interleaved gradient noise on the pixel only: the grain stands still from frame to frame.
    let jitter = fract(52.9829189 * fract(dot(input.pixel, vec2<f32>(0.06711056, 0.00583715))));
    var lit = 0.0;
    for (var i = 0; i < STEPS; i++) {
        let q = ray * (len * (f32(i) + jitter) / f32(STEPS));
        let p = shadow_position(q);
        lit += textureSampleCompareLevel(shadow_map, shadow_sampler, p.xy, p.z);
    }
    let toward = max(dot(ray, frame.light_direction), 0.0);
    // Forward scattering: the air glows toward the light and is nearly clear away from it.
    let phase = 0.12 + 0.88 * toward * toward * toward;
    let density = mix(0.07, 0.50, low_sun());
    let open = smoothstep(0.0, 0.25, frame.eye_light_smooth.y);
    let scatter = key_color() * (lit / f32(STEPS)) * (len / REACH) * phase * density * open * shaft_strength;
    return vec4<f32>(scatter, len);
}
