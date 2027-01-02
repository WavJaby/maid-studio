//! The game-free modules of mods/wristcraft, compiled without the game, and a stand-in for the watch's drawing.
#[path = "../../src/faces.rs"]
pub mod faces;
#[path = "../../src/jpeg.rs"]
pub mod jpeg;
#[path = "../../src/lead.rs"]
pub mod lead;
#[path = "../../src/local.rs"]
pub mod local;
#[path = "../../src/png.rs"]
pub mod png;
#[path = "../../src/route.rs"]
pub mod route;
#[path = "../../src/scene.rs"]
pub mod scene;
#[path = "../../src/session.rs"]
pub mod session;
#[path = "../../src/set.rs"]
pub mod set;
#[path = "../../src/shapes.rs"]
pub mod shapes;
#[path = "../../src/textures.rs"]
pub mod textures;
#[path = "../../src/wire.rs"]
pub mod wire;

pub mod candidates;
pub mod draw;
/// W2i: a coarse ring behind the full blocks.
pub mod report;
pub mod ring;
pub mod ring_sweep;
/// W2r: the sky picture without the near blocks, in the watch's view.
pub mod sky_cut;
/// W2m: water and glass against the sky picture.
pub mod water;
/// W2d: colour breakdown and palette evaluation.
pub mod colour;
/// W2p: near-leaf holes and turn stability.
pub mod w2p;
/// W2q: when to start a face set.
pub mod w2q;

impl faces::Paint for scene::Scene {
    fn light(&self, cell: u32) -> u8 {
        self.light[cell as usize]
    }
    fn tint(&self, cell: u32, index: i32) -> u32 {
        self.tints.get(&(cell, index)).copied().unwrap_or(0xff_ffff)
    }
}
