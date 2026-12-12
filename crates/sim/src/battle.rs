//! Battles: the sequence that runs one, from what the field or a script hands it. Ported so far: the start, up to
//! the stage shown with its music and the encounter blur let go of; the battle holds there.

use crate::encounter_tables::{ENCOUNTERS, PACKS};
use crate::event::EventHost;
use crate::field_files;
use crate::process::{ProcessFn, ProcessId, Scheduler};
use crate::scene::{self, FieldModel};
use crate::scene_files::FieldObjects;
use crate::sequence::{self, CallData, SequenceHooks};

/// The battle's sequence.
pub const SEQUENCE: i32 = 20;

/// What a battle is started with: the encounter pack (0 for scripted battles) and the encounter, which for random
/// encounters also carries the rate table (bits 24 and up) and its entry (16 to 23).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Call {
    pub pack: i32,
    pub encounter: i32,
}

impl Call {
    /// The encounter's number, its rate table and its entry in it.
    pub fn parts(self) -> (i32, i32, i32) {
        (self.encounter & 0xFFFF, self.encounter >> 24 & 0xFF, self.encounter >> 16 & 0xFF)
    }

    /// The stage (field and area from 1): the pack's, else the encounter's own, else the default one.
    pub fn stage(self) -> (i32, i32) {
        if self.pack > 0 {
            let p = usize::try_from(self.pack).ok().and_then(|i| PACKS.get(i));
            return p.map_or(DEFAULT_STAGE, |p| (i32::from(p.stage), i32::from(p.stage_area)));
        }
        match ENCOUNTERS.get(self.parts().0 as usize) {
            Some(e) if e.stage != 0 || e.stage_area != 0 => (i32::from(e.stage), i32::from(e.stage_area)),
            _ => DEFAULT_STAGE,
        }
    }

    /// The kind of music: the encounter's own, else the pack's, else the usual battle music.
    pub fn music_kind(self) -> usize {
        let mut kind = usize::try_from(self.pack)
            .ok()
            .filter(|&p| p > 0)
            .and_then(|p| PACKS.get(p))
            .map_or(0, |p| p.music);
        if let Some(e) = ENCOUNTERS.get(self.parts().0 as usize).filter(|e| e.music != 0) {
            kind = e.music;
        }
        usize::from(if kind == 0 { 1 } else { kind })
    }

    /// The encounter shows its enemies at once instead of letting the encounter blur go first.
    fn shows_at_once(self) -> bool {
        ENCOUNTERS.get(self.parts().0 as usize).is_some_and(|e| e.flags & AT_ONCE != 0)
    }
}

/// The stage of encounters that name none.
const DEFAULT_STAGE: (i32, i32) = (201, 1);
/// Encounter flag: enemies shown at once.
const AT_ONCE: u16 = 8;

/// Battle music by kind (from 1): the piece's two-digit number and how many variants it has.
const MUSIC: [(u8, u32); 15] = [
    (1, 7),
    (3, 8),
    (5, 8),
    (8, 1),
    (2, 1),
    (4, 1),
    (6, 1),
    (7, 1),
    (9, 1),
    (12, 1),
    (13, 1),
    (14, 1),
    (15, 1),
    (11, 1),
    (10, 1),
];

/// The name of the music of kind `kind` with the variant counter at `variant`.
pub fn music_name(kind: usize, variant: u32) -> Option<String> {
    let &(n, count) = MUSIC.get(kind.checked_sub(1)?)?;
    // The first kind takes the counter modulo its seven variants, the next two its low three bits.
    let v = match count {
        1 => 0,
        7 => variant % 7,
        _ => variant & 7,
    };
    Some(format!("B{n:02}00_B{n:02}{:02}_BGM01", v + 1))
}

/// Battle event packs: the encounter that loads each (0: none) and whether it has one. Rows are checked one a tick.
const EVENT_PACKS: [(i32, i32); 16] = [
    (0, 0),
    (0x14, 901),
    (199, 0),
    (0x11C, 903),
    (0x14D, 904),
    (0x14E, 905),
    (0x14E, 906),
    (0x1D8, 907),
    (0x1D8, 908),
    (0x1D9, 909),
    (0x1D9, 0),
    (0x14D, 911),
    (0x11C, 912),
    (0xE, 913),
    (0x1C1, 914),
    (0x1C2, 915),
];

/// Ticks the battle's setup takes before the stage may load (its interface is not ported).
const SETUP_TICKS: u8 = 5;
/// Ticks a stage fades in over when no encounter blur shows it.
const STAGE_FADE_IN: u16 = 15;
/// The battle's fixed camera: where it stands and its field of view (40 degrees, in radians).
const STAGE_CAMERA: [f32; 3] = [0.0, -100.0, -600.0];
const STAGE_FOVY: f32 = 0.698_131_7;
/// The battle's sky table (rows by the stage area's sky index), and the alpha and colour share each row is shown
/// with (rows 0 to 79; the original reads past the table for higher rows).
const BATTLE_SKY: (&str, &str) = ("f_bin", "dds3data/fld/f/bin/BATTLEBG.SKY.bytes");
#[rustfmt::skip]
const BATTLE_SKY_ALPHA: [(i32, i32); 81] = [
    (0, 0), (-65, 0), (-70, 0), (-80, 0), (-70, 0), (-70, 0), (-80, 0), (-80, 0),
    (-90, 0), (-100, 0), (-30, 0), (-30, 0), (-40, 0), (-20, 0), (-40, 0), (-60, 0),
    (-20, 0), (-30, 0), (-25, 0), (-20, 0), (-60, 0), (-60, 0), (-40, 0), (-65, 0),
    (-65, 0), (-20, 0), (0, 130), (-70, 0), (-75, 0), (-40, 0), (-50, 0), (-20, 0),
    (-20, 0), (-30, 0), (0, 0), (-20, 0), (-30, 0), (-50, 0), (0, 140), (0, 140),
    (0, 140), (-30, 0), (0, 0), (0, 140), (0, 110), (0, 110), (0, 120), (0, 150),
    (-10, 0), (0, 0), (-60, 0), (-10, 0), (0, 0), (-60, 0), (0, 140), (-60, 0),
    (0, 110), (0, 150), (-70, 0), (-70, 0), (0, 0), (0, 0), (0, 0), (-60, 0),
    (-70, 0), (-80, 0), (-70, 0), (-60, 0), (-60, 0), (-80, 0), (-60, 0), (-55, 0),
    (-55, 0), (-60, 0), (-60, 0), (-80, 0), (-80, 0), (-80, 0), (-80, 0), (-80, 0),
    (-80, 0),
];
const SKY_ALPHA_ROWS: usize = 80;

/// The battle's main process; the sequence ends once it is gone.
const PROCESS: &str = "BattleMain";
const PRIORITY: u32 = 0x3FA;

/// The battle's progress: its phase and the step within it, the setup's ticks, the event pack rows checked, the
/// stage's loading step, and the music's.
#[derive(Clone, Debug, Default)]
struct Battle {
    call: Call,
    phase: u8,
    step: u8,
    setup: u8,
    ready_to_load: bool,
    prepare: Prepare,
    event_row: usize,
    event_loading: bool,
    stage: Stage,
    music: Option<String>,
}

/// The preparation running beside the main phases: the stage asked for, event packs checked, music loaded and
/// synchronised, and played.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Prepare {
    #[default]
    Start,
    EventPacksFirst,
    EventPacks,
    LoadMusic,
    SyncMusic,
    PlayMusic,
    Done,
}

/// The stage: idle, asked for (waiting for its files), its files loaded, built, ready.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    Idle,
    Asked,
    Loading,
    Built,
    Ready,
}

/// Hooks of the battle sequence.
pub fn hooks<C: EventHost>() -> SequenceHooks<C> {
    SequenceHooks { start: Some(start::<C>), end: Some(end::<C>), check: Some(check::<C>) }
}

/// Entering: a battle with the call data; coming back to the battle (after a screen it called): it ends.
fn start<C: EventHost>(_ctx: &mut C, s: &mut Scheduler<C>, back: bool, data: Option<CallData>) -> i32 {
    if back {
        sequence::exit(s);
        return 1;
    }
    let Some(call) = data.as_ref().and_then(|d| d.downcast_ref::<Call>()).copied() else {
        log::error!("battle sequence entered without a battle");
        return 0;
    };
    let (encounter, table, entry) = call.parts();
    log::info!("battle: encounter {encounter} (pack {}, table {table}, entry {entry})", call.pack);
    let battle = Battle { call, ..Battle::default() };
    s.start(PROCESS, PRIORITY, 1, 1, Some(ProcessFn(run::<C>)), None, Some(Box::new(battle)));
    1
}

fn check<C: EventHost>(_: &mut C, s: &mut Scheduler<C>) -> i32 {
    i32::from(s.find_by_priority(PRIORITY as i32).is_none())
}

fn end<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>) -> i32 {
    if let Some(id) = s.find_by_priority(PRIORITY as i32) {
        s.kill(ctx, id, 1);
    }
    ctx.scene().begin(0);
    0
}

/// One tick of the battle: the preparation, the stage, then the main phases, in the original's order.
fn run<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    let mut b = s.data_mut(id)?.downcast_mut::<Battle>()?.clone();
    if b.phase >= 1 {
        prepare(ctx, &mut b);
        stage(ctx, &mut b);
    }
    main(ctx, &mut b);
    if let Some(d) = s.data_mut(id).and_then(|d| d.downcast_mut::<Battle>()) {
        *d = b;
    }
    None
}

fn prepare<C: EventHost>(ctx: &mut C, b: &mut Battle) {
    match b.prepare {
        Prepare::Start => {
            b.stage = Stage::Asked;
            // The stage's tint for the battle's start is not ported.
            b.prepare = Prepare::EventPacksFirst;
        }
        Prepare::EventPacksFirst => {
            (b.event_row, b.event_loading) = (0, false);
            b.prepare = Prepare::EventPacks;
        }
        Prepare::EventPacks => {
            if b.event_loading {
                b.event_loading = false;
                b.event_row += 1;
            } else {
                let (encounter, pack) = EVENT_PACKS[b.event_row];
                if encounter != 0 && encounter == b.call.parts().0 && pack != 0 {
                    log::warn!("battle event pack e{pack:03} is not ported");
                    b.event_loading = true;
                } else {
                    b.event_row += 1;
                }
            }
            if b.event_row >= EVENT_PACKS.len() {
                b.prepare = Prepare::LoadMusic;
            }
        }
        Prepare::LoadMusic => {
            let kind = b.call.music_kind();
            b.music = music_name(kind, ctx.global().battle_music);
            if b.music.is_none() {
                log::warn!("battle music kind {kind} is not known");
            }
            b.prepare = Prepare::SyncMusic;
        }
        // The music's files are there when the port needs them.
        Prepare::SyncMusic => b.prepare = Prepare::PlayMusic,
        Prepare::PlayMusic => {
            if let Some(name) = &b.music {
                let (sounds, backend) = ctx.sounds();
                sounds.play_music_named(backend, name);
            }
            b.prepare = Prepare::Done;
        }
        Prepare::Done => {}
    }
}

/// The stage, once asked for and while the event packs are not being checked.
fn stage<C: EventHost>(ctx: &mut C, b: &mut Battle) {
    if matches!(b.prepare, Prepare::EventPacksFirst | Prepare::EventPacks) {
        return;
    }
    match b.stage {
        Stage::Asked if b.ready_to_load => {
            let (field, _) = b.call.stage();
            ctx.load_event_bundle(&format!("f{field:03}"));
            b.stage = Stage::Loading;
        }
        Stage::Loading => {
            let (field, area) = b.call.stage();
            if !ctx.event_bundle_loaded(&format!("f{field:03}")) {
                return;
            }
            load_stage(ctx, field, area);
            b.stage = Stage::Built;
        }
        Stage::Built => {
            b.stage = Stage::Ready;
            if !b.call.shows_at_once() && !ctx.scene().effects.encounter.on {
                let f = ctx.fade();
                f.set_color(0, 0, 0);
                f.fade_in_from_current(STAGE_FADE_IN);
            }
        }
        _ => {}
    }
}

fn main<C: EventHost>(ctx: &mut C, b: &mut Battle) {
    match (b.phase, b.step) {
        (0, _) => {
            (b.phase, b.step) = (1, 0);
            // Without an encounter's blur the screen goes black at once (and fades in with the stage).
            if !ctx.scene().effects.encounter.on {
                ctx.fade().fade_out(0, 0, 0, 0);
            }
        }
        // The setup (the battle's interface, not ported) takes its ticks; then the stage may load.
        (1, 0) => {
            b.setup += 1;
            if b.setup > SETUP_TICKS {
                (b.ready_to_load, b.step) = (true, 1);
            }
        }
        (1, _) => {
            if b.stage == Stage::Ready {
                (b.phase, b.step) = (2, 0);
            }
        }
        // The enemies' and the party's data (not ported), then the encounter blur is let go of.
        (2, 0 | 1) => b.step += 1,
        (2, 2) => {
            let e = &mut ctx.scene().effects.encounter;
            if b.call.shows_at_once() {
                log::warn!("encounters that show their enemies at once are not ported");
            } else if e.on {
                e.fade();
            }
            b.step = 3;
            log::warn!("battles are not ported past their stage: the battle holds here");
        }
        _ => {}
    }
}

/// Build the stage: the area's scene, the fixed camera, and the battle sky's filter, fog and lights.
fn load_stage<C: EventHost>(ctx: &mut C, field: i32, area: i32) {
    let k = format!("f{field:03}");
    let name = format!("{k}_{area:03}");
    let kind = match field {
        ..200 => "f",
        200..500 => "b",
        _ => "e",
    };
    if field < 200 {
        log::warn!("a field area ({name}) as a battle stage is not ported (player model and sky table)");
    }
    let file =
        |ctx: &mut C, ext: &str| ctx.event_file(&k, &format!("dds3data/fld/{kind}/{k}/{name}.{ext}.bytes"));
    let objects = match file(ctx, "f2").map(|d| FieldObjects::parse(&d)) {
        Some(Ok(o)) => o,
        Some(Err(e)) => {
            log::error!("objects of stage {name}: {e:#}");
            FieldObjects::default()
        }
        None => FieldObjects::default(),
    };
    let sky = match file(ctx, "f1").map(|d| field_files::area_sky(&d)) {
        Some(Ok(i)) => i,
        Some(Err(e)) => {
            log::error!("stage {name}: {e:#}");
            0
        }
        None => 0,
    };
    let scene = ctx.scene();
    scene.begin_area((field, area));
    let model = FieldModel { bundle: k.clone(), dir: format!("field/{kind}/{k}"), prefab: name };
    scene::place_area(ctx, objects, model);
    let scene = ctx.scene();
    let camera = scene.create_camera();
    scene.set_camera_pos(camera, STAGE_CAMERA);
    scene.select_camera_fovy(camera, STAGE_FOVY);
    battle_sky(ctx, sky);
}

/// The battle sky's row `row`: filter, fog, light and ambient.
fn battle_sky<C: EventHost>(ctx: &mut C, row: i32) {
    let Some(sky) = ctx
        .event_file(BATTLE_SKY.0, BATTLE_SKY.1)
        .and_then(|d| field_files::parse_skies(&d).ok())
        .and_then(|v| usize::try_from(row).ok().and_then(|r| v.get(r).copied()))
    else {
        return log::error!("battle sky {row} is missing");
    };
    let Some(&(alpha, share)) =
        usize::try_from(row).ok().filter(|&r| r < SKY_ALPHA_ROWS).and_then(|r| BATTLE_SKY_ALPHA.get(r))
    else {
        return log::warn!(
            "battle sky row {row}: the rows past the alpha table are not settled; the stage keeps its light"
        );
    };
    let scene = ctx.scene();
    scene.set_battle_sky(
        sky.filter as usize,
        sky.filter_mode,
        sky.filter_alpha,
        alpha,
        share,
        sky.filter_anime,
    );
    scene.set_fog_color(0, sky.fog_color.map(|v| v as f32 / 256.0));
    scene.set_fog(0, sky.fog);
    scene.set_light_dir(0, sky.light_dir);
    scene.set_light_color(0, sky.light);
    scene.set_ambient(0, sky.ambient);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_and_music_follow_the_pack_then_the_encounter() {
        // Encounter 1 names no stage or music: the default stage and the usual battle music.
        let plain = Call { pack: 0, encounter: 1 };
        assert_eq!((plain.stage(), plain.music_kind()), ((201, 1), 1));
        // Encounter 133: its own stage and music kind 6.
        let own = Call { pack: 0, encounter: 133 };
        assert_eq!((own.stage(), own.music_kind()), ((217, 1), 6));
        // A pack's stage, with the encounter's parts packed above its number.
        let p = &PACKS[89];
        let packed = Call { pack: 89, encounter: 317 | 1 << 16 };
        assert_eq!(packed.stage(), (i32::from(p.stage), i32::from(p.stage_area)));
        assert_eq!(packed.parts(), (317, 0, 1));
    }

    #[test]
    fn music_variants() {
        assert_eq!(music_name(1, 0).as_deref(), Some("B0100_B0101_BGM01"));
        assert_eq!(music_name(1, 7).as_deref(), Some("B0100_B0101_BGM01"));
        assert_eq!(music_name(2, 9).as_deref(), Some("B0300_B0302_BGM01"));
        assert_eq!(music_name(15, 3).as_deref(), Some("B1000_B1001_BGM01"));
        assert_eq!(music_name(16, 0), None);
    }
}
