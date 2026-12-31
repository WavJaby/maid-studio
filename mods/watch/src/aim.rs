//! A point of the watch's picture as a ray, and what it meets: the answer to `client_crosshair`, so attack and use act there
//! while the view stays. The game silently keeps its own pick for an unreachable answer, so out of reach is answered as a miss.
use mod_api::{BlockHit, BlockPos, BlockFace, ClientHost, ClipBlock, ClipFluid, CrosshairTarget};

/// Where attack and use act.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Aim {
    /// A point of the watch's picture, 0 to 1 from its top left.
    #[cfg_attr(not(watch_probe), expect(dead_code))]
    Point([f32; 2]),
    /// A direction, whatever the view does meanwhile.
    Look([f32; 2]),
}
/// tan(70 deg / 2): the camera's picture is square.
const HALF: f64 = 0.700_207_538;

/// Unit ray from the eye through `[u, v]` (0..1, from the picture's top left).
fn ray([yaw, pitch]: [f32; 2], [u, v]: [f32; 2]) -> [f64; 3] {
    let (ys, yc) = f64::from(yaw).to_radians().sin_cos();
    let (ps, pc) = f64::from(pitch).to_radians().sin_cos();
    let forward = [-ys * pc, -ps, yc * pc];
    let right = [-yc, 0.0, -ys];
    let up = [-ys * ps, pc, yc * ps];
    let (x, y) = ((2.0 * f64::from(u) - 1.0) * HALF, (1.0 - 2.0 * f64::from(v)) * HALF);
    let d: [f64; 3] = std::array::from_fn(|i| forward[i] + right[i] * x + up[i] * y);
    let n = d.iter().map(|c| c * c).sum::<f64>().sqrt();
    d.map(|c| c / n)
}

/// Distance along the ray at which it enters the box, if it does.
fn enter(from: [f64; 3], d: [f64; 3], [min, max]: [[f64; 3]; 2]) -> Option<f64> {
    let (mut near, mut far) = (0.0f64, f64::MAX);
    for i in 0..3 {
        let (a, b) = ((min[i] - from[i]) / d[i], (max[i] - from[i]) / d[i]);
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    (near <= far).then_some(near)
}

/// What the point of the picture meets within reach: the nearer of a block's outline and an entity's box.
pub fn pick(host: &dyn ClientHost, aim: Aim) -> Option<CrosshairTarget> {
    let me = host.local_player()?.entity();
    let living = host.living(me)?;
    let reach = |of: &str| living.attribute_value(host, of).unwrap_or(0.0);
    let (block_reach, entity_reach) = (reach("minecraft:block_interaction_range"), reach("minecraft:entity_interaction_range"));
    let from = me.eye_position(host)?;
    let d = match aim {
        Aim::Point(point) => ray(host.local_rotation()?, point),
        Aim::Look(look) => ray(look, [0.5; 2]),
    };
    let at = |s: f64| -> [f64; 3] { std::array::from_fn(|i| from[i] + d[i] * s) };
    let level = host.level(host.dimension())?;
    let hit = level.clip(host, from, at(block_reach), ClipBlock::Outline, ClipFluid::None).filter(|h| !h.miss);
    let block_at = hit.as_ref().map_or(f64::MAX, |h| (0..3).map(|i| (h.location[i] - from[i]).powi(2)).sum::<f64>().sqrt());
    let end = at(entity_reach);
    let entity = level
        .entities_in(host, std::array::from_fn(|i| from[i].min(end[i]) - 2.0), std::array::from_fn(|i| from[i].max(end[i]) + 2.0))
        .unwrap_or_default()
        .into_iter()
        .filter(|&e| e != me)
        .filter_map(|e| Some((e, enter(from, d, e.bounding_box(host)?)?)))
        .filter(|&(_, s)| s <= entity_reach && s < block_at)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((entity, s)) = entity {
        return Some(CrosshairTarget::Entity { entity, point: at(s) });
    }
    let h = hit?;
    let [x, y, z] = h.block;
    let face = match h.face {
        BlockFace::Down => [0, -1, 0],
        BlockFace::Up => [0, 1, 0],
        BlockFace::North => [0, 0, -1],
        BlockFace::South => [0, 0, 1],
        BlockFace::West => [-1, 0, 0],
        BlockFace::East => [1, 0, 0],
        _ => return None,
    };
    Some(CrosshairTarget::Block { pos: BlockPos::new(x, y, z), state: level.block_state(host, h.block)?, hit: BlockHit::new(h.location, face, h.inside) })
}

/// `block x y z`, `entity id` or `nothing`.
#[cfg(watch_probe)]
pub fn name(target: Option<&CrosshairTarget>) -> String {
    match target {
        Some(CrosshairTarget::Block { pos, .. }) => format!("block {} {} {}", pos.x, pos.y, pos.z),
        Some(CrosshairTarget::Entity { entity, .. }) => format!("entity {}", entity.id()),
        _ => "nothing".into(),
    }
}
