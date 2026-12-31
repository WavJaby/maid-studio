//! What the face finder works on: block cells, their light and tint, the models of their states and the sprites. No game types, so that a
//! dump of it runs in host tests (`mods/watch/host`). Axes as in the game (y up); a cube of cells is indexed x, then z, then y.
use std::collections::HashMap;
use std::io::{self, Read, Write};

/// No block known there: an unloaded chunk.
pub const UNKNOWN: u16 = u16::MAX;
/// Tint index standing for the water in a block, whose own model may use 0.
pub const WATER_TINT: i32 = -2;

/// A quad as the game baked it, positions in blocks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Quad {
    pub at: [[f32; 3]; 4],
    /// Over the whole sprite, 0 to 1.
    pub uv: [[f32; 2]; 4],
    /// Index into `Scene::sprites`.
    pub sprite: u32,
    pub tint: i32,
    pub opaque: bool,
    /// The side (down, up, north, south, west, east) whose neighbour can hide it.
    pub cull: Option<u8>,
    /// Block light it gives itself.
    pub glow: u8,
    pub shade: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// `minecraft:oak_slab[type=bottom,waterlogged=false]`
    pub name: String,
    pub quads: Vec<Quad>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sprite {
    pub edge: u32,
    pub rgba: Vec<u8>,
}

/// A box of cells: the index into the states for each.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Region {
    pub min: [i32; 3],
    pub size: [i32; 3],
    pub cells: Vec<u16>,
}

impl Region {
    pub fn around(center: [i32; 3], radius: i32) -> Self {
        let edge = 2 * radius + 1;
        Self { min: center.map(|c| c - radius), size: [edge; 3], cells: vec![UNKNOWN; (edge * edge * edge) as usize] }
    }
    pub fn index(&self, p: [i32; 3]) -> Option<usize> {
        let q: [i32; 3] = std::array::from_fn(|i| p[i] - self.min[i]);
        let inside = (0..3).all(|i| q[i] >= 0 && q[i] < self.size[i]);
        inside.then(|| ((q[1] * self.size[2] + q[2]) * self.size[0] + q[0]) as usize)
    }
    pub fn position(&self, index: usize) -> [i32; 3] {
        let i = index as i32;
        let [sx, _, sz] = self.size;
        [self.min[0] + i % sx, self.min[1] + i / (sx * sz), self.min[2] + i / sx % sz]
    }
    pub fn get(&self, p: [i32; 3]) -> u16 {
        self.index(p).map_or(UNKNOWN, |i| self.cells[i])
    }
}

/// Where the player looks from: the game's yaw and pitch in degrees.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub eye: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub pose: Pose,
    /// What time and weather take from the sky light.
    pub dark: u8,
    pub region: Region,
    /// Per cell: sky light << 4 | block light.
    pub light: Vec<u8>,
    pub states: Vec<State>,
    pub sprites: Vec<Sprite>,
    /// The still textures of water and lava.
    pub fluids: [u32; 2],
    /// Colour by cell and tint index, 0xRRGGBB.
    pub tints: HashMap<(u32, i32), u32>,
}

const MAGIC: u32 = 0x3157_4157;

impl Scene {
    pub fn write(&self, out: &mut impl Write) -> io::Result<()> {
        let u = |out: &mut dyn Write, v: u32| out.write_all(&v.to_le_bytes());
        let f = |out: &mut dyn Write, v: f32| out.write_all(&v.to_le_bytes());
        u(out, MAGIC)?;
        for v in self.pose.eye {
            out.write_all(&v.to_le_bytes())?;
        }
        f(out, self.pose.yaw)?;
        f(out, self.pose.pitch)?;
        u(out, self.dark.into())?;
        for v in self.region.min.into_iter().chain(self.region.size) {
            u(out, v as u32)?;
        }
        for v in &self.region.cells {
            out.write_all(&v.to_le_bytes())?;
        }
        out.write_all(&self.light)?;
        u(out, self.states.len() as u32)?;
        for s in &self.states {
            u(out, s.name.len() as u32)?;
            out.write_all(s.name.as_bytes())?;
            u(out, s.quads.len() as u32)?;
            for q in &s.quads {
                for v in q.at.iter().flatten().chain(q.uv.iter().flatten()) {
                    f(out, *v)?;
                }
                u(out, q.sprite)?;
                u(out, q.tint as u32)?;
                out.write_all(&[u8::from(q.opaque), q.cull.unwrap_or(255), q.glow, u8::from(q.shade)])?;
            }
        }
        u(out, self.sprites.len() as u32)?;
        for s in &self.sprites {
            u(out, s.edge)?;
            out.write_all(&s.rgba)?;
        }
        u(out, self.fluids[0])?;
        u(out, self.fluids[1])?;
        u(out, self.tints.len() as u32)?;
        for ((cell, index), rgb) in &self.tints {
            u(out, *cell)?;
            u(out, *index as u32)?;
            u(out, *rgb)?;
        }
        Ok(())
    }

    pub fn read(from: &mut impl Read) -> io::Result<Self> {
        fn n<const N: usize>(from: &mut impl Read) -> io::Result<[u8; N]> {
            let mut b = [0; N];
            from.read_exact(&mut b)?;
            Ok(b)
        }
        fn u(from: &mut impl Read) -> io::Result<u32> {
            Ok(u32::from_le_bytes(n(from)?))
        }
        fn f(from: &mut impl Read) -> io::Result<f32> {
            Ok(f32::from_le_bytes(n(from)?))
        }
        fn bytes(from: &mut impl Read, len: usize) -> io::Result<Vec<u8>> {
            let mut b = vec![0; len];
            from.read_exact(&mut b)?;
            Ok(b)
        }
        if u(from)? != MAGIC {
            return Err(io::Error::other("not a scene dump"));
        }
        let mut s = Self::default();
        for v in &mut s.pose.eye {
            *v = f64::from_le_bytes(n(from)?);
        }
        s.pose.yaw = f(from)?;
        s.pose.pitch = f(from)?;
        s.dark = u(from)? as u8;
        for v in s.region.min.iter_mut().chain(&mut s.region.size) {
            *v = u(from)? as i32;
        }
        let cells = s.region.size.iter().product::<i32>() as usize;
        s.region.cells = bytes(from, cells * 2)?.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        s.light = bytes(from, cells)?;
        for _ in 0..u(from)? {
            let len = u(from)? as usize;
            let name = String::from_utf8_lossy(&bytes(from, len)?).into_owned();
            let mut quads = Vec::new();
            for _ in 0..u(from)? {
                let mut q = Quad::default();
                for v in q.at.iter_mut().flatten().chain(q.uv.iter_mut().flatten()) {
                    *v = f(from)?;
                }
                q.sprite = u(from)?;
                q.tint = u(from)? as i32;
                let [opaque, cull, glow, shade] = n(from)?;
                (q.opaque, q.cull, q.glow, q.shade) = (opaque != 0, (cull != 255).then_some(cull), glow, shade != 0);
                quads.push(q);
            }
            s.states.push(State { name, quads });
        }
        for _ in 0..u(from)? {
            let edge = u(from)?;
            s.sprites.push(Sprite { edge, rgba: bytes(from, (edge * edge * 4) as usize)? });
        }
        s.fluids = [u(from)?, u(from)?];
        for _ in 0..u(from)? {
            s.tints.insert((u(from)?, u(from)? as i32), u(from)?);
        }
        Ok(s)
    }
}
