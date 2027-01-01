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
        let search = |holed: &Holed| kinds.seen_through(&place.region, &pose, holed);
        let mut leaves = Leaves::default();
        let found = search(&leaves.holed(leaves.first()));
        let (records, cut) = within(&place.region, &kinds.shapes, found, search, &pose, place.dark, &place, LIMIT, &mut leaves);
        let step = faces::LEAF_RADII.iter().position(|&r| r == cut.leaves).unwrap_or(4);
        let mut seen = search(&Leaves::default().holed(step));
        seen.retain(|s| s.distance <= cut.radius);
        let (water_seen, back_seen): (Vec<Seen>, Vec<Seen>) = seen.into_iter().partition(|s| s.face.template == water_t);
        let (w_infos, front) = unmerged_draw(kinds, &w.scene.sprites, &place, &water_seen, zero, &pose);
        // Back draw as actual watch
        let plain: Vec<Record> = records.into_iter().filter(|r| !kinds.blend.contains(&r.material.template)).collect();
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
        let found = search(&leaves.holed(leaves.first()));
        let (_, cut) = within(&place.region, &kinds.shapes, found, search, &pose, place.dark, &place, LIMIT, &mut leaves);
        let step = faces::LEAF_RADII.iter().position(|&r| r == cut.leaves).unwrap_or(4);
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
