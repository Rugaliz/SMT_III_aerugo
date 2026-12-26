//! The cathedral where demons are fused: two of the stock become another, with a sacrifice at a full moon.
//!
//! Not ported: the ritual's own scene (the new demon is there at once), and the mouse.

use crate::camp::{List as Window, Shown};
use crate::camp_rules;
use crate::compendium::{self, Compendium};
use crate::config::Cursor;
use crate::event::EventHost;
use crate::facility::{
    self, Chamber, FusionRow, Keeper, Key, List, NO, Named, Place, PlaceKind, PlaceScreen, Rows, SAID, Se,
    TALK, Visit, se,
};
use crate::field::{VARIABLE_DEMON, VARIABLE_NICKNAME, VARIABLE_RACE, variable_text};
use crate::fusion::{self, FIEND_ITEM, Fused, Way};
use crate::global::{GlobalWork, Unit};
use crate::guide::GuideOp;
use crate::input::Check;
use crate::level_up::{Extras, Picker, StatusScreen, skill_name};
use crate::party;
use crate::process::{ProcessFn, ProcessId, Scheduler};
use crate::rng::Rng;
use crate::sequence::{CallData, SequenceHooks};
use crate::talk_tables::TALKERS;
use crate::trade::join;

pub const SEQUENCE: i32 = 0x1C;
const PROCESS: &str = "combine";
const PRIORITY: u32 = 0x400;
const EVENT: i32 = 0x320;
const BUNDLE: &str = "e800";
const SCRIPT: &str = "dds3data/facility/scr/combine/message.bf.bytes";

/// Procedures of its script. The greetings: the usual, at a full moon, to the cursed.
const GREETINGS: [usize; 3] = [0, 1, 2];
const RECORDS: usize = 3;
const TOO_FEW: usize = 4;
const TOO_STRONG: usize = 5;
const HAVE_IT: usize = 6;
const SACRIFICE: usize = 7;
const SURE: usize = 8;
const ANYTHING_ELSE: usize = 9;
const CHAT: usize = 10;
const GOODBYE: usize = 11;
const BORN: usize = 12;
const TOLD: usize = 13;
const NOBODY: usize = 20;
const NOTHING: usize = 21;

/// Values its scripts read: a sacrifice was made, it went wrong, the item a fiend takes, and of the new demon (or the
/// entry talked about) its voice, number and race.
const V_SACRIFICE: usize = 2;
const V_WRONG: usize = 3;
const V_ITEM: usize = 7;
const V_VOICE: usize = 8;
const V_DEMON: usize = 9;
const V_RACE: usize = 10;

/// The menus' texts, and which entry of each leaves.
const ROOT: std::ops::RangeInclusive<usize> = 3..=6;
const FUSE: usize = 0;
const COMPENDIUM: usize = 1;
const TALKS: usize = 2;
const LEAVE: usize = 3;
const TOPICS: std::ops::RangeInclusive<usize> = 7..=14;
const TOPICS_LEAVE: usize = 7;
const BOOK: std::ops::RangeInclusive<usize> = 15..=17;
const REGISTER: usize = 0;
const READ: usize = 1;
const BOOK_ENTRIES: usize = 3;
const TOPIC_SACRIFICE: usize = 2;
const TOPIC_COMPENDIUM: usize = 5;
const TOPIC_MAGATAMA: usize = 6;

/// Flags: sacrifices are known, the compendium is (either), its magatama was given, and the first fusion was seen.
const F_SACRIFICES: i32 = 0x25;
const F_COMPENDIUM: [i32; 2] = [0x28, 0x8A0];
const F_MAGATAMA: i32 = 0xA3;
const F_SEEN: i32 = 0x915;

const FULL_MOON: i32 = 8;
const CURSE: u16 = 0x8000;
const FALLEN: u16 = 0x800;
const IN_USE: u32 = 1;
/// Units that are not to be fused, and those that can't be chosen.
const AWAY: u32 = 0x10;
const KEPT: u32 = 0x800;
const FIENDS: u8 = 0x26;
const FIRST: usize = 4;
const PLACES: usize = 16;
const LIST_ROWS: usize = 12;
const SKILL_ROWS: usize = 5;
const SKILLS: usize = 8;
/// Two demons whose own music plays at a new moon when only one of them is there.
const SINGERS: [u16; 2] = [0x51, 0x52];
/// Ticks after another unit is shown until the skills can be changed.
const CHANGE_WAITS: i32 = 8;
/// The first one's name comes up from nothing, this much a tick.
pub const FADED: i32 = 0x200;
const FADES: i32 = 0x30;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Step {
    #[default]
    Root,
    /// Choosing the first, the second (1) or the sacrifice (2).
    Choose(usize),
    /// The stats of the one under the cursor there.
    Look(usize),
    Result,
    /// Choosing the skills to inherit, and looking at those it has.
    Skills,
    Own,
    AskSacrifice,
    Confirm,
    Wrong,
    Born,
    Topics,
    Records,
    /// The compendium is open.
    Book,
    /// Something is said; the menu that follows.
    Said(Menu),
    Goodbye,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Menu {
    Root,
    Topics,
    Records,
}

/// Choosing skills: how the demon was before, how many there are to choose, and the ones taken.
#[derive(Clone, Debug, Default)]
struct Choosing {
    before: Fused,
    most: usize,
    at: Window,
    own: usize,
}

#[derive(Clone, Debug, Default)]
struct Cathedral {
    keeper: Keeper,
    music: &'static str,
    step: Step,
    greeted: bool,
    root: Cursor,
    topics: Cursor,
    records: Cursor,
    book: Compendium,
    /// The units that can be fused, and what each pair of them gives: rows of the second, then of the first.
    units: Vec<usize>,
    table: Vec<Vec<Fused>>,
    /// What each gives as the sacrifice.
    with: Vec<Fused>,
    at: [Window; 3],
    /// The places in `units` of those chosen.
    chosen: [Option<usize>; 3],
    legend: bool,
    /// How far the first one's name is from being there (of [`FADED`]).
    fading: i32,
    fused: Fused,
    accident: Option<Unit>,
    skills: Choosing,
    /// The places of the inherited skills are marked: once they were changed, until another unit is looked at.
    marks: bool,
    /// Whose stats are shown (3: the result's), and the wait after a change.
    shown: usize,
    waits: i32,
    aside: bool,
    status: StatusScreen,
}

pub fn hooks<C: EventHost>() -> SequenceHooks<C> {
    SequenceHooks { start: Some(start::<C>), end: Some(end::<C>), check: Some(check::<C>) }
}

fn cursed(g: &GlobalWork) -> bool {
    g.party.first().is_some_and(|h| h.bad_status & CURSE != 0)
}

/// The music by who is there, the hero's curse and the moon.
fn music(g: &GlobalWork) -> &'static str {
    let there = |id| g.party.iter().any(|u| u.flag & IN_USE != 0 && u.id == id);
    match SINGERS.map(|id| g.moon.age == 0 && there(id)) {
        [true, false] => "JYAKYO04_BGM00",
        [false, true] => "JYAKYO05_BGM00",
        _ if cursed(g) => "JYAKYO01_BGM00",
        _ if g.moon.age == FULL_MOON => "JYAKYO03_BGM00",
        _ => "JYAKYO00_BGM00",
    }
}

/// Entering: the call data is the visit.
fn start<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, _back: bool, data: Option<CallData>) -> i32 {
    let visit = data.as_ref().and_then(|d| d.downcast_ref::<Visit>()).copied().unwrap_or_default();
    log::info!("cathedral {}", visit.number);
    let music = music(ctx.global());
    facility::enter(ctx, &Place { event: EVENT, bundle: BUNDLE, music }, visit);
    let appendix = ctx.language_appendix();
    ctx.load_event_bundle(&format!("{BUNDLE}{appendix}"));
    for (bundle, name) in [
        (BUNDLE, "MES_DATA"),
        (BUNDLE, "TALK"),
        ("common", "CAMP"),
        ("common", "BIRTH"),
        ("common", "DATSKILLHELP"),
    ] {
        ctx.load_more_text(bundle, name);
    }
    let w = Cathedral {
        keeper: Keeper::new(ctx, BUNDLE, SCRIPT),
        music,
        shown: 3,
        fading: FADED,
        ..Cathedral::default()
    };
    s.start(PROCESS, PRIORITY, 1, 1, Some(ProcessFn(run::<C>)), None, Some(Box::new(w)));
    1
}

fn check<C: EventHost>(_: &mut C, s: &mut Scheduler<C>) -> i32 {
    i32::from(s.find_by_name(PROCESS).is_none())
}

fn end<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>) -> i32 {
    ctx.field_view().show_camp(None);
    let music = music(ctx.global());
    facility::leave(ctx, s, &Place { event: EVENT, bundle: BUNDLE, music }, PROCESS)
}

fn run<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    let mut w = s.data_mut(id)?.downcast_mut::<Cathedral>()?.clone();
    if w.keeper.closed(ctx) {
        ctx.guide(GuideOp::Off);
        w.keeper.say(ctx, s, None);
        ctx.field_view().show_place(None);
        s.request_end(id);
        return None;
    }
    if w.keeper.shows(ctx) && !w.greeted {
        w.greeted = true;
        w.units = usable(ctx.global());
        let g = ctx.global();
        let how = if cursed(g) { 2 } else { usize::from(g.moon.age == FULL_MOON) };
        w.keeper.say(ctx, s, Some(GREETINGS[how]));
    }
    if w.keeper.open(ctx, s, &Place { event: EVENT, bundle: BUNDLE, music: w.music }) {
        w.tick(ctx, s);
    }
    if w.keeper.shows(ctx) {
        let hint = w.hint();
        w.keeper.hint(ctx, hint);
    }
    let stats = if w.step == Step::Book { w.book.stats(ctx) } else { w.aside.then(|| w.stats(ctx)) };
    if let Some(screen) = stats {
        ctx.field_view().show_place(None);
        ctx.field_view().show_camp(Some(Shown::Status(&screen)));
    } else {
        let screen = w.keeper.shows(ctx).then(|| w.screen(ctx));
        ctx.field_view().show_place(screen.as_ref());
    }
    if let Some(d) = s.data_mut(id).and_then(|d| d.downcast_mut::<Cathedral>()) {
        *d = w;
    }
    None
}

/// The units of the stock that can be fused.
fn usable(g: &GlobalWork) -> Vec<usize> {
    let fit = |u: &Unit| u.flag & IN_USE != 0 && u.bad_status & FALLEN == 0 && u.flag & AWAY == 0;
    (FIRST..PLACES).filter(|&k| g.party.get(k).is_some_and(fit)).collect()
}

/// Put the new demon in the place of those that made it.
fn born(g: &mut GlobalWork, used: &[u16], u: &Unit, way: Way) {
    for &id in used {
        party::remove_demon(g, id);
    }
    join(g, u);
    if fusion::race(u.id) == FIENDS && way != Way::Soul {
        g.add_item(FIEND_ITEM as i32, -1);
    }
}

/// Another draw of the skills it inherits, as many as it had.
fn draw_again(f: &mut Fused, rng: &mut Rng) {
    let count = f.inherited.len();
    f.demon.skills.retain(|&s| !f.inherited.contains(&(s as u16)));
    f.inherited = fusion::inherit(&mut f.demon, &f.choice, count, rng);
    fusion::fill(&mut f.demon);
}

impl Cathedral {
    /// The button hints of where it stands.
    fn hint(&self) -> Option<&'static str> {
        Some(match self.step {
            Step::Root => "CMB01",
            Step::Choose(part) => ["CMB02", "CMB04", "CMB07"].get(part).copied()?,
            Step::Look(_) => "CMB03",
            // With skills to choose there are more buttons.
            Step::Result | Step::AskSacrifice if self.fused.inherited.is_empty() => "CMB05",
            Step::Result | Step::AskSacrifice => "CMB21",
            Step::Skills => "CMB22",
            Step::Own => "CMB23",
            Step::Topics => "CMB19",
            Step::Records => "CMB10",
            Step::Book => return self.book.hint(),
            _ => return None,
        })
    }

    fn unit(&self, g: &GlobalWork, i: usize) -> Unit {
        self.units.get(i).and_then(|&k| g.party.get(k)).cloned().unwrap_or_default()
    }

    /// The unit chosen for a part.
    fn part(&self, g: &GlobalWork, part: usize) -> Option<Unit> {
        self.chosen[part].map(|i| self.unit(g, i))
    }

    fn drawn<C: EventHost, T>(&self, ctx: &mut C, f: impl FnOnce(&GlobalWork, &mut Rng) -> T) -> T {
        let mut rng = *ctx.generator();
        let r = f(ctx.global(), &mut rng);
        *ctx.generator() = rng;
        r
    }

    /// Open the list of a part; `anew` when it is gone on to, not back.
    fn choose<C: EventHost>(&mut self, ctx: &mut C, part: usize, anew: bool) {
        self.close_stats(ctx);
        self.units = usable(ctx.global());
        let units: Vec<Unit> = self.units.iter().map(|&k| ctx.global().party[k].clone()).collect();
        match part {
            0 => {
                self.table = self.drawn(ctx, |g, rng| {
                    let row = |b: &Unit, rng: &mut Rng| {
                        units.iter().map(|a| fusion::fuse(g, a, b, None, false, rng)).collect()
                    };
                    units.iter().map(|b| row(b, rng)).collect()
                });
                self.chosen = [None; 3];
            }
            2 if anew => {
                let [a, b] = [0, 1].map(|p| self.part(ctx.global(), p).unwrap_or_default());
                self.with = self.drawn(ctx, |g, rng| {
                    units.iter().map(|s| fusion::fuse(g, &a, &b, Some(s), false, rng)).collect()
                });
            }
            _ => {}
        }
        if anew {
            self.at[part] = Window::to_its_ends(self.units.len(), LIST_ROWS);
        }
        self.legend = false;
        self.step = Step::Choose(part);
    }

    fn close_stats<C: EventHost>(&mut self, ctx: &mut C) {
        if std::mem::take(&mut self.aside) {
            ctx.field_view().show_camp(None);
            ctx.set_scene_aside(false);
        }
    }

    fn open_stats<C: EventHost>(&mut self, ctx: &mut C) {
        self.status = StatusScreen::default();
        self.aside = true;
        ctx.set_scene_aside(true);
    }

    /// The result of those chosen; whether something goes wrong is settled here.
    fn result<C: EventHost>(&mut self, ctx: &mut C) {
        let [first, second, sacrifice] = self.chosen;
        let (Some(a), Some(b)) = (first, second) else { return };
        self.fused = match sacrifice {
            Some(s) => self.with[s].clone(),
            None => self.table[b][a].clone(),
        };
        let g = ctx.global();
        let (a, b, s) = (self.unit(g, a), self.unit(g, b), self.part(g, 2));
        let may = g.flag(F_SEEN);
        let other = self.drawn(ctx, |g, rng| fusion::fuse(g, &a, &b, s.as_ref(), may, rng));
        self.accident = (other.way == Way::Accident).then_some(other.demon);
        (self.shown, self.waits, self.marks) = (3, 0, false);
        self.open_stats(ctx);
        self.step = Step::Result;
    }

    fn back_to_list<C: EventHost>(&mut self, ctx: &mut C) {
        let part = if self.chosen[2].is_some() { 2 } else { 1 };
        self.choose(ctx, part, false);
    }

    fn say_to<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>, words: usize, step: Step) {
        ctx.field().facility.signals[NO] = false;
        self.keeper.say(ctx, s, Some(words));
        self.step = step;
    }

    fn come_back<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        (self.topics, self.records) = (Cursor::default(), Cursor::default());
        self.units = usable(ctx.global());
        self.say_to(ctx, s, ANYTHING_ELSE, Step::Root);
    }

    fn goodbye<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        self.root.at = LEAVE;
        self.say_to(ctx, s, GOODBYE, Step::Goodbye);
    }

    /// The entries of the first menu and of the topics that are there.
    fn root_entries(g: &GlobalWork) -> Vec<usize> {
        let known = F_COMPENDIUM.iter().any(|&f| g.flag(f));
        (FUSE..=LEAVE).filter(|&e| e != COMPENDIUM || known).collect()
    }

    fn topic_entries(g: &GlobalWork) -> Vec<usize> {
        let known = F_COMPENDIUM.iter().any(|&f| g.flag(f));
        let there = |e: usize| match e {
            TOPIC_SACRIFICE => g.flag(F_SACRIFICES),
            TOPIC_COMPENDIUM => known,
            TOPIC_MAGATAMA => !g.flag(F_MAGATAMA),
            _ => true,
        };
        (0..=TOPICS_LEAVE).filter(|&e| there(e)).collect()
    }

    fn tick<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        let first = matches!(self.step, Step::Root | Step::Choose(0) | Step::Look(_));
        self.fading = (self.fading + if first { FADES } else { -FADES }).clamp(0, FADED);
        match self.step {
            Step::Root => self.root(ctx, s),
            Step::Choose(part) => self.list(ctx, s, part),
            Step::Look(part) => {
                if facility::key(ctx, false) == Some(Key::Cancel) {
                    se(ctx, Se::Cancel);
                    self.choose(ctx, part, false);
                }
            }
            Step::Result => self.look_at_result(ctx, s),
            Step::Skills => self.choose_skills(ctx),
            Step::Own => self.look_at_own(ctx),
            Step::AskSacrifice if !self.keeper.speaks(s) => {
                if ctx.field().facility.signals[NO] {
                    self.say_to(ctx, s, SURE, Step::Confirm);
                } else {
                    self.choose(ctx, 2, true);
                }
            }
            Step::Confirm if !self.keeper.speaks(s) => {
                if ctx.field().facility.signals[NO] {
                    self.back_to_list(ctx);
                } else {
                    self.make(ctx, s);
                }
            }
            Step::Wrong if !self.keeper.speaks(s) => self.back_to_list(ctx),
            Step::Born if !self.keeper.speaks(s) => {
                ctx.global().set_flag(F_SEEN);
                self.chosen = [None; 3];
                self.come_back(ctx, s);
            }
            Step::Topics => self.topics(ctx, s),
            Step::Records => self.records(ctx, s),
            Step::Book => {
                if self.book.tick(ctx, s, &mut self.keeper) {
                    self.say_to(ctx, s, RECORDS, Step::Records);
                }
            }
            Step::Said(menu) if !self.keeper.speaks(s) => match menu {
                Menu::Topics => self.say_to(ctx, s, CHAT, Step::Topics),
                Menu::Records => self.say_to(ctx, s, RECORDS, Step::Records),
                Menu::Root => self.come_back(ctx, s),
            },
            Step::Goodbye if !self.keeper.speaks(s) => self.keeper.close(ctx),
            _ => {}
        }
    }

    /// The new demon takes the place of those chosen.
    fn make<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        let used: Vec<u16> = (0..3).filter_map(|p| self.part(ctx.global(), p)).map(|u| u.id).collect();
        let wrong = self.accident.take();
        let went_wrong = wrong.is_some();
        let u = wrong.unwrap_or_else(|| self.fused.demon.clone());
        let way = self.fused.way;
        born(ctx.global(), &used, &u, way);
        log::info!("{used:?} fused into {} ({way:?}, wrong: {went_wrong}); the ritual is not ported", u.id);
        self.close_stats(ctx);
        let race = fusion::race(u.id);
        let item = match race {
            FIENDS if way == Way::Soul => -1,
            FIENDS => FIEND_ITEM as i32,
            _ => 0,
        };
        let v = &mut ctx.field().facility.values;
        v[V_SACRIFICE] = self.chosen[2].is_some().into();
        v[V_WRONG] = went_wrong.into();
        v[V_ITEM] = item;
        v[V_VOICE] = TALKERS.get(usize::from(u.id)).map_or(0, |t| t.voice.into());
        v[V_DEMON] = u.id.into();
        v[V_RACE] = race.into();
        self.say_to(ctx, s, BORN, Step::Born);
    }

    fn root<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        ctx.field().facility.values[TALK] = 0;
        let there = Self::root_entries(ctx.global());
        match facility::key(ctx, false) {
            Some(Key::Ok) => {
                se(ctx, Se::Ok);
                match there.get(self.root.at).copied().unwrap_or(LEAVE) {
                    FUSE if self.units.len() < 2 => self.say_to(ctx, s, TOO_FEW, Step::Said(Menu::Root)),
                    FUSE => {
                        self.keeper.say(ctx, s, None);
                        self.choose(ctx, 0, true);
                    }
                    COMPENDIUM => self.say_to(ctx, s, RECORDS, Step::Records),
                    TALKS => {
                        ctx.field().facility.values[TALK] = 1;
                        self.say_to(ctx, s, CHAT, Step::Topics);
                    }
                    _ => {
                        self.goodbye(ctx, s);
                        self.root.at = there.len() - 1;
                    }
                }
            }
            Some(Key::Cancel) => {
                se(ctx, Se::Cancel);
                self.goodbye(ctx, s);
                self.root.at = there.len() - 1;
            }
            k => step_menu(ctx, &mut self.root, k, there.len()),
        }
    }

    /// The compendium's menu.
    fn records<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        match facility::key(ctx, false) {
            Some(Key::Ok) => {
                se(ctx, Se::Ok);
                let book = match self.records.at {
                    REGISTER if compendium::can_register(ctx.global()) => {
                        Compendium::register(ctx, s, &mut self.keeper)
                    }
                    REGISTER => return self.say_to(ctx, s, NOBODY, Step::Said(Menu::Records)),
                    READ if !ctx.global().compendium.entries.is_empty() => {
                        Compendium::read(ctx, s, &mut self.keeper)
                    }
                    READ => return self.say_to(ctx, s, NOTHING, Step::Said(Menu::Records)),
                    _ => return self.come_back(ctx, s),
                };
                (self.book, self.step) = (book, Step::Book);
            }
            Some(Key::Cancel) => {
                se(ctx, Se::Cancel);
                self.come_back(ctx, s);
            }
            k => step_menu(ctx, &mut self.records, k, BOOK_ENTRIES),
        }
    }

    fn topics<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        ctx.field().facility.values[TALK] = 0;
        let there = Self::topic_entries(ctx.global());
        let key = facility::key(ctx, false);
        let entry = there.get(self.topics.at).copied().unwrap_or(TOPICS_LEAVE);
        match key {
            Some(Key::Ok) if entry != TOPICS_LEAVE => {
                se(ctx, Se::Ok);
                ctx.field().facility.values[V_VOICE] = entry as i32;
                self.say_to(ctx, s, TOLD, Step::Said(Menu::Topics));
            }
            Some(Key::Ok | Key::Cancel) => {
                se(ctx, if key == Some(Key::Ok) { Se::Ok } else { Se::Cancel });
                ctx.field().facility.values[TALK] = 2;
                self.come_back(ctx, s);
            }
            k => step_menu(ctx, &mut self.topics, k, there.len()),
        }
    }

    fn list<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>, part: usize) {
        let at = self.at[part].at();
        match facility::key(ctx, false) {
            Some(Key::Ok) => {
                if self.unit(ctx.global(), at).flag & KEPT != 0 {
                    return se(ctx, Se::Refused);
                }
                let gives = match part {
                    0 => true,
                    1 => self.chosen[0].is_some_and(|a| self.table[at][a].way != Way::Nothing),
                    _ => self.with[at].way != Way::Nothing,
                };
                if !gives {
                    // Without a sound.
                    return;
                }
                se(ctx, Se::Ok);
                self.chosen[part] = Some(at);
                if part == 0 {
                    self.choose(ctx, 1, true);
                } else {
                    self.result(ctx);
                }
            }
            Some(Key::Cancel) => {
                se(ctx, Se::Cancel);
                self.chosen[part] = None;
                match part {
                    0 => self.come_back(ctx, s),
                    p => self.choose(ctx, p - 1, false),
                }
            }
            Some(Key::Row(by)) => {
                self.at[part].step(by);
                if self.at[part].stop != 2 {
                    se(ctx, Se::Cursor);
                }
            }
            _ if ctx.name_pad(2, 1, Check::Trigger) => self.legend = !self.legend,
            _ if ctx.name_pad(10, 1, Check::Repeat) => {
                self.legend = false;
                self.open_stats(ctx);
                self.step = Step::Look(part);
            }
            _ if !facility::held(ctx) => self.at[part].step(0),
            _ => {}
        }
    }

    fn look_at_result<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        self.waits = (self.waits - 1).max(0);
        let changes = self.shown == 3 && self.waits == 0 && !self.fused.inherited.is_empty();
        let turn =
            i32::from(ctx.name_pad(10, 1, Check::Repeat)) - i32::from(ctx.name_pad(8, 1, Check::Repeat));
        match facility::key(ctx, false) {
            Some(Key::Ok) => {
                se(ctx, Se::Ok);
                self.show(3);
                let g = ctx.global();
                let (id, level) = (self.fused.demon.id, self.fused.demon.level);
                let used = [0, 1].map(|p| self.part(g, p).map_or(0, |u| u.id));
                if !used.contains(&id) && g.party.iter().any(|u| u.flag & IN_USE != 0 && u.id == id) {
                    return self.say_to(ctx, s, HAVE_IT, Step::Wrong);
                }
                if level > g.party[0].level {
                    return self.say_to(ctx, s, TOO_STRONG, Step::Wrong);
                }
                if g.moon.age == FULL_MOON && self.chosen[2].is_none() && g.flag(F_SACRIFICES) {
                    return self.say_to(ctx, s, SACRIFICE, Step::AskSacrifice);
                }
                self.say_to(ctx, s, SURE, Step::Confirm);
            }
            Some(Key::Cancel) => {
                se(ctx, Se::Cancel);
                self.back_to_list(ctx);
            }
            _ if turn != 0 => {
                se(ctx, Se::Cursor);
                let mut to = (self.shown as i32 + turn).rem_euclid(4) as usize;
                if to == 2 && self.chosen[2].is_none() {
                    to = if turn > 0 { 3 } else { 1 };
                }
                self.show(to);
                self.waits = CHANGE_WAITS;
                self.marks = false;
            }
            _ if changes && ctx.name_pad(2, 1, Check::Trigger) => {
                facility::se_named(ctx, "COMSE_SE0E");
                let before = self.fused.clone();
                let f = &mut self.fused;
                f.demon.skills.retain(|&s| !before.inherited.contains(&(s as u16)));
                f.inherited.clear();
                fusion::fill(&mut f.demon);
                let at = Window::to_its_ends(before.choice.len(), SKILL_ROWS);
                self.skills = Choosing { most: before.inherited.len(), before, at, own: 0 };
                self.marks = true;
                self.step = Step::Skills;
            }
            _ if changes && ctx.name_pad(0, 1, Check::Trigger) => {
                let mut f = self.fused.clone();
                self.drawn(ctx, |_, rng| draw_again(&mut f, rng));
                self.fused = f;
                self.marks = true;
                se(ctx, Se::Ok);
            }
            _ => {}
        }
    }

    fn show(&mut self, who: usize) {
        if self.shown != who {
            self.shown = who;
            self.status = StatusScreen::default();
        }
    }

    fn choose_skills<C: EventHost>(&mut self, ctx: &mut C) {
        let f = &mut self.fused;
        match facility::key(ctx, false) {
            Some(Key::Ok) => {
                let Some(&skill) = f.choice.get(self.skills.at.at()) else { return };
                if f.demon.skills.iter().any(|&s| s as u16 == skill) {
                    return se(ctx, Se::Refused);
                }
                f.demon.skills.push(skill.into());
                f.inherited.push(skill);
                fusion::fill(&mut f.demon);
                if f.inherited.len() == self.skills.most {
                    self.step = Step::Result;
                }
                se(ctx, Se::Ok);
            }
            Some(Key::Cancel) => {
                if f.inherited.pop().is_some() {
                    f.demon.skills.pop();
                    fusion::fill(&mut f.demon);
                } else {
                    *f = self.skills.before.clone();
                    self.step = Step::Result;
                }
                se(ctx, Se::Cancel);
            }
            Some(Key::Row(by)) => {
                self.skills.at.step(0);
                self.skills.at.step(by);
                se(ctx, Se::Cursor);
            }
            _ if ctx.name_pad(2, 1, Check::Trigger) => {
                self.skills.own = 0;
                self.step = Step::Own;
                se(ctx, Se::Ok);
            }
            _ => {}
        }
    }

    fn look_at_own<C: EventHost>(&mut self, ctx: &mut C) {
        let side = |b| ctx.name_pad(b, 0, Check::Repeat);
        let by = i32::from(side(5)) - i32::from(side(4));
        let to = match facility::key(ctx, false) {
            Some(Key::Cancel) => {
                self.step = Step::Skills;
                return se(ctx, Se::Cancel);
            }
            Some(Key::Row(by)) => by,
            _ if by != 0 => by * 4,
            _ => return,
        };
        let to = self.skills.own as i32 + to;
        if (0..SKILLS as i32).contains(&to) {
            self.skills.own = to as usize;
        }
        se(ctx, Se::Cursor);
    }

    /// The stats of whom they are open for.
    fn stats<C: EventHost>(&mut self, ctx: &mut C) -> crate::level_up::LevelScreen {
        let label = |n: usize| format!("<COMBINE_L{n:04}>");
        let sacrifice = self.chosen[2].is_some();
        let (unit, tabs, at) = match self.step {
            Step::Look(part) => {
                let u = self.unit(ctx.global(), self.at[part].at());
                (Some(u), vec![[19, 20, 22][part]], 0)
            }
            _ => {
                let tabs = if sacrifice { vec![19, 20, 22, 21] } else { vec![19, 20, 21] };
                let at = if self.shown == 3 { tabs.len() - 1 } else { self.shown };
                (self.part(ctx.global(), self.shown.min(2)).filter(|_| self.shown < 3), tabs, at)
            }
        };
        let result = unit.is_none();
        let u = unit.unwrap_or_else(|| self.fused.demon.clone());
        let picking = matches!(self.step, Step::Skills | Step::Own);
        let mut extras = Extras {
            tabs: tabs.iter().map(|&n| ctx.localized(&label(n))).collect(),
            tab: at,
            title: picking.then(|| ctx.localized("<MES_DATA_L0036>")),
            ..Extras::default()
        };
        if result {
            extras.too_strong = u.level > ctx.global().party[0].level;
            if self.marks {
                let own = u.skills.len() - self.fused.inherited.len();
                let most = if picking { self.skills.most } else { self.fused.inherited.len() };
                extras.marked = (0..SKILLS).map(|i| (own..own + most).contains(&i)).collect();
            }
            extras.gained = self.gained(ctx.global());
        }
        if picking {
            extras.own = (self.step == Step::Own).then_some(self.skills.own);
            extras.picker = Some(self.picker(ctx, &u));
        }
        self.status.show_with(ctx, &u, extras)
    }

    /// The stats that a soul or a sacrifice added.
    fn gained(&self, g: &GlobalWork) -> [i32; 6] {
        let from = match self.fused.way {
            Way::Soul => (0..2).filter_map(|p| self.part(g, p)).find(|u| u.id == self.fused.demon.id),
            Way::Sacrifice | Way::SacrificeOwn => Some(party::demon_unit(g, self.fused.demon.id)),
            Way::Fiend if self.chosen[2].is_some() => Some(party::demon_unit(g, self.fused.demon.id)),
            _ => None,
        };
        let Some(from) = from else { return [0; 6] };
        std::array::from_fn(|i| i32::from(self.fused.demon.stats[i]) - i32::from(from.stats[i]))
    }

    fn picker<C: EventHost>(&self, ctx: &mut C, u: &Unit) -> Picker {
        let at = &self.skills.at;
        let choosing = self.step == Step::Skills;
        let mut rows = Vec::new();
        for (n, &skill) in self.fused.choice.iter().enumerate().skip(at.top).take(SKILL_ROWS) {
            let has = u.skills.iter().any(|&s| s as u16 == skill);
            let color = facility::color(n == at.at(), has);
            rows.push((skill_name(ctx, skill), color, camp_rules::cost(u, skill)));
        }
        let told = if choosing {
            self.fused.choice.get(at.at()).copied()
        } else {
            u.skills.get(self.skills.own).map(|&s| s as u16)
        };
        let help = told.map(|s| ctx.localized(&format!("<DATSKILLHELP_L{s:04}>"))).unwrap_or_default();
        let help =
            help.split("<AF_DEL>").next().unwrap_or_default().split('\n').map(str::to_string).collect();
        Picker {
            rows,
            row: choosing.then_some(at.row),
            more: [at.top > 0, at.top + SKILL_ROWS < self.fused.choice.len()],
            help,
        }
    }

    fn named<C: EventHost>(ctx: &mut C, u: &Unit, color: u8) -> Named {
        let race = variable_text(ctx, VARIABLE_RACE, fusion::race(u.id).into()).unwrap_or_default();
        let name = variable_text(ctx, VARIABLE_DEMON, u.id.into()).unwrap_or_default();
        Named { race, name, level: u.level.into(), color }
    }

    fn screen<C: EventHost>(&self, ctx: &mut C) -> PlaceScreen {
        let said = ctx.field().facility.signals[SAID];
        let list = match self.step {
            Step::Choose(part) => Some(self.list_screen(ctx, part)),
            Step::Book => Some(self.book.list(ctx)),
            _ => None,
        };
        let menu = list.is_none() && self.step != Step::Born;
        let entries = menu.then(|| {
            let (there, first, at) = match self.step {
                Step::Topics | Step::Said(Menu::Topics) => {
                    (Self::topic_entries(ctx.global()), *TOPICS.start(), self.topics.at)
                }
                Step::Records | Step::Said(Menu::Records) => {
                    ((0..BOOK_ENTRIES).collect(), *BOOK.start(), self.records.at)
                }
                _ => (Self::root_entries(ctx.global()), *ROOT.start(), self.root.at),
            };
            let ids: Vec<String> = there.iter().map(|e| format!("<COMBINE_L{:04}>", first + e)).collect();
            let cursor =
                (matches!(self.step, Step::Root | Step::Topics | Step::Records) && said).then_some(at);
            (facility::entries(ctx, &ids, at), cursor)
        });
        let macca = ctx.global().macca;
        PlaceScreen { kind: PlaceKind::Cathedral, entries, list, macca, fee: 0, fee_shown: false }
    }

    fn list_screen<C: EventHost>(&self, ctx: &mut C, part: usize) -> List {
        let at = &self.at[part];
        let mut rows = Vec::new();
        for i in 0..self.units.len() {
            let u = self.unit(ctx.global(), i);
            let kept = u.flag & KEPT != 0;
            let color = |refused: bool| facility::color(i == at.at(), refused || kept);
            let made = match part {
                0 => None,
                1 => self.chosen[0].map(|a| &self.table[i][a]),
                _ => self.with.get(i),
            };
            let nothing = made.is_some_and(|f| f.way == Way::Nothing);
            let result = made.filter(|_| !nothing).map(|f| f.demon.clone());
            let itself = part == 1 && self.chosen[0] == Some(i);
            let ways = match part {
                0 => (0..self.units.len()).map(|b| (b != i).then(|| self.table[b][i].way)).collect(),
                _ => vec![(!itself).then(|| made.map_or(Way::Nothing, |f| f.way))],
            };
            rows.push(FusionRow {
                unit: Self::named(ctx, &u, color(nothing)),
                ways,
                result: result.map(|r| Self::named(ctx, &r, color(false))),
            });
        }
        let hero = variable_text(ctx, VARIABLE_NICKNAME, 0).unwrap_or_default();
        let level = ctx.global().party[0].level.into();
        // Those chosen before this one.
        let picked = [0, 1].map(|p| {
            let u = self.part(ctx.global(), p).filter(|_| p < part)?;
            Some(Self::named(ctx, &u, 1))
        });
        let legend = self.legend.then(|| {
            let t = |n: usize| ctx.localized(&format!("<COMBINE_L{n:04}>"));
            [t(30), t(31), format!("{}/{}", t(32), t(33)), t(34)]
        });
        let results = part > 0;
        List {
            title: ctx.localized(&format!("<COMBINE_L{part:04}>")),
            rows: Some(Rows::Fusion(Box::new(Chamber {
                rows,
                results,
                hero: (hero, level),
                picked,
                fading: self.fading,
                legend,
            }))),
            row: at.row,
            cursor: true,
            more: [false; 2],
        }
    }
}

fn step_menu<C: EventHost>(ctx: &mut C, cursor: &mut Cursor, key: Option<Key>, len: usize) {
    match key {
        Some(Key::Row(by)) => {
            cursor.step(by, len);
            if cursor.stop != 2 {
                se(ctx, Se::Cursor);
            }
        }
        _ if !facility::held(ctx) => cursor.step(0, len),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> GlobalWork {
        let mut g = GlobalWork::default();
        party::new_game(&mut g);
        g.party[0].level = 40;
        g
    }

    #[test]
    fn the_new_demon_takes_the_place_of_the_two() {
        let mut g = game();
        for id in [40, 60, 80] {
            let u = party::demon_unit(&g, id);
            join(&mut g, &u);
        }
        let count = g.stock_count;
        let u = party::demon_unit(&g, 100);
        born(&mut g, &[40, 80], &u, Way::Usual);
        let there = |id: i32| party::find_demon(&g, id).is_some();
        assert_eq!([40, 60, 80, 100].map(there), [false, true, false, true]);
        assert_eq!(g.stock_count, count - 1);
    }

    #[test]
    fn some_units_are_not_to_be_fused() {
        let mut g = game();
        for id in [40, 60, 80] {
            let u = party::demon_unit(&g, id);
            join(&mut g, &u);
        }
        let all = usable(&g);
        assert!(all.len() >= 3 && all.iter().all(|&k| k >= FIRST));
        g.party[all[0]].bad_status |= FALLEN;
        g.party[all[1]].flag |= AWAY;
        assert_eq!(usable(&g), all[2..]);
    }

    #[test]
    fn menus_hide_what_is_not_known_yet() {
        let mut g = game();
        assert_eq!(Cathedral::root_entries(&g), [FUSE, TALKS, LEAVE]);
        assert_eq!(Cathedral::topic_entries(&g), [0, 1, 3, 4, 6, 7]);
        g.set_flag(F_COMPENDIUM[0]);
        g.set_flag(F_SACRIFICES);
        g.set_flag(F_MAGATAMA);
        assert_eq!(Cathedral::root_entries(&g), [0, 1, 2, 3]);
        assert_eq!(Cathedral::topic_entries(&g), [0, 1, 2, 3, 4, 5, 7]);
    }

    #[test]
    fn a_new_draw_keeps_the_demons_own_skills() {
        let g = game();
        let (a, b) = (party::demon_unit(&g, 40), party::demon_unit(&g, 60));
        let mut rng = Rng::seeded(3);
        let mut f = fusion::fuse(&g, &a, &b, None, false, &mut rng);
        if f.way == Way::Nothing {
            return;
        }
        let own = f.demon.skills.len() - f.inherited.len();
        let (before, count) = (f.demon.skills[..own].to_vec(), f.inherited.len());
        for _ in 0..20 {
            draw_again(&mut f, &mut rng);
            assert_eq!(f.demon.skills[..own], before);
            assert_eq!(f.inherited.len(), count);
        }
    }
}
