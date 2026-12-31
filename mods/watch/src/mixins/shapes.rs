// Hands the mod the game's own finished quads of the states it asks for through `block_sprites`, whose public answer leaves out crossed
// planes and turned elements. Does nothing on another mod's call.
fn watch_shapes(game: &Game<'_>, blocks: &[horizon_world::registry::BlockStateId]) {
    if !mod_horizon_watch::wants_quads() {
        return;
    }
    let lookup = game.native_sprite_lookup();
    for state in blocks {
        let mut quads = ::std::vec::Vec::new();
        let models = game.pack.context.render.model_catalog.collect(*state, horizon_core::position::BlockPos::new(0, 0, 0)).unwrap_or_default();
        for face in models.iter().flat_map(|(_, model)| &model.faces) {
            let quad = &face.quad;
            quads.push((
                mod_horizon_watch::Quad {
                    at: quad.positions,
                    uv: quad.uv,
                    sprite: 0,
                    tint: quad.tint_index,
                    opaque: face.opaque || face.translucent,
                    cull: quad.cull.map(|side| side as u8),
                    glow: quad.light_emission,
                    shade: quad.shade,
                },
                lookup.sprite(face.layer),
            ));
        }
        mod_horizon_watch::quads(quads);
    }
}
