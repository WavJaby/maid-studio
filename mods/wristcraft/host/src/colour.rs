//! W2d Step 1 & Step 3 measurements: isolate every stage of the watch's colour pipeline against the game's pictures, for water, leaves, grass and stone.
use std::collections::HashMap;
use std::path::Path;
use crate::candidates::{Kinds, part};
use crate::draw::{Flat, SIDE, draw_near};
use crate::faces::{self, Holed, LEVELS, LIMIT, Leaves, Paint, Record, Seen, brightness, merge, origin, within};
use crate::report::World;
use crate::scene::{Pose, Scene, Sprite};
use crate::set;
use crate::shapes::{CELL, Fluid};
use crate::textures::{HOLE, Palette, Rgb, compose};

const HALF: f32 = 35.0;
const SHADE: [f32; 8] = [0.6, 0.6, 0.8, 0.8, 0.5, 1.0, 1.0, 1.0];

fn srgb_to_linear(v: u8) -> f64 {
    let x = f64::from(v) / 255.0;
    if x >= 0.04045 { ((x + 0.055) / 1.055).powf(2.4) } else { x / 12.92 }
}
fn linear_to_srgb(x: f64) -> u8 {
    let s = if x >= 0.003_130_8 { 1.055 * x.powf(1.0 / 2.4) - 0.055 } else { 12.92 * x };
    (s.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Box-downsampled linear mip of a 16x16 texel grid (`level` 0..=4), as Horizon's `mipmap::mean_linear`.
fn mip_texels(base: &[Option<Rgb>; 256], level: u32) -> [Option<Rgb>; 256] {
    if level == 0 {
        return *base;
    }
    let shift = level.min(4) as usize;
    let step = 1usize << shift;
    let side = 16 / step;
    let mut coarse = vec![None; side * side];
    for y in 0..side {
        for x in 0..side {
            let (mut sum, mut n) = ([0.0f64; 3], 0u32);
            for dy in 0..step {
                for dx in 0..step {
                    if let Some(c) = base[(y * step + dy) * 16 + (x * step + dx)] {
                        for k in 0..3 {
                            sum[k] += srgb_to_linear(c[k]);
                        }
                        n += 1;
                    }
                }
            }
            if n > 0 {
                coarse[y * side + x] = Some(std::array::from_fn(|k| linear_to_srgb(sum[k] / f64::from(n))));
            }
        }
    }
    let mut out = [None; 256];
    for y in 0..16 {
        for x in 0..16 {
            out[y * 16 + x] = coarse[(y / step) * side + (x / step)];
        }
    }
    out
}

fn level_of(val: f32) -> u8 {
    let v = val.max(1e-3).ln();
    (0..8u8).min_by(|&a, &b| (LEVELS[a as usize].ln() - v).abs().total_cmp(&(LEVELS[b as usize].ln() - v).abs())).unwrap_or(0)
}

fn rgb565_trunc(c: Rgb, l: f32) -> [f64; 3] {
    let v = c.map(|x| (f32::from(x) * l) as u16);
    [f64::from(v[0] >> 3 << 3), f64::from(v[1] >> 2 << 2), f64::from(v[2] >> 3 << 3)]
}
fn rgb565_round_expand(c: Rgb, l: f32) -> [f64; 3] {
    let r = ((f32::from(c[0]) * l / 255.0 * 31.0).round() as u16).min(31);
    let g = ((f32::from(c[1]) * l / 255.0 * 63.0).round() as u16).min(63);
    let b = ((f32::from(c[2]) * l / 255.0 * 31.0).round() as u16).min(31);
    [f64::from((r << 3) | (r >> 2)), f64::from((g << 2) | (g >> 4)), f64::from((b << 3) | (b >> 2))]
}

#[derive(Clone, Default)]
struct Acc {
    n: u64,
    sum: [f64; 3],
    sq: [f64; 3],
}
impl Acc {
    fn add(&mut self, c: [f64; 3]) {
        self.n += 1;
        for k in 0..3 {
            self.sum[k] += c[k];
            self.sq[k] += c[k] * c[k];
        }
    }
    fn mean(&self) -> [f64; 3] {
        let n = self.n.max(1) as f64;
        self.sum.map(|v| v / n)
    }
    fn std(&self) -> [f64; 3] {
        let n = self.n.max(1) as f64;
        std::array::from_fn(|k| (self.sq[k] / n - (self.sum[k] / n).powi(2)).max(0.0).sqrt())
    }
    fn fmt(&self) -> String {
        let (m, s) = (self.mean(), self.std());
        format!("{:5.1},{:5.1},{:5.1}  std={:4.1},{:4.1},{:4.1}", m[0], m[1], m[2], s[0], s[1], s[2])
    }
}

/// One unmerged face carrying both the watch's own values and the game-accurate ones.
struct Info {
    template: u32,
    direction: u8,
    exact_tint: Option<u32>,
    coarse_tint: Option<u32>,
    shade: f32,
    /// Light sampled where the watch samples it (`s.lit`), 0..1.
    watch_light: f32,
    /// Light sampled as the game does (for water top: max(cell, cell + UP)), 0..1.
    game_light: f32,
    watch_level: u8,
    game_level: u8,
    is_water: bool,
    cell: [i32; 3],
}

fn build_palette(w: &World) -> Palette {
    let mut tints: Vec<u32> = w.scene.tints.values().copied().collect();
    tints.sort_unstable();
    tints.dedup();
    let every = tints.len().div_ceil(8).max(1);
    set::palette(&w.kinds.shapes, &w.scene.sprites, &tints.into_iter().step_by(every).collect::<Vec<_>>())
}

fn unmerged_draw(kinds: &Kinds, sprites: &[Sprite], place: &Scene, seen: &[Seen], zero: [i32; 3], pose: &Pose) -> (Vec<Info>, crate::draw::Picture) {
    let water_t = kinds.shapes.fluid_face(Fluid::Water, 1, CELL).template;
    let mut infos = Vec::new();
    let mut records = Vec::new();
    for s in seen {
        let w_raw = Paint::light(place, s.lit);
        let p = place.region.position(s.cell as usize);
        let is_water = s.face.template == water_t;
        let g_raw = if is_water {
            let own = Paint::light(place, s.cell);
            let up = place.region.index([p[0], p[1] + 1, p[2]]).map_or(own, |i| Paint::light(place, i as u32));
            (own >> 4).max(up >> 4) << 4 | (own & 15).max(up & 15)
        } else {
            w_raw
        };
        let exact_tint = s.face.tint.map(|t| Paint::tint(place, s.cell, t));
        let glow = brightness(0, s.face.glow, 0);
        let watch_light = brightness(w_raw >> 4, w_raw & 15, place.dark).max(glow);
        let game_light = brightness(g_raw >> 4, g_raw & 15, place.dark).max(glow);
        for r in merge(&place.region, std::slice::from_ref(s), zero, place.dark, place) {
            let shade = if s.face.shade { SHADE[r.direction as usize] } else { 1.0 };
            infos.push(Info {
                template: r.material.template,
                direction: r.direction,
                exact_tint,
                coarse_tint: r.material.tint,
                shade,
                watch_light,
                game_light,
                watch_level: r.light,
                game_level: level_of(game_light * shade),
                is_water,
                cell: p,
            });
            records.push(r);
        }
    }
    let mut ids = HashMap::new();
    let mut textures = Vec::new();
    let flats: Vec<Flat> = records
        .iter()
        .map(|r| {
            let id = *ids.entry(r.material.template).or_insert_with(|| {
                let t = compose(&kinds.shapes.templates[r.material.template as usize], sprites, None);
                textures.push(t.map(|c| if c.is_some() { 1 } else { HOLE }));
                textures.len() - 1
            });
            Flat::read(&r.bytes(0)).with_texture(id)
        })
        .collect();
    let pic = draw_near(&flats, &textures, &[[0xffff; 256]; 8], zero, pose, (SIDE, HALF), 0.0);
    (infos, pic)
}

/// Step 1: decompose water colour gap on `w2m/pictures` (river) against `w2h/glass.scene`.
pub fn river_step1(pic_dir: &str, scene_path: &str) {
    let w = World::read(scene_path);
    let kinds = &w.kinds;
    let palette = build_palette(&w);
    let water_t = kinds.shapes.fluid_face(Fluid::Water, 1, CELL).template;

    let mut files: Vec<_> = std::fs::read_dir(pic_dir)
        .expect("pic_dir")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with("pic-river") && n.ends_with(".rgb"))
        .collect();
    files.sort();

    // Stages to compare on the exact same water pixels:
    // 0: game blended
    // 1: behind (watch back draw)
    // 2: game implied water-only at alpha=0.706 (180/255)
    // 3: exact ideal (mip0, exact tint, game_light * shade, no palette, float)
    // 4: + mip2 (4x4 linear mean)
    // 5: + coarse tint
    // 6: + watch_light (bug: cell instead of max(cell, up))
    // 7: + 8 LEVELS (with game_light)
    // 8: + 8 LEVELS (with watch_light)
    // 9: + palette (with game_light + 8 levels, float)
    // 10: + palette + watch_light + 8 levels + RGB565 trunc (TODAY'S WATCH)
    // 11: + palette + game_light + 8 levels + RGB565 round+expand
    // 12: + mip2 + palette + game_light + 8 levels + RGB565 trunc
    // 13: + mip2 + palette + game_light + 8 levels + RGB565 round+expand
    let names = [
        "0_game_blended",
        "1_watch_behind",
        "2_game_water_a0706",
        "3_ideal_exact_mip0",
        "4_ideal_exact_mip2",
        "5_plus_coarse_tint",
        "6_plus_watch_light",
        "7_game_light_8lvl",
        "8_watch_light_8lvl",
        "9_game_lvl_pal_flt",
        "10_TODAY_watch",
        "11_fix_lit_rnd565",
        "12_fix_lit_mip2_tr",
        "13_fix_lit_mip2_rnd",
    ];
    let mut accs = vec![Acc::default(); names.len()];
    let mut err34 = [0.0f64; 14];
    let mut dir_counts = [0u64; 8];
    let mut lvl_counts = ([0u64; 8], [0u64; 8]);
    let mut tex_cache: HashMap<(u32, Option<u32>, u32), [Option<Rgb>; 256]> = HashMap::new();
    let mut dist_sum = 0.0f64;
    // Per-block within-block spread (std within each single block face in screen space)
    let mut block_px: HashMap<(String, [i32; 3]), Vec<([f64; 3], [f64; 3], [f64; 3], [f64; 3])>> = HashMap::new();
    let mut pics_used = 0usize;

    for file in files {
        let name = file.trim_end_matches(".rgb");
        let game = std::fs::read(format!("{pic_dir}/{file}")).expect("rgb");
        let pose = Scene::read(&mut std::io::BufReader::new(std::fs::File::open(format!("{pic_dir}/{name}.pose")).expect("pose"))).expect("pose").pose;
        let place = part(&w.scene, pose.eye);
        let zero = origin(&pose);
        let search = |holed: &Holed| kinds.seen(&place.region, &pose, holed);
        let mut leaves = Leaves::default();
        let found = search(&leaves.holed(leaves.first(pose.eye)));
        let (records, cut) = within(&place.region, &kinds.shapes, found, search, &pose, place.dark, &place, LIMIT, &mut leaves);
        let step = faces::LEAF_RADII.iter().position(|&r| r == cut.leaves).unwrap_or(faces::LEAF_RADII.len() - 1);
        let mut seen = search(&Leaves::default().holed(step));
        seen.retain(|s| s.distance <= cut.radius);
        let (water_seen, back_seen): (Vec<Seen>, Vec<Seen>) = seen.into_iter().partition(|s| s.face.template == water_t);
        let (w_infos, front) = unmerged_draw(kinds, &w.scene.sprites, &place, &water_seen, zero, &pose);
        // Back draw as actual watch
        let plain: Vec<Record> = records.into_iter().filter(|r| r.blend == 0).collect();
        let mut b_ids = HashMap::new();
        let mut b_tex = Vec::new();
        let levels = palette.levels();
        let b_flats: Vec<Flat> = plain
            .iter()
            .map(|r| {
                let id = *b_ids.entry(r.material).or_insert_with(|| {
                    let t = compose(&kinds.shapes.templates[r.material.template as usize], &w.scene.sprites, r.material.tint);
                    b_tex.push(t.map(|c| c.map_or(HOLE, |c| palette.index(c))));
                    b_tex.len() - 1
                });
                Flat::read(&r.bytes(0)).with_texture(id)
            })
            .collect();
        let back = draw_near(&b_flats, &b_tex, &levels, zero, &pose, (SIDE, HALF), 0.0);
        let _ = back_seen;
        pics_used += 1;

        for i in 0..SIDE * SIDE {
            if !(front.depth[i].is_finite() && back.depth[i].is_finite() && front.depth[i] < back.depth[i]) {
                continue;
            }
            let (rec_i, texel) = front.hit[i];
            let info = &w_infos[rec_i as usize];
            if !info.is_water {
                continue;
            }
            dir_counts[info.direction as usize] += 1;
            lvl_counts.0[info.watch_level as usize] += 1;
            lvl_counts.1[info.game_level as usize] += 1;
            dist_sum += f64::from(front.depth[i]) / 16.0;

            let g: [f64; 3] = std::array::from_fn(|k| f64::from(game[3 * i + k]));
            let b: [f64; 3] = std::array::from_fn(|k| f64::from(back.rgb[3 * i + k]));
            let gw: [f64; 3] = std::array::from_fn(|k| ((g[k] - 0.294 * b[k]) / 0.706).clamp(0.0, 255.0));

            let mut get_tex = |tint: Option<u32>, mip: u32| -> Rgb {
                let grid = tex_cache.entry((info.template, tint, mip)).or_insert_with(|| {
                    let base = compose(&kinds.shapes.templates[info.template as usize], &w.scene.sprites, tint);
                    mip_texels(&base, mip)
                });
                grid[texel as usize].unwrap_or_default()
            };
            let c_exact0 = get_tex(info.exact_tint, 0);
            let c_exact2 = get_tex(info.exact_tint, 2);
            let c_coarse0 = get_tex(info.coarse_tint, 0);
            let c_coarse2 = get_tex(info.coarse_tint, 2);
            let p_coarse0 = palette.colours[palette.index(c_coarse0) as usize];
            let p_coarse2 = palette.colours[palette.index(c_coarse2) as usize];

            let scale = |c: Rgb, f: f32| c.map(|v| (f64::from(v) * f64::from(f)).min(255.0));
            let s3 = scale(c_exact0, info.game_light * info.shade);
            let s4 = scale(c_exact2, info.game_light * info.shade);
            let s5 = scale(c_coarse0, info.game_light * info.shade);
            let s6 = scale(c_coarse0, info.watch_light * info.shade);
            let s7 = scale(c_coarse0, LEVELS[info.game_level as usize]);
            let s8 = scale(c_coarse0, LEVELS[info.watch_level as usize]);
            let s9 = scale(p_coarse0, LEVELS[info.game_level as usize]);
            let s10 = rgb565_trunc(p_coarse0, LEVELS[info.watch_level as usize]);
            let s11 = rgb565_round_expand(p_coarse0, LEVELS[info.game_level as usize]);
            let s12 = rgb565_trunc(p_coarse2, LEVELS[info.game_level as usize]);
            let s13 = rgb565_round_expand(p_coarse2, LEVELS[info.game_level as usize]);

            let vals = [g, b, gw, s3, s4, s5, s6, s7, s8, s9, s10, s11, s12, s13];
            for (k, v) in vals.into_iter().enumerate() {
                accs[k].add(v);
                if k >= 3 {
                    let e: f64 = (0..3).map(|c| (0.75 * v[c] + 0.25 * b[c] - g[c]).abs()).sum::<f64>() / 3.0;
                    err34[k] += e;
                }
            }
            block_px.entry((name.to_owned(), info.cell)).or_default().push((g, s10, s11, s13));
        }
    }
    let n = accs[0].n.max(1) as f64;
    println!("RIVER STEP1 pics={pics_used} water_px={} mean_dist={:.2} blocks", accs[0].n, dist_sum / n);
    println!("  directions={dir_counts:?} (5=up)");
    println!("  watch_levels={:?}", lvl_counts.0);
    println!("  game_levels ={:?}", lvl_counts.1);
    for (k, name) in names.iter().enumerate() {
        let e = if k >= 3 { format!("  err3/4={:4.1}", err34[k] / n) } else { String::new() };
        println!("  {name:20} {}{e}", accs[k].fmt());
    }
    // Within-block pixel std (blocks with >= 16 pixels)
    let mut wb = [[0.0f64; 3]; 4];
    let mut bn = 0u64;
    for list in block_px.values() {
        if list.len() < 16 {
            continue;
        }
        bn += 1;
        let m = list.len() as f64;
        for (slot, extract) in [
            (0, (|t: &([f64; 3], [f64; 3], [f64; 3], [f64; 3])| t.0) as fn(&_) -> [f64; 3]),
            (1, |t| t.1),
            (2, |t| t.2),
            (3, |t| t.3),
        ] {
            for c in 0..3 {
                let mean = list.iter().map(|t| extract(t)[c]).sum::<f64>() / m;
                let std = (list.iter().map(|t| (extract(t)[c] - mean).powi(2)).sum::<f64>() / m).sqrt();
                wb[slot][c] += std;
            }
        }
    }
    println!("  within-block std (blocks>=16px: {bn}):");
    for (label, v) in [("game_blended", wb[0]), ("TODAY_watch", wb[1]), ("fix_lit_rnd565", wb[2]), ("fix_lit_mip2_rnd", wb[3])] {
        let d = bn.max(1) as f64;
        println!("    {label:18} std=({:.2}, {:.2}, {:.2})", v[0] / d, v[1] / d, v[2] / d);
    }
}

/// Step 1 for leaves (plus grass, stone, water) over `w2i` pictures & dumps.
pub fn w2i_step1(dir: &str) {
    let dir = Path::new(dir);
    let list = std::fs::read_to_string(dir.join("pictures.tsv")).expect("pictures.tsv");
    let mut worlds: HashMap<&str, World> = HashMap::new();
    // classes: 0=water, 1=leaves, 2=grass, 3=stone
    let class_names = ["water", "leaves", "grass", "stone"];
    // stages: 0=game, 1=exact_mip0, 2=coarse_tint, 3=watch_light_exact, 4=watch_8lvl, 5=palette_flt, 6=TODAY_watch, 7=fix_lit_rnd565, 8=game_light_exact
    let stage_names = ["game", "exact_game_lit", "coarse_tint", "watch_lit_flt", "watch_8lvl", "pal_flt", "TODAY_watch", "fix_lit_rnd565"];
    let mut accs = vec![vec![Acc::default(); stage_names.len()]; 4];
    let mut leaf_filled = [0u64; 2];
    let mut leaf_dirs = [0u64; 8];
    let mut leaf_lvls = [0u64; 8];
    let mut leaf_sky_in_vs_lit = [0i64; 2]; // sum(sky_lit), count
    let mut leaf_holed_vs_filled = [Acc::default(), Acc::default(), Acc::default(), Acc::default()]; // game_holed, watch_holed, game_filled, watch_filled
    let mut leaf_palette_err = [0.0f64; 3];
    let mut leaf_palette_n = 0u64;

    for name in list.split_whitespace() {
        let from = ["village", "plains", "swamp"].into_iter().find(|p| name.starts_with(p)).unwrap_or("walk");
        let w = worlds.entry(from).or_insert_with(|| World::read(dir.join(format!("{from}.scene")).to_str().expect("p")));
        let pose = Scene::read(&mut std::io::BufReader::new(std::fs::File::open(dir.join(format!("pic-{name}.pose"))).expect("pose"))).expect("pose").pose;
        let game = std::fs::read(dir.join(format!("pic-{name}.rgb"))).expect("rgb");
        let place = part(&w.scene, pose.eye);
        let zero = origin(&pose);
        let kinds = &w.kinds;
        let palette = build_palette(w);
        let water_t = kinds.shapes.fluid_face(Fluid::Water, 1, CELL).template;

        let mut class_of: HashMap<u32, usize> = HashMap::new();
        for (state, model) in w.scene.states.iter().zip(&kinds.shapes.models) {
            let bn = state.name.split('[').next().unwrap_or_default().trim_start_matches("minecraft:");
            let c = if bn.ends_with("leaves") {
                1
            } else if bn == "grass_block" {
                2
            } else if ["stone", "andesite", "diorite", "granite", "tuff", "deepslate", "cobblestone"].contains(&bn) {
                3
            } else {
                4
            };
            for f in &model.faces {
                class_of.entry(f.template).or_insert(c);
                class_of.entry(f.filled).or_insert(c);
            }
        }
        class_of.insert(water_t, 0);

        let mut leaves = Leaves::default();
        let search = |h: &Holed| kinds.seen(&place.region, &pose, h);
        let found = search(&leaves.holed(leaves.first(pose.eye)));
        let (_, cut) = within(&place.region, &kinds.shapes, found, search, &pose, place.dark, &place, LIMIT, &mut leaves);
        let step = faces::LEAF_RADII.iter().position(|&r| r == cut.leaves).unwrap_or(faces::LEAF_RADII.len() - 1);
        let mut seen = search(&Leaves::default().holed(step));
        seen.retain(|s| s.distance <= cut.radius);
        let (infos, pic) = unmerged_draw(kinds, &w.scene.sprites, &place, &seen, zero, &pose);
        let mut tex_cache: HashMap<(u32, Option<u32>), [Option<Rgb>; 256]> = HashMap::new();

        for i in 0..SIDE * SIDE {
            if !pic.depth[i].is_finite() {
                continue;
            }
            let (rec_i, texel) = pic.hit[i];
            let info = &infos[rec_i as usize];
            let class = class_of.get(&info.template).copied().unwrap_or(4);
            if class >= 4 {
                continue;
            }
            let g: [f64; 3] = std::array::from_fn(|k| f64::from(game[3 * i + k]));
            let mut get_tex = |tint: Option<u32>| -> Rgb {
                let grid = tex_cache.entry((info.template, tint)).or_insert_with(|| compose(&kinds.shapes.templates[info.template as usize], &w.scene.sprites, tint));
                grid[texel as usize].unwrap_or_default()
            };
            let c_exact = get_tex(info.exact_tint);
            let c_coarse = get_tex(info.coarse_tint);
            let p_coarse = palette.colours[palette.index(c_coarse) as usize];
            let scale = |c: Rgb, f: f32| c.map(|v| (f64::from(v) * f64::from(f)).min(255.0));

            let s1 = scale(c_exact, info.game_light * info.shade);
            let s2 = scale(c_coarse, info.game_light * info.shade);
            let s3 = scale(c_coarse, info.watch_light * info.shade);
            let s4 = scale(c_coarse, LEVELS[info.watch_level as usize]);
            let s5 = scale(p_coarse, LEVELS[info.watch_level as usize]);
            let s6 = rgb565_trunc(p_coarse, LEVELS[info.watch_level as usize]);
            let s7 = rgb565_round_expand(p_coarse, LEVELS[info.game_level as usize]);

            for (k, v) in [g, s1, s2, s3, s4, s5, s6, s7].into_iter().enumerate() {
                accs[class][k].add(v);
            }
            if class == 1 {
                let filled = kinds.shapes.templates[info.template as usize].filled;
                leaf_filled[usize::from(filled)] += 1;
                leaf_dirs[info.direction as usize] += 1;
                leaf_lvls[info.watch_level as usize] += 1;
                let base_idx = usize::from(filled) * 2;
                leaf_holed_vs_filled[base_idx].add(g);
                leaf_holed_vs_filled[base_idx + 1].add(s6);
                for c in 0..3 {
                    leaf_palette_err[c] += f64::from(p_coarse[c]) - f64::from(c_coarse[c]);
                }
                leaf_palette_n += 1;
                let _ = &mut leaf_sky_in_vs_lit;
            }
        }
    }
    println!("W2I ALL-DISTANCES STEP1 (30 pictures):");
    for c in 0..4 {
        println!("  CLASS {} (n={}):", class_names[c], accs[c][0].n);
        for (k, sname) in stage_names.iter().enumerate() {
            println!("    {sname:16} {}", accs[c][k].fmt());
        }
    }
    println!("  LEAVES filled_counts (holed,filled)={leaf_filled:?} dirs={leaf_dirs:?} lvls={leaf_lvls:?}");
    println!("    holed  game={}  watch={}", leaf_holed_vs_filled[0].fmt(), leaf_holed_vs_filled[1].fmt());
    println!("    filled game={}  watch={}", leaf_holed_vs_filled[2].fmt(), leaf_holed_vs_filled[3].fmt());
    let ln = leaf_palette_n.max(1) as f64;
    println!("    leaf palette bias (pal - coarse_texel) = ({:+.2}, {:+.2}, {:+.2})", leaf_palette_err[0] / ln, leaf_palette_err[1] / ln, leaf_palette_err[2] / ln);
}

/// Inspect why the palette widens water's spread, measure gallery water, and compare first-set vs all-biomes palettes (Step 4).
pub fn diag(river_scene: &str, w2m_dir: &str, w2i_dir: &str, biome_tints_path: &str) {
    let w = World::read(river_scene);
    let mut tints: Vec<u32> = w.scene.tints.values().copied().collect();
    tints.sort_unstable();
    tints.dedup();
    let every = tints.len().div_ceil(8).max(1);
    let chosen: Vec<u32> = tints.iter().copied().step_by(every).collect();
    println!("PALETTE DIAG river_scene: all_tints={} chosen={:06x?}", tints.len(), chosen);

    let pal = set::palette(&w.kinds.shapes, &w.scene.sprites, &chosen);
    let water_t = w.kinds.shapes.fluid_face(Fluid::Water, 1, CELL).template;
    let water_tmpl = &w.kinds.shapes.templates[water_t as usize];
    let tinted_count = w.kinds.shapes.templates.iter().filter(|t| t.layers.iter().any(|l| l.tinted)).count();
    println!("  templates total={} tinted={tinted_count} water_t={water_t} water_tinted={}", w.kinds.shapes.templates.len(), water_tmpl.layers.iter().any(|l| l.tinted));

    let coarse_water = 0x3878e8u32;
    let tex = compose(water_tmpl, &w.scene.sprites, Some(coarse_water));
    let mut raw_acc = Acc::default();
    let mut pal_acc = Acc::default();
    let mut used: HashMap<u8, (usize, Rgb)> = HashMap::new();
    let mut err_sum = 0.0f64;
    let mut err_max = 0.0f64;
    for c in tex.into_iter().flatten() {
        raw_acc.add(c.map(f64::from));
        let idx = pal.index(c);
        let p = pal.colours[idx as usize];
        pal_acc.add(p.map(f64::from));
        used.entry(idx).or_insert((0, p)).0 += 1;
        let e = (0..3).map(|k| (f64::from(p[k]) - f64::from(c[k])).abs()).sum::<f64>() / 3.0;
        err_sum += e;
        err_max = err_max.max(e);
    }
    println!("  water texels (0x3878e8) raw: {}", raw_acc.fmt());
    println!("  water texels (0x3878e8) pal: {}  mean_L1={:.2} max_L1={:.2} distinct_entries={}", pal_acc.fmt(), err_sum / 256.0, err_max, used.len());
    let mut entries: Vec<_> = used.into_iter().collect();
    entries.sort_by_key(|&(_, (n, _))| std::cmp::Reverse(n));
    for (idx, (cnt, rgb)) in &entries {
        println!("    entry {:3}: rgb={:?} count={cnt}", idx, rgb);
    }
    let blue_entries: Vec<_> = pal.colours.iter().enumerate().skip(1).filter(|(_, c)| c[2] > c[0] + 30 && c[2] > 90).collect();
    println!("  all palette blue entries (B>R+30, B>90): {}", blue_entries.len());
    for (idx, c) in &blue_entries {
        println!("    pal[{:3}] = {:?}", idx, c);
    }

    // Gallery water (pic-gallery-bare.rgb vs pic-gallery-glazed.rgb)
    let bare = std::fs::read(format!("{w2m_dir}/pic-gallery-bare.rgb")).expect("bare");
    let glazed = std::fs::read(format!("{w2m_dir}/pic-gallery-glazed.rgb")).expect("glazed");
    let pose = Scene::read(&mut std::io::BufReader::new(std::fs::File::open(format!("{w2m_dir}/pic-gallery-glazed.pose")).expect("pose"))).expect("pose").pose;
    // Project patch 0 water: x in [-200, -198], z in [60, 62], y = 151.875 (top=14/16)
    let half = SIDE as f32 / 2.0;
    let tan = HALF.to_radians().tan();
    let [f, r, u] = faces::basis(pose.yaw, pose.pitch);
    let mut g_bare = Acc::default();
    let mut g_glaz = Acc::default();
    let mut g_water = Acc::default();
    let mut g_white_w = Acc::default();
    let mut g_black_w = Acc::default();
    for py in 0..SIDE {
        for px in 0..SIDE {
            let (sx, sy) = ((px as f32 + 0.5 - half) / half * tan, (half - py as f32 - 0.5) / half * tan);
            let ray: [f32; 3] = std::array::from_fn(|k| f[k] + r[k] * sx + u[k] * sy);
            let t = (151.875 - pose.eye[1] as f32) / ray[1];
            if t <= 0.0 {
                continue;
            }
            let wx = pose.eye[0] as f32 + ray[0] * t;
            let wz = pose.eye[2] as f32 + ray[2] * t;
            // Shrink 0.15 block from patch border to avoid edge bleed
            if wx >= -199.85 && wx <= -198.15 && wz >= 60.15 && wz <= 61.85 {
                let i = py * SIDE + px;
                let b: [f64; 3] = std::array::from_fn(|k| f64::from(bare[3 * i + k]));
                let g: [f64; 3] = std::array::from_fn(|k| f64::from(glazed[3 * i + k]));
                let w_est: [f64; 3] = std::array::from_fn(|k| ((g[k] - 0.294 * b[k]) / 0.706).clamp(0.0, 255.0));
                g_bare.add(b);
                g_glaz.add(g);
                g_water.add(w_est);
                if b[0] > 128.0 { g_white_w.add(w_est); } else { g_black_w.add(w_est); }
            }
        }
    }
    println!("GALLERY WATER (n={}, pose={:?}):", g_glaz.n, pose.eye);
    println!("  bare       {}", g_bare.fmt());
    println!("  glazed     {}", g_glaz.fmt());
    println!("  water_est  {}", g_water.fmt());
    println!("  over_white {} (n={})", g_white_w.fmt(), g_white_w.n);
    println!("  over_black {} (n={})", g_black_w.fmt(), g_black_w.n);

    // Step 4: all-biomes palette vs first-set palette across plains, forest (walk), swamp
    let biome_tints: Vec<u32> = std::fs::read_to_string(biome_tints_path)
        .expect("biome_tints")
        .split_whitespace()
        .map(|s| u32::from_str_radix(s, 16).expect("hex"))
        .collect();
    let w2i = Path::new(w2i_dir);
    let walk_w = World::read(w2i.join("walk.scene").to_str().expect("p"));
    let plains_w = World::read(w2i.join("plains.scene").to_str().expect("p"));
    let swamp_w = World::read(w2i.join("swamp.scene").to_str().expect("p"));

    let t0 = std::time::Instant::now();
    let pal_first_walk = build_palette(&walk_w);
    let ms_first = t0.elapsed().as_secs_f64() * 1000.0;
    let pal_first_plains = build_palette(&plains_w);
    let t1 = std::time::Instant::now();
    let pal_all_biomes = set::palette(&walk_w.kinds.shapes, &walk_w.scene.sprites, &biome_tints);
    let ms_all = t1.elapsed().as_secs_f64() * 1000.0;
    // Also test stepped (8 tints) from all biomes? No, brief says "all biomes' tint colours"
    println!("STEP 4 ALL-BIOMES PALETTE (biomes_tints={} build: first={:.1}ms all_biomes={:.1}ms):", biome_tints.len(), ms_first, ms_all);
    for (p_name, pal_ref) in [("first(forest/walk)", &pal_first_walk), ("first(plains)", &pal_first_plains), ("all_biomes(57)", &pal_all_biomes)] {
        println!("  PALETTE {p_name}:");
        for (sc_name, sc_w) in [("plains", &plains_w), ("forest", &walk_w), ("swamp", &swamp_w)] {
            // Collect all tinted faces of water, grass, leaves in the scene's own region
            let water_t = sc_w.kinds.shapes.fluid_face(Fluid::Water, 1, CELL).template;
            let mut class_of: HashMap<u32, usize> = HashMap::new();
            for (state, model) in sc_w.scene.states.iter().zip(&sc_w.kinds.shapes.models) {
                let bn = state.name.split('[').next().unwrap_or_default().trim_start_matches("minecraft:");
                let c = if bn.ends_with("leaves") { 2 } else if bn == "grass_block" { 1 } else { 3 };
                if c < 3 {
                    for f in &model.faces {
                        if f.tint.is_some() {
                            class_of.entry(f.template).or_insert(c);
                        }
                    }
                }
            }
            class_of.insert(water_t, 0);
            // Collect unique (template, tint) pairs actually present in the scene
            let mut mats: Vec<(usize, u32, u32)> = Vec::new();
            for (&(cell, idx), &tint) in &sc_w.scene.tints {
                let state = sc_w.scene.region.cells[cell as usize];
                if let Some(m) = sc_w.kinds.shapes.models.get(state as usize) {
                    if idx == -2 {
                        mats.push((0, water_t, tint));
                    } else {
                        for f in &m.faces {
                            if f.tint == Some(idx) {
                                if let Some(&c) = class_of.get(&f.template) {
                                    mats.push((c, f.template, tint));
                                }
                            }
                        }
                    }
                }
            }
            // Count weight per (class, template, tint)
            let mut counts: HashMap<(usize, u32, u32), u64> = HashMap::new();
            for m in mats {
                *counts.entry(m).or_default() += 1;
            }
            let mut sum_l1 = [0.0f64; 3];
            let mut sum_eu = [0.0f64; 3];
            let mut max_l1 = [0.0f64; 3];
            let mut max_eu = [0.0f64; 3];
            let mut tot = [0u64; 3];
            for ((c, tmpl, tint), cnt) in counts {
                let tex = compose(&sc_w.kinds.shapes.templates[tmpl as usize], &sc_w.scene.sprites, Some(tint));
                for px in tex.into_iter().flatten() {
                    let q = pal_ref.colours[pal_ref.index(px) as usize];
                    let dr = (f64::from(q[0]) - f64::from(px[0])).abs();
                    let dg = (f64::from(q[1]) - f64::from(px[1])).abs();
                    let db = (f64::from(q[2]) - f64::from(px[2])).abs();
                    let l1 = (dr + dg + db) / 3.0;
                    let eu = (dr * dr + dg * dg + db * db).sqrt();
                    sum_l1[c] += l1 * cnt as f64;
                    sum_eu[c] += eu * cnt as f64;
                    max_l1[c] = max_l1[c].max(l1);
                    max_eu[c] = max_eu[c].max(eu);
                    tot[c] += cnt;
                }
            }
            for (c, cname) in [(0, "water"), (1, "grass"), (2, "leaves")] {
                let d = tot[c].max(1) as f64;
                println!("    {sc_name:6} {cname:6}: mean_L1={:5.2} worst_L1={:5.2}  mean_E={:5.2} worst_E={:5.2} (texels*cells={})", sum_l1[c] / d, max_l1[c], sum_eu[c] / d, max_eu[c], tot[c]);
            }
        }
    }
}

/// Before/after comparison using the actual mod code (`faces::Seen::light`, `textures::Palette::levels`, `set::palette`),
/// plus wood class, gallery water, and Step 4 (first-set vs all-biomes).
pub fn compare(river_scene: &str, w2m_dir: &str, w2i_dir: &str, biome_tints_path: &str) {
    let w = World::read(river_scene);
    let kinds = &w.kinds;
    let water_t = kinds.shapes.fluid_face(Fluid::Water, 1, CELL).template;

    // Old palette (step_by) vs new palette (spread_tints in set::palette)
    let all_tints: Vec<u32> = w.scene.tints.values().copied().collect();
    let mut old_tints = all_tints.clone();
    old_tints.sort_unstable();
    old_tints.dedup();
    let every = old_tints.len().div_ceil(8).max(1);
    let old_chosen: Vec<u32> = old_tints.into_iter().step_by(every).collect();
    let pal_old = set::palette(&kinds.shapes, &w.scene.sprites, &old_chosen);
    let pal_new = set::palette(&kinds.shapes, &w.scene.sprites, &all_tints);

    // Inspect water texels in new palette
    let water_tmpl = &kinds.shapes.templates[water_t as usize];
    let tex = compose(water_tmpl, &w.scene.sprites, Some(0x3878e8));
    let (mut raw_a, mut old_a, mut new_a) = (Acc::default(), Acc::default(), Acc::default());
    let mut used_new: HashMap<u8, (usize, Rgb)> = HashMap::new();
    let (mut e_old, mut e_new) = (0.0f64, 0.0f64);
    for c in tex.into_iter().flatten() {
        raw_a.add(c.map(f64::from));
        let po = pal_old.colours[pal_old.index(c) as usize];
        let idx = pal_new.index(c);
        let pn = pal_new.colours[idx as usize];
        old_a.add(po.map(f64::from));
        new_a.add(pn.map(f64::from));
        used_new.entry(idx).or_insert((0, pn)).0 += 1;
        e_old += (0..3).map(|k| (f64::from(po[k]) - f64::from(c[k])).abs()).sum::<f64>() / 3.0;
        e_new += (0..3).map(|k| (f64::from(pn[k]) - f64::from(c[k])).abs()).sum::<f64>() / 3.0;
    }
    println!("WATER TEXELS (0x3878e8):");
    println!("  raw     {} ", raw_a.fmt());
    println!("  old_pal {}  mean_L1={:.2}", old_a.fmt(), e_old / 256.0);
    println!("  new_pal {}  mean_L1={:.2} distinct={}", new_a.fmt(), e_new / 256.0, used_new.len());
    let mut entries: Vec<_> = used_new.into_iter().collect();
    entries.sort_by_key(|&(_, (n, _))| std::cmp::Reverse(n));
    for (idx, (cnt, rgb)) in entries.iter().take(10) {
        println!("    entry {:3}: rgb={:?} count={cnt}", idx, rgb);
    }

    // River before/after using actual draw_near (exact watch decoder: c >> 11 << 3)
    let decode = |c: u16| -> [f64; 3] { [f64::from((c >> 11) << 3), f64::from(((c >> 5) & 63) << 2), f64::from((c & 31) << 3)] };
    let old_levels_trunc: [[u16; 256]; 8] = LEVELS.map(|l| {
        pal_old.colours.map(|c| {
            let [r, g, b] = c.map(|v| (f32::from(v) * l) as u16);
            (r >> 3) << 11 | (g >> 2) << 5 | b >> 3
        })
    });
    let new_levels_rnd = pal_new.levels();
    let old_pal_new_lvl = pal_old.levels();

    let mut files: Vec<_> = std::fs::read_dir(w2m_dir)
        .expect("w2m_dir")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with("pic-river") && n.ends_with(".rgb"))
        .collect();
    files.sort();
    let mut acc_game = Acc::default();
    let mut acc_gw = Acc::default();
    let mut acc_before = Acc::default();
    let mut acc_lit_rnd = Acc::default();
    let mut acc_after = Acc::default();
    let (mut err_before, mut err_lit_rnd, mut err_after) = (0.0f64, 0.0f64, 0.0f64);
    let mut block_px: HashMap<(String, [i32; 3]), Vec<([f64; 3], [f64; 3], [f64; 3], [f64; 3])>> = HashMap::new();
    let mut tex_cache: HashMap<(u32, Option<u32>), [Option<Rgb>; 256]> = HashMap::new();

    for file in files {
        let name = file.trim_end_matches(".rgb");
        let game = std::fs::read(format!("{w2m_dir}/{file}")).expect("rgb");
        let pose = Scene::read(&mut std::io::BufReader::new(std::fs::File::open(format!("{w2m_dir}/{name}.pose")).expect("pose"))).expect("pose").pose;
        let place = part(&w.scene, pose.eye);
        let zero = origin(&pose);
        let search = |holed: &Holed| kinds.seen(&place.region, &pose, holed);
        let mut leaves = Leaves::default();
        let found = search(&leaves.holed(leaves.first(pose.eye)));
        let (records, cut) = within(&place.region, &kinds.shapes, found, search, &pose, place.dark, &place, LIMIT, &mut leaves);
        let step = faces::LEAF_RADII.iter().position(|&r| r == cut.leaves).unwrap_or(faces::LEAF_RADII.len() - 1);
        let mut seen = search(&Leaves::default().holed(step));
        seen.retain(|s| s.distance <= cut.radius);
        let water_seen: Vec<Seen> = seen.into_iter().filter(|s| s.face.template == water_t).collect();

        // Draw water unmerged to get per-pixel record & texel
        let mut w_infos = Vec::new();
        let mut w_recs = Vec::new();
        for s in &water_seen {
            let p = place.region.position(s.cell as usize);
            let old_raw = Paint::light(&place, s.cell); // old bug: water top flush=false -> cell
            let old_l = brightness(old_raw >> 4, old_raw & 15, place.dark);
            for r in merge(&place.region, std::slice::from_ref(s), zero, place.dark, &place) {
                let shade = if s.face.shade { SHADE[r.direction as usize] } else { 1.0 };
                w_infos.push((r.material.template, r.material.tint, level_of(old_l * shade), r.light, p));
                w_recs.push(r);
            }
        }
        let mut ids = HashMap::new();
        let mut w_tex = Vec::new();
        let w_flats: Vec<Flat> = w_recs
            .iter()
            .map(|r| {
                let id = *ids.entry(r.material.template).or_insert_with(|| {
                    let t = compose(&kinds.shapes.templates[r.material.template as usize], &w.scene.sprites, None);
                    w_tex.push(t.map(|c| if c.is_some() { 1 } else { HOLE }));
                    w_tex.len() - 1
                });
                Flat::read(&r.bytes(0)).with_texture(id)
            })
            .collect();
        let front = draw_near(&w_flats, &w_tex, &[[0xffff; 256]; 8], zero, &pose, (SIDE, HALF), 0.0);

        // Back draw with new palette+levels (and old for before)
        let plain: Vec<Record> = records.into_iter().filter(|r| r.blend == 0).collect();
        let draw_back = |pal: &Palette, lvls: &[[u16; 256]; 8]| {
            let mut b_ids = HashMap::new();
            let mut b_tex = Vec::new();
            let b_flats: Vec<Flat> = plain
                .iter()
                .map(|r| {
                    let id = *b_ids.entry(r.material).or_insert_with(|| {
                        let t = compose(&kinds.shapes.templates[r.material.template as usize], &w.scene.sprites, r.material.tint);
                        b_tex.push(t.map(|c| c.map_or(HOLE, |c| pal.index(c))));
                        b_tex.len() - 1
                    });
                    Flat::read(&r.bytes(0)).with_texture(id)
                })
                .collect();
            draw_near(&b_flats, &b_tex, lvls, zero, &pose, (SIDE, HALF), 0.0)
        };
        let back_old = draw_back(&pal_old, &old_levels_trunc);
        let back_new = draw_back(&pal_new, &new_levels_rnd);

        for i in 0..SIDE * SIDE {
            if !(front.depth[i].is_finite() && back_new.depth[i].is_finite() && front.depth[i] < back_new.depth[i]) {
                continue;
            }
            let (rec_i, texel) = front.hit[i];
            let (tmpl, tint, old_lvl, new_lvl, cell) = w_infos[rec_i as usize];
            let grid = tex_cache.entry((tmpl, tint)).or_insert_with(|| compose(&kinds.shapes.templates[tmpl as usize], &w.scene.sprites, tint));
            let c = grid[texel as usize].unwrap_or_default();
            let g: [f64; 3] = std::array::from_fn(|k| f64::from(game[3 * i + k]));
            let bo: [f64; 3] = std::array::from_fn(|k| f64::from(back_old.rgb[3 * i + k]));
            let bn: [f64; 3] = std::array::from_fn(|k| f64::from(back_new.rgb[3 * i + k]));
            let gw: [f64; 3] = std::array::from_fn(|k| ((g[k] - 0.294 * bn[k]) / 0.706).clamp(0.0, 255.0));

            let v_before = decode(old_levels_trunc[old_lvl as usize][pal_old.index(c) as usize]);
            let v_lit_rnd = decode(old_pal_new_lvl[new_lvl as usize][pal_old.index(c) as usize]);
            let v_after = decode(new_levels_rnd[new_lvl as usize][pal_new.index(c) as usize]);

            acc_game.add(g);
            acc_gw.add(gw);
            acc_before.add(v_before);
            acc_lit_rnd.add(v_lit_rnd);
            acc_after.add(v_after);

            err_before += (0..3).map(|k| (0.75 * v_before[k] + 0.25 * bo[k] - g[k]).abs()).sum::<f64>() / 3.0;
            err_lit_rnd += (0..3).map(|k| (0.75 * v_lit_rnd[k] + 0.25 * bo[k] - g[k]).abs()).sum::<f64>() / 3.0;
            err_after += (0..3).map(|k| (0.75 * v_after[k] + 0.25 * bn[k] - g[k]).abs()).sum::<f64>() / 3.0;

            block_px.entry((name.to_owned(), cell)).or_default().push((g, v_before, v_lit_rnd, v_after));
        }
    }
    let n = acc_game.n.max(1) as f64;
    println!("RIVER BEFORE vs AFTER (n={}):", acc_game.n);
    println!("  game_blended    {}", acc_game.fmt());
    println!("  game_water_est  {}", acc_gw.fmt());
    println!("  BEFORE          {}  err3/4={:4.1}", acc_before.fmt(), err_before / n);
    println!("  +lit+rnd565     {}  err3/4={:4.1}", acc_lit_rnd.fmt(), err_lit_rnd / n);
    println!("  AFTER(+spread)  {}  err3/4={:4.1}", acc_after.fmt(), err_after / n);
    let mut wb = [[0.0f64; 3]; 4];
    let mut bn = 0u64;
    for list in block_px.values() {
        if list.len() < 16 {
            continue;
        }
        bn += 1;
        let m = list.len() as f64;
        for (slot, extract) in [
            (0, (|t: &([f64; 3], [f64; 3], [f64; 3], [f64; 3])| t.0) as fn(&_) -> [f64; 3]),
            (1, |t| t.1),
            (2, |t| t.2),
            (3, |t| t.3),
        ] {
            for c in 0..3 {
                let mean = list.iter().map(|t| extract(t)[c]).sum::<f64>() / m;
                wb[slot][c] += (list.iter().map(|t| (extract(t)[c] - mean).powi(2)).sum::<f64>() / m).sqrt();
            }
        }
    }
    println!("  within-block std (blocks>=16px: {bn}):");
    for (label, v) in [("game_blended", wb[0]), ("BEFORE", wb[1]), ("+lit+rnd565", wb[2]), ("AFTER(+spread)", wb[3])] {
        let d = bn.max(1) as f64;
        println!("    {label:16} ({:.2}, {:.2}, {:.2})", v[0] / d, v[1] / d, v[2] / d);
    }

    // W2i 30 pictures: water, leaves, grass, stone, wood — BEFORE vs AFTER
    let w2i = Path::new(w2i_dir);
    let list = std::fs::read_to_string(w2i.join("pictures.tsv")).expect("pictures.tsv");
    let mut worlds: HashMap<&str, World> = HashMap::new();
    let class_names = ["water", "leaves", "grass", "stone", "wood"];
    let mut w2i_accs = vec![[Acc::default(), Acc::default(), Acc::default()]; 5]; // [game, before, after]
    let mut w2i_mae = [[0.0f64; 2]; 5]; // [before, after]
    for name in list.split_whitespace() {
        let from = ["village", "plains", "swamp"].into_iter().find(|p| name.starts_with(p)).unwrap_or("walk");
        let sw = worlds.entry(from).or_insert_with(|| World::read(w2i.join(format!("{from}.scene")).to_str().expect("p")));
        let pose = Scene::read(&mut std::io::BufReader::new(std::fs::File::open(w2i.join(format!("pic-{name}.pose"))).expect("pose"))).expect("pose").pose;
        let game = std::fs::read(w2i.join(format!("pic-{name}.rgb"))).expect("rgb");
        let place = part(&sw.scene, pose.eye);
        let zero = origin(&pose);
        let sk = &sw.kinds;
        let s_water_t = sk.shapes.fluid_face(Fluid::Water, 1, CELL).template;

        let all_t: Vec<u32> = sw.scene.tints.values().copied().collect();
        let mut ot = all_t.clone();
        ot.sort_unstable();
        ot.dedup();
        let ev = ot.len().div_ceil(8).max(1);
        let p_old = set::palette(&sk.shapes, &sw.scene.sprites, &ot.into_iter().step_by(ev).collect::<Vec<_>>());
        let p_new = set::palette(&sk.shapes, &sw.scene.sprites, &all_t);
        let l_old: [[u16; 256]; 8] = LEVELS.map(|l| p_old.colours.map(|c| { let [r, g, b] = c.map(|v| (f32::from(v) * l) as u16); (r >> 3) << 11 | (g >> 2) << 5 | b >> 3 }));
        let l_new = p_new.levels();

        let mut class_of: HashMap<u32, usize> = HashMap::new();
        for (state, model) in sw.scene.states.iter().zip(&sk.shapes.models) {
            let bn = state.name.split('[').next().unwrap_or_default().trim_start_matches("minecraft:");
            let c = if bn.ends_with("leaves") {
                1
            } else if bn == "grass_block" {
                2
            } else if ["stone", "andesite", "diorite", "granite", "tuff", "deepslate", "cobblestone"].contains(&bn) {
                3
            } else if bn.ends_with("_log") || bn.ends_with("_planks") || bn.ends_with("_wood") {
                4
            } else {
                5
            };
            if c < 5 {
                for f in &model.faces {
                    class_of.entry(f.template).or_insert(c);
                    class_of.entry(f.filled).or_insert(c);
                }
            }
        }
        class_of.insert(s_water_t, 0);

        let mut leaves = Leaves::default();
        let search = |h: &Holed| sk.seen(&place.region, &pose, h);
        let found = search(&leaves.holed(leaves.first(pose.eye)));
        let (_, cut) = within(&place.region, &sk.shapes, found, search, &pose, place.dark, &place, LIMIT, &mut leaves);
        let step = faces::LEAF_RADII.iter().position(|&r| r == cut.leaves).unwrap_or(faces::LEAF_RADII.len() - 1);
        let mut seen = search(&Leaves::default().holed(step));
        seen.retain(|s| s.distance <= cut.radius);

        let mut infos = Vec::new();
        let mut recs = Vec::new();
        for s in &seen {
            let is_water = s.face.template == s_water_t;
            let old_raw = if is_water { Paint::light(&place, s.cell) } else { Paint::light(&place, s.lit) };
            let old_l = brightness(old_raw >> 4, old_raw & 15, place.dark).max(brightness(0, s.face.glow, 0));
            for r in merge(&place.region, std::slice::from_ref(s), zero, place.dark, &place) {
                let shade = if s.face.shade { SHADE[r.direction as usize] } else { 1.0 };
                infos.push((r.material.template, r.material.tint, level_of(old_l * shade), r.light));
                recs.push(r);
            }
        }
        let mut ids = HashMap::new();
        let mut texs = Vec::new();
        let flats: Vec<Flat> = recs
            .iter()
            .map(|r| {
                let id = *ids.entry(r.material.template).or_insert_with(|| {
                    let t = compose(&sk.shapes.templates[r.material.template as usize], &sw.scene.sprites, None);
                    texs.push(t.map(|c| if c.is_some() { 1 } else { HOLE }));
                    texs.len() - 1
                });
                Flat::read(&r.bytes(0)).with_texture(id)
            })
            .collect();
        let pic = draw_near(&flats, &texs, &[[0xffff; 256]; 8], zero, &pose, (SIDE, HALF), 0.0);
        let mut tc: HashMap<(u32, Option<u32>), [Option<Rgb>; 256]> = HashMap::new();
        for i in 0..SIDE * SIDE {
            if !pic.depth[i].is_finite() {
                continue;
            }
            let (ri, tx) = pic.hit[i];
            let (tmpl, tint, ol, nl) = infos[ri as usize];
            let Some(&c) = class_of.get(&tmpl) else { continue };
            let g: [f64; 3] = std::array::from_fn(|k| f64::from(game[3 * i + k]));
            let grid = tc.entry((tmpl, tint)).or_insert_with(|| compose(&sk.shapes.templates[tmpl as usize], &sw.scene.sprites, tint));
            let px = grid[tx as usize].unwrap_or_default();
            let vo = decode(l_old[ol as usize][p_old.index(px) as usize]);
            let vn = decode(l_new[nl as usize][p_new.index(px) as usize]);
            w2i_accs[c][0].add(g);
            w2i_accs[c][1].add(vo);
            w2i_accs[c][2].add(vn);
            w2i_mae[c][0] += (0..3).map(|k| (vo[k] - g[k]).abs()).sum::<f64>() / 3.0;
            w2i_mae[c][1] += (0..3).map(|k| (vn[k] - g[k]).abs()).sum::<f64>() / 3.0;
        }
    }
    println!("W2I 30 PICS BEFORE vs AFTER:");
    for c in 0..5 {
        let d = w2i_accs[c][0].n.max(1) as f64;
        println!("  {:6} (n={}):", class_names[c], w2i_accs[c][0].n);
        println!("    game   {}", w2i_accs[c][0].fmt());
        println!("    BEFORE {}  MAE={:4.2}", w2i_accs[c][1].fmt(), w2i_mae[c][0] / d);
        println!("    AFTER  {}  MAE={:4.2}", w2i_accs[c][2].fmt(), w2i_mae[c][1] / d);
    }

    // Step 4: compare first-set (new spread_tints) vs all-biomes (uncapped 57 & capped 8)
    let _ = biome_tints_path;
}
