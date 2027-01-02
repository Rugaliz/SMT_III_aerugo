//! Battles: the sequence that runs one, from what the field or a script hands it: the start (the stage shown with
//! its music, the encounter blur let go of, the units brought in), then the turns (`battle_flow`) until the battle
//! is won or left, and back to the field.

use crate::battle_camera::{self, BattleCamera, Seen};
use crate::battle_effects::{ARRIVAL, Playground};
use crate::battle_flow::merging;
use crate::battle_flow::{self, Event, Fight};
use crate::battle_menu;
use crate::battle_panel::{self, Gauge};
use crate::battle_rewards::{self, Ask, Results};
use crate::battle_script;
use crate::battle_shadows;
use crate::battle_shots::{self, guest_cameras::GUEST_CAMERAS};
use crate::battle_talk;
use crate::battle_tint::Tint;
use crate::battle_units::{self, Form, Load};
use crate::encounter_tables::{ENCOUNTERS, PACKS};
use crate::event::EventHost;
use crate::field_files;
use crate::guide::GuideOp;
use crate::message_text::{self, TextContext, TextStart};
use crate::process::{ProcessFn, ProcessId, Scheduler};
use crate::scene::Casts;
use crate::scene::{self, FieldModel};
use crate::scene_files::FieldObjects;
use crate::sequence::{self, CallData, SequenceHooks};
use crate::unit_sounds;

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

    /// The encounter that may follow this one: a certain one, or by the entry of the pack's rate table (five times as often
    /// while Riberama is in effect).
    fn chain(self, riberama: bool) -> Option<battle_flow::Chain> {
        let (encounter, table, entry) = self.parts();
        if ENCOUNTERS.get(encounter as usize).is_some_and(|e| e.flags & LEADS_ON != 0) {
            let (encounter, entry) = LED_TO;
            return Some(battle_flow::Chain { encounter, entry, chance: None });
        }
        let pack = usize::try_from(self.pack).ok().filter(|&p| p > 0).and_then(|p| PACKS.get(p))?;
        let rates = &pack.rates.get(table as usize)?.entries;
        let own = rates.get(entry as usize)?;
        let next = rates.get(usize::from(own.chain))?;
        let chance = u32::from(own.chain_rate) * if riberama { RIBERAMA_CHANCE } else { 1 };
        let (encounter, entry) = (i32::from(next.encounter), i32::from(own.chain));
        Some(battle_flow::Chain { encounter, entry, chance: Some(chance) })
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
/// An encounter with this flag always leads on to this one (its number, and the entry it counts as).
const LEADS_ON: u16 = 0x10;
const LED_TO: (i32, i32) = (0x149, 1);
/// Encounters follow each other this many times as often while Riberama, this spell, is in effect.
const RIBERAMA_CHANCE: u32 = 5;
const RIBERAMA: u32 = 2;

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
/// with (rows 0 to 79, then the usual stage's).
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

/// The bundle of the skills' effect files.
const SKILL_EFFECTS: &str = "sobed";
/// The event flags the enemies' scripts keep for one battle, and the fields in which they use the second
/// file (which one edition uses everywhere).
const SCRIPT_FLAGS: std::ops::Range<i32> = 0xBF0..0xC00;
const SECOND_SCRIPTS_FIELDS: [i32; 2] = [0x104, 0x105];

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
    /// Ticks it has run.
    time: u32,
    /// Where numbers and words rise from: place, copy, whether a word, and the way from the unit's place.
    tops: Vec<(usize, usize, bool, [f32; 3])>,
    /// The places and who stands there, and the gap between enemies.
    forms: Vec<Form>,
    enemy_gap: f32,
    /// The results screen, and whether the party's units have been handed back already.
    results: Option<Results>,
    /// The button hint of the results or of a demon looked into.
    hint: Option<&'static str>,
    stored: bool,
    /// It is over, and the level ups or the game over come next.
    leaving: bool,
    lost: bool,
    /// The intro (enemies brought in) and its run ticks, the camera (and the scene camera it moves; the start camera
    /// asked for), and the stage's tint.
    intro: Option<Intro>,
    intro_ticks: u32,
    camera: BattleCamera,
    /// The camera as it was before an enemy's script placed it.
    old_view: Option<BattleCamera>,
    /// The windows of a talk's files, and the window that speaks with its line (number, and whether it is a choice)
    /// while it is shown.
    talk_windows: Vec<(usize, i32)>,
    talk_line: Option<SpokenLine>,
    stage_camera: Option<i32>,
    start_camera: bool,
    tint: Tint,
    shadows: battle_shadows::Shadows,
    /// A skill (or the intro) lights the stage.
    skill_on: bool,
    /// The effects playing on units.
    playground: Playground,
    /// The points a scene's units follow, and the scene's light.
    path: Option<i32>,
    path_light: Option<i32>,
    /// The model the camera goes with, and the points it looks at and stands at.
    model_camera: Option<(i32, [usize; 2])>,
    /// The guest's skill whose cameras run.
    guest_camera: Option<GuestCameras>,
    /// What the banner says before the turns start; the party stands further back until then.
    notice: battle_panel::Banner,
    stands_back: bool,
    /// Who strikes first (battle state bits), and the turns once both sides stand.
    start_state: u32,
    fight: Option<Fight>,
    /// More enemies are coming in: they do not stand in the fight yet, and its turns wait.
    wave: Option<Wave>,
}

/// The intro's steps: enemies asked for, waiting for them, letting them in one by one, the party asked for and
/// waiting for it, then the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Intro {
    Enemies,
    WaitEnemies,
    LetIn,
    Party,
    WaitParty,
    End,
}

/// The enemies of a further encounter: to take their places, and there (their entrance still going on).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wave {
    Comes,
    Stands,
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
    ctx.battle_view().end_battle();
    // (What follows at once may have no map of its own.)
    ctx.scene_view().1.hide_field();
    ctx.scene().begin(0);
    ctx.scene().blank = true;
    // On to where a script that called it said, unless what called it comes back.
    crate::field::after_event(ctx, s)
}

/// Development: the party's places are healed in a running battle; `weaken`: the enemies have one point left.
pub fn aid<C>(s: &mut Scheduler<C>, weaken: bool) {
    let Some(id) = s.find_by_name(PROCESS) else { return };
    let battle = s.data_mut(id).and_then(|d| d.downcast_mut::<Battle>());
    let Some(fight) = battle.and_then(|b| b.fight.as_mut()) else { return };
    for (i, p) in fight.places.iter_mut().enumerate() {
        let u = &mut p.unit;
        if i < battle_flow::FIRST_ENEMY && u.hp > 0 {
            (u.hp, u.mp, u.bad_status) = (u.max_hp, u.max_mp, 0);
        } else if i >= battle_flow::FIRST_ENEMY && weaken && u.hp > 0 {
            u.hp = 1;
        }
    }
}

/// One tick of the battle: the preparation, the stage, then the main phases, in the original's order.
fn run<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    let mut b = s.data_mut(id)?.downcast_mut::<Battle>()?.clone();
    if b.leaving {
        return None;
    }
    b.time += 1;
    if b.phase >= 1 {
        load_units(ctx, &mut b);
        prepare(ctx, &mut b);
        if b.stage == Stage::Ready || b.stage == Stage::Built {
            b.tint.tick(ctx.scene());
        }
        stage(ctx, &mut b);
        intro(ctx, &mut b);
    }
    main(ctx, &mut b);
    let over = fight(ctx, s, id, &mut b);
    if b.phase >= 1 {
        camera(ctx, &mut b);
        let forms = b.fight.as_ref().map_or_else(|| b.forms.clone(), |f| standing(&b.forms, f));
        b.playground.tick(ctx, &forms);
        fade_units(ctx, &mut b);
        shadows(ctx, &mut b);
    }
    place_numbers(ctx, &mut b);
    show_panels(ctx, &b);
    let hint = if b.results.is_some() {
        Some("RSLT01")
    } else {
        b.fight.as_ref().and_then(|f| f.analyzed).map(|_| "BTL04")
    };
    if b.hint != hint {
        ctx.guide(hint.map_or(GuideOp::Out, |name| GuideOp::Show { name, context: 0 }));
        b.hint = hint;
    }
    let leveling = over
        && !b.lost
        && !b.fight.as_ref().is_some_and(Fight::defeat)
        && crate::level_up::waits(ctx.global());
    let lost = over && b.lost;
    b.leaving = leveling || lost;
    if over {
        b.playground.clear(ctx);
    }
    if let Some(d) = s.data_mut(id).and_then(|d| d.downcast_mut::<Battle>()) {
        *d = b;
    }
    if lost {
        crate::field::call_event(s, GAME_OVER_EVENT);
    } else if leveling {
        crate::level_up::call(s);
    } else if over {
        s.request_end(id);
    }
    None
}

/// The text tables the battle's interface reads: names of commands and what commands and skills do.
const MESSAGES: (&str, &str) = ("battle", "DATJYOKYOHELP");
const PANEL_TEXTS: [(&str, &str); 5] = [
    MESSAGES,
    ("battle", "MISCACTION"),
    ("battle", "DATACTIONMISCHELP"),
    ("common", "DATSKILLHELP"),
    ("common", "DATITEMHELP"),
];
/// The settings that keep the menu where it was: for the player, and in auto battle.
const REMEMBER_SETTINGS: [u32; 2] = [11, 12];
/// Where a skill's help text ends.
const HELP_END: &str = "<AF_DEL>";
/// Ticks the arrows of a longer list blink over, and those they are shown for.
const ARROW_CYCLE: u32 = 25;
const ARROW_SHOWN: u32 = 13;

/// The battle's interface as it is this tick.
fn show_panels<C: EventHost>(ctx: &mut C, b: &Battle) {
    let results = b.results.as_ref().filter(|r| r.shown()).map(|r| results_screen(ctx, r));
    ctx.battle_view().show_results(results.as_ref());
    let analyzed = b.fight.as_ref().and_then(|f| f.analyzed.map(|i| f.places[i].unit.clone()));
    let analysis = analyzed.map(|u| analysis(ctx, &u));
    ctx.battle_view().show_analysis(analysis.as_ref());
    let macca = b.fight.as_ref().and_then(|f| f.macca_shown).map(|_| ctx.global().macca);
    ctx.battle_view().show_macca(macca);
    let banner = b.fight.as_ref().map_or(b.notice.shown, |f| f.banner.shown).map(|l| label(ctx, l));
    let Some(p) = b.fight.as_ref().filter(|_| b.phase >= 3).and_then(Fight::panel) else {
        return ctx.battle_view().show_battle(None, banner.as_deref());
    };
    let mut rising = Vec::new();
    let mut screen = battle_panel::BattleScreen { icons: p.icons, auto: p.auto, ..Default::default() };
    for (unit, window, order) in p.members {
        let Some(u) = unit else {
            screen.party.push(battle_panel::Member { window, ..Default::default() });
            continue;
        };
        screen.party.push(battle_panel::Member {
            name: unit_name(ctx, u),
            life: Gauge::new(u.hp.into(), u.max_hp.into()),
            magic: Gauge::new(u.mp.into(), u.max_mp.into()),
            status: battle_panel::status_sign(u.bad_status & 0xFFF & (u.bad_status & 0xFFF).wrapping_neg()),
            window,
            order,
        });
    }
    if let (Some((m, unit)), Some(f)) = (p.menu, &b.fight) {
        let mut menu = menu_screen(ctx, m, unit, b.time, &f.items);
        if m.tab == battle_menu::SUMMON_TAB {
            menu.stock = Some((stock_rows(ctx, m, f), m.grown));
        }
        screen.menu = Some(menu);
    }
    let (eye, direction, fovy) = (b.camera.eye(), b.camera.direction, b.camera.fovy);
    for place in p.aimed {
        let Some(form) = b.forms.get(place) else { continue };
        let at = point(ctx, form, POINT_MIDDLE);
        let at = at.and_then(|p| battle_panel::on_canvas(p, eye, direction, fovy));
        screen.cursors.extend(at.map(|at| (place, at)));
    }
    for r in b.fight.as_ref().map_or(Vec::new(), Fight::rising) {
        let top = b.tops.iter().find(|t| (t.0, t.1, t.2) == (r.place, r.copy, r.word));
        let Some((top, form)) = top.zip(b.forms.get(r.place)) else { continue };
        let p = std::array::from_fn(|i| form.pos[i] + top.3[i]);
        rising.extend(battle_panel::on_canvas(p, eye, direction, fovy).map(|at| (r, at)));
    }
    screen.hits = battle_panel::hit_marks(&rising);
    ctx.battle_view().show_battle(Some(&screen), banner.as_deref());
}

/// What Analyze tells of a unit; bosses keep all but their name and race to themselves.
fn analysis<C: EventHost>(ctx: &mut C, u: &crate::global::Unit) -> battle_panel::Analysis {
    const NONE: &str = "\u{ff1f}";
    const NO_FEATURE: i32 = 448;
    let id = usize::from(u.id);
    let kept = (0x100..0x190).contains(&id);
    let plain = ctx.global().flag(crate::name_tags::EDITION_FLAG);
    let race = crate::devil_ai_tables::ENEMY_FORMATS.get(id).map_or(0, |f| f.race);
    let feature = if kept { NO_FEATURE } else { crate::battle_rules::affinity_row(u) };
    let mut skills: Vec<String> = Vec::new();
    for s in crate::party_tables::DEMONS.get(id).map_or([0; 8], |d| d.skills) {
        skills.push(if kept || s == 0 {
            String::new()
        } else {
            ctx.localized(&crate::name_tags::skill_tag(s.into(), plain))
        });
    }
    if kept {
        skills[0] = NONE.to_owned();
    }
    battle_panel::Analysis {
        level: (!kept).then(|| u.level.into()),
        race: crate::field::variable_text(ctx, crate::field::VARIABLE_RACE, race.into()).unwrap_or_default(),
        name: crate::field::variable_text(ctx, crate::field::VARIABLE_DEMON, i32::from(u.id))
            .unwrap_or_default(),
        life: (!kept).then(|| (u.hp.into(), u.max_hp.into())),
        magic: (!kept).then(|| (u.mp.into(), u.max_mp.into())),
        skills,
        feature: ctx.localized(&format!("<AISYO_L{feature:04}>")),
    }
}

/// Points on demons' bodies: the middle, the top, and one more for numbers.
const POINT_MIDDLE: u8 = 0;
const POINT_CLOSE_UP: u8 = 1;
/// Where one boss is looked at as it strikes.
const POINT_STRIKING: u8 = 20;
const POINT_TOP: u8 = 2;
const POINT_NUMBERS: u8 = 10;

/// Point `kind` of a unit's body, if its model has it.
pub(crate) fn point<C: EventHost>(ctx: &mut C, form: &Form, kind: u8) -> Option<[f32; 3]> {
    let &(.., bone, at) = crate::mark_points::POINTS.iter().find(|m| (m.0, m.1) == (form.demon, kind))?;
    let id = form.unit?;
    let (scene, view) = ctx.scene_view();
    let unit = scene.units.iter().find(|u| u.id == id)?;
    view.bone_point(unit, bone, at)
}

/// Where new numbers and words rise from: the unit's top, or, when that is off the screen, whichever of its other points
/// is nearest and is not; else its middle. (A few boss skills' own places are not ported.)
fn place_numbers<C: EventHost>(ctx: &mut C, b: &mut Battle) {
    let (eye, direction, fovy) = (b.camera.eye(), b.camera.direction, b.camera.fovy);
    let see = |p| battle_panel::on_canvas(p, eye, direction, fovy);
    for r in b.fight.as_ref().map_or(Vec::new(), Fight::rising) {
        if r.time != 0 {
            continue;
        }
        let Some(form) = b.forms.get(r.place).cloned() else { continue };
        let Some(v) = form.visual else { continue };
        let center = std::array::from_fn(|i| form.pos[i] + v.center[i] * v.scale);
        let over = [center[0], center[1] - v.size * v.scale, center[2]];
        let top = point(ctx, &form, POINT_TOP).filter(|_| !(r.word && r.kind == 0)).unwrap_or(over);
        let at = see(top);
        let ok = |p: Option<[f32; 2]>| p.is_some_and(battle_panel::inside);
        let start = if ok(at) {
            top
        } else {
            let others = [POINT_NUMBERS, POINT_MIDDLE].map(|k| point(ctx, &form, k).unwrap_or(center));
            let far = others.map(|p| match (see(p), at) {
                (Some(p), Some(a)) => (p[0] - a[0]).hypot(p[1] - a[1]),
                _ => f32::MAX,
            });
            if far[0] < far[1] && ok(see(others[0])) {
                others[0]
            } else if ok(see(others[1])) {
                others[1]
            } else {
                center
            }
        };
        let way = std::array::from_fn(|i| start[i] - form.pos[i]);
        b.tops.retain(|t| (t.0, t.1, t.2) != (r.place, r.copy, r.word));
        b.tops.push((r.place, r.copy, r.word, way));
    }
}

pub(crate) fn item_name<C: EventHost>(ctx: &mut C, item: u16) -> String {
    crate::field::variable_text(ctx, crate::field::VARIABLE_ITEM, item.into()).unwrap_or_default()
}

/// The text of one message and what it speaks of.
struct Words {
    text: String,
    about: String,
}

impl TextContext for Words {
    fn localize(&self, _id: &str) -> String {
        self.text.clone()
    }
    fn western(&self) -> bool {
        false
    }
    fn chinese_or_korean(&self) -> bool {
        false
    }
    fn in_facility(&self) -> bool {
        false
    }
    fn field_id(&self) -> i32 {
        0
    }
    fn western_speed_scale(&self) -> f32 {
        1.0
    }
    fn name(&self, _kind: crate::names::NameKind, _who: i32) -> String {
        String::new()
    }
    fn variable(&self, _n: i32) -> String {
        self.about.clone()
    }
    fn word_wrap(&self, text: String, _spaces: bool) -> String {
        text
    }
}

/// Scripts set it when the player's side goes next after a boss has split.
const PLAYERS_NEXT_FLAG: i32 = 3056;

/// What the banner says of `l`.
fn label<C: EventHost>(ctx: &mut C, l: battle_panel::Label) -> String {
    use battle_panel::Label;
    match l {
        Label::Skill(n) => {
            let plain = ctx.global().flag(crate::name_tags::EDITION_FLAG);
            ctx.localized(&crate::name_tags::skill_tag(n.into(), plain))
        }
        Label::Item(n) => item_name(ctx, n),
        Label::Command(n) => ctx.localized(&format!("<MISCACTION_L{n:04}>")),
        Label::Demon(n) => {
            let race = crate::devil_ai_tables::ENEMY_FORMATS.get(usize::from(n)).map_or(0, |f| f.race);
            let [race, name] = [
                (crate::field::VARIABLE_RACE, i32::from(race)),
                (crate::field::VARIABLE_DEMON, i32::from(n)),
            ]
            .map(|(kind, n)| crate::field::variable_text(ctx, kind, n).unwrap_or_default());
            format!("{race}\u{3000}{name}")
        }
        Label::Message(n, about) => {
            use battle_panel::About;
            let about = match about {
                About::Nothing => String::new(),
                About::Unit(0) => {
                    crate::field::variable_text(ctx, crate::field::VARIABLE_NICKNAME, 0).unwrap_or_default()
                }
                About::Unit(n) => crate::field::variable_text(ctx, crate::field::VARIABLE_DEMON, n.into())
                    .unwrap_or_default(),
                About::Number(n) => n.to_string(),
            };
            let words = Words { text: ctx.localized(&format!("<DATJYOKYOHELP_L{n:04}>")), about };
            let start = TextStart { style: 0, color: 0, tp: 0, speed: message_text::SPEED_INSTANT };
            message_text::analyze(b"<DATJYOKYOHELP>", start, &words, true).plain()
        }
    }
}

fn unit_name<C: EventHost>(ctx: &mut C, u: &crate::global::Unit) -> String {
    if u.flag & battle_flow::HERO != 0 {
        let names = ctx.global().names.clone();
        let language = ctx.text_language();
        names.text(crate::names::NameKind::Nick, 0, language, &|id| ctx.localized(id))
    } else {
        let kind = crate::field::VARIABLE_DEMON;
        crate::field::variable_text(ctx, kind, i32::from(u.id)).unwrap_or_default()
    }
}

/// The summon tab's rows.
fn stock_rows<C: EventHost>(ctx: &mut C, m: &battle_menu::Menu, f: &Fight) -> Vec<battle_panel::StockRow> {
    let t = battle_menu::SUMMON_TAB;
    let mut rows = Vec::new();
    for (i, &(k, refused)) in m.lists[t].iter().enumerate().skip(m.top[t]).take(m.rows(t)) {
        let Some((_, u)) = f.stock.iter().find(|s| s.0 == usize::from(k)) else { continue };
        rows.push(battle_panel::StockRow {
            name: unit_name(ctx, u),
            look: battle_panel::Look::of(refused != 0, i == m.cursor[t]),
            level: u.level.min(99).into(),
            fell: refused != 0,
            life: Gauge::new(u.hp.into(), u.max_hp.into()),
            magic: Gauge::new(u.mp.into(), u.max_mp.into()),
            status: battle_panel::SIGNS.iter().find(|s| s.0 == u.bad_status & 0xFFF).map(|s| s.1),
        });
    }
    rows
}

/// The menu `m` of `unit`, `ticks` into the battle.
fn menu_screen<C: EventHost>(
    ctx: &mut C,
    m: &crate::battle_menu::Menu,
    unit: &crate::global::Unit,
    ticks: u32,
    items: &[u8],
) -> battle_panel::MenuScreen {
    let plain = ctx.global().flag(crate::name_tags::EDITION_FLAG);
    let (tab, list) = (m.tab, &m.lists[m.tab]);
    let (top, cursor, shown) = (m.top[tab], m.cursor[tab], m.rows(tab));
    let mut rows = Vec::new();
    for (i, &(entry, refused)) in list.iter().enumerate().skip(top).take(shown.min(battle_panel::ROWS)) {
        if tab == battle_menu::SUMMON_TAB {
            break;
        }
        let item = tab == battle_menu::ITEM_TAB;
        let count = item.then(|| items.get(usize::from(entry)).map_or(0, |&n| n.into()));
        let (text, cost) = match battle_panel::entry_texts(entry) {
            None if item => (item_name(ctx, entry), None),
            Some((name, _)) => (ctx.localized(name), None),
            None => {
                let cost = match crate::battle_rules::skill_cost(unit, entry.into()) {
                    (0, 0) => None,
                    (0, magic) => Some(battle_panel::Cost::Magic(magic)),
                    (life, _) => Some(battle_panel::Cost::Life(life)),
                };
                (ctx.localized(&crate::name_tags::skill_tag(entry.into(), plain)), cost)
            }
        };
        let look = battle_panel::Look::of(refused != 0, i == cursor);
        rows.push(battle_panel::Row { text, look, cost, count });
    }
    let help = list.get(cursor).map_or(String::new(), |&(entry, _)| match battle_panel::entry_texts(entry) {
        Some((_, help)) => ctx.localized(help),
        None => {
            let table = if tab == battle_menu::ITEM_TAB { "DATITEMHELP" } else { "DATSKILLHELP" };
            let text = ctx.localized(&format!("<{table}_L{entry:04}>"));
            text.split(HELP_END).next().unwrap_or_default().to_string()
        }
    });
    let filled = |r: std::ops::Range<usize>| r.filter(|&t| !m.lists[t].is_empty()).count();
    let blink = ticks % ARROW_CYCLE <= ARROW_SHOWN;
    battle_panel::MenuScreen {
        tab,
        before: filled(0..tab),
        tabs: filled(0..m.lists.len()),
        rows,
        cursor: cursor.checked_sub(top),
        above: blink && top > 0,
        below: blink && top + shown < list.len(),
        help: help.replace('\n', ""),
        look: m.look,
        stock: None,
    }
}

/// Event flags: no first strikes; the extra press icon of some story battles.
const NO_FIRST_STRIKE_FLAG: i32 = 0xC0A;
const EXTRA_ICON_FLAG: i32 = 0x8C0;

/// Who strikes first, decided as the battle starts.
fn first_strike<C: EventHost>(ctx: &mut C, b: &mut Battle) {
    if ctx.global().flag(NO_FIRST_STRIKE_FLAG) {
        return;
    }
    let difficulty = ctx.config_value(crate::script_process::CONFIG_DIFFICULTY);
    let mut rng = ctx.scene().random;
    let g = ctx.global();
    let party: Vec<&crate::global::Unit> =
        b.forms.iter().filter_map(|f| f.stock.and_then(|k| g.party.get(k))).collect();
    let Some(hero) = g.party.first() else { return };
    let (encounter, table, entry) = b.call.parts();
    b.start_state =
        battle_flow::first_strike(encounter, b.call.pack, table, entry, hero, &party, difficulty, &mut rng);
    ctx.scene().random = rng;
    if b.start_state != 0 {
        log::debug!("battle: the enemies strike first");
    }
}

/// What the enemies' scripts reach while they run.
struct ScriptStage<'a, C> {
    ctx: &'a mut C,
    processes: &'a mut Scheduler<C>,
    battle: ProcessId,
    forms: &'a [Form],
    camera: &'a mut BattleCamera,
    /// The camera as it was before scripts placed it.
    old: &'a mut Option<BattleCamera>,
}

use battle_script::PictureChange;

impl<C: EventHost> battle_script::Stage for ScriptStage<'_, C> {
    fn global(&mut self) -> &mut crate::global::GlobalWork {
        self.ctx.global()
    }

    fn start_messages(&mut self, data: Vec<u8>, demon: u16) -> i32 {
        let handle = self.ctx.with_messages(|m, _| m.initialize(data));
        let name = crate::field::variable_text(self.ctx, crate::field::VARIABLE_DEMON, i32::from(demon));
        if let Some(name) = name.filter(|_| handle >= 0) {
            self.ctx.with_messages(|m, _| m.set_variable(handle, 0, name));
        }
        handle
    }

    fn end_messages(&mut self, handle: i32) {
        self.ctx.with_messages(|m, env| m.release(handle, env.view));
    }

    fn message(&mut self, handle: i32, n: i32) -> bool {
        self.ctx.with_messages(|m, env| m.message_command(handle, n, env))
    }

    fn open_window(&mut self, handle: i32) {
        self.ctx.with_messages(|m, _| m.open_window_command(handle));
    }

    fn close_window(&mut self, handle: i32) -> bool {
        self.ctx.with_messages(|m, env| m.close_window_command(handle, env.view))
    }

    fn look_from(&mut self, pos: [f32; 3], rot: [f32; 4]) {
        log::debug!("battle: a script looks from {pos:?}");
        self.old.get_or_insert_with(|| self.camera.clone());
        self.camera.look_from(pos, rot);
    }

    fn close_up(&mut self, place: usize, side: bool) -> bool {
        let Some(me) = self.forms.get(place) else { return false };
        let Some(v) = me.visual.filter(|_| mark(me.demon).is_some()) else { return false };
        log::debug!("battle: a script looks at place {place}{}", if side { " from its side" } else { "" });
        self.old.get_or_insert_with(|| self.camera.clone());
        if side {
            self.camera.look_at_side(place, &seen(self.forms, me.enemy));
        } else {
            self.camera.look_at(place, me.rot, v.one_shot * v.scale);
        }
        let shown: Vec<bool> = (0..self.forms.len())
            .map(|i| if side { self.forms[i].enemy == me.enemy } else { i == place })
            .collect();
        for (i, shown) in shown.into_iter().enumerate() {
            battle_script::Stage::show(self, i, shown);
        }
        true
    }

    fn show(&mut self, place: usize, shown: bool) {
        if let Some(id) = self.forms.get(place).filter(|f| f.used && !f.gone).and_then(|f| f.unit) {
            self.ctx.scene().show_unit(id, shown);
        }
    }

    fn load_picture(&mut self, path: &str) -> i32 {
        crate::picture::load(self.ctx, self.processes, self.battle, path)
    }

    fn picture(&mut self, number: i32, change: PictureChange) {
        use crate::picture;
        match change {
            PictureChange::Show(shown) => picture::show(self.ctx, self.processes, number, shown),
            PictureChange::Remove => picture::remove(self.ctx, self.processes, number),
            PictureChange::Move(from, to, time) => picture::set_pos(self.processes, number, from, to, time),
            PictureChange::Fade(from, to, time) => {
                picture::set_alpha(self.processes, number, from, to, time);
            }
        }
    }
}

/// The window that spoke last, and its line while that is shown.
type SpokenLine = (i32, Option<(i32, bool)>);

/// Show a line of a talk. Each file has a window of its own, opened as it first speaks.
fn say<C: EventHost>(
    ctx: &mut C,
    windows: &mut Vec<(usize, i32)>,
    now: &mut Option<SpokenLine>,
    l: &battle_talk::Line,
    [demon, talker]: [&crate::global::Unit; 2],
) {
    let handle = match windows.iter().find(|w| w.0 == l.file.0) {
        Some(w) => w.1,
        None => {
            ctx.load_more_text("battle", l.file.1);
            let Some(data) = ctx.message_file(l.file.0) else {
                return log::error!("the words of a talk are missing ({})", l.file.1);
            };
            let h = ctx.with_messages(|m, _| m.initialize(data));
            windows.push((l.file.0, h));
            h
        }
    };
    if let Some(old) = now.filter(|n| n.0 != handle) {
        ctx.with_messages(|m, env| m.close_window_command(old.0, env.view));
    }
    let [its, mine] = [demon, talker].map(|u| {
        let format = crate::devil_ai_tables::ENEMY_FORMATS.get(usize::from(u.id));
        let race = if u.flag & battle_flow::HERO != 0 { 0 } else { format.map_or(0, |f| f.race) };
        crate::field::variable_text(ctx, crate::field::VARIABLE_RACE, race.into()).unwrap_or_default()
    });
    let item = if l.item == 0 { String::new() } else { item_name(ctx, l.item as u16) };
    let words = [unit_name(ctx, demon), unit_name(ctx, talker), item, l.macca.to_string(), its, mine];
    ctx.with_messages(|m, env| {
        for (n, text) in words.into_iter().enumerate() {
            m.set_variable(handle, n as i32, text);
        }
        if l.choice {
            m.select_command(handle, l.number, env);
        } else {
            m.open_window_command(handle);
            m.message_command(handle, l.number, env);
        }
    });
    *now = Some((handle, Some((l.number, l.choice))));
}

/// One tick of a talk under way, with its windows.
fn talk<C: EventHost>(ctx: &mut C, b: &mut Battle, rng: &mut crate::rng::Rng, ev: &mut Vec<Event>) {
    let Some(f) = &mut b.fight else { return };
    let said = match b.talk_line {
        Some((h, Some((n, true)))) => ctx.with_messages(|m, env| m.select_command(h, n, env)),
        Some((h, Some((n, false)))) => ctx.with_messages(|m, env| m.message_command(h, n, env)).then_some(0),
        _ => Some(0),
    };
    let mut voice = battle_talk::Voice { said, ..Default::default() };
    let over = said.is_some();
    let area = ctx.field().field;
    f.talk_tick(ctx.global(), area, &mut voice, rng, ev);
    if over && let Some(l) = &mut b.talk_line {
        // The window stays for the next line.
        l.1 = None;
    }
    if voice.hush
        && let Some((h, ..)) = b.talk_line.take()
    {
        ctx.with_messages(|m, env| m.close_window_command(h, env.view));
    }
    if let Some(l) = voice.say {
        let units = [l.demon, l.talker].map(|i| f.places[i].unit.clone());
        say(ctx, &mut b.talk_windows, &mut b.talk_line, &l, [&units[0], &units[1]]);
    }
    if f.talk_over() {
        end_talk(ctx, b);
    }
}

/// The windows of a talk are given up.
fn end_talk<C: EventHost>(ctx: &mut C, b: &mut Battle) {
    b.talk_line = None;
    for (_, h) in b.talk_windows.drain(..) {
        ctx.with_messages(|m, env| m.release(h, env.view));
    }
}

/// The event of a game over, and the flag that makes the game go on after a defeat.
const GAME_OVER_EVENT: i32 = 799;
const GOES_ON_FLAG: i32 = 0xC0C;
const DEAD: u16 = 0x800;
const HERO_FLAGS: u32 = 7;
/// Unit flags: in the stock, in the battle.
const IN_STOCK: u32 = 1;
const IN_BATTLE: u32 = 2;
/// The sound of an enemy's arrival.
use merging::ARRIVAL_SOUND;
/// The moon's age when it is full.
const FULL_MOON_AGE: i32 = 8;
/// The most macca the party carries.
pub(crate) const MOST_MACCA: i32 = 9_999_999;

/// What the enemies there need: their scripts, and the timings of the effects of the skills they may use.
fn prepare_enemies<C: EventHost>(ctx: &mut C, fight: &mut Fight) {
    for (key, table) in PANEL_TEXTS {
        ctx.load_more_text(key, table);
    }
    if fight.scripted() && !fight.has_scripts() {
        let edition = ctx.global().flag(crate::name_tags::EDITION_FLAG);
        ctx.load_enemy_texts(edition);
        let second = edition || SECOND_SCRIPTS_FIELDS.contains(&ctx.field().field);
        match ctx.enemy_scripts(second).map(|d| crate::script::Script::parse(&d)) {
            Some(Ok(s)) => fight.set_scripts(std::rc::Rc::new(s)),
            Some(Err(e)) => log::error!("the enemies' scripts: {e}"),
            None => log::error!("the enemies' scripts are missing"),
        }
    }
    for skill in fight.enemy_skills() {
        let path = format!("dds3data/sobed/so{skill:03x}.bed.bytes");
        let times = ctx.event_file(SKILL_EFFECTS, &path).map(|d| crate::effect_files::CutTimes::parse(&d));
        match times {
            Some(Ok(t)) => fight.set_cut(skill, t),
            Some(Err(e)) => log::error!("effect of skill {skill:#x}: {e:#}"),
            None => log::warn!("skill {skill:#x} has no effect file"),
        }
    }
}

/// The bundle with skills' models.
const SKILL_MODELS: &str = "sobed_pb";

/// The cameras of a skill of the guest's: how long it has run, and the camera running with its model's unit.
#[derive(Clone, Copy, Debug)]
struct GuestCameras {
    skill: usize,
    user: usize,
    ticks: i32,
    running: Option<(usize, i32)>,
}

/// One tick of the cameras of the guest's skill: the latest begun shows, from points of its model, which stands where the
/// guest does.
fn run_guest_cameras<C: EventHost>(
    ctx: &mut C,
    (cameras, camera): (&mut Option<GuestCameras>, &mut BattleCamera),
    placed: &[Form],
    f: &mut Fight,
    old_view: &mut Option<BattleCamera>,
) {
    let Some(mut g) = cameras.take() else { return };
    let n = g.ticks;
    g.ticks += 1;
    let now =
        GUEST_CAMERAS.iter().rposition(|c| c.skill == g.skill && (c.from..c.from + c.ticks).contains(&n));
    let over = !GUEST_CAMERAS.iter().any(|c| c.skill == g.skill && n < c.from + c.ticks);
    let acts = (battle_shots::ATTACK..=battle_shots::CUT_SECOND).contains(&f.shots.state);
    let changed = g.running.map(|r| r.0) != now;
    if changed && let Some((_, id)) = g.running.take() {
        scene::remove_unit(ctx, id);
    }
    if over || !acts {
        if let Some((_, id)) = g.running {
            scene::remove_unit(ctx, id);
        }
        return;
    }
    *cameras = Some(g);
    let Some(k) = now else { return };
    let c = &GUEST_CAMERAS[k];
    let target = f.target_of_action().and_then(|t| placed.get(t)).map_or(0, |t| t.demon);
    let others = match battle_shots::guest_sees(c.skill, target) {
        battle_shots::GuestView::Own => return,
        battle_shots::GuestView::Fixed => {
            if n == c.from {
                let x = |p: usize| placed.get(p).map_or(0.0, |f| f.pos[0]);
                f.shots.guest_view(x(g.user) < f.target_of_action().map_or(0.0, x));
            }
            return;
        }
        battle_shots::GuestView::Model { others } => others,
    };
    let id = match g.running {
        Some((_, id)) => id,
        None => {
            let key = format!("so{:03x}", c.skill);
            let prefab = format!("{key}_{}", c.model);
            let id = scene::add_unit_model(ctx, SKILL_MODELS, &format!("dds3data/sobed_pb/{key}"), &prefab);
            ctx.scene().start_motion(id, 0, 0, 0, 2);
            g.running = Some((k, id));
            *cameras = Some(g);
            id
        }
    };
    let forms = standing(placed, f);
    let (pos, rot) = (forms[g.user].pos, forms[g.user].rot);
    if let Some(u) = ctx.scene().unit_mut(id) {
        (u.place.pos, u.place.rot) = (pos, rot);
    }
    let (scene, view) = ctx.scene_view();
    let unit = scene.units.iter().find(|u| u.id == id);
    let point = |n: usize| view.bone_point(unit?, &format!("node{n:03}"), [0.0; 3]);
    let [at, eye] = if others { c.others } else { c.points };
    if let (Some(at), Some(eye)) = (point(at), point(eye)) {
        *old_view = None;
        camera.look_between(at, eye);
        camera.fovy = if c.skill < 0x10B { 50f32 } else { 55.0 }.to_radians();
    }
}

/// The turns: started once both sides stand, run each tick, and the party's units handed back at the end. Whether
/// the battle is over.
fn fight<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId, b: &mut Battle) -> bool {
    if b.phase == 3 && b.fight.is_none() {
        let difficulty = ctx.config_value(crate::script_process::CONFIG_DIFFICULTY);
        let area = ctx.field().field;
        let remembers = REMEMBER_SETTINGS.map(|n| ctx.config_value(n) != 0);
        let g = ctx.global();
        let units = b
            .forms
            .iter()
            .enumerate()
            .map(|(i, f)| {
                if !f.used {
                    None
                } else if f.enemy {
                    Some(battle_flow::enemy_unit(g, f.demon))
                } else {
                    f.stock.and_then(|k| g.party.get(k)).cloned()
                }
                .filter(|_| i < battle_flow::PLACES)
            })
            .collect();
        let forms = b
            .forms
            .iter()
            .map(|f| battle_flow::Form::new(f.visual, f.pos, f.rot, !f.enemy, f.stock))
            .collect();
        let setup = battle_flow::Setup {
            encounter: b.call.parts().0,
            difficulty,
            moon_age: g.moon.age,
            magatama: g.magatama_worn,
            extra_icon: g.flag(EXTRA_ICON_FLAG),
            state: b.start_state,
            boss_rush: battle_rewards::in_boss_rush(g, b.call.parts().0),
            remembers,
            area,
            edition: g.flag(crate::name_tags::EDITION_FLAG),
        };
        // The flags the enemies' scripts keep for one battle.
        for n in SCRIPT_FLAGS {
            g.clear_flag(n);
        }
        let mut fight = Fight::new(setup, units, forms);
        fight.items = ctx.global().items.to_vec();
        fight.banner = b.notice;
        prepare_enemies(ctx, &mut fight);
        b.fight = Some(fight);
    }
    let Some(f) = &mut b.fight else { return false };
    if b.wave == Some(Wave::Comes) && (b.phase, b.step) >= (2, 2) {
        for (i, form) in b.forms.iter().enumerate().filter(|(_, f)| f.used && f.enemy) {
            let unit = battle_flow::enemy_unit(ctx.global(), form.demon);
            f.follows(i, unit, battle_flow::Form::new(form.visual, form.pos, form.rot, false, None));
        }
        prepare_enemies(ctx, f);
        b.wave = Some(Wave::Stands);
    }
    if b.wave.is_some() {
        f.banner.tick();
        if b.phase < 3 {
            return false;
        }
        b.wave = None;
        f.wave_stands();
    }
    f.enemy_gap = b.enemy_gap;
    f.chain = b.call.chain(ctx.global().spells & RIBERAMA != 0);
    f.macca = ctx.global().macca;
    f.items = ctx.global().items.to_vec();
    let g = ctx.global();
    f.stock = g
        .stock_list
        .iter()
        .take(usize::try_from(g.stock_count).unwrap_or(0))
        .filter_map(|&k| usize::try_from(k).ok())
        .filter_map(|k| g.party.get(k).map(|u| (k, u)))
        .filter(|(_, u)| u.flag & (IN_STOCK | IN_BATTLE | battle_flow::HERO) == IN_STOCK)
        .map(|(k, u)| (k, u.clone()))
        .collect();
    f.special_flags = f
        .places
        .iter()
        .map(|p| crate::reward_tables::REWARDS.get(usize::from(p.unit.id)).map_or(0, |r| r.special.0))
        .map(|flag| flag != 0 && g.flag(flag.into()))
        .collect();
    if let Some(mut r) = b.results.take() {
        if count_results(ctx, &mut r, &b.forms) {
            fade_music(ctx, b.music.as_deref());
            f.counting = false;
        } else {
            b.results = Some(r);
        }
    }
    f.marks = b.forms.iter().take(battle_flow::PLACES).map(|form| point(ctx, form, POINT_CLOSE_UP)).collect();
    f.striking_mark = b
        .forms
        .get(battle_flow::FIRST_ENEMY)
        .filter(|f| f.demon == battle_shots::NOAH)
        .and_then(|f| point(ctx, f, POINT_STRIKING));
    f.fall_plays = {
        let (sounds, backend) = ctx.sounds();
        sounds.fall_plays(backend)
    };
    if let Some(id) = b.path {
        let (scene, view) = ctx.scene_view();
        let unit = scene.units.iter().find(|u| u.id == id);
        let point = |n: usize| view.bone_point(unit?, &format!("node{:03}", n + 1), [0.0; 3]);
        let points: Vec<_> = (0..merging::POINTS).map_while(point).collect();
        f.path_points = points.try_into().ok();
    }
    f.looks = Some((b.camera.target, b.camera.direction, b.camera.distance));
    if let Some((id, points)) = b.model_camera {
        let (scene, view) = ctx.scene_view();
        let unit = scene.units.iter().find(|u| u.id == id);
        let point = |n: usize| view.bone_point(unit?, &format!("node{n:03}"), [0.0; 3]);
        if let (Some(at), Some(eye)) = (point(points[0]), point(points[1])) {
            b.old_view = None;
            b.camera.look_between(at, eye);
        }
    }
    f.loading = b.forms.iter().any(|f| f.used && !f.gone && f.load != Load::In);
    let mut rng = ctx.scene().random;
    let mut ev = Vec::new();
    {
        let pad = |button: u32, context: i32, check| ctx.name_pad(button, context, check);
        f.tick(&pad, &mut rng, &mut ev);
    }
    {
        let mut stage = ScriptStage {
            ctx: &mut *ctx,
            processes: &mut *s,
            battle: id,
            forms: &b.forms,
            camera: &mut b.camera,
            old: &mut b.old_view,
        };
        f.script_tick(&mut stage, &mut rng);
    }
    talk(ctx, b, &mut rng, &mut ev);
    let Some(f) = &mut b.fight else { return false };
    if let Some((target, direction, distance, fovy)) = f.view.take() {
        b.camera.look(target, direction, distance);
        b.camera.fovy = fovy;
    }
    run_guest_cameras(ctx, (&mut b.guest_camera, &mut b.camera), &b.forms, f, &mut b.old_view);
    ctx.scene().random = rng;
    for e in ev {
        match e {
            Event::Se(n) => {
                let (sounds, backend) = ctx.sounds();
                sounds.play_effect(backend, n);
            }
            Event::Motion { place, motion, mode, speed } => {
                if let Some(form) = b.forms.get(place)
                    && let Some(id) = form.unit
                {
                    ctx.scene().motion_speed(id, speed, form.visual.map_or(1.0, |v| v.wait_speed));
                    ctx.scene().start_motion(id, motion, 0, 0, mode);
                }
            }
            Event::Stop(place) => {
                if let Some(id) = b.forms.get(place).and_then(|f| f.unit) {
                    ctx.scene().stop_motion(id);
                }
            }
            Event::Release(place) => {
                if let Some(id) = b.forms.get(place).and_then(|f| f.unit) {
                    ctx.scene().release_motion(id);
                }
            }
            Event::Fall(demon) => {
                let edition = ctx.global().flag(crate::name_tags::EDITION_FLAG);
                let bundle = unit_sounds::bundle(demon, edition);
                let (sounds, backend) = ctx.sounds();
                // (Another shape's sounds come with it.)
                bundle.iter().for_each(|key| sounds.load_effects(key));
                if !sounds.fall_plays(backend) {
                    sounds.play_effect_named(backend, &unit_sounds::fall(demon, edition));
                }
            }
            Event::SkillSe(name) => {
                let (sounds, backend) = ctx.sounds();
                sounds.load_effect(name);
                sounds.play_effect_named(backend, name);
            }
            Event::SeNamed(name) => {
                let (sounds, backend) = ctx.sounds();
                sounds.play_effect_named(backend, name);
            }
            Event::Hide(place) => {
                if let Some(f) = b.forms.get_mut(place) {
                    f.gone = true;
                }
                if let Some(id) = b.forms.get(place).and_then(|f| f.unit) {
                    ctx.scene().show_unit(id, false);
                }
            }
            Event::WhiteOut(ticks) => ctx.fade().fade_out(0xFF, 0xFF, 0xFF, ticks),
            Event::FadeIn(ticks) => ctx.fade().fade_in_from_current(ticks),
            Event::Look { target, direction } => {
                b.old_view = None;
                if let Some((id, _)) = b.model_camera.take() {
                    scene::remove_unit(ctx, id);
                }
                b.camera.look(target, direction, 1.0);
            }
            Event::LookFrom { target, direction, distance } => {
                b.old_view = None;
                b.camera.look(target, direction, distance);
            }
            Event::Split { from, to, copies, demon } => {
                b.forms.swap(from, to);
                for place in copies {
                    b.forms[place] = Form::called(demon, None);
                    let form = &b.forms[place];
                    let form = battle_flow::Form::new(form.visual, form.pos, form.rot, false, None);
                    f.copy_boss(place, form);
                }
                prepare_enemies(ctx, f);
            }
            Event::LineUp { without } => {
                let away = |i: usize| without & 1 << i != 0;
                let absent: Vec<usize> = (0..b.forms.len().min(16)).filter(|&i| away(i)).collect();
                let used: Vec<bool> = absent.iter().map(|&i| std::mem::take(&mut b.forms[i].used)).collect();
                b.enemy_gap = battle_units::line_up_enemies(&mut b.forms, f.setup.encounter, b.enemy_gap);
                for (i, form) in b.forms.iter().enumerate().filter(|(_, form)| form.used && form.enemy) {
                    (f.forms[i].home, f.forms[i].pos) = (form.pos, form.pos);
                }
                for (i, was) in absent.into_iter().zip(used) {
                    b.forms[i].used = was;
                }
            }
            Event::Room { place, size } => {
                for v in [&mut b.forms[place].visual, &mut f.forms[place].visual].into_iter().flatten() {
                    v.size = size;
                }
            }
            Event::PathStarts => {
                scene::load_pack(ctx, merging::PACK, false);
                let (bundle, dir, prefab) = merging::PATH;
                let id = scene::add_unit_model(ctx, bundle, dir, prefab);
                ctx.scene().start_motion(id, 0, 0, 0, 2);
                b.path = Some(id);
                let (item, _) = merging::EFFECT;
                match ctx.scene().pack_item(merging::PACK, item) {
                    Some(d) => {
                        let name = format!("{}/{item}", merging::PACK);
                        b.path_light = Some(ctx.scene().add_script_effect(&name, d, [0.0; 4]));
                    }
                    None => log::error!("the light of a merging scene is missing"),
                }
            }
            Event::PathEnds => {
                f.path_points = None;
                if let Some(id) = b.path.take() {
                    scene::remove_unit(ctx, id);
                }
            }
            Event::PathLight => {
                if let Some(n) = b.path_light {
                    ctx.scene().start_script_effect(n, merging::EFFECT.1, 1.0);
                }
            }
            Event::PathGone => {
                if let Some(n) = b.path_light.take() {
                    ctx.scene().remove_effect_object(n);
                }
            }
            Event::Shake { ticks, range } => ctx.scene().quake.set(ticks, range),
            Event::Chains(next) => {
                log::info!("battle: encounter {} follows", next.encounter);
                let table = b.call.encounter & 0xFF << 24;
                b.call.encounter = table | next.entry << 16 | next.encounter;
                for form in b.forms.iter_mut().filter(|f| f.enemy) {
                    *form = Form::default();
                }
                (b.wave, b.start_state) = (Some(Wave::Comes), 0);
                (b.phase, b.step) = (2, 0);
            }
            Event::Follows(encounter) => {
                for form in b.forms.iter_mut().filter(|f| f.enemy) {
                    *form = Form::default();
                }
                for (i, form) in battle_units::enemies(encounter) {
                    b.forms[i] = Form { load: Load::Asked, ..form };
                }
                b.enemy_gap = battle_units::line_up_enemies(&mut b.forms, f.setup.encounter, b.enemy_gap);
                for (i, form) in b.forms.iter().enumerate().filter(|(_, f)| f.used && f.enemy) {
                    let unit = battle_flow::enemy_unit(ctx.global(), form.demon);
                    f.follows(i, unit, battle_flow::Form::new(form.visual, form.pos, form.rot, false, None));
                }
                prepare_enemies(ctx, f);
            }
            Event::SplitOver => {
                f.players_next = ctx.global().flag(PLAYERS_NEXT_FLAG);
            }
            Event::MoveIn(place) => {
                b.old_view = None;
                b.camera.move_in(place);
            }
            Event::PackLoads(event) => {
                scene::load_pack(ctx, event, false);
                ctx.sounds().0.load_effects(&format!("e{event:03}"));
            }
            Event::ModelCamera(model) => {
                if let Some((id, _)) = b.model_camera.take() {
                    scene::remove_unit(ctx, id);
                }
                if let Some((event, prefab, points)) = model {
                    let bundle = format!("e{event:03}");
                    let id =
                        scene::add_unit_model(ctx, &bundle, &format!("dds3data/event_pb/{bundle}"), prefab);
                    ctx.scene().start_motion(id, 0, 0, 0, 2);
                    b.model_camera = Some((id, points));
                }
            }
            Event::Becomes { place, demon, encounter } => {
                if let Some(id) = b.forms[place].unit.take() {
                    scene::remove_unit(ctx, id);
                }
                b.forms[place] = Form { called: false, ..Form::called(demon, None) };
                b.enemy_gap = battle_units::line_up_enemies(&mut b.forms, encounter, b.enemy_gap);
                let form = &b.forms[place];
                let unit = battle_flow::enemy_unit(ctx.global(), demon);
                f.follows(place, unit, battle_flow::Form::new(form.visual, form.pos, form.rot, false, None));
                prepare_enemies(ctx, f);
            }
            Event::Appears { place, demon } => {
                let last = &b.forms[place];
                let pos = last.pos;
                if let Some(id) = b.forms[place].unit.take() {
                    scene::remove_unit(ctx, id);
                }
                b.forms[place] = Form { pos, hidden: true, ..Form::called(demon, None) };
                let form = &b.forms[place];
                let form = battle_flow::Form::new(form.visual, form.pos, form.rot, false, None);
                let unit = battle_flow::enemy_unit(ctx.global(), demon);
                f.appears(place, unit, form);
                prepare_enemies(ctx, f);
            }
            Event::EnemiesLineUp => {
                for form in b.forms.iter_mut().filter(|f| f.gone) {
                    form.used = false;
                }
                b.enemy_gap = battle_units::line_up_enemies(&mut b.forms, f.setup.encounter, b.enemy_gap);
                let there = |form: &Form| form.used && form.enemy;
                let spots: Vec<_> =
                    (0..b.forms.len()).filter(|&i| there(&b.forms[i])).map(|i| (i, b.forms[i].pos)).collect();
                f.stand_at(&spots);
            }
            Event::EffectsEnd { event, items, ticks } => b.playground.end_items(event, items, ticks),
            Event::TurnsToFly(place) => {
                let form = &mut b.forms[place];
                (form.demon, form.load, form.called) = (battle_flow::FLY_DEMON, Load::Asked, true);
                (form.pos, form.rot) = (f.forms[place].pos, f.forms[place].rot);
                if let Some(id) = form.unit.take() {
                    scene::remove_unit(ctx, id);
                }
            }
            Event::Resized(place) => {
                let form = &mut b.forms[place];
                form.visual = Some(battle_flow::FLY_FIGURE);
                if let Some(u) = form.unit.and_then(|id| ctx.scene().unit_mut(id)) {
                    u.place.scale = [battle_flow::FLY_FIGURE.scale; 3];
                }
            }
            Event::MusicOf(encounter) => {
                b.music = music_name(encounter_music(encounter), ctx.global().battle_music);
                if let Some(name) = &b.music {
                    let (sounds, backend) = ctx.sounds();
                    sounds.play_music_named(backend, name);
                }
            }
            Event::Moon(age) => ctx.global().moon.set_age(age),
            Event::FullMoon => ctx.global().moon.set_age(FULL_MOON_AGE),
            Event::ShowEnemies => {
                for form in b.forms.iter().filter(|f| f.used && !f.gone) {
                    if let Some(id) = form.unit {
                        ctx.scene().show_unit(id, form.enemy);
                    }
                }
            }
            Event::ShowOnly(place) => {
                for (i, form) in b.forms.iter().enumerate() {
                    if let Some(id) = form.unit.filter(|_| form.used && !form.gone) {
                        ctx.scene().show_unit(id, i == place);
                    }
                }
            }
            Event::MusicFade => {
                fade_music(ctx, b.music.as_deref());
            }
            Event::Stored { stock, unit } => {
                if let Some(u) = ctx.global().party.get_mut(stock) {
                    *u = unit;
                }
            }
            Event::Results => {
                let g = ctx.global();
                store_party(g, f);
                b.stored = true;
                b.results = Some(Results::new(g, f.rewards, f.setup.encounter));
                battle_rewards::record_rush(g, f.setup.encounter, f.icons_used);
                ctx.load_more_text("battle", "MISCACTION");
                ctx.load_more_text(MESSAGES.0, MESSAGES.1);
            }
            // The next shot sets the camera and the units shown.
            Event::ViewBack => b.old_view = None,
            Event::Show { place, shown } => {
                if let Some(id) = b.forms.get(place).filter(|f| f.used && !f.gone).and_then(|f| f.unit) {
                    ctx.scene().show_unit(id, shown);
                }
            }
            Event::SkillStart(skill) => {
                b.skill_on = true;
                b.tint.start_skill(b.call.stage(), skill);
                b.playground.lights_on();
            }
            Event::SkillEnd => {
                b.skill_on = false;
                b.tint.end();
                b.playground.lights_off();
            }
            Event::EncounterReset => crate::encounter::reset(ctx.global()),
            Event::Effect { what, place, ticks, user, on_enemies, target } => {
                // Where the turns have put everyone.
                let forms = standing(&b.forms, f);
                b.playground.start(ctx, &forms, what, (place, ticks), (user, on_enemies, target));
                if let battle_flow::Effect::Skill { skill, on_target: false } = what
                    && GUEST_CAMERAS.iter().any(|c| c.skill == skill)
                    && !forms[user].enemy
                {
                    b.guest_camera = Some(GuestCameras { skill, user, ticks: 0, running: None });
                }
            }
            Event::Joins(demon) => {
                let g = ctx.global();
                if crate::party::add_demon(g, demon.into(), false).is_some() {
                    log::info!("battle: demon {demon} joins the party");
                }
            }
            Event::MusicQuiet(quiet) => ctx.sounds().0.set_music_quiet(quiet),
            Event::ItemUsed(n) => ctx.global().add_item(n, -1),
            Event::Macca(n) => {
                let g = ctx.global();
                g.macca = (g.macca + n).clamp(0, MOST_MACCA);
            }
            Event::Call { place, demon, stock } => {
                let enemy = stock.is_none();
                // Those that left make room, and everyone moves up.
                for form in b.forms.iter_mut().filter(|f| f.gone) {
                    form.used = false;
                }
                b.forms[place] = Form::called(demon, stock);
                if enemy {
                    b.enemy_gap = battle_units::line_up_enemies(&mut b.forms, f.setup.encounter, b.enemy_gap);
                } else {
                    battle_units::line_up(&mut b.forms, false, 0.0);
                }
                let spots: Vec<_> = (0..b.forms.len())
                    .filter(|&i| b.forms[i].used && b.forms[i].enemy == enemy)
                    .map(|i| (i, b.forms[i].pos))
                    .collect();
                let form = &b.forms[place];
                let form = battle_flow::Form::new(form.visual, form.pos, form.rot, !enemy, stock);
                let g = ctx.global();
                let unit = match stock.and_then(|k| g.party.get_mut(k)) {
                    Some(u) => {
                        u.flag |= IN_BATTLE;
                        u.clone()
                    }
                    None => battle_flow::enemy_unit(g, demon),
                };
                f.join(place, unit, form, &spots);
                prepare_enemies(ctx, f);
            }
        }
    }
    // The units where the turns put them, and their colour once effects have touched it.
    for (i, form) in f.forms.iter().enumerate() {
        let Some(id) = b.forms.get(i).and_then(|bf| bf.unit) else { continue };
        let entering = b.forms[i].fading.is_some();
        if let Some(u) = ctx.scene().unit_mut(id) {
            if f.places[i].flag & 1 != 0 {
                u.place.pos = [form.pos[0] + form.shake_x + form.aside_x, form.pos[1], form.pos[2]];
                u.place.rot = form.rot;
            }
            if form.tinted && !entering {
                if !b.playground.colors(i) {
                    u.color = Some([f32::from(form.colour) / 128.0; 3]);
                }
                u.ripple = form.ripple;
                u.transparency = (form.alpha < 128).then_some(f32::from(form.alpha) / 128.0);
            }
        }
    }
    if !f.done {
        return false;
    }
    if !b.stored {
        store_party(ctx.global(), f);
    }
    // A hero who fell stands up again, whatever comes next.
    if let Some(hero) = ctx.global().party.first_mut().filter(|u| u.hp == 0 || u.bad_status == DEAD) {
        (hero.flag, hero.bad_status) = (HERO_FLAGS, 0);
        (hero.hp, hero.mp) = (hero.max_hp, hero.max_mp);
    }
    b.lost =
        matches!(b.fight.as_ref().map(|f| f.end), Some(battle_flow::HERO_FELL | battle_flow::ALL_UNABLE))
            && !ctx.global().flag(GOES_ON_FLAG);
    log::info!("battle: over{}", if b.lost { ": game over" } else { ", back to the field" });
    true
}

/// The forms where the turns have put them.
fn standing(forms: &[Form], f: &Fight) -> Vec<Form> {
    let mut out = forms.to_vec();
    for (o, now) in out.iter_mut().zip(&f.forms).filter(|(o, _)| o.used && !o.gone) {
        (o.pos, o.rot) = (now.pos, now.rot);
    }
    out
}

/// The party's units as the battle leaves them.
fn store_party(g: &mut crate::global::GlobalWork, f: &Fight) {
    for (k, u) in f.party_units() {
        if let Some(slot) = g.party.get_mut(k) {
            *slot = u;
        }
    }
}

/// The kind of music encounter `encounter` has.
fn encounter_music(encounter: i32) -> usize {
    let row = usize::try_from(encounter).ok().and_then(|i| ENCOUNTERS.get(i));
    row.map_or(1, |e| usize::from(e.music.max(1)))
}

fn fade_music<C: EventHost>(ctx: &mut C, name: Option<&str>) {
    if let Some(name) = name {
        let (sounds, backend) = ctx.sounds();
        let n = sounds.music_number(name);
        sounds.fade_out_music_number(backend, n);
    }
}

/// One tick of the results screen. At its end what was won is handed out; whether that is now.
fn count_results<C: EventHost>(ctx: &mut C, r: &mut Results, forms: &[Form]) -> bool {
    let party = ctx.global().party.clone();
    let mut asks = Vec::new();
    r.tick(&party, &|button, context, check| ctx.name_pad(button, context, check), &mut asks);
    let mut over = false;
    for a in asks {
        match a {
            Ask::Se(n) => {
                let (sounds, backend) = ctx.sounds();
                sounds.play_effect(backend, n);
            }
            Ask::Black => ctx.fade().fade_out(0, 0, 0, 0),
            Ask::FadeIn(ticks) => ctx.fade().fade_in_from_current(ticks),
            Ask::FadeOut(ticks) => ctx.fade().fade_out(0, 0, 0, ticks),
            Ask::Clear => {
                for id in forms.iter().filter_map(|f| f.unit) {
                    ctx.scene().show_unit(id, false);
                }
            }
            Ask::Over => over = true,
        }
    }
    if over {
        let g = ctx.global();
        r.give(g);
        let (exp, macca) = r.exp_and_macca();
        log::info!("battle: won {exp} experience, {macca} macca, items {:?}", r.rewards.items);
        if battle_rewards::levels_wait(g) {
            log::debug!("battle: level ups wait");
        }
    }
    over
}

/// The results screen as it is this tick.
fn results_screen<C: EventHost>(ctx: &mut C, r: &Results) -> battle_panel::ResultsScreen {
    let (exp, macca) = r.exp_and_macca();
    let items = if r.items_shown { r.items() } else { Vec::new() };
    let items = items.into_iter().map(|(i, n)| (item_name(ctx, i.into()), n)).collect();
    let mut rows = Vec::new();
    for row in &r.rows {
        let unit = ctx.global().party[row.unit].clone();
        rows.push((row.clone(), unit_name(ctx, &unit)));
    }
    battle_panel::ResultsScreen { exp, macca, items, rows }
}

fn prepare<C: EventHost>(ctx: &mut C, b: &mut Battle) {
    match b.prepare {
        Prepare::Start => {
            b.stage = Stage::Asked;
            b.skill_on = true;
            b.tint.start(b.call.stage());
            b.playground.lights_on();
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
                    // (The port loads a scene's pack as the scene needs it: building the stage would drop it.)
                    let ported = [
                        merging::PACK,
                        battle_flow::calling::PACK,
                        battle_flow::parts::APART_PACK,
                        battle_flow::parts::BACK_PACK,
                    ]
                    .contains(&pack)
                        || battle_flow::changing::SCENES.iter().any(|s| s.pack == pack)
                        || crate::battle_events::SCENES.iter().any(|s| s.pack.is_some_and(|p| p.0 == pack));
                    if !ported {
                        log::warn!("battle event pack e{pack:03} is not ported");
                    }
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
            b.stage_camera = Some(load_stage(ctx, field, area));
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
            // The party takes its places.
            b.forms = vec![Form::default(); battle_units::FORMS];
            for (i, f) in battle_units::party(ctx.global()).into_iter().enumerate() {
                b.forms[i] = f;
            }
            battle_units::line_up(&mut b.forms, false, 0.0);
            // Without an encounter's blur the screen goes black at once (and fades in with the stage).
            if !ctx.scene().effects.encounter.on {
                ctx.fade().fade_out(0, 0, 0, 0);
            }
            first_strike(ctx, b);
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
        // The enemies take their places, then their formation.
        (2, 0) => {
            for (i, f) in battle_units::enemies(b.call.parts().0) {
                b.forms[i] = f;
            }
            b.step = 1;
        }
        (2, 1) => {
            b.enemy_gap = battle_units::line_up_enemies(&mut b.forms, b.call.parts().0, b.enemy_gap);
            b.step = 2;
        }
        // The start camera, and the encounter blur is let go of.
        (2, 2) => {
            b.start_camera = true;
            // The party of an encounter before this one steps out of the picture.
            for id in b.forms.iter().filter(|f| f.used && !f.enemy).filter_map(|f| f.unit) {
                ctx.scene().show_unit(id, false);
            }
            let e = &mut ctx.scene().effects.encounter;
            if !b.call.shows_at_once() && e.on {
                e.fade();
            }
            b.step = 3;
        }
        (2, 3) => {
            (b.intro, b.intro_ticks) = (Some(Intro::Enemies), 0);
            b.step = 4;
        }
        (2, 4) => b.step = 5,
        (2, 5) if b.intro.is_none() => b.phase = 3,
        _ => {}
    }
}

/// One tick of model loading: one unit at a time, in place order.
fn load_units<C: EventHost>(ctx: &mut C, b: &mut Battle) {
    for i in 0..b.forms.len() {
        let busy = b.forms.iter().any(|f| matches!(f.load, Load::Sounds(_) | Load::Model(_)));
        let f = &mut b.forms[i];
        if !f.used {
            continue;
        }
        match f.load {
            // Asked for, while no other is loading: its files.
            Load::Asked if !busy => {
                let demon = f.demon;
                let edition = ctx.global().flag(crate::name_tags::EDITION_FLAG);
                let ticks = unit_sounds::bundle(demon, edition).map_or(0, |key| {
                    let (sounds, _) = ctx.sounds();
                    sounds.load_effects(&key);
                    sounds.effect_count(&key) / unit_sounds::LOADED_A_TICK
                });
                b.forms[i].load = Load::Sounds(ticks);
            }
            // Its sounds, a few a tick.
            Load::Sounds(0) => f.load = Load::Model(0),
            Load::Sounds(n) => f.load = Load::Sounds(n - 1),
            Load::Model(n @ 0..=2) => f.load = Load::Model(n + 1),
            Load::Model(_) => {
                let (demon, pos, rot) = (f.demon, f.pos, f.rot);
                let size = f.visual.map_or(1.0, |v| v.scale);
                let unit = scene::add_model_unit(ctx, DEMON_MODELS, i32::from(demon));
                if let Some(u) = unit.and_then(|id| ctx.scene().unit_mut(id)) {
                    (u.place.pos, u.place.rot, u.place.scale) = (pos, rot, [size; 3]);
                    if b.stands_back && !b.forms[i].enemy {
                        u.place.pos[2] -= battle_camera::STEPS_BACK;
                    }
                }
                if let Some(id) = unit {
                    ctx.scene().show_unit(id, false);
                }
                let f = &mut b.forms[i];
                (f.unit, f.load) = (unit, Load::Waiting);
            }
            _ => {}
        }
        // Its entrance, once let in: shown (or kept hidden). (The original asks for a random number below 0 here,
        // which draws nothing.)
        let f = &mut b.forms[i];
        if f.load == Load::Waiting && !f.held {
            f.load = Load::In;
            let (unit, hidden) = (f.unit, f.hidden);
            if let Some(id) = unit.filter(|_| !hidden) {
                ctx.scene().show_unit(id, true);
                // One called during the battle fades in by the battle's own effects.
                b.forms[i].fading = (!b.forms[i].called).then_some(0);
            }
        }
    }
}

/// The shadows of both sides, and which units cast one.
fn shadows<C: EventHost>(ctx: &mut C, b: &mut Battle) {
    if b.phase < 2 {
        return;
    }
    let forms = b.fight.as_ref().map_or_else(|| b.forms.clone(), |f| standing(&b.forms, f));
    let mut units = Vec::new();
    for (i, f) in forms.iter().enumerate().filter(|(_, f)| f.used && !f.gone) {
        let (Some(id), Some(v)) = (f.unit, f.visual) else { continue };
        let at = point(ctx, f, POINT_MIDDLE)
            .unwrap_or_else(|| middle(f.pos, f.rot, v.center.map(|c| c * v.scale)));
        let hides = battle_flow::hides_shadow(b.call.parts().0, ctx.global().moon.age, b.fight.as_ref(), i);
        let scene = ctx.scene();
        let motion = scene.motion_of(id);
        let Some(u) = scene.units.iter().find(|u| u.id == id) else { continue };
        let faint = u.transparency.is_some_and(|a| a < FAINT) && !NEVER_FAINT.contains(&f.demon);
        let casts = match f.enemy {
            _ if faint || hides || !battle_shadows::casts(f.demon) => Casts::Nothing,
            true => Casts::Second,
            false => Casts::First,
        };
        let dir = u.light.map_or_else(|| scene.unit_lighting(u, at).dir, |l| l.dir);
        if u.shown && !hides {
            units.push(battle_shadows::Caster {
                enemy: f.enemy,
                demon: f.demon,
                motion,
                middle: at,
                room: v.size,
                height: v.height,
                scale: v.scale,
                lit: [dir[0], dir[2]],
            });
        }
        if let Some(u) = scene.unit_mut(id) {
            u.casts = casts;
        }
    }
    let c = &b.camera;
    let view = battle_shadows::View { eye: c.eye(), target: c.target, fovy: c.fovy };
    let now = b.shadows.tick(b.call.stage(), &view, &units, b.skill_on);
    ctx.scene().battle_shadows = Some(now);
}

/// One tick of the units' entrance fades.
fn fade_units<C: EventHost>(ctx: &mut C, b: &mut Battle) {
    for f in &mut b.forms {
        let (Some(a), Some(id)) = (f.fading, f.unit) else { continue };
        let (alpha, color) = battle_units::entrance(a);
        if let Some(u) = ctx.scene().unit_mut(id) {
            u.transparency = alpha;
            u.color = Some([f32::from(color) / 128.0; 3]);
        }
        f.fading = (color < 128).then_some(a + 1);
    }
}

/// Ask for the models of one side's units: held back until let in, and entering hidden.
fn ask_models(b: &mut Battle, enemy: bool, held: bool, hidden: bool) {
    for f in b.forms.iter_mut().filter(|f| f.used && f.enemy == enemy && f.load == Load::None) {
        (f.load, f.held, f.hidden) = (Load::Asked, held, hidden);
    }
}

fn loaded(b: &Battle, enemy: bool) -> bool {
    b.forms.iter().filter(|f| f.used && f.enemy == enemy).all(|f| matches!(f.load, Load::Waiting | Load::In))
}

/// A unit this see-through casts no shadow, but for three demons.
const FAINT: f32 = 0.5;
const NEVER_FAINT: [u16; 3] = [0x20, 0x4C, 0x53];

/// The model kind of demons (as scripts show them).
const DEMON_MODELS: i32 = 1;
/// Ticks between enemies coming in.
const LET_IN_EVERY: u32 = 8;

/// One tick of the intro.
fn intro<C: EventHost>(ctx: &mut C, b: &mut Battle) {
    let Some(step) = b.intro else { return };
    let at_once = b.call.shows_at_once();
    match step {
        Intro::Enemies => {
            b.tint.start(b.call.stage());
            b.playground.lights_on();
            ask_models(b, true, true, false);
            b.intro = Some(Intro::WaitEnemies);
        }
        Intro::WaitEnemies => {
            if loaded(b, true) {
                // The party comes hidden, but for a back attack.
                let back = b.start_state & battle_flow::BACK_ATTACK != 0;
                ask_models(b, false, !back, false);
                b.intro = Some(Intro::LetIn);
            }
        }
        Intro::LetIn => {
            if at_once {
                // All at once, without their entrance, and the screen with them.
                for f in b.forms.iter_mut().filter(|f| f.used && f.enemy) {
                    (f.held, f.load) = (false, Load::In);
                    if let Some(id) = f.unit {
                        ctx.scene().show_unit(id, true);
                    }
                }
                ctx.fade().fade_in(0, 0, 0, 0);
                let e = &mut ctx.scene().effects.encounter;
                if e.on {
                    e.fade();
                }
                b.intro = Some(Intro::Party);
            } else if b.intro_ticks.is_multiple_of(LET_IN_EVERY) {
                let next = b.forms.iter().position(|f| f.used && f.enemy && f.held);
                match next {
                    Some(place) => {
                        let f = &mut b.forms[place];
                        f.held = false;
                        log::debug!("battle: demon {} comes in", f.demon);
                        let (sounds, backend) = ctx.sounds();
                        sounds.play_effect(backend, ARRIVAL_SOUND);
                        let forms = b.forms.clone();
                        let what = battle_flow::Effect::Own(ARRIVAL);
                        b.playground.start(ctx, &forms, what, (place, 0), (place, true, place));
                    }
                    None => b.intro = Some(Intro::Party),
                }
            }
        }
        Intro::Party => {
            if b.start_state & battle_flow::BACK_ATTACK != 0 {
                ctx.load_more_text(MESSAGES.0, MESSAGES.1);
                b.notice.show(battle_panel::Label::Message(
                    battle_flow::SAYS_BEHIND,
                    battle_panel::About::Nothing,
                ));
            }
            b.intro = Some(Intro::WaitParty);
        }
        Intro::WaitParty => {
            if loaded(b, false) {
                for f in b.forms.iter_mut().filter(|f| f.used && !f.enemy && f.held) {
                    (f.held, f.hidden) = (false, true);
                }
                b.intro = Some(Intro::End);
            }
        }
        Intro::End => {
            let all = b
                .forms
                .iter()
                .filter(|f| f.used)
                .all(|f| f.unit.is_some() && !f.fading.is_some_and(battle_units::alpha_fading));
            if all && b.camera.start_done() {
                b.skill_on = false;
                b.tint.end();
                b.playground.lights_off();
                b.intro = None;
            }
        }
    }
    b.intro_ticks += 1;
    b.notice.tick();
}

/// The point close-ups of a demon look at, if known: its bone and where it is from there.
fn mark(demon: u16) -> Option<(&'static str, [f32; 3])> {
    let close = |m: &&(u16, u8, &str, [f32; 3])| (m.0, m.1) == (demon, POINT_CLOSE_UP);
    crate::mark_points::POINTS.iter().find(close).map(|&(.., bone, at)| (bone, at))
}

/// A unit's middle: its centre turned with it (the other way round, as the original turns it).
pub(crate) fn middle(pos: [f32; 3], [x, y, z, w]: [f32; 4], c: [f32; 4]) -> [f32; 3] {
    [
        pos[0]
            + c[0] * (1.0 - 2.0 * (y * y + z * z))
            + c[1] * 2.0 * (x * y + w * z)
            + c[2] * 2.0 * (x * z - w * y),
        pos[1]
            + c[0] * 2.0 * (x * y - w * z)
            + c[1] * (1.0 - 2.0 * (x * x + z * z))
            + c[2] * 2.0 * (y * z + w * x),
        pos[2]
            + c[0] * 2.0 * (x * z + w * y)
            + c[1] * 2.0 * (y * z - w * x)
            + c[2] * (1.0 - 2.0 * (x * x + y * y)),
    ]
}

/// One side's units as the camera sees them.
fn seen(forms: &[Form], enemy: bool) -> Vec<Seen> {
    forms
        .iter()
        .filter(|f| f.used && f.enemy == enemy)
        .filter_map(|f| {
            let v = f.visual?;
            Some(Seen {
                pos: f.pos,
                center: middle([0.0; 3], f.rot, v.center),
                r: v.size,
                h: v.height,
                scl: v.scale,
            })
        })
        .collect()
}

/// One tick of the camera: the start camera once asked for, and the pose given to the stage's camera.
fn camera<C: EventHost>(ctx: &mut C, b: &mut Battle) {
    if std::mem::take(&mut b.start_camera) {
        let enemies = seen(&b.forms, true);
        if b.start_state & battle_flow::BACK_ATTACK == 0 {
            b.camera.start(&enemies, b.enemy_gap);
        } else {
            b.stands_back = battle_camera::steps_back(&enemies, &seen(&b.forms, false));
            let mut party = seen(&b.forms, false);
            for p in party.iter_mut().filter(|_| b.stands_back) {
                p.pos[2] -= battle_camera::STEPS_BACK;
            }
            b.camera.start_back(&enemies, &party, b.enemy_gap);
        }
    }
    let loaded = b.forms.iter().filter(|f| f.used && f.enemy).all(|f| f.unit.is_some());
    b.camera.tick(loaded);
    if let Some(form) = b.camera.close_place().and_then(|p| b.forms.get(p)).filter(|f| f.used && !f.gone)
        && let Some(v) = form.visual
    {
        // The point on its body, or its middle.
        let point = point(ctx, form, POINT_CLOSE_UP);
        let point = point.unwrap_or_else(|| middle(form.pos, form.rot, v.center.map(|c| c * v.scale)));
        b.camera.close_tick(point, v.one_shot * v.scale);
    }
    let Some(id) = b.stage_camera else { return };
    let (eye, rot, fovy) = (b.camera.eye(), scene::looking(b.camera.direction), b.camera.fovy);
    let scene = ctx.scene();
    scene.set_camera_pos(id, eye);
    scene.set_camera_rot(id, rot);
    scene.select_camera_fovy(id, fovy);
}

/// Build the stage: the area's scene, the fixed camera, and the battle sky's filter, fog and lights.
fn load_stage<C: EventHost>(ctx: &mut C, field: i32, area: i32) -> i32 {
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
    // The battle's camera, set up where the original first puts it; the battle's camera work moves it the same tick.
    let camera = scene.create_camera();
    scene.set_camera_pos(camera, STAGE_CAMERA);
    scene.select_camera_fovy(camera, STAGE_FOVY);
    battle_sky(ctx, sky);
    camera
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
    // The usual stage's row stands past the others: its alpha is the table's last.
    let (alpha, share) = usize::try_from(row)
        .ok()
        .filter(|&r| r < SKY_ALPHA_ROWS)
        .map_or(BATTLE_SKY_ALPHA[SKY_ALPHA_ROWS], |r| BATTLE_SKY_ALPHA[r]);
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
    fn encounters_lead_on() {
        // By the entry of the pack's rate table, more often with Riberama.
        let call = Call { pack: 1, encounter: 10 };
        let next = |encounter, entry, chance| Some(battle_flow::Chain { encounter, entry, chance });
        assert_eq!(call.chain(false), next(4, 2, Some(15)));
        assert_eq!(call.chain(true), next(4, 2, Some(75)));
        // One always does; one of no pack does not.
        assert_eq!(Call { pack: 0, encounter: 307 }.chain(false), next(329, 1, None));
        assert_eq!(Call { pack: 0, encounter: 10 }.chain(true), None);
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
