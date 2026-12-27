//! Level ups after a battle: the hero's points, the magatama's skills and whims, then each demon with the experience:
//! its points, skills, a skill turning into another, a gift, and changing into another demon.
//!
//! Not ported: the pictures and effects of the magatama's whims, the scene of a
//! demon changing (it changes without it), and achievements.

use crate::battle_panel::{Gauge, status_sign};
use crate::battle_rewards;
use crate::event::EventHost;
use crate::global::{GlobalWork, Unit};
use crate::input::Check;
use crate::level_poses::{POSES, REACTIONS};
use crate::level_rules::{
    self as rules, CHANGED_SKILL, Change, HERO, IN_USE, RAISED, SKILLS, STAT_MOST, Turn,
};
use crate::level_tables::{BENTS, MAGATAMA};
use crate::message::Notice;
use crate::party;
use crate::process::{ProcessFn, ProcessId, Scheduler};
use crate::scene;
use crate::sequence::{self, CallData, SequenceHooks};

pub const SEQUENCE: i32 = 15;
const PROCESS: &str = "result2_update";
const PRIORITY: u32 = 0x38E;

const FADE: u16 = 15;
const MUSIC: &str = "LEVELUP_BGM00_L_";
const SE_SKILL: &str = "LEVELUP_SE02";
const SE_HEALED: i32 = 0x10;
const SE_GIFT: i32 = 0x19;
const SE_MOVED: &str = "COMSE_SE00";
const SE_CHOSEN: &str = "COMSE_SE08";
const SE_BACK: &str = "COMSE_SE0A";
const SE_REFUSED: &str = "COMSE_SE0D";
/// Ticks a skill flashes before its message.
const FLASH: i32 = 30;

/// The screen's messages and texts.
const MESSAGES: (&str, &str) = ("battle", "dds3data/result2/mes_data.bmd.bytes");
const TEXTS: [&str; 5] = ["RESULT2_MES_DATA", "DATSKILLHELP", "BIRTH", "CAMP", "GIFT"];
const GIFT_TEXTS_SECOND: &str = "GIFTD";
const SECOND_EDITION: i32 = 0xE80;
const YES_NO: i32 = 0x2B;
const M_POINTS: i32 = 0;
const M_ALL_FULL: i32 = 1;
const M_POINTS_DONE: i32 = 2;
const M_GAINED: [i32; 3] = [3, 4, 5];
const M_SKILL: i32 = 6;
const M_TOO_MANY: i32 = 7;
const M_DROP: i32 = 8;
const M_DROPPED: [i32; 2] = [9, 10];
const M_TURN: i32 = 0xD;
const M_TURN_NO: i32 = 0xE;
const M_TURNED: [i32; 3] = [0xF, 0x10, 0x11];
const M_SIGNS: i32 = 0x12;
const M_CHANGE: i32 = 0x15;
const M_CHANGED: i32 = 0x16;
const M_CHANGE_NO: i32 = 0x17;
const M_GIFT: i32 = 0x18;
const M_GIFT_TAKE: i32 = 0x19;
const M_GIFT_TAKEN: i32 = 0x1A;
const M_GIFT_NO: i32 = 0x1B;
const M_WHIM: i32 = 0x1C;
const M_WHIM_NO: i32 = 0x1D;
const M_WHIM_STAT: i32 = 0x1E;
const M_WHIM_SKILL: i32 = 0x1F;
const M_WHIM_ILL: i32 = 0x21;
const M_WHIM_HEALS: i32 = 0x24;
const M_WHIM_NOTHING: i32 = 0x26;
const M_MASTERED: i32 = 0x27;
/// A demon's words with its gift: four for each way of speaking.
const M_WORDS: i32 = 0x2C;
/// Message variables: names of the demon, the item, the stat, its points, a skill, the magatama, and of a changed demon.
const V_DEMON: i32 = 1;
const V_ITEM: i32 = 2;
const V_STAT: i32 = 8;
const V_POINTS: i32 = 9;
const V_SKILL: i32 = 10;
const V_MAGATAMA: i32 = 12;
const V_TURN: [i32; 2] = [15, 16];
const V_CHANGED: [i32; 2] = [17, 18];
/// What the whims that hurt do: poison, numbness, a curse; and the status bits healing leaves.
const ILLS: [u16; 3] = [0x40, 0x100, 0x8000];
pub(crate) const CURSE: u16 = 0x8000;
const STATUS: u16 = 0xFFF;
/// The hero's level skills may turn from.
const TURNS_FROM: u16 = 7;
/// The dearest gift a demon's gift is counted up to.
const MOST_ITEMS: i32 = 99;

/// Colours of the skills' texts.
const TEXT_PLAIN: u8 = 0;
const TEXT_CHOSEN: u8 = 0x15;
const TEXT_NEXT: u8 = 0xE;
/// The models' kind, the camera's distance and field of view (radians), and the light they stand in.
const MODELS: i32 = 6;
const CAMERA_BACK: f32 = -400.0;
const CAMERA_FOVY: f32 = 0.755_19;
pub const LIGHT: [f32; 3] = [1.0; 3];
const LIGHT_DIR: [f32; 3] = [0.96, 0.36, 0.44];
pub const AMBIENT: [f32; 3] = [0.48, 0.45, 0.54];
const FOG_COLOR: [f32; 3] = [0.1; 3];
const FOG: [f32; 4] = [255.0, 255.0, 2000.0, 30000.0];
pub const SOFTEN: (f32, f32) = (0.0, 5.0);
/// Ticks a new model waits before it is shown.
const MODEL_WAITS: u8 = 3;
/// A cursed hero's waiting motion, and the demons whose picture is added to what is behind.
const CURSED_MOTION: i16 = 0x1A;
const ADDED: [u16; 2] = [0x33, 0x57];
/// What demons answer: a level up, a gift taken, a skill changed or left as it is, a gift refused.
const R_LEVEL: usize = 0;
const R_GIFT: usize = 1;
const R_TURNED: usize = 2;
const R_NOT_TURNED: usize = 3;
const R_NO_GIFT: usize = 4;
const HIDDEN_SKILL: &str = "\u{ff1f}";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Points,
    PointsAsk,
    HeroSkill,
    WhimAnswer,
    WhimDone,
    Master,
    NextDemon,
    DemonSkill,
    TurnAnswer,
    Gift,
    GiftAnswer,
    ChangeAnswer,
    Changed,
    Signs,
    Drop,
    DropAsk,
    Leaving,
}

/// A skill lit up in the lists: one held, or the first to come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lit {
    Held(usize),
    Coming,
}

/// A cell of a stat's bar: off, its own, a point just given, the magatama's.
pub const CELL_OFF: i32 = 0;
pub const CELL_OWN: i32 = 1;
pub const CELL_NEW: i32 = 2;
pub const CELL_MAGATAMA: i32 = 3;
const CELL_MAGATAMA_LIT: i32 = 4;
pub const CELLS: usize = STAT_MOST as usize;

/// The screen as it is one tick.
#[derive(Clone, Debug, PartialEq)]
pub struct LevelScreen {
    pub race: String,
    pub name: String,
    pub level: i32,
    pub next: i64,
    pub life: (Gauge, i32),
    pub magic: (Gauge, i32),
    pub sign: i32,
    pub cursed: bool,
    /// The points left to give (none: not shown).
    pub points: Option<i32>,
    pub stat_names: [String; 5],
    /// Per row: the stat, and its bar's cells.
    pub stats: [(i32, [i32; CELLS]); 5],
    pub row: Option<usize>,
    /// The affinities, or a skill's help.
    pub feature: String,
    pub help: Option<String>,
    /// Skills held and to come, with their texts' colours, and the one under the cursor (8: the first to come).
    pub held: Vec<(String, u8)>,
    pub coming: Vec<(String, u8)>,
    pub cursor: Option<usize>,
    pub lit: Option<Lit>,
    /// The unit's model is shown.
    pub model: bool,
    pub extras: Extras,
}

/// What the cathedral adds to the status screen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extras {
    /// Whose stats can be shown, and whose are.
    pub tabs: Vec<String>,
    pub tab: usize,
    /// What is asked instead of them.
    pub title: Option<String>,
    /// The places of inherited skills.
    pub marked: Vec<bool>,
    /// The level is above the hero's.
    pub too_strong: bool,
    /// What the stats gained.
    pub gained: [i32; 6],
    /// The cursor on the skills held.
    pub own: Option<usize>,
    pub picker: Option<Picker>,
}

/// A skill to inherit: its name, its text's colour and what it costs (whether it is life).
pub type PickerRow = (String, u8, Option<(bool, i32)>);

/// The list of skills to inherit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picker {
    pub rows: Vec<PickerRow>,
    pub row: Option<usize>,
    pub more: [bool; 2],
    pub help: Vec<String>,
}

/// The level ups while they run.
#[derive(Clone, Debug, Default)]
struct LevelUp {
    state: State,
    begun: bool,
    notice: Notice,
    /// A message is up; the answer once one is chosen.
    busy: bool,
    answer: Option<i32>,
    /// The next place of the stock to look at, and the unit being raised.
    at: usize,
    unit: usize,
    /// The levels gained that are not used up by skills yet, the level before them, the points to give and left.
    count: i32,
    from: i32,
    most: i32,
    left: i32,
    more: [i32; 6],
    row: usize,
    /// Steps within a state.
    step: usize,
    gained: Vec<(usize, i32)>,
    /// The skills a demon still learns, the one shown, whether there is room, and how many the magatama gave.
    learns: Vec<u16>,
    skill: u16,
    room: bool,
    given: i32,
    flash: i32,
    lit: Option<Lit>,
    cursor: usize,
    whim: usize,
    turn: Option<Turn>,
    item: u8,
    words: i32,
    into: Option<Box<Unit>>,
    /// The demon whose model stands there with its unit, and the ticks before it is shown.
    model: Option<(u16, i32)>,
    model_waits: u8,
}

pub fn hooks<C: EventHost>() -> SequenceHooks<C> {
    SequenceHooks { start: Some(start::<C>), end: Some(end::<C>), check: Some(check::<C>) }
}

/// Go to the level ups, to come back here after.
pub fn call<C: EventHost>(s: &mut Scheduler<C>) {
    sequence::call(s, SEQUENCE, None, 0, true);
}

fn start<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, _back: bool, _: Option<CallData>) -> i32 {
    let gifts = if ctx.global().flag(SECOND_EDITION) { GIFT_TEXTS_SECOND } else { TEXTS[4] };
    for t in TEXTS[..4].iter().chain([&gifts]) {
        ctx.load_more_text("common", t);
    }
    let mut w = LevelUp { at: 1, ..LevelUp::default() };
    match ctx.event_file(MESSAGES.0, MESSAGES.1) {
        Some(data) => ctx.with_messages(|m, _| w.notice.open(data, m)),
        None => log::error!("the level ups' messages are missing"),
    }
    ctx.fade().fade_in(0, 0, 0, FADE);
    play_music(ctx);
    log::info!("level ups");
    s.start(PROCESS, PRIORITY, 1, 1, Some(ProcessFn(run::<C>)), None, Some(Box::new(w)));
    1
}

fn check<C: EventHost>(_: &mut C, s: &mut Scheduler<C>) -> i32 {
    i32::from(s.find_by_priority(PRIORITY as i32).is_none())
}

fn end<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>) -> i32 {
    if let Some(id) = s.find_by_priority(PRIORITY as i32) {
        s.kill(ctx, id, 1);
    }
    ctx.battle_view().show_level_up(None);
    ctx.scene().begin(0);
    0
}

fn play_music<C: EventHost>(ctx: &mut C) {
    let (sounds, backend) = ctx.sounds();
    sounds.stop_music_named(backend, MUSIC);
    sounds.play_music_named(backend, MUSIC);
}

fn se<C: EventHost>(ctx: &mut C, name: &str) {
    let (sounds, backend) = ctx.sounds();
    sounds.play_effect_named(backend, name);
}

fn run<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    let mut w = s.data_mut(id)?.downcast_mut::<LevelUp>()?.clone();
    let fading = ctx.fade().is_fading();
    let mut over = false;
    if !w.begun {
        w.begun = true;
        w.enter(ctx, State::Points);
    } else if w.state == State::Leaving {
        over = !fading;
    } else if !fading {
        w.tick(ctx);
        w.answer = None;
        let now = ctx.with_messages(|m, env| w.notice.update(m, env));
        if w.busy && now.is_some() {
            w.busy = false;
            w.answer = now;
            ctx.with_messages(|m, env| w.notice.close(m, env));
        }
    }
    if over {
        ctx.with_messages(|m, env| w.notice.end(m, env));
        let (sounds, backend) = ctx.sounds();
        let n = sounds.music_number(MUSIC);
        sounds.fade_out_music_number(backend, n);
        s.request_end(id);
    } else {
        w.show_model(ctx);
        let screen = w.screen(ctx);
        ctx.battle_view().show_level_up(Some(&screen));
    }
    if let Some(d) = s.data_mut(id).and_then(|d| d.downcast_mut::<LevelUp>()) {
        *d = w;
    }
    None
}

/// What the player presses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Confirm,
    Cancel,
    /// Up (-1) or down (1), and whether it is just pressed.
    Row(i32, bool),
    /// Left (-1) or right (1).
    Side(i32),
}

fn key<C: EventHost>(ctx: &C) -> Option<Key> {
    let pad = |b, check| ctx.name_pad(b, 0, check);
    if pad(1, Check::Trigger) {
        Some(Key::Confirm)
    } else if pad(3, Check::Trigger) {
        Some(Key::Cancel)
    } else if pad(6, Check::Repeat) {
        Some(Key::Row(-1, pad(6, Check::Trigger)))
    } else if pad(7, Check::Repeat) {
        Some(Key::Row(1, pad(7, Check::Trigger)))
    } else if pad(4, Check::Repeat) {
        Some(Key::Side(-1))
    } else if pad(5, Check::Repeat) {
        Some(Key::Side(1))
    } else {
        None
    }
}

/// Move a cursor over `n` rows: round the ends when just pressed, else stopping there. Whether it moved.
fn step(row: &mut usize, n: usize, by: i32, pressed: bool) -> bool {
    let to = *row as i32 + by;
    if !(0..n as i32).contains(&to) && !pressed {
        return false;
    }
    *row = to.rem_euclid(n as i32) as usize;
    true
}

impl LevelUp {
    /// The model of the unit being raised, in a scene of its own.
    fn show_model<C: EventHost>(&mut self, ctx: &mut C) {
        let u = self.unit(ctx.global());
        let (id, cursed) = (u.id, u.bad_status & CURSE != 0);
        if self.model.is_some_and(|m| m.0 == id) {
            self.model_waits = self.model_waits.saturating_sub(1);
            return;
        }
        let Some(&(motion, pos, turned)) = POSES.get(usize::from(id)) else { return };
        let scene = ctx.scene();
        // (An area's number only keeps the scene on; it has no map.)
        scene.begin_area((0, 0));
        scene.in_screen = Some(ADDED.contains(&id));
        scene.set_light_color(0, LIGHT);
        scene.set_light_dir(0, LIGHT_DIR);
        scene.set_ambient(0, AMBIENT);
        scene.set_fog_color(0, FOG_COLOR);
        scene.set_fog(0, FOG);
        scene.set_soften(0, SOFTEN.0, SOFTEN.1);
        let camera = scene.create_camera();
        scene.set_camera_pos(camera, [0.0, 0.0, CAMERA_BACK - pos[2]]);
        scene.select_camera_fovy(camera, CAMERA_FOVY);
        self.model_waits = MODEL_WAITS;
        let Some(unit) = scene::add_model_unit(ctx, MODELS, id.into()) else {
            log::warn!("demon {id} has no model");
            return;
        };
        if let Some(m) = ctx.scene().unit_mut(unit) {
            (m.place.pos, m.half_turn) = ([pos[0], pos[1], 0.0], false);
            m.place.rot = scene::standing([turned[0], turned[1] + 180.0, turned[2]]);
        }
        let motion = if id == 0 && cursed { CURSED_MOTION } else { motion };
        ctx.scene().start_motion(unit, motion.into(), 0, 0, 1);
        self.model = Some((id, unit));
    }

    /// A demon answers with a motion.
    fn react<C: EventHost>(&mut self, ctx: &mut C, what: usize) {
        self.show_model(ctx);
        let Some((id, unit)) = self.model.filter(|m| m.0 != 0) else { return };
        if let Some(&n) = REACTIONS.get(usize::from(id)).map(|r| &r[what]).filter(|n| **n >= 0) {
            ctx.scene().start_motion(unit, n.into(), 0, 0, 0);
        }
    }

    fn say<C: EventHost>(&mut self, ctx: &mut C, n: i32) {
        ctx.with_messages(|m, env| self.notice.start(n, m, env));
        self.busy = true;
    }

    fn ask<C: EventHost>(&mut self, ctx: &mut C, n: i32) {
        ctx.with_messages(|m, env| self.notice.ask(n, YES_NO, None, m, env));
        self.busy = true;
    }

    fn set<C: EventHost>(&self, ctx: &mut C, n: i32, text: String) {
        ctx.with_messages(|m, _| self.notice.set_variable(n, text, m));
    }

    fn set_skill<C: EventHost>(&self, ctx: &mut C, n: i32, skill: u16) {
        let text = skill_name(ctx, skill);
        self.set(ctx, n, text);
    }

    fn set_magatama<C: EventHost>(&self, ctx: &mut C) {
        let h = ctx.global().magatama_worn;
        let name = ctx.localized(&format!("<HEARTS_L{h:04}>"));
        self.set(ctx, V_MAGATAMA, name);
    }

    fn unit<'a>(&self, g: &'a mut GlobalWork) -> &'a mut Unit {
        &mut g.party[self.unit]
    }

    fn heal_bounds<C: EventHost>(&self, ctx: &mut C) {
        rules::set_most(self.unit(ctx.global()), &self.more, false);
    }

    /// Raise unit `k` to the level it has the experience for, if there is one.
    fn raise(&mut self, g: &mut GlobalWork, k: usize) -> bool {
        let u = &mut g.party[k];
        if u.flag & IN_USE == 0 || !rules::is_due(u) {
            return false;
        }
        let n = rules::levels_due(u);
        self.unit = k;
        (self.from, self.most, self.left) = (u.level.into(), n, n);
        u.level += n as u16;
        // One that changed below its own level learns from there on.
        let passed = if u.flag & RAISED != 0 { self.from - rules::made_at(u) } else { 0 };
        self.count = n + passed;
        self.from -= passed;
        self.more = [0; 6];
        rules::set_most(u, &self.more, false);
        log::info!("level up: unit {k} (demon {}) is at level {}", u.id, u.level);
        true
    }

    /// Enter a state; those with nothing to do go on at once.
    fn enter<C: EventHost>(&mut self, ctx: &mut C, state: State) {
        let mut next = Some(state);
        while let Some(s) = next {
            self.state = s;
            self.step = 0;
            log::debug!("level up: {s:?}");
            next = self.begin(ctx, s);
        }
    }

    fn begin<C: EventHost>(&mut self, ctx: &mut C, state: State) -> Option<State> {
        match state {
            State::Points => {
                if !self.raise(ctx.global(), 0) {
                    return Some(State::NextDemon);
                }
                if rules::full(ctx.global(), 0, &self.more) {
                    self.most = 0;
                    self.say(ctx, M_ALL_FULL);
                } else {
                    self.say(ctx, M_POINTS);
                }
            }
            State::HeroSkill => {
                let skill = (self.given < self.count).then(|| rules::magatama_skill(ctx.global())).flatten();
                let Some(skill) = skill else { return Some(State::WhimAnswer) };
                self.show_skill(ctx, skill);
            }
            State::WhimAnswer => {
                let mut rng = Draw::new(ctx);
                let g = ctx.global();
                let Some(mut whim) = rules::whim(g, &mut rng.0) else {
                    rng.done(ctx);
                    return Some(State::Master);
                };
                self.turn = rules::turn(g, 0, self.count, &mut rng.0);
                if whim == 1 && !matches!(self.turn, Some(Turn::Stronger { .. } | Turn::Another { .. })) {
                    whim = 0;
                }
                rng.done(ctx);
                self.whim = whim;
                log::debug!("level up: the magatama's whim {whim} ({:?})", self.turn);
                self.set_magatama(ctx);
                self.ask(ctx, M_WHIM);
            }
            State::Master => {
                if !rules::to_be_mastered(ctx.global()) {
                    return Some(State::NextDemon);
                }
                self.set_magatama(ctx);
                rules::master(ctx.global());
                self.say(ctx, M_MASTERED);
            }
            State::NextDemon => {
                loop {
                    let g = ctx.global();
                    let Some(&k) = g.stock_list.get(self.at) else {
                        ctx.fade().fade_out(0, 0, 0, FADE);
                        return Some(State::Leaving);
                    };
                    self.at += 1;
                    if let Ok(k) = usize::try_from(k)
                        && k < g.party.len()
                        && g.party[k].flag & HERO == 0
                        && self.raise(g, k)
                    {
                        break;
                    }
                }
                let mut rng = Draw::new(ctx);
                let u = self.unit(ctx.global()).clone();
                self.more = rules::demon_points(&u, self.most, &mut rng.0);
                rng.done(ctx);
                play_music(ctx);
                let name = demon_name(ctx, u.id);
                self.set(ctx, V_DEMON, name);
                self.gained = (0..6).filter(|&i| self.more[i] > 0).map(|i| (i, self.more[i])).collect();
                self.learns = rules::learned(&u, self.from);
                self.learns.reverse();
                self.heal_bounds(ctx);
                self.react(ctx, R_LEVEL);
            }
            State::DemonSkill => {
                self.unit(ctx.global()).flag &= !RAISED;
                loop {
                    let Some(skill) = self.learns.pop() else { return Some(State::TurnAnswer) };
                    if !self.unit(ctx.global()).skills.contains(&skill.into()) {
                        self.show_skill(ctx, skill);
                        break;
                    }
                    self.count -= 1;
                }
            }
            State::TurnAnswer => {
                let mut rng = Draw::new(ctx);
                let g = ctx.global();
                self.turn = None;
                if g.party[0].level >= TURNS_FROM && rng.0.below(4) == 0 {
                    self.turn = rules::turn(g, self.unit, self.count, &mut rng.0);
                }
                rng.done(ctx);
                match self.turn {
                    None => return Some(State::Gift),
                    Some(Turn::Stronger { slot, new } | Turn::Another { slot, new }) => {
                        let old = self.unit(ctx.global()).skills[slot] as u16;
                        for (n, s) in V_TURN.into_iter().zip([old, new]) {
                            self.set_skill(ctx, n, s);
                        }
                    }
                    Some(Turn::Fails) => {}
                }
                self.ask(ctx, M_TURN);
            }
            State::Gift => {
                let mut rng = Draw::new(ctx);
                if rng.0.below(3) != 0 {
                    rng.done(ctx);
                    return Some(State::ChangeAnswer);
                }
                self.item = rules::gift(ctx.global(), &mut rng.0);
                let id = usize::from(self.unit(ctx.global()).id);
                let way = BENTS.get(id).map_or(0, |b| i32::from(b.3));
                self.words = M_WORDS + way * 4 + rng.0.below(4) as i32;
                rng.done(ctx);
                self.say(ctx, M_GIFT);
            }
            State::GiftAnswer => self.ask(ctx, M_GIFT_TAKE),
            State::ChangeAnswer => {
                let mut rng = Draw::new(ctx);
                let change = rules::change(ctx.global(), self.unit, self.from, &mut rng.0);
                rng.done(ctx);
                match change {
                    Some(Change::Into(u)) => {
                        self.into = Some(u);
                        self.ask(ctx, M_CHANGE);
                    }
                    Some(Change::Signs) => return Some(State::Signs),
                    None => return Some(self.finish(ctx)),
                }
            }
            State::Signs => self.say(ctx, M_SIGNS),
            State::Drop => self.cursor = SKILLS,
            State::DropAsk => {
                let skill = self.chosen(ctx.global());
                self.set_skill(ctx, V_SKILL, skill);
                self.ask(ctx, M_DROP);
            }
            State::PointsAsk => self.ask(ctx, M_POINTS_DONE),
            State::WhimDone | State::Changed | State::Leaving => {}
        }
        None
    }

    /// A demon's points become its own; the next one's turn.
    fn finish<C: EventHost>(&mut self, ctx: &mut C) -> State {
        self.add_points(ctx);
        State::NextDemon
    }

    fn add_points<C: EventHost>(&mut self, ctx: &mut C) {
        let more = std::mem::take(&mut self.more);
        let u = self.unit(ctx.global());
        for (s, m) in u.stats.iter_mut().zip(more) {
            *s = (i32::from(*s) + m) as i8;
        }
        self.heal_bounds(ctx);
    }

    fn show_skill<C: EventHost>(&mut self, ctx: &mut C, skill: u16) {
        self.skill = skill;
        self.room = self.unit(ctx.global()).skills.len() < SKILLS;
        self.flash(ctx, Lit::Coming);
    }

    fn flash<C: EventHost>(&mut self, ctx: &mut C, lit: Lit) {
        se(ctx, SE_SKILL);
        (self.flash, self.lit) = (FLASH, Some(lit));
    }

    /// The skill under the cursor.
    fn chosen(&self, g: &GlobalWork) -> u16 {
        g.party[self.unit].skills.get(self.cursor).map_or(self.skill, |&s| s as u16)
    }

    fn tick<C: EventHost>(&mut self, ctx: &mut C) {
        // A skill lights up first; confirming ends that at once.
        if self.flash > 0 {
            self.flash -= 1;
            if self.flash > 0 && !ctx.name_pad(1, 0, Check::Trigger) {
                return;
            }
            self.flash = 0;
            if matches!(self.state, State::HeroSkill | State::DemonSkill) {
                self.set_skill(ctx, V_SKILL, self.skill);
                self.say(ctx, M_SKILL);
            }
            return;
        }
        if self.busy {
            return;
        }
        let yes = self.answer == Some(0);
        match self.state {
            State::Points => self.points(ctx),
            State::PointsAsk => {
                if yes {
                    self.add_points(ctx);
                    self.enter(ctx, State::HeroSkill);
                } else {
                    (self.more, self.left) = ([0; 6], self.most);
                    self.heal_bounds(ctx);
                    self.state = State::Points;
                }
            }
            State::HeroSkill | State::DemonSkill => {
                self.lit = None;
                if !self.room {
                    self.say(ctx, M_TOO_MANY);
                    self.enter(ctx, State::Drop);
                    return;
                }
                if self.state == State::HeroSkill {
                    rules::take_magatama_skill(ctx.global(), self.skill, true);
                    self.given += 1;
                } else {
                    self.count -= 1;
                    rules::learn(self.unit(ctx.global()), self.skill);
                }
                self.heal_bounds(ctx);
                self.enter(ctx, self.state);
            }
            State::WhimAnswer => {
                self.state = State::WhimDone;
                self.answer_whim(ctx, yes);
            }
            State::WhimDone => {
                if self.step == 1 {
                    self.whim_comes(ctx);
                }
                self.lit = None;
                self.enter(ctx, State::Master);
            }
            State::Master => self.enter(ctx, State::NextDemon),
            State::NextDemon => {
                if let Some(&(i, n)) = self.gained.get(self.step) {
                    let name = ctx.localized(&format!("<CAMP_L{:04}>", 26 + i));
                    self.set(ctx, V_STAT, name);
                    self.set(ctx, V_POINTS, n.to_string());
                    self.say(ctx, M_GAINED[if self.step == 0 { 0 } else { 2 }]);
                    self.step += 1;
                } else if self.step == 0 {
                    self.say(ctx, M_GAINED[1]);
                    self.step = 1;
                } else {
                    self.enter(ctx, State::DemonSkill);
                }
            }
            State::TurnAnswer => self.answer_turn(ctx, yes),
            State::Gift => self.enter(ctx, State::GiftAnswer),
            State::GiftAnswer => match self.step {
                0 if yes => {
                    let name = ctx.localized(&format!("<ITEM_L{:04}>", self.item));
                    self.set(ctx, V_ITEM, name);
                    let g = ctx.global();
                    if i32::from(g.items[usize::from(self.item)]) < MOST_ITEMS {
                        g.add_item(self.item.into(), 1);
                    }
                    log::info!("level up: a gift, item {}", self.item);
                    self.say(ctx, self.words);
                    self.react(ctx, R_GIFT);
                    self.step = 1;
                }
                0 => {
                    self.say(ctx, M_GIFT_NO);
                    self.react(ctx, R_NO_GIFT);
                    self.step = 2;
                }
                1 => {
                    let (sounds, backend) = ctx.sounds();
                    sounds.play_effect(backend, SE_GIFT);
                    self.say(ctx, M_GIFT_TAKEN);
                    self.step = 2;
                }
                _ => self.enter(ctx, State::ChangeAnswer),
            },
            State::ChangeAnswer => {
                self.state = State::Changed;
                match self.into.take().filter(|_| yes) {
                    None => self.say(ctx, M_CHANGE_NO),
                    Some(new) => {
                        log::warn!("the scene of a demon changing is not ported: it changes without it");
                        let old = self.unit(ctx.global()).clone();
                        for (n, id) in V_CHANGED.into_iter().zip([old.id, new.id]) {
                            let name = demon_name(ctx, id);
                            self.set(ctx, n, name);
                        }
                        self.more = [0; 6];
                        let u = rules::changed(&old, &new);
                        *self.unit(ctx.global()) = u.clone();
                        party::record(ctx.global(), &u, false);
                        log::info!("level up: demon {} changes into {}", old.id, u.id);
                        self.say(ctx, M_CHANGED);
                    }
                }
            }
            State::Changed | State::Signs => {
                let next = self.finish(ctx);
                self.enter(ctx, next);
            }
            State::Drop => self.choose_skill(ctx),
            State::DropAsk => self.answer_drop(ctx, yes),
            State::Leaving => {}
        }
    }

    /// The hero's points: up and down choose a stat, right gives it one, left takes it back, cancel takes all back.
    fn points<C: EventHost>(&mut self, ctx: &mut C) {
        if self.most == 0 {
            return self.enter(ctx, State::HeroSkill);
        }
        if self.left == 0 || rules::full(ctx.global(), 0, &self.more) {
            self.left = 0;
            return self.enter(ctx, State::PointsAsk);
        }
        let i = rules::ROWS[self.row];
        let sound = match key(ctx) {
            None => return,
            Some(k @ (Key::Confirm | Key::Side(1))) => {
                if rules::base(ctx.global(), 0, i) + self.more[i] < STAT_MOST {
                    self.more[i] += 1;
                    self.left -= 1;
                    if k == Key::Confirm { SE_CHOSEN } else { SE_MOVED }
                } else {
                    SE_REFUSED
                }
            }
            Some(Key::Side(_)) => {
                if self.more[i] > 0 {
                    self.more[i] -= 1;
                    self.left += 1;
                }
                SE_MOVED
            }
            Some(Key::Cancel) => {
                (self.more, self.left) = ([0; 6], self.most);
                SE_BACK
            }
            Some(Key::Row(by, pressed)) => {
                if !step(&mut self.row, rules::ROWS.len(), by, pressed) {
                    return;
                }
                SE_MOVED
            }
        };
        se(ctx, sound);
        self.heal_bounds(ctx);
    }

    /// Which skill to drop: those held in two columns, the new one beside them.
    fn choose_skill<C: EventHost>(&mut self, ctx: &mut C) {
        let new = self.cursor == SKILLS;
        let sound = match key(ctx) {
            Some(Key::Confirm) => {
                se(ctx, SE_CHOSEN);
                return self.enter(ctx, State::DropAsk);
            }
            Some(Key::Row(by, pressed)) if !new => {
                if !step(&mut self.cursor, SKILLS, by, pressed) {
                    return;
                }
                SE_MOVED
            }
            Some(Key::Side(by)) => {
                self.cursor = match (by, self.cursor) {
                    (-1, 0..=3) => SKILLS,
                    (-1, c) => c - 4,
                    (_, c @ 0..=3) => c + 4,
                    (_, 4..=7) => SKILLS,
                    _ => 0,
                };
                SE_MOVED
            }
            _ => return,
        };
        se(ctx, sound);
    }

    fn answer_drop<C: EventHost>(&mut self, ctx: &mut C, yes: bool) {
        let hero = self.unit == 0;
        if self.step == 1 {
            let next = if hero { State::HeroSkill } else { State::DemonSkill };
            return self.enter(ctx, next);
        }
        if !yes {
            self.state = State::Drop;
            return;
        }
        let g = ctx.global();
        if hero {
            rules::take_magatama_skill(g, self.skill, false);
        }
        if self.cursor < SKILLS {
            let u = self.unit(g);
            u.skills.remove(self.cursor);
            rules::learn(u, self.skill);
        }
        self.count -= 1;
        self.heal_bounds(ctx);
        self.say(ctx, M_DROPPED[usize::from(!hero)]);
        self.step = 1;
    }

    fn put_skill<C: EventHost>(&mut self, ctx: &mut C, slot: usize, new: u16) {
        self.unit(ctx.global()).skills[slot] = new.into();
        self.heal_bounds(ctx);
        self.flash(ctx, Lit::Held(slot));
    }

    fn answer_turn<C: EventHost>(&mut self, ctx: &mut C, yes: bool) {
        match self.step {
            0 if yes => {
                let changes = match self.turn {
                    Some(Turn::Stronger { slot, new } | Turn::Another { slot, new }) => Some((slot, new)),
                    _ => None,
                };
                if let Some((slot, new)) = changes {
                    log::info!("level up: skill {slot} turns into {new}");
                    self.put_skill(ctx, slot, new);
                    self.react(ctx, R_TURNED);
                }
                self.step = 1;
            }
            0 => {
                if matches!(self.turn, Some(Turn::Stronger { .. })) {
                    self.unit(ctx.global()).flag &= !CHANGED_SKILL;
                }
                self.say(ctx, M_TURN_NO);
                self.react(ctx, R_NOT_TURNED);
                self.step = 2;
            }
            1 => {
                let n = match self.turn {
                    Some(Turn::Stronger { .. }) => 0,
                    Some(Turn::Another { .. }) => 1,
                    _ => 2,
                };
                self.say(ctx, M_TURNED[n]);
                self.step = 2;
            }
            _ => {
                self.lit = None;
                self.enter(ctx, State::Gift);
            }
        }
    }

    /// The hero takes the magatama's whim, or does not.
    fn answer_whim<C: EventHost>(&mut self, ctx: &mut C, yes: bool) {
        if !yes {
            return self.say(ctx, M_WHIM_NO);
        }
        self.step = 1;
        // The stat a whim raises; with none found it is still the first, as in the original.
        self.row = 0;
        match self.whim {
            0 => {
                let mut rng = Draw::new(ctx);
                let stat = rules::whim_stat(ctx.global(), &mut rng.0);
                rng.done(ctx);
                let Some(i) = stat else { return self.say(ctx, M_WHIM_NOTHING) };
                self.more[i] = 1;
                self.row = i;
                self.heal_bounds(ctx);
                let name = ctx.localized(&format!("<CAMP_L{:04}>", 26 + i));
                self.set(ctx, V_STAT, name);
                self.set(ctx, V_POINTS, "1".into());
                self.say(ctx, M_WHIM_STAT);
            }
            1 => {
                let Some(Turn::Stronger { slot, new } | Turn::Another { slot, new }) = self.turn else {
                    return;
                };
                let another = matches!(self.turn, Some(Turn::Another { .. }));
                let old = ctx.global().party[0].skills[slot] as u16;
                for (n, s) in V_TURN.into_iter().zip([old, new]) {
                    self.set_skill(ctx, n, s);
                }
                let g = ctx.global();
                let h = usize::from(g.magatama_worn);
                if let Some(s) = g.magatama_skills.get_mut(h).and_then(|m| m.get_mut(slot)) {
                    *s = new;
                }
                self.put_skill(ctx, slot, new);
                self.say(ctx, M_WHIM_SKILL + i32::from(another));
            }
            w @ 2..=4 => self.say(ctx, M_WHIM_ILL + w as i32 - 2),
            w @ 5..=6 => {
                let (sounds, backend) = ctx.sounds();
                sounds.play_effect(backend, SE_HEALED);
                self.say(ctx, M_WHIM_HEALS + w as i32 - 5);
            }
            _ => self.say(ctx, M_WHIM_NOTHING),
        }
    }

    /// What the whim does, once its message is gone.
    fn whim_comes<C: EventHost>(&mut self, ctx: &mut C) {
        let g = ctx.global();
        match self.whim {
            0 => {
                self.more = [0; 6];
                g.party[0].stats[self.row] += 1;
                g.party[0].level_stats[self.row] += 1;
                self.row = 0;
            }
            w @ 2..=4 => {
                let (ill, u) = (ILLS[w - 2], &mut g.party[0]);
                u.bad_status = if ill == CURSE { u.bad_status | ill } else { u.bad_status & !STATUS | ill };
            }
            w @ 5..=6 => {
                for (k, u) in g.party.iter_mut().enumerate() {
                    if k == 0 || w == 5 && u.flag & (IN_USE | rules::SUMMONED) == IN_USE | rules::SUMMONED {
                        rules::set_most(u, &[0; 6], true);
                        u.bad_status &= CURSE;
                    }
                }
            }
            _ => {}
        }
        self.heal_bounds(ctx);
    }

    fn screen<C: EventHost>(&self, ctx: &mut C) -> LevelScreen {
        let u = self.unit(ctx.global()).clone();
        let hero = u.flag & HERO != 0;
        let adds = if hero { rules::magatama_adds(ctx.global()) } else { [0; 6] };
        let mastering = self.state == State::Master;
        let stats = std::array::from_fn(|r| {
            let i = rules::ROWS[r];
            let v = (i32::from(u.stats[i]) + self.more[i]).clamp(0, STAT_MOST);
            (v, bar(v, self.more[i], adds[i], mastering))
        });
        let affinity = if hero {
            let h = usize::from(ctx.global().magatama_worn);
            MAGATAMA.get(h).map_or(0, |m| i32::from(m.affinity))
        } else {
            BENTS.get(usize::from(u.id)).map_or(0, |b| i32::from(b.0))
        };
        let choosing = matches!(self.state, State::Drop | State::DropAsk);
        let cursor = choosing.then_some(self.cursor);
        let held = u.skills.iter().enumerate().take(SKILLS);
        let held: Vec<(u16, u8)> = held
            .map(|(i, &s)| (s as u16, if cursor == Some(i) { TEXT_CHOSEN } else { TEXT_PLAIN }))
            .collect();
        let held = held.into_iter().map(|(s, c)| (skill_name(ctx, s), c)).collect();
        let learning = choosing || matches!(self.state, State::HeroSkill | State::DemonSkill);
        let mut coming = rules::to_come(ctx.global(), self.unit, self.count);
        if learning && let Some(i) = coming.iter().position(|&s| s == self.skill) {
            coming.drain(..i);
        }
        let hidden = coming.first().is_some_and(|&s| rules::secret(ctx.global(), s));
        let lit = learning && cursor.is_none_or(|c| c == SKILLS);
        let coming = coming.iter().take(SKILLS).enumerate().map(|(i, &s)| match i {
            0 if !hidden => (skill_name(ctx, s), if lit { TEXT_CHOSEN } else { TEXT_NEXT }),
            _ => (HIDDEN_SKILL.to_string(), TEXT_PLAIN),
        });
        let coming = coming.collect();
        let help = (self.state == State::Drop && !self.busy).then(|| {
            let skill = self.chosen(ctx.global());
            let text = ctx.localized(&format!("<DATSKILLHELP_L{skill:04}>"));
            text.split("<AF_DEL>").next().unwrap_or_default().replace('\n', "")
        });
        let (race, name) = if hero {
            let n = rules::hero_race(ctx.global());
            let race = ctx.localized(&format!("<PLAYERRACE_L{n:04}>"));
            (race, crate::field::variable_text(ctx, crate::field::VARIABLE_NICKNAME, 0))
        } else {
            let race = crate::devil_ai_tables::ENEMY_FORMATS.get(usize::from(u.id)).map_or(0, |f| f.race);
            let race = crate::field::variable_text(ctx, crate::field::VARIABLE_RACE, race.into());
            (race.unwrap_or_default(), Some(demon_name(ctx, u.id)))
        };
        let giving = self.state == State::Points && self.most > 0;
        LevelScreen {
            race,
            name: name.unwrap_or_default(),
            level: u.level.into(),
            next: rules::missing(&u),
            life: (Gauge::new(u.hp.into(), u.max_hp.into()), u.max_hp.into()),
            magic: (Gauge::new(u.mp.into(), u.max_mp.into()), u.max_mp.into()),
            sign: status_sign(u.bad_status & STATUS),
            cursed: u.bad_status & CURSE != 0,
            points: (giving || self.state == State::PointsAsk).then_some(self.left),
            stat_names: std::array::from_fn(|r| ctx.localized(&format!("<CAMP_L{:04}>", 49 + r))),
            stats,
            row: (giving && !self.busy).then_some(self.row),
            feature: ctx.localized(&format!("<AISYO_L{affinity:04}>")),
            help,
            held,
            coming,
            cursor,
            lit: self.lit,
            model: self.model.is_some() && self.model_waits == 0,
            extras: Extras::default(),
        }
    }
}

/// The status screen of one unit, as the camp menu shows it.
#[derive(Clone, Debug, Default)]
pub struct StatusScreen(LevelUp);

impl StatusScreen {
    /// Unit `k` this tick, its model in the scene.
    pub fn show<C: EventHost>(&mut self, ctx: &mut C, k: usize) -> LevelScreen {
        (self.0.unit, self.0.state) = (k, State::Leaving);
        self.0.show_model(ctx);
        self.0.screen(ctx)
    }
}

impl StatusScreen {
    /// As [`Self::show_unit`], with what the cathedral adds.
    pub(crate) fn show_with<C: EventHost>(&mut self, ctx: &mut C, u: &Unit, extras: Extras) -> LevelScreen {
        let mut plain = u.clone();
        for (s, g) in plain.stats.iter_mut().zip(extras.gained) {
            *s = (i32::from(*s) - g) as _;
        }
        self.0.more = extras.gained;
        let mut screen = self.show_unit(ctx, &plain);
        if extras.own.is_some() {
            screen.cursor = extras.own;
        }
        LevelScreen { extras, ..screen }
    }

    /// A unit that isn't of the party this tick, its model in the scene.
    pub fn show_unit<C: EventHost>(&mut self, ctx: &mut C, u: &Unit) -> LevelScreen {
        let k = ctx.global().party.len();
        ctx.global().party.push(u.clone());
        let screen = self.show(ctx, k);
        ctx.global().party.truncate(k);
        screen
    }
}

/// The cells of a stat's bar: its own, the points just given, then the magatama's share (one it takes away is shown
/// past the end).
fn bar(v: i32, new: i32, adds: i32, lit: bool) -> [i32; CELLS] {
    let share = if lit { CELL_MAGATAMA_LIT } else { CELL_MAGATAMA };
    let own = v - new - adds.max(0);
    std::array::from_fn(|c| match c as i32 {
        c if c < own => CELL_OWN,
        c if c < own + new => CELL_NEW,
        c if c < own + new + adds.abs() => share,
        _ => CELL_OFF,
    })
}

pub(crate) fn skill_name<C: EventHost>(ctx: &mut C, skill: u16) -> String {
    crate::field::variable_text(ctx, crate::field::VARIABLE_SKILL, skill.into()).unwrap_or_default()
}

fn demon_name<C: EventHost>(ctx: &mut C, id: u16) -> String {
    crate::field::variable_text(ctx, crate::field::VARIABLE_DEMON, id.into()).unwrap_or_default()
}

/// The game's generator, taken for a few draws and put back.
struct Draw(crate::rng::Rng);

impl Draw {
    fn new<C: EventHost>(ctx: &mut C) -> Self {
        Self(*ctx.generator())
    }

    fn done<C: EventHost>(self, ctx: &mut C) {
        *ctx.generator() = self.0;
    }
}

/// Whether some unit has levels to gain.
pub fn waits(g: &GlobalWork) -> bool {
    battle_rewards::levels_wait(g)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_show_own_new_and_magatama_cells() {
        let count = |b: [i32; CELLS], k| b.iter().filter(|&&c| c == k).count();
        let b = bar(12, 2, 3, false);
        assert_eq!((count(b, CELL_OWN), count(b, CELL_NEW), count(b, CELL_MAGATAMA)), (7, 2, 3));
        let b = bar(5, 0, -1, true);
        assert_eq!((count(b, CELL_OWN), b[5], b[6]), (5, CELL_MAGATAMA_LIT, CELL_OFF));
    }

    #[test]
    fn a_cursor_wraps_only_when_pressed() {
        let mut row = 4;
        assert!(!step(&mut row, 5, 1, false) && row == 4);
        assert!(step(&mut row, 5, 1, true) && row == 0);
        assert!(step(&mut row, 5, -1, true) && row == 4);
    }

    #[test]
    fn a_unit_is_raised_once() {
        let party = vec![Unit { flag: 7, level: 1, hp: 5, exp: 40, stats: [3; 6], ..Unit::default() }];
        let mut g = GlobalWork { party, ..GlobalWork::default() };
        let mut w = LevelUp::default();
        assert!(w.raise(&mut g, 0));
        assert_eq!((g.party[0].level, w.from, w.most, w.count), (3, 1, 2, 2));
        // Life is not filled up.
        assert_eq!((g.party[0].hp, g.party[0].max_hp), (5, 36));
        assert!(!w.raise(&mut g, 0));
    }
}
