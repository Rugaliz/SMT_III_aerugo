//! Tests against the user's game installation. They skip themselves when `AERUGO_GAME_DIR` is not set.

use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;

use aerugo_sim::Rng;
use aerugo_sim::battle_ai::{self, Choice, Place, Situation};
use aerugo_sim::battle_script::{self, Around, PictureChange, Progress, Running, Stage};
use aerugo_sim::devil_ai_tables::DevilAi;
use aerugo_sim::effect_files::number_blocks;
use aerugo_sim::effects::{Effect, EffectMesh, Stand};
use aerugo_sim::global::{GlobalWork, Unit};
use aerugo_sim::particles::{Picture, SpriteBatch};
use aerugo_sim::script::Script;
use aerugo_unity::{Archive, ReadOpts};

/// The bytes of text asset `path` in bundle `bundle`.
fn text_asset(bundle: &str, path: &str) -> Option<Vec<u8>> {
    let game = PathBuf::from(std::env::var_os("AERUGO_GAME_DIR")?);
    let ar = Archive::open(&game.join("smt3hd_Data/StreamingAssets/PC").join(bundle)).expect("open bundle");
    let want = format!("assets/assetbundle/assetdata/{path}").to_lowercase();
    let (_, r) = ar.container.iter().find(|(p, _)| p.to_lowercase() == want).expect("file in bundle");
    let opts = ReadOpts { max_array: 0, max_bytes: 0, max_string: usize::MAX };
    let (_, v, raw) = ar.read(*r, opts).expect("read text asset");
    // Text that reads as UTF-8 comes back as a string.
    if let Some(text) = v["m_Script"].as_str() {
        return Some(text.as_bytes().to_vec());
    }
    let off = v["m_Script"]["$off"].as_u64().unwrap() as usize;
    let len = v["m_Script"]["$bytes"].as_u64().unwrap() as usize;
    Some(raw[off..off + len].to_vec())
}

#[test]
fn demon_appearance_effect_draws_all_its_parts() {
    let Some(d) = text_asset("f_bin", "dds3data/fld/f/bin/DEVILGEN.BED.bytes") else {
        eprintln!("AERUGO_GAME_DIR not set, skipping");
        return;
    };
    let (mut rng, mut order, mut unported) = (Rng::seeded(1), Rng::seeded(2), HashSet::new());
    let mut e =
        Effect::new("DEVILGEN", &d, 0, ([0.0; 3], [0.0, 0.0, 0.0, 1.0]), 0.0, &mut rng, &mut unported);
    assert!(unported.is_empty(), "{unported:?}");
    let (mut materials, mut pictures, mut bolt) = (HashSet::new(), HashSet::new(), false);
    for _ in 0..40 {
        let (mut out, mut sprites): (Vec<EffectMesh>, Vec<SpriteBatch>) = (Vec::new(), Vec::new());
        e.draw(
            (&mut rng, &mut order),
            [0.0, 0.0, 1.0],
            &mut out,
            &mut sprites,
            (&Default::default(), &mut Default::default(), &mut Vec::new()),
        );
        materials.extend(out.iter().map(|m| m.material));
        pictures.extend(sprites.iter().filter(|b| !b.sprites.is_empty()).map(|b| b.picture.clone()));
        for m in &out {
            assert_eq!(m.positions.len(), m.colors.len());
            assert!(m.indices.iter().all(|&i| (i as usize) < m.positions.len()));
            // A bolt: 20 steps of two rows of five points.
            bolt |= m.positions.len() == 200 && m.indices.len() == 39 * 24;
        }
    }
    // Rings and pipes in subtractive (3) and additive (2) blending, the bolt, and smoke (picture 0) and sparks (7).
    assert!(materials.contains(&3) && materials.contains(&2), "{materials:?}");
    assert!(bolt);
    assert_eq!(pictures, HashSet::from([Picture::General(0), Picture::General(7)]));
}

#[test]
fn magatsuhi_spirals_trail_red_sprites_round_their_point() {
    let Some(d) = text_asset("f020", "dds3data/fld/f/f020/maga02.D3P.bytes") else {
        eprintln!("AERUGO_GAME_DIR not set, skipping");
        return;
    };
    let mut rng = Rng::seeded(1);
    let mut m = aerugo_sim::magatsuhi::Magatsuhi::parse(&d, &mut rng).expect("a magatsuhi spiral");
    m.place([0.0; 3], [0.0, 0.0, 0.0, 1.0]);
    let mut most = 0;
    for _ in 0..200 {
        let b = m.draw(&mut rng, [0.0, 0.0, 1.0]);
        assert_eq!((&b.picture, b.mode), (&Picture::General(0), 2));
        most = most.max(b.sprites.len());
        for s in &b.sprites {
            // Round the point at radius 240 (rising 10 a frame), a trail at most 45 points of 5.4 behind.
            let r = (s.pos[0] * s.pos[0] + s.pos[2] * s.pos[2]).sqrt();
            assert!(r < 240.0 + 45.0 * 5.4 + 1.0, "{:?}", s.pos);
            // Red: no green, and the trail colour's red.
            assert_eq!(s.color >> 8 & 0xFF, 0, "{:#x}", s.color);
        }
    }
    // 50 trails of up to 45 points, 8 dropped at their ends once there are many.
    assert!(most > 50 && most <= 50 * 37, "{most}");
}

#[test]
fn water_rings_start_wide_and_narrow_over_their_life() {
    let Some(d) = text_asset("f020", "dds3data/fld/f/f020/WAVE.D3P.bytes") else {
        eprintln!("AERUGO_GAME_DIR not set, skipping");
        return;
    };
    let mut r = aerugo_sim::rings::PolygonRings::parse(&d).expect("a ring polygon effect");
    r.place([0.0; 3], [0.0, 0.0, 0.0, 1.0]);
    let mut rng = Rng::seeded(1);
    let mut out = Vec::new();
    // The first tick: the ring starts at radius 1750 (outer 1750 + 370), 26 steps round, fading in from nothing.
    r.draw(&mut rng, &mut out);
    assert!(out.is_empty(), "invisible while its alpha is 0");
    let mut meshes = Vec::new();
    for _ in 0..10 {
        meshes.clear();
        r.draw(&mut rng, &mut meshes);
    }
    let m = &meshes[0];
    assert_eq!((m.positions.len(), m.indices.len(), m.material), (54, 26 * 6, 2));
    let radius = |p: [f32; 3]| (p[0] * p[0] + p[2] * p[2]).sqrt();
    // After 10 frames the inner circle has moved in by 10 of 120 steps of (615 - 1750).
    let want = 1750.0 + 10.0 * (615.0 - 1750.0) / 120.0;
    assert!((radius(m.positions[1]) - want).abs() < 0.5, "{}", radius(m.positions[1]));
    assert!((radius(m.positions[0]) - (want + 370.0)).abs() < 0.5);
}

#[test]
fn will_o_wisps_step_through_their_frames_each_tick() {
    let Some(d) = text_asset("f021", "dds3data/fld/f/f021/f021_FIRE01.P2A.bytes") else {
        eprintln!("AERUGO_GAME_DIR not set, skipping");
        return;
    };
    let mut b = aerugo_sim::particles::FrameBillboard::parse(&d).expect("a frame-animated picture");
    let file = Picture::File { bundle: "f021".into(), path: "x".into() };
    b.set_pictures(vec![file.clone()]);
    // 18 frames of 16 by 32 sixteenths, each held one tick, the first shown after one step; alpha blended, grey.
    let corners: Vec<_> = (0..20).map(|_| b.draw([0.0; 3]).expect("runs").frames[0].corners).collect();
    assert_eq!(corners[0], Some([[336.0, 0.0], [648.0, 632.0]]));
    assert_eq!(corners[17], Some([[0.0, 0.0], [312.0, 632.0]]));
    assert_eq!(corners[18], corners[0]);
    let s = b.draw([1.0, 2.0, 3.0]).unwrap();
    assert_eq!(
        (s.mode, &s.picture, s.sprites[0].pos, s.sprites[0].color),
        (1, &file, [1.0, 2.0, 3.0], 0x8080_8080)
    );
    assert_eq!((s.frames[0].half, s.frames[0].offset), ([8.0, 16.0], [0.0, 0.0]));
}

#[test]
fn brazier_flames_draw_the_second_animation_frame_rising_from_each_spark() {
    let Some(d) = text_asset("f017", "dds3data/fld/f/f017/f017_flame01.D3P.bytes") else {
        eprintln!("AERUGO_GAME_DIR not set, skipping");
        return;
    };
    let mut p = aerugo_sim::particles::ParticleEffect::parse(&d).expect("sparks with frame-animated sprites");
    assert_eq!(p.own_picture(), Some(0));
    p.place([0.0; 3], [0.0, 0.0, 0.0, 1.0]);
    let (mut rng, mut order) = (Rng::seeded(1), Rng::seeded(2));
    let b = p.draw((&mut rng, &mut order), [0.0, 0.0, 1.0], &mut Vec::new()).expect("running");
    // One frame: the left half of the picture, 128 by 256 sixteenths wide and tall, standing on the spark.
    assert_eq!(b.mode, 2);
    assert_eq!(b.frames.len(), 1);
    let f = b.frames[0];
    assert_eq!((f.half, f.offset), ([64.0, 128.0], [0.0, -128.0]));
    assert_eq!(f.corners, Some([[0.0, 0.0], [1016.0, 2040.0]]));
    assert!(!b.sprites.is_empty() && b.sprites.iter().all(|s| s.frame == 0));
}

#[test]
fn fireflies_use_a_picture_of_their_own() {
    let Some(d) = text_asset("f035", "dds3data/fld/f/f035/HOTAL5.D3P.bytes") else {
        eprintln!("AERUGO_GAME_DIR not set, skipping");
        return;
    };
    // The picture data comes first; its block names the field's picture 0.
    let mut p = aerugo_sim::particles::ParticleEffect::parse(&d).expect("sphere smoke with its own picture");
    assert_eq!(p.own_picture(), Some(0));
    p.place([0.0; 3], [0.0, 0.0, 0.0, 1.0]);
    let (mut rng, mut order) = (Rng::seeded(1), Rng::seeded(2));
    let b = p.draw((&mut rng, &mut order), [0.0, 0.0, 1.0], &mut Vec::new()).expect("running");
    assert_eq!((&b.picture, b.mode), (&Picture::Own(0), 2));
    let list = text_asset("f035", "dds3data/fld/f/f035/F035_TEX/TexList.bytes").expect("picture list");
    assert_eq!(list.len(), "HOTAL4_0\r\nHOTAL5_0\r\nHOTAL6_0\r\nHOTAL7_0\r\n".len() * 2);
}

#[test]
fn area_effects_place_brazier_flames_and_smoke() {
    let Some(d) = text_asset("f024", "dds3data/fld/f/f024/f024_001.f1.bytes") else {
        eprintln!("AERUGO_GAME_DIR not set, skipping");
        return;
    };
    let e = aerugo_sim::scene_files::parse_effects(&d).expect("area effects");
    let names: Vec<_> = e.files.iter().map(|f| f.as_deref()).collect();
    assert_eq!(names[..3], [Some("F01.D3P"), Some("F02.D3P"), Some("F03.D3P")]);
    assert_eq!(e.points.len(), 36);
    assert!(e.points.iter().all(|p| p.kind == 2 && p.file < 3 && p.group == 0));
    // Every file is a particle effect the port draws; the flames' sparks leave from the point, unturned.
    for name in ["F01.D3P", "F02.D3P", "F03.D3P"] {
        let d = text_asset("f024", &format!("dds3data/fld/f/f024/{name}.bytes")).expect("effect file");
        let mut p =
            aerugo_sim::particles::ParticleEffect::parse(&d).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        let at = [100.0, -200.0, 300.0];
        p.place(at, [0.0, 0.70710677, 0.0, 0.70710677]);
        let (mut rng, mut order) = (Rng::seeded(1), Rng::seeded(2));
        let b = p.draw((&mut rng, &mut order), [0.0, 0.0, 1.0], &mut Vec::new()).expect("running");
        if name != "F03.D3P" {
            let near = b.sprites.iter().filter(|s| (0..3).all(|i| (s.pos[i] - at[i]).abs() < 60.0)).count();
            assert!(near > 0, "{name}: no spark near its point");
        }
    }
}

#[test]
fn trap_smoke_bursts_out_follows_its_point_and_ends() {
    let Some(d) = text_asset("f_bin", "dds3data/fld/f/bin/F_SMOKE.D3P.bytes") else {
        eprintln!("AERUGO_GAME_DIR not set, skipping");
        return;
    };
    let mut p = aerugo_sim::particles::ParticleEffect::parse(&d).expect("offset sparks");
    p.place([0.0, -80.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    let (mut rng, mut order) = (Rng::seeded(1), Rng::seeded(2));
    let mut draw = |p: &mut aerugo_sim::particles::ParticleEffect| {
        p.draw((&mut rng, &mut order), [0.0, 0.0, 1.0], &mut Vec::new())
    };
    // The first tick runs the warm-up: every puff is already out, general picture 5.
    let b = draw(&mut p).expect("running");
    assert_eq!((&b.picture, b.sprites.len()), (&Picture::General(5), 100));
    let far = |b: &aerugo_sim::particles::SpriteBatch, c: [f32; 3]| {
        b.sprites
            .iter()
            .map(|s| (0..3).map(|i| (s.pos[i] - c[i]).powi(2)).sum::<f32>().sqrt())
            .fold(0.0, f32::max)
    };
    assert!(far(&b, [0.0, -80.0, 0.0]) > 30.0);
    // Moving the point takes the puffs along.
    p.place([1000.0, -80.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    let b = draw(&mut p).expect("running");
    assert!(far(&b, [1000.0, -80.0, 0.0]) < 300.0);
    // Not repeating: gone after its life.
    let left = (0..20).filter_map(|_| draw(&mut p)).count();
    assert!(left < 20 && draw(&mut p).is_none(), "{left}");
}

#[test]
fn treasure_flash_is_a_sphere_of_strips_that_ends() {
    let Some(d) = text_asset("f_bin", "dds3data/fld/f/bin/takara_get.PCF.bytes") else {
        eprintln!("AERUGO_GAME_DIR not set, skipping");
        return;
    };
    let proc = aerugo_sim::effect_files::Procedure::parse(&d, 0).expect("a procedure");
    assert_eq!(proc.kind, aerugo_sim::flash::SPHERE);
    let shape = aerugo_sim::flash::parse(proc.kind, &d, proc.records[0][1] as usize)
        .unwrap()
        .expect("sphere settings");
    let mut rng = Rng::seeded(1);
    let mut f = aerugo_sim::flash::FlashShape::new(shape, &mut rng);
    // Strips start within the wait, live their life once (no repeat), and are gone after both.
    let drawn: Vec<_> = (0..90).map(|_| f.draw(&mut rng, [0.0, 0.0, 1.0])).collect();
    let most = drawn.iter().flatten().map(|m| m.positions.len() / 5).max().unwrap_or(0);
    assert!(most > 20 && most <= 40, "{most} strips at once");
    assert!(drawn.iter().flatten().all(|m| m.material == 2));
    assert!(drawn[80..].iter().all(Option::is_none));
}

#[test]
fn treasure_sparkle_orbits_with_ribbons() {
    let Some(d) = text_asset("f_bin", "dds3data/fld/f/bin/TAKARA.D3P.bytes") else {
        eprintln!("AERUGO_GAME_DIR not set, skipping");
        return;
    };
    let mut p =
        aerugo_sim::particles::ParticleEffect::parse(&d).expect("plain sphere-spiral particles with ribbons");
    p.place([0.0, -80.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    let (mut rng, mut order) = (Rng::seeded(1), Rng::seeded(2));
    let (mut sprites, mut ribbons) = (0, 0);
    for _ in 0..200 {
        let mut meshes = Vec::new();
        let b = p.draw((&mut rng, &mut order), [0.0, 0.0, 1.0], &mut meshes).expect("repeating");
        // The general picture 0, added, at the effect's own size.
        assert_eq!((&b.picture, b.mode), (&Picture::General(0), 2));
        assert!(b.sprites.iter().all(|s| (s.size - 2.0).abs() < 1e-3 && s.rot == 0.0));
        sprites += b.sprites.len();
        for m in &meshes {
            assert_eq!(m.material, 2);
            assert!(m.positions.len() <= 28 && m.indices.iter().all(|&i| (i as usize) < m.positions.len()));
        }
        ribbons += meshes.len();
    }
    assert!(sprites > 0 && ribbons > 0, "{sprites} sprites, {ribbons} ribbons");
}

#[test]
fn encounter_areas_name_packs() {
    // f015 area 1 and f022 area 9 have encounter areas with packs of their own.
    for (field, area, pack) in [(15, 1, 122), (22, 9, 19)] {
        let path = format!("dds3data/fld/f/f{field:03}/f{field:03}_{area:03}.f2.bytes");
        let Some(d) = text_asset(&format!("f{field:03}"), &path) else {
            eprintln!("AERUGO_GAME_DIR not set, skipping");
            return;
        };
        let o = aerugo_sim::scene_files::FieldObjects::parse(&d).expect("objects");
        let packs: HashSet<i16> = o
            .collision
            .iter()
            .flatten()
            .filter(|f| f.attributes & 0x2000 != 0)
            .map(|f| f.names.encounters)
            .collect();
        assert_eq!(packs, HashSet::from([pack]), "f{field:03}_{area:03}");
    }
}

#[test]
fn skill_effect_files_give_their_timings() {
    let Some(d) = text_asset("sobed", "dds3data/sobed/so001.bed.bytes") else {
        eprintln!("AERUGO_GAME_DIR not set, skipping");
        return;
    };
    let t = aerugo_sim::effect_files::CutTimes::parse(&d).expect("effect file");
    assert_eq!((t.length, t.react), ([0, 55], [0, 12]));
}

/// The enemies' script file `n` of the installation.
fn enemy_scripts(n: usize) -> Option<Script> {
    let game = PathBuf::from(std::env::var_os("AERUGO_GAME_DIR")?);
    let mut dirs = vec![game.join("smt3hd_Data")];
    while let Some(dir) = dirs.pop() {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let path = e.path();
            if path.is_dir() && !path.ends_with("StreamingAssets") {
                dirs.push(path);
            } else if path.extension().is_some_and(|x| x == "dat") {
                let d = std::fs::read(path).unwrap();
                let at: Vec<usize> = (8..d.len() - 4).filter(|&i| &d[i..i + 4] == b"FLW0").collect();
                if let Some(at) = at.get(n) {
                    return Some(Script::parse(&d[at - 8..]).expect("script file"));
                }
            }
        }
    }
    panic!("no script file");
}

struct Run {
    places: Vec<Place>,
    s: Situation,
    script: u16,
}

impl Run {
    /// Demon at place 4 with procedure `script`, one foe, the hero, at place 0.
    fn new(script: u16) -> Self {
        let mut places = vec![Place::default(); 16];
        places[0].unit = Unit { flag: 7, hp: 50, max_hp: 50, level: 10, ..Unit::default() };
        places[4].unit = Unit { flag: 0x23, id: 61, hp: 40, max_hp: 40, level: 10, ..Unit::default() };
        (places[0].flag, places[4].flag) = (1, 3);
        let s = Situation { me: 4, state: 8, players: 1, enemies: 1, hero_level: 10, ..Situation::default() };
        Self { places, s, script }
    }

    fn start(&self, file: &Rc<Script>) -> Running {
        Running::new(file, self.script, self.s.clone())
    }

    /// One tick of a script, the enemy's table being to always pass.
    fn tick(&mut self, run: &mut Running, stage: &mut Quiet, rng: &mut Rng) -> Progress {
        let ai = passes(self.script);
        let mut around = Around {
            encounter: 1,
            can_leave: true,
            moon_age: 0,
            keep_order: &mut false,
            step: &mut 0,
            panels: &mut true,
            numbers_end: &mut true,
        };
        run.tick(&ai, &mut self.places, &mut around, stage, rng)
    }

    /// The choice of a script that does not wait.
    fn choose(&mut self, file: &Rc<Script>, rng: &mut Rng) -> Option<Choice> {
        let (mut run, mut stage) = (self.start(file), Quiet::default());
        self.tick(&mut run, &mut stage, rng).ended.expect("ended at once")
    }
}

fn passes(script: u16) -> DevilAi {
    let (checks, rows) = ([([0, 0], 0); 3], [[(100, 0x8002, 0); 5]; 3]);
    DevilAi { script, level: 0, checks, rows, dead_script: 0, dead_event: 0 }
}

/// A stage that notes what scripts do; messages take a tick.
#[derive(Default)]
struct Quiet {
    global: GlobalWork,
    said: Vec<i32>,
    camera: Option<[f32; 3]>,
    hidden: Vec<usize>,
    open: bool,
}

impl Stage for Quiet {
    fn global(&mut self) -> &mut GlobalWork {
        &mut self.global
    }
    fn start_messages(&mut self, _: Vec<u8>, _: u16) -> i32 {
        0
    }
    fn end_messages(&mut self, _: i32) {
        self.open = false;
    }
    fn message(&mut self, _: i32, n: i32) -> bool {
        let over = self.said.last() == Some(&n);
        if !over {
            self.said.push(n);
        }
        over
    }
    fn open_window(&mut self, _: i32) {
        self.open = true;
    }
    fn close_window(&mut self, _: i32) -> bool {
        self.open = false;
        true
    }
    fn look_from(&mut self, pos: [f32; 3], _: [f32; 4]) {
        self.camera = Some(pos);
    }
    fn close_up(&mut self, _: usize, _: bool) -> bool {
        true
    }
    fn show(&mut self, place: usize, shown: bool) {
        if !shown {
            self.hidden.push(place);
        }
    }
    fn load_picture(&mut self, _: &str) -> i32 {
        1
    }
    fn picture(&mut self, _: i32, _: PictureChange) {}
}

#[test]
fn the_flee_script_file_matches_the_flee_rule() {
    let Some(file) = enemy_scripts(0) else {
        eprintln!("AERUGO_GAME_DIR not set, skipping");
        return;
    };
    let file = Rc::new(file);
    let mut left = 0;
    for (seed, level, hp) in (0..200).flat_map(|n| [(n, 25, 24), (n, 24, 24), (n, 25, 25)]) {
        let mut r = Run::new(70);
        (r.s.hero_level, r.places[4].unit.hp) = (level, hp);
        let (mut a, mut b) = (Rng::seeded(seed), Rng::seeded(seed));
        let c = r.choose(&file, &mut a).expect("a choice");
        let mut places = r.places.clone();
        let want = battle_ai::flee_or_table(&passes(70), &mut places, &r.s, true, &mut b);
        assert_eq!((c, a), (want, b), "seed {seed} level {level} life {hp}");
        left += u32::from(c.command == battle_ai::LEAVE);
    }
    assert!((30..90).contains(&left), "{left}");
}

#[test]
fn an_enemy_script_attacks_the_frozen() {
    let Some(file) = enemy_scripts(0) else {
        eprintln!("AERUGO_GAME_DIR not set, skipping");
        return;
    };
    let file = Rc::new(file);
    // Procedure 32 from level 35 on: a frozen foe is attacked, otherwise half the time skill 10 is used.
    let mut r = Run::new(32);
    r.places[4].unit.level = 40;
    r.s.hero_level = 40;
    r.places[0].unit.bad_status = 2;
    let c = r.choose(&file, &mut Rng::seeded(1)).expect("a choice");
    assert_eq!((c.command, c.select), (battle_ai::ATTACK, 1));
    r.places[0].unit.bad_status = 0;
    let used = (0..100).filter(|&n| {
        r.choose(&file, &mut Rng::seeded(n)).is_some_and(|c| c.command == battle_ai::SKILL && c.index == 10)
    });
    assert!((30..70).contains(&used.count()));
    assert!(battle_script::skills(&file, 32).contains(&10));
}

#[test]
fn every_skill_effect_plays_through() {
    let Some(game) = std::env::var_os("AERUGO_GAME_DIR").map(PathBuf::from) else {
        eprintln!("AERUGO_GAME_DIR not set, skipping");
        return;
    };
    let ar = Archive::open(&game.join("smt3hd_Data/StreamingAssets/PC/sobed")).expect("open bundle");
    let opts = ReadOpts { max_array: 0, max_bytes: 0, max_string: usize::MAX };
    let stand = Stand {
        middle: [0.0, -100.0, 400.0],
        half: 100.0,
        reach: 80.0,
        rot: [0.0, 0.0, 0.0, 1.0],
        scale: 1.0,
        eye: [0.0, -200.0, -600.0],
        look: [0.0, 0.1, 1.0],
        ..Stand::default()
    };
    let (mut files, mut drew) = (0, 0);
    for (path, r) in ar.container.iter().filter(|(p, _)| p.ends_with(".bed.bytes")) {
        let (_, v, raw) = ar.read(*r, opts).expect("read text asset");
        let off = v["m_Script"]["$off"].as_u64().unwrap_or(0) as usize;
        let len = v["m_Script"]["$bytes"].as_u64().unwrap_or(0) as usize;
        let mut d = raw[off..off + len].to_vec();
        number_blocks(&mut d);
        files += 1;
        for cut in [0, 2] {
            let (mut rng, mut order) = (Rng::seeded(files), Rng::seeded(2));
            let mut e = Effect::on_unit(path, &d, cut, stand.clone(), &mut rng, &mut HashSet::new());
            let (mut out, mut sprites) = (Vec::new(), Vec::new());
            for _ in 0..90 {
                e.draw(
                    (&mut rng, &mut order),
                    stand.look,
                    &mut out,
                    &mut sprites,
                    (&Default::default(), &mut Default::default(), &mut Vec::new()),
                );
                for m in out.drain(..) {
                    drew += 1;
                    assert_eq!(m.positions.len(), m.colors.len(), "{path}");
                    assert!(m.indices.iter().all(|&i| (i as usize) < m.positions.len()), "{path}");
                    assert!(m.positions.iter().flatten().all(|v| v.is_finite()), "{path}: {}", m.material);
                }
                sprites.clear();
            }
        }
    }
    assert!(files > 290 && drew > 10_000, "{files} files, {drew} meshes");
}

#[test]
fn the_guests_partner_has_a_picture() {
    let Some(file) = enemy_scripts(0) else {
        eprintln!("AERUGO_GAME_DIR not set, skipping");
        return;
    };
    assert_eq!(file.string(0), b"/battle/aibo.tmx");
}

#[test]
fn every_tube_can_be_flown_to_its_end() {
    use aerugo_sim::pipe::{BIG, BOX, Flight, Keys, MAGATSUHI, SMALL, Show, Skill, Tube};
    let (mut won, mut hurt, mut boxes, mut bursts, mut reds) = (0, 0, 0, 0, 0);
    for n in 1..=30 {
        let Some(d) = text_asset("pipe_common", &format!("dds3data/pipe/PIPE_{n:02}.DAT.bytes")) else {
            eprintln!("AERUGO_GAME_DIR not set, skipping");
            return;
        };
        let tube = Tube::parse(&d).expect("a tube");
        // Its pieces are as long as its axis, and each goes on where the last ended.
        assert!(tube.pieces.iter().all(|p| (1..=6).contains(&p.from) && (1..=6).contains(&p.to)), "{n}");
        assert!(tube.axis.iter().all(|(at, up)| {
            at.iter().all(|v| v.is_finite()) && (up.iter().map(|v| v * v).sum::<f32>() - 1.0).abs() < 1e-2
        }));
        let mut f = Flight::new(tube, Skill::new(25, 15, 20));
        let mut rng = Rng::seeded(n);
        let mut ticks = 0;
        while !f.over() {
            f.advance();
            // Toward the nearest thing worth having ahead, striking what is in the way.
            let hero = *f.hero().expect("the hero");
            let ahead = |id: &[u8]| {
                let things = f.things.iter().flatten().filter(|t| id.contains(&t.id));
                things.filter(|t| t.offset >= hero.offset).min_by_key(|t| t.offset).copied()
            };
            let goal = ahead(&[MAGATSUHI, BOX]).map_or([0.0; 2], |t| t.pos);
            let near = ahead(&[BIG, SMALL]).is_some_and(|t| t.offset - hero.offset < 60);
            let keys = Keys {
                left: goal[0] < hero.pos[0] - 30.0,
                right: goal[0] > hero.pos[0] + 30.0,
                up: goal[1] < hero.pos[1] - 30.0,
                down: goal[1] > hero.pos[1] + 30.0,
                strike: near && ticks % 8 == 0,
            };
            f.tick(keys, false, &mut rng);
            f.quake = (f.quake - 1).max(0);
            f.take_sounds();
            assert!(f.things.iter().flatten().all(|t| t.pos.iter().all(|v| v.is_finite())), "{n}");
            assert!(hero.pos.iter().map(|v| v * v).sum::<f32>().sqrt() < 500.5);
            for s in f.show.drain(..) {
                match s {
                    Show::Burst(..) => bursts += 1,
                    Show::Won { red: true, .. } => reds += 1,
                    _ => {}
                }
            }
            ticks += 1;
            assert!(ticks < 10_000, "tube {n} does not end");
        }
        (won, boxes) = (won + f.magatsuhi, boxes + f.boxes);
        hurt += f.hurt.0 + f.hurt.1;
    }
    eprintln!("won {won}, hurt {hurt}, boxes {boxes}, bursts {bursts}, reds {reds}");
    assert!(won > 0 && hurt > 0 && boxes > 0 && bursts > 0 && reds > 0);
}
