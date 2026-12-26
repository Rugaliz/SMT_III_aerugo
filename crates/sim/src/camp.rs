//! The camp menu, over the field: items, skills, the party, stats, and the system's entries.
//!
//! Not ported: loading a game from here (refused), the panels' effects as a unit is healed, and choosing with the
//! mouse.

use std::rc::Rc;

use crate::battle_panel::{Gauge, status_sign};
use crate::battle_rules::{CLOSE, DEAD};
use crate::camp_magatama::{self, Magatama, MagatamaScreen};
use crate::camp_rules::{self as rules, Area, ItemList, Units, who};
use crate::config::{self, Cursor};
use crate::event::EventHost;
use crate::field::{self, VARIABLE_DEMON, VARIABLE_ITEM, VARIABLE_NICKNAME, VARIABLE_SKILL, variable_text};
use crate::global::Unit;
use crate::guide::GuideOp;
use crate::input::Check;
use crate::level_rules::{self, HERO, SUMMONED};
use crate::level_up::{CURSE, LevelScreen, StatusScreen};
use crate::message::Notice;
use crate::party;
use crate::process::{ProcessFn, ProcessId, Scheduler};
use crate::sequence::{self, CallData};
use crate::title;

const PROCESS: &str = "camp";
const PRIORITY: u32 = 0x3F2;

/// The menu's own messages, among the message files, and its text tables.
const MESSAGES: usize = 39;
const TEXTS: [&str; 9] = [
    "CAMP",
    "CMPMESDATA",
    "CMPMESITEM",
    "CMPMESITSKERR",
    "CMPMESSKILL",
    "CMPMESTOKUSYU",
    "DATSKILLHELP",
    "DATITEMHELP",
    "DATHEARTSHELP",
];
/// Tables of this platform's bundle.
const OWN_BUNDLE: &str = "common_STEAM";
const OWN_TEXTS: [&str; 2] = ["CAMP_STEAM", "CMPMESDATA_STEAM"];

const M_WORN: i32 = 0;
const M_CURSED: i32 = 1;
const M_INGEST: i32 = 2;
const M_INGESTED: i32 = 3;
const M_PART: i32 = 6;
const M_PARTED: [i32; 2] = [7, 8];
const M_DISCARD: i32 = 9;
const M_STAYS: i32 = 0xA;
const YES_NO: i32 = 0xB;
const M_SUSPEND: i32 = 0xC;
const M_SUSPENDED: i32 = 0xD;
const M_TITLE: i32 = 0xF;
const M_END: i32 = 0x10;
/// Before the first message of a skill's and an item's use, and of one that does nothing.
const M_SKILL: i32 = 0x11;
const M_ITEM: i32 = 0x18;
const M_USELESS: i32 = 0x25;
/// What divining water says: the change is near, there is none, two and three levels off, far, and too high.
const M_CHANGE: [i32; 6] = [0x1F, 0x20, 0x21, 0x22, 0x23, 0x24];
const M_IN_EFFECT: i32 = 0x26;
const M_NOT_HERE: i32 = 0x27;
/// Message variables: whose name, the item, how many.
const V_NAME: i32 = 0;
const V_ITEM: i32 = 2;
const V_COUNT: i32 = 11;
const V_MAGATAMA: i32 = 12;
const TIMES: &str = "×";

const SE_CURSOR: &str = "COMSE_SE00";
const SE_OK: &str = "COMSE_SE08";
const SE_CANCEL: &str = "COMSE_SE0A";
const SE_REFUSED: &str = "COMSE_SE0D";
const SE_NOTHING: i32 = 0xD;
const SE_USED: i32 = 0x10;
const SE_CALLED: i32 = 0x11;
const SE_SENT_BACK: i32 = 0x12;
const SE_PARTED: i32 = 0x13;
const SE_USED_ON_ALL: i32 = 0x16;
const SE_RAISED: i32 = 0x17;
const SE_INGESTED: i32 = 0x18;
const SE_ESTOMA: i32 = 0x1A;
const SE_RIBERAMA: i32 = 0x1B;
/// The sound of leaving the game (the first answer's).
const YES_SOUND: u32 = 0x11;

const FADE_LEAVE: u16 = 15;
/// The downloadable content with the grimoires.
pub(crate) const GRIMOIRES_CONTENT: i32 = 10;
/// Rows a list shows, and how near its ends the cursor pushes it.
const ROWS: usize = 8;
const PUSH: usize = 2;

/// Texts' colours: plain, chosen, refused, fallen.
pub const PLAIN: u8 = 0;
pub const CHOSEN: u8 = 1;
pub const REFUSED: u8 = 2;
const FALLEN: u8 = 5;

/// The entries' texts, by number in the menu's table.
const ROOT: [i32; 6] = [35, 36, 37, 38, 39, 55];
const ITEMS: [i32; 4] = [22, 23, 24, 25];
const PARTY: [i32; 3] = [32, 33, 34];
const SYSTEM: [i32; 5] = [40, 41, 46, 56, 57];
const TEXT_OUT: i32 = 2;
/// The titles' texts.
const T_MENU: i32 = 5;
const T_SKILL: i32 = 6;
const T_STATS: i32 = 7;
const T_PARTY: i32 = 8;
const T_ITEM: i32 = 9;
const T_WHO: i32 = 10;
const T_ON_WHOM: i32 = 11;
const T_ITEMS: [i32; 4] = [12, 21, 13, 14];
const T_UNITS: [i32; 3] = [18, 19, 20];

/// A list longer than its window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct List {
    len: usize,
    /// The rows of the window.
    rows: usize,
    /// The window moves with the cursor this many rows from its ends.
    push: usize,
    pub(crate) top: usize,
    /// The row of the window.
    pub(crate) row: usize,
    /// As a [`Cursor`]'s.
    pub(crate) stop: i32,
}

impl Default for List {
    fn default() -> Self {
        Self::in_window(0, ROWS)
    }
}

impl List {
    fn new(len: usize) -> Self {
        Self::in_window(len, ROWS)
    }

    pub(crate) fn in_window(len: usize, rows: usize) -> Self {
        Self { len, rows, push: PUSH, top: 0, row: 0, stop: 0 }
    }

    /// One whose cursor goes to the window's ends.
    pub(crate) fn to_its_ends(len: usize, rows: usize) -> Self {
        Self { push: 1, ..Self::in_window(len, rows) }
    }

    pub(crate) fn at(&self) -> usize {
        self.top + self.row
    }

    fn window(&self) -> usize {
        self.len.min(self.rows)
    }

    pub(crate) fn step(&mut self, by: i32) {
        if self.len < 2 {
            self.stop = 2;
        } else if by == 0 {
            self.stop = 0;
        } else if self.stop != 0 {
            self.stop = 2;
        } else {
            let (window, last) = (self.window(), self.len - 1);
            if by < 0 {
                match self.at() {
                    0 => (self.top, self.row) = (self.len - window, window - 1),
                    _ if self.row < self.push && self.top > 0 => self.top -= 1,
                    _ => self.row -= 1,
                }
            } else if self.at() == last {
                (self.top, self.row) = (0, 0);
            } else if self.row + self.push >= window && self.top + window < self.len {
                self.top += 1;
            } else {
                self.row += 1;
            }
            let end = if by < 0 { 0 } else { last };
            self.stop = i32::from(self.at() == end);
        }
    }

    /// Go a window's rows on, up to the end; whether the cursor moved.
    pub(crate) fn page(&mut self, by: i32) -> bool {
        let mut moved = false;
        for _ in 0..self.window() {
            if self.stop != 0 || self.len < 2 {
                break;
            }
            self.step(by);
            moved = true;
        }
        moved
    }

    /// Put the cursor on an entry, in the same row where that can be, and not in an end row there is more behind.
    pub(crate) fn go_to(&mut self, at: usize) {
        let window = self.window();
        self.top = at.saturating_sub(self.row).min(self.len - window);
        self.row = at - self.top;
        if self.row == 0 && self.top > 0 {
            (self.top, self.row) = (self.top - 1, 1);
        } else if window > 1 && self.row == window - 1 && self.top + window < self.len {
            (self.top, self.row) = (self.top + 1, self.row - 1);
        }
    }

    /// The list has `len` rows now.
    pub(crate) fn resize(&mut self, len: usize) {
        if self.len == 0 {
            *self = Self { push: self.push, ..Self::in_window(len, self.rows) };
        } else if len != self.len {
            let window = self.window();
            if len >= window && len < self.len && len - self.top.min(len) < window {
                self.top = (self.top + len).saturating_sub(self.len);
            }
            self.len = len;
            if len < window {
                self.top = 0;
            }
            self.row = self.row.min(self.window().saturating_sub(1));
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Step {
    #[default]
    Root,
    ItemRoot,
    Items,
    ItemTarget,
    Discard,
    SkillUser,
    Skills,
    SkillTarget,
    Magatama,
    /// One is worn for show, over the stats.
    MagatamaStats,
    MagatamaAsk,
    /// A message tells why not.
    MagatamaNot,
    Ingested,
    Party,
    PartyUnit,
    Part,
    Parted,
    Stats,
    StatsOpen,
    System,
    Config,
    Suspend,
    Suspended,
    ToTitle,
    ToDesktop,
    /// The picture is dark: go to the title, or out of the game.
    Leaving(bool),
    Over,
}

#[derive(Clone, Debug, Default)]
struct Camp {
    step: Step,
    notice: Notice,
    /// A message is up; the answer once one is chosen.
    busy: bool,
    answer: Option<i32>,
    root: Cursor,
    item_root: Cursor,
    party_root: Cursor,
    system: Cursor,
    list: List,
    items: Vec<u16>,
    /// The units to choose from, and those to use something on.
    units: Units,
    unit: Cursor,
    targets: Units,
    target: Cursor,
    status: StatusScreen,
    magatama: Magatama,
}

/// A row of a list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub text: String,
    pub color: u8,
    /// How many, or what it costs, and what kind of number it is.
    pub number: Option<(i32, Number)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Number {
    Count,
    Life,
    Magic,
    /// A skill that works by itself: no number.
    ByItself,
}

/// A unit's row in the panels.
#[derive(Clone, Debug, PartialEq)]
pub struct UnitRow {
    pub name: String,
    pub color: u8,
    /// What it says instead of life and magic, for one of the stock that is out.
    pub out: Option<String>,
    pub life: Gauge,
    pub magic: Gauge,
    pub level: i32,
    pub sign: i32,
    pub fallen: bool,
    pub chosen: bool,
}

/// The menu as it is one tick.
#[derive(Clone, Debug, PartialEq)]
pub struct CampScreen {
    pub title: String,
    /// The entries, or a list with its help.
    pub entries: Vec<Row>,
    pub list: Option<ListScreen>,
    pub cursor: Option<usize>,
    pub macca: i32,
    /// Those out, and the stock.
    pub out: Vec<UnitRow>,
    pub stock: Vec<UnitRow>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListScreen {
    pub rows: Vec<Row>,
    pub help: Vec<String>,
    /// There is more above and below.
    pub more: [bool; 2],
}

/// What the menu shows.
#[derive(Debug)]
pub enum Shown<'a> {
    Menu(&'a CampScreen),
    Status(&'a LevelScreen),
    Magatama(&'a MagatamaScreen),
    /// Another screen is over it.
    Nothing,
}

/// Open the menu.
pub fn open<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>) {
    for t in TEXTS {
        ctx.load_more_text("common", t);
    }
    for t in OWN_TEXTS {
        ctx.load_more_text(OWN_BUNDLE, t);
    }
    let mut w = Camp::default();
    match ctx.message_file(MESSAGES) {
        Some(data) => ctx.with_messages(|m, _| w.notice.open(data, m)),
        None => log::error!("the camp menu's messages are missing"),
    }
    log::info!("camp menu");
    s.start(PROCESS, PRIORITY, 1, 1, Some(ProcessFn(run::<C>)), None, Some(Box::new(w)));
}

/// Whether the menu is open.
pub fn is_open<C>(s: &Scheduler<C>) -> bool {
    s.find_by_name(PROCESS).is_some()
}

/// Put the menu away at once.
pub fn close<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>) {
    if is_open(s) {
        s.kill_by_name(ctx, PROCESS, 1);
        ctx.guide(GuideOp::Off);
        ctx.field_view().show_camp(None);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Ok,
    Cancel,
    Menu,
    Row(i32),
}

fn key<C: EventHost>(ctx: &C) -> Option<Key> {
    let pad = |b, context, check| ctx.name_pad(b, context, check);
    if pad(1, 0, Check::Trigger) {
        Some(Key::Ok)
    } else if pad(3, 0, Check::Trigger) {
        Some(Key::Cancel)
    } else if pad(6, 0, Check::Repeat) {
        Some(Key::Row(-1))
    } else if pad(7, 0, Check::Repeat) {
        Some(Key::Row(1))
    } else if pad(0, 1, Check::Trigger) {
        Some(Key::Menu)
    } else {
        None
    }
}

fn se<C: EventHost>(ctx: &mut C, name: &str) {
    let (sounds, backend) = ctx.sounds();
    sounds.play_effect_named(backend, name);
}

fn se_number<C: EventHost>(ctx: &mut C, n: i32) {
    let (sounds, backend) = ctx.sounds();
    sounds.play_effect(backend, n);
}

/// Move a cursor over `rows` rows; whether it sounds.
fn step(c: &mut Cursor, key: Option<Key>, rows: usize, held: bool) -> bool {
    let by = if let Some(Key::Row(by)) = key { by } else { 0 };
    if by != 0 {
        if rows > 1 {
            c.step(by, rows);
        }
    } else if !held {
        c.step(0, rows);
    }
    by != 0 && rows > 1 && c.stop != 2
}

fn text<C: EventHost>(ctx: &C, n: i32) -> String {
    ctx.localized(&format!("<CAMP_L{n:04}>"))
}

pub(crate) fn unit_name<C: EventHost>(ctx: &mut C, u: &Unit) -> String {
    let name = if u.flag & HERO != 0 {
        variable_text(ctx, VARIABLE_NICKNAME, 0)
    } else {
        variable_text(ctx, VARIABLE_DEMON, u.id.into())
    };
    name.unwrap_or_default()
}

fn run<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    let mut w = s.data_mut(id)?.downcast_mut::<Camp>()?.clone();
    w.tick(ctx, s);
    if !w.busy
        && let Some(name) = w.guide()
    {
        ctx.guide(GuideOp::Show { name, context: 0 });
    }
    w.answer = None;
    let now = ctx.with_messages(|m, env| w.notice.update(m, env));
    if w.busy && now.is_some() {
        w.busy = false;
        w.answer = now;
        ctx.with_messages(|m, env| w.notice.close(m, env));
    }
    if w.step == Step::Over {
        ctx.guide(GuideOp::Off);
        ctx.with_messages(|m, env| w.notice.end(m, env));
        ctx.field_view().show_camp(None);
        s.request_end(id);
        return None;
    }
    match w.step {
        Step::StatsOpen => {
            let k = w.units.get(w.unit.at).unwrap_or(0);
            let screen = w.status.show(ctx, k);
            ctx.field_view().show_camp(Some(Shown::Status(&screen)));
        }
        Step::Magatama => {
            let cursor = !w.busy;
            let screen = w.magatama.screen(ctx, cursor);
            ctx.field_view().show_camp(Some(Shown::Magatama(&screen)));
        }
        Step::MagatamaStats | Step::MagatamaAsk | Step::MagatamaNot | Step::Ingested => {
            let screen = w.status.show(ctx, 0);
            ctx.field_view().show_camp(Some(Shown::Status(&screen)));
        }
        Step::Config => ctx.field_view().show_camp(Some(Shown::Nothing)),
        _ => {
            let screen = w.screen(ctx);
            ctx.field_view().show_camp(Some(Shown::Menu(&screen)));
        }
    }
    if let Some(d) = s.data_mut(id).and_then(|d| d.downcast_mut::<Camp>()) {
        *d = w;
    }
    None
}

impl Camp {
    /// The button hints of where it stands (none: those there were stay).
    fn guide(&self) -> Option<&'static str> {
        Some(match self.step {
            Step::Root | Step::System => "CMP01",
            Step::ItemRoot => "ITM01",
            Step::Items => "ITM02",
            Step::SkillUser => "SKL01",
            Step::Skills => "SKL02",
            Step::Party => "PARTY01",
            Step::PartyUnit => ["PARTY02", "PARTY03", "PARTY04"].get(self.party_root.at).copied()?,
            Step::Magatama => "MAG01",
            Step::Stats => "STS01",
            _ => return None,
        })
    }

    fn say<C: EventHost>(&mut self, ctx: &mut C, n: i32) {
        ctx.with_messages(|m, env| self.notice.start(n, m, env));
        self.busy = true;
    }

    fn ask<C: EventHost>(&mut self, ctx: &mut C, n: i32, yes: Option<u32>) {
        ctx.with_messages(|m, env| self.notice.ask(n, YES_NO, yes, m, env));
        self.busy = true;
    }

    fn set<C: EventHost>(&self, ctx: &mut C, n: i32, text: String) {
        ctx.with_messages(|m, _| self.notice.set_variable(n, text, m));
    }

    /// The units chosen from in the step entered.
    fn list_units<C: EventHost>(&mut self, ctx: &mut C, flags: u32) {
        self.units = rules::units(ctx.global(), flags);
        self.unit.at = self.unit.at.min(self.units.len().saturating_sub(1));
    }

    fn user(&self) -> Option<usize> {
        self.units.get(self.unit.at)
    }

    fn item(&self) -> Option<u16> {
        self.items.get(self.list.at()).copied()
    }

    fn skill<C: EventHost>(&self, ctx: &mut C) -> Option<u16> {
        let u = ctx.global().party.get(self.user()?)?;
        u.skills.get(self.list.at()).map(|&s| s as u16)
    }

    fn item_list(&self) -> ItemList {
        match self.item_root.at {
            2 => ItemList::Gems,
            3 => ItemList::Keys,
            _ => ItemList::Usual,
        }
    }

    fn tick<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        if self.busy {
            return;
        }
        let k = key(ctx);
        let held = ctx.name_pad(6, 0, Check::Press) || ctx.name_pad(7, 0, Check::Press);
        match self.step {
            Step::Root => {
                let moved = step(&mut self.root, k, ROOT.len(), held);
                match k {
                    Some(Key::Ok) => self.choose(ctx),
                    Some(Key::Cancel | Key::Menu) => {
                        if k == Some(Key::Cancel) {
                            se(ctx, SE_CANCEL);
                        }
                        ctx.fade().fade_out_from_current(0);
                        self.step = Step::Over;
                    }
                    _ if moved => se(ctx, SE_CURSOR),
                    _ => {}
                }
            }
            Step::ItemRoot => {
                let moved = step(&mut self.item_root, k, ITEMS.len(), held);
                match k {
                    Some(Key::Ok) => {
                        se(ctx, SE_OK);
                        self.items = rules::items(ctx.global(), self.item_list());
                        self.list = List::new(self.items.len());
                        self.step = Step::Items;
                    }
                    Some(Key::Cancel) => self.back(ctx, Step::Root),
                    _ if moved => se(ctx, SE_CURSOR),
                    _ => {}
                }
            }
            Step::Items => self.items_step(ctx, k, held),
            Step::Skills => self.skills_step(ctx, k, held),
            Step::ItemTarget | Step::SkillTarget => self.target_step(ctx, k, held),
            Step::Discard => {
                if self.answer == Some(0)
                    && let Some(item) = self.item()
                {
                    let n = i32::from(ctx.global().items[usize::from(item)]);
                    ctx.global().add_item(item.into(), -n);
                    self.renew_items(ctx);
                }
                self.step = if self.items.is_empty() { Step::Root } else { Step::Items };
            }
            Step::SkillUser => {
                let moved = step(&mut self.unit, k, self.units.len(), held);
                match k {
                    Some(Key::Ok) => {
                        let Some(u) = self.user().map(|u| ctx.global().party[u].clone()) else { return };
                        if u.skills.is_empty() || u.bad_status & CLOSE != 0 {
                            return se(ctx, SE_REFUSED);
                        }
                        se(ctx, SE_OK);
                        // The first skill that can be used now, if there is one.
                        self.list = List::new(u.skills.len());
                        if let Some(n) = u.skills.iter().position(|&s| rules::can_use(&u, s as u16)) {
                            for _ in 0..n {
                                self.list.stop = 0;
                                self.list.step(1);
                            }
                        }
                        self.list.stop = 0;
                        self.step = Step::Skills;
                    }
                    Some(Key::Cancel) => {
                        self.unit = Cursor::default();
                        self.back(ctx, Step::Root);
                    }
                    _ if moved => se(ctx, SE_CURSOR),
                    _ => {}
                }
            }
            Step::Magatama | Step::MagatamaStats | Step::MagatamaAsk | Step::MagatamaNot | Step::Ingested => {
                self.magatama_step(ctx, k);
            }
            Step::Party => {
                let moved = step(&mut self.party_root, k, PARTY.len(), held);
                match k {
                    Some(Key::Ok) => {
                        self.unit = Cursor::default();
                        self.list_party(ctx);
                        if self.units.is_empty() {
                            return se(ctx, SE_REFUSED);
                        }
                        se(ctx, SE_OK);
                        self.step = Step::PartyUnit;
                    }
                    Some(Key::Cancel) => self.back(ctx, Step::Root),
                    _ if moved => se(ctx, SE_CURSOR),
                    _ => {}
                }
            }
            Step::PartyUnit => self.party_step(ctx, k, held),
            Step::Part => {
                let Some(u) = self.user().map(|u| ctx.global().party[u].clone()) else { return };
                if self.answer != Some(0) {
                    self.step = Step::PartyUnit;
                    return;
                }
                se_number(ctx, SE_PARTED);
                let name = unit_name(ctx, &u);
                self.set(ctx, V_NAME, name);
                self.say(ctx, M_PARTED[usize::from(u.bad_status & DEAD != 0)]);
                party::remove_demon(ctx.global(), u.id);
                self.step = Step::Parted;
            }
            Step::Parted => {
                self.list_party(ctx);
                self.step = if self.units.is_empty() { Step::Party } else { Step::PartyUnit };
            }
            Step::Stats => {
                let moved = step(&mut self.unit, k, self.units.len(), held);
                match k {
                    Some(Key::Ok) => {
                        se(ctx, SE_OK);
                        self.status = StatusScreen::default();
                        self.step = Step::StatsOpen;
                    }
                    Some(Key::Cancel) => {
                        self.unit = Cursor::default();
                        self.back(ctx, Step::Root);
                    }
                    _ if moved => se(ctx, SE_CURSOR),
                    _ => {}
                }
            }
            Step::StatsOpen => match k {
                Some(Key::Cancel) => {
                    ctx.scene().begin(0);
                    self.back(ctx, Step::Stats);
                }
                Some(Key::Row(by)) if self.units.len() > 1 => {
                    let n = self.units.len() as i32;
                    self.unit = Cursor { at: (self.unit.at as i32 + by).rem_euclid(n) as usize, stop: 0 };
                    se(ctx, SE_CURSOR);
                }
                _ => {}
            },
            Step::System => {
                let moved = step(&mut self.system, k, SYSTEM.len(), held);
                match k {
                    Some(Key::Ok) => self.choose_system(ctx, s),
                    Some(Key::Cancel) => self.back(ctx, Step::Root),
                    _ if moved => se(ctx, SE_CURSOR),
                    _ => {}
                }
            }
            Step::Config => {
                if !config::is_open(s) {
                    self.step = Step::System;
                }
            }
            Step::Suspend | Step::ToTitle | Step::ToDesktop => {
                if self.answer != Some(0) {
                    self.step = Step::System;
                } else if self.step == Step::Suspend {
                    if field::suspend(ctx) {
                        self.say(ctx, M_SUSPENDED);
                        self.step = Step::Suspended;
                    } else {
                        // (Port design: the original shows an error of its own.)
                        se_number(ctx, SE_NOTHING);
                        self.step = Step::System;
                    }
                } else {
                    ctx.fade().fade_out(0, 0, 0, FADE_LEAVE);
                    self.step = Step::Leaving(self.step == Step::ToTitle);
                }
            }
            Step::Suspended => {
                ctx.fade().fade_out(0, 0, 0, FADE_LEAVE);
                self.step = Step::Leaving(true);
            }
            Step::Leaving(title) => {
                if ctx.fade().is_fading() {
                    return;
                }
                if title {
                    field::end_music(ctx, true);
                    sequence::call(s, title::SEQUENCE, Some(Rc::new(0i32) as CallData), 4, false);
                } else {
                    ctx.request_exit();
                }
                self.step = Step::Over;
            }
            Step::Over => {}
        }
    }

    fn back<C: EventHost>(&mut self, ctx: &mut C, to: Step) {
        se(ctx, SE_CANCEL);
        if to == Step::Root {
            (self.item_root, self.party_root, self.system) = Default::default();
        }
        self.step = to;
    }

    /// An entry of the main list.
    fn choose<C: EventHost>(&mut self, ctx: &mut C) {
        (self.unit, self.target) = Default::default();
        (self.item_root, self.party_root, self.system) = Default::default();
        let usual = who::OUT | who::STOCK | who::THE_HERO | who::DEMONS;
        self.list_units(ctx, usual);
        self.step = match self.root.at {
            0 => Step::ItemRoot,
            1 => Step::SkillUser,
            2 => Step::Party,
            4 => {
                self.list_units(ctx, usual | who::HELD | who::FALLEN);
                Step::Stats
            }
            5 => Step::System,
            _ => {
                self.magatama = Magatama::new(ctx.global());
                Step::Magatama
            }
        };
        se(ctx, SE_OK);
    }

    fn choose_system<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        let (to, words) = match self.system.at {
            0 => {
                config::open(ctx, s);
                (Step::Config, None)
            }
            2 => (Step::Suspend, Some(M_SUSPEND)),
            3 => (Step::ToTitle, Some(M_TITLE)),
            4 => (Step::ToDesktop, Some(M_END)),
            _ => {
                log::warn!("loading from the camp menu is not ported");
                return se(ctx, SE_REFUSED);
            }
        };
        se(ctx, SE_OK);
        if let Some(n) = words {
            self.ask(ctx, n, Some(YES_SOUND));
        }
        self.step = to;
    }

    fn magatama_step<C: EventHost>(&mut self, ctx: &mut C, k: Option<Key>) {
        match self.step {
            Step::Magatama => match k {
                Some(Key::Ok) => {
                    if !self.magatama.try_on(ctx.global()) {
                        return se(ctx, SE_REFUSED);
                    }
                    se(ctx, SE_OK);
                    self.status = StatusScreen::default();
                    self.step = Step::MagatamaStats;
                }
                Some(Key::Cancel) => self.back(ctx, Step::Root),
                _ => {
                    if let Some(way) = camp_magatama::arrow(ctx) {
                        self.magatama.step(ctx.global(), way);
                        se(ctx, SE_CURSOR);
                    }
                }
            },
            Step::MagatamaStats => match k {
                Some(Key::Ok) => {
                    let (id, before) = (self.magatama.id(), self.magatama.worn_before());
                    let name = ctx.localized(&format!("<HEARTS_L{id:04}>"));
                    self.set(ctx, V_MAGATAMA, name);
                    let cursed = ctx.global().party[0].bad_status & CURSE != 0;
                    se(ctx, SE_OK);
                    self.step = Step::MagatamaNot;
                    if before == id {
                        self.say(ctx, M_WORN);
                    } else if before != 0 && cursed {
                        self.say(ctx, M_CURSED);
                    } else {
                        self.ask(ctx, M_INGEST, None);
                        self.step = Step::MagatamaAsk;
                    }
                }
                Some(Key::Cancel) => {
                    se(ctx, SE_CANCEL);
                    self.leave_stats(ctx);
                }
                _ => {}
            },
            Step::MagatamaAsk if self.answer == Some(0) => {
                self.magatama.keep();
                se_number(ctx, SE_INGESTED);
                self.say(ctx, M_INGESTED);
                self.step = Step::Ingested;
            }
            _ => self.leave_stats(ctx),
        }
    }

    /// Back to the magatama; the one worn for show comes off.
    fn leave_stats<C: EventHost>(&mut self, ctx: &mut C) {
        self.magatama.put_back(ctx.global());
        ctx.scene().begin(0);
        self.step = Step::Magatama;
    }

    fn renew_items<C: EventHost>(&mut self, ctx: &mut C) {
        self.items = rules::items(ctx.global(), self.item_list());
        self.list.resize(self.items.len());
    }

    fn items_step<C: EventHost>(&mut self, ctx: &mut C, k: Option<Key>, held: bool) {
        let moved = self.move_list(k, held);
        match k {
            Some(Key::Ok) => {
                let Some(item) = self.item() else { return };
                match self.item_root.at {
                    0 if !self.item_usable(ctx, item) => se(ctx, SE_REFUSED),
                    0 => {
                        se(ctx, SE_OK);
                        if rules::area(rules::item_skill(item)) == Area::Nobody {
                            self.use_item(ctx, item);
                        } else {
                            let hero = if item == rules::DIVINING_WATER { 0 } else { who::THE_HERO };
                            self.aim(ctx, hero);
                            self.step = Step::ItemTarget;
                        }
                    }
                    1 if !rules::can_discard(item) => se(ctx, SE_REFUSED),
                    1 => {
                        se(ctx, SE_OK);
                        let name = variable_text(ctx, VARIABLE_ITEM, item.into()).unwrap_or_default();
                        self.set(ctx, V_ITEM, name);
                        let n = ctx.global().items[usize::from(item)];
                        self.set(ctx, V_COUNT, format!("{TIMES}{n}"));
                        self.ask(ctx, M_DISCARD, None);
                        self.step = Step::Discard;
                    }
                    _ => {}
                }
            }
            Some(Key::Cancel) => self.back(ctx, Step::ItemRoot),
            _ if moved => se(ctx, SE_CURSOR),
            _ => {}
        }
    }

    fn move_list(&mut self, k: Option<Key>, held: bool) -> bool {
        match k {
            Some(Key::Row(by)) => {
                self.list.step(by);
                self.list.stop != 2
            }
            _ => {
                if !held {
                    self.list.step(0);
                }
                false
            }
        }
    }

    fn item_usable<C: EventHost>(&self, ctx: &mut C, item: u16) -> bool {
        let grimoires = ctx.has_content(GRIMOIRES_CONTENT);
        rules::item_usable(ctx.global(), item, grimoires)
    }

    /// The units something can be used on.
    fn aim<C: EventHost>(&mut self, ctx: &mut C, hero: u32) {
        let flags = who::OUT | who::STOCK | who::DEMONS | who::FALLEN | hero;
        self.targets = rules::units(ctx.global(), flags);
        self.target.at = self.target.at.min(self.targets.len().saturating_sub(1));
    }

    fn skills_step<C: EventHost>(&mut self, ctx: &mut C, k: Option<Key>, held: bool) {
        let moved = self.move_list(k, held);
        match k {
            Some(Key::Ok) => {
                let Some((user, skill)) = self.user().zip(self.skill(ctx)) else { return };
                if !rules::can_use(&ctx.global().party[user], skill) {
                    return se(ctx, SE_REFUSED);
                }
                se(ctx, SE_OK);
                if rules::area(skill) == Area::Nobody {
                    self.use_skill(ctx, skill);
                } else {
                    self.aim(ctx, who::THE_HERO);
                    self.step = Step::SkillTarget;
                }
            }
            Some(Key::Cancel) => self.back(ctx, Step::SkillUser),
            _ if moved => se(ctx, SE_CURSOR),
            _ => {}
        }
    }

    /// What is being used: the item, if it is one, and the skill.
    fn used<C: EventHost>(&self, ctx: &mut C) -> (Option<u16>, u16) {
        if matches!(self.step, Step::ItemTarget | Step::Items) {
            let item = self.item().unwrap_or(0);
            (Some(item), rules::item_skill(item))
        } else {
            (None, self.skill(ctx).unwrap_or(0))
        }
    }

    fn target_step<C: EventHost>(&mut self, ctx: &mut C, k: Option<Key>, held: bool) {
        let (item, skill) = self.used(ctx);
        let all = rules::area(skill) == Area::All;
        let moved = step(&mut self.target, k, self.targets.len(), held);
        let list = if item.is_some() { Step::Items } else { Step::Skills };
        match k {
            Some(Key::Ok) => {
                let stays = match item {
                    Some(item) => self.use_item(ctx, item),
                    None => self.use_skill(ctx, skill),
                };
                if !stays {
                    self.step = list;
                } else {
                    let hero = if item == Some(rules::DIVINING_WATER) { 0 } else { who::THE_HERO };
                    self.aim(ctx, hero);
                }
            }
            Some(Key::Cancel) => {
                self.target = Cursor::default();
                // (With all as targets no sound is heard.)
                if all {
                    self.step = list;
                } else {
                    self.back(ctx, list);
                }
            }
            _ if moved && !all => se(ctx, SE_CURSOR),
            _ => {}
        }
    }

    /// Those a use reaches, by index.
    fn reached<C: EventHost>(&self, ctx: &mut C, skill: u16) -> Vec<usize> {
        match rules::area(skill) {
            Area::Nobody => Vec::new(),
            Area::One => self.targets.get(self.target.at).into_iter().collect(),
            Area::All => {
                let party = ctx.global().party.iter().enumerate();
                party.filter(|(_, u)| u.flag & SUMMONED != 0).map(|(i, _)| i).collect()
            }
        }
    }

    /// Say what a use does or why it does nothing; whether it is refused.
    fn tell_use<C: EventHost>(&mut self, ctx: &mut C, item: Option<u16>, skill: u16, to: &[usize]) -> bool {
        if let Some(&one) = to.first() {
            let u = ctx.global().party[one].clone();
            let name = unit_name(ctx, &u);
            self.set(ctx, V_NAME, name);
        }
        if skill == rules::LIGHTOMA && ctx.global().spells & 8 == 0 {
            log::warn!("dark places are not ported: Lightoma can't be used");
            self.say(ctx, M_NOT_HERE);
            return true;
        }
        let useless = rules::useless(ctx.global(), skill, to);
        if rules::spell(skill).is_some() && useless {
            self.say(ctx, M_IN_EFFECT);
            return true;
        }
        let of_item = item.map_or(0, |i| rules::item_words(i, useless));
        let (n, base) = if of_item > 0 {
            (of_item, M_ITEM)
        } else if skill != 0 {
            (rules::skill_words(skill, useless), M_SKILL)
        } else {
            return false;
        };
        if n > 0 {
            self.say(ctx, n + if useless { M_USELESS } else { base });
        }
        if useless {
            se_number(ctx, SE_NOTHING);
        }
        useless
    }

    /// Use a skill's effect and sound.
    fn work<C: EventHost>(&mut self, ctx: &mut C, skill: u16, from: usize, to: &[usize], pays: bool) {
        let mut rng = *ctx.generator();
        if pays {
            rules::use_skill(ctx.global(), skill, from, to, &mut rng);
        } else {
            rules::apply(ctx.global(), skill, from, to, &mut rng);
        }
        *ctx.generator() = rng;
        if rules::spell(skill).is_some() {
            field::spell_cast(ctx, skill);
        }
        let raises = matches!(skill, 0x31 | 0x32);
        let n = match (rules::area(skill), skill) {
            (_, rules::ESTOMA) => SE_ESTOMA,
            (_, rules::RIBERAMA) => SE_RIBERAMA,
            (Area::Nobody, _) => SE_USED,
            _ if raises => SE_RAISED,
            (Area::All, _) => SE_USED_ON_ALL,
            _ => SE_USED,
        };
        se_number(ctx, n);
    }

    /// Use an item; whether the choice of whom stays.
    fn use_item<C: EventHost>(&mut self, ctx: &mut C, item: u16) -> bool {
        let skill = rules::item_skill(item);
        let to = self.reached(ctx, skill);
        let one = to.first().copied().unwrap_or(0);
        if item == rules::DIVINING_WATER {
            let u = ctx.global().party[one].clone();
            let name = unit_name(ctx, &u);
            self.set(ctx, V_NAME, name);
            let hero = i32::from(ctx.global().party[0].level);
            self.say(ctx, change_words(level_rules::changes_at(&u), u.level.into(), hero));
        } else if self.tell_use(ctx, Some(item), skill, &to) {
            return true;
        }
        if rules::incense(ctx.global(), item, one) {
            se_number(ctx, SE_USED);
        } else if item == rules::DIVINING_WATER {
            se_number(ctx, SE_CALLED);
        } else if rules::GRIMOIRES.contains(&item) {
            if !level_rules::study(&mut ctx.global().party[one], item == rules::GRIMOIRES[1]) {
                se_number(ctx, SE_NOTHING);
                return true;
            }
            se_number(ctx, SE_USED);
        } else if skill != 0 {
            self.work(ctx, skill, 0, &to, false);
        }
        let left = rules::use_up(ctx.global(), item);
        if !left {
            self.renew_items(ctx);
        }
        left
    }

    /// Use a skill; whether the choice of whom stays (it can be paid for again, or did nothing).
    fn use_skill<C: EventHost>(&mut self, ctx: &mut C, skill: u16) -> bool {
        let Some(user) = self.user() else { return false };
        let to = self.reached(ctx, skill);
        if self.tell_use(ctx, None, skill, &to) {
            return true;
        }
        self.work(ctx, skill, user, &to, true);
        rules::can_pay(&ctx.global().party[user], skill)
    }

    fn list_party<C: EventHost>(&mut self, ctx: &mut C) {
        let flags = match self.party_root.at {
            0 => who::STOCK | who::DEMONS,
            1 => who::OUT | who::DEMONS,
            _ => who::OUT | who::STOCK | who::DEMONS | who::FALLEN,
        };
        self.list_units(ctx, flags);
    }

    fn party_step<C: EventHost>(&mut self, ctx: &mut C, k: Option<Key>, held: bool) {
        let moved = step(&mut self.unit, k, self.units.len(), held);
        match k {
            Some(Key::Ok) => {
                let Some(unit) = self.user() else { return };
                match self.party_root.at {
                    0 if !rules::can_call(ctx.global(), unit) => return se(ctx, SE_REFUSED),
                    0 => {
                        se_number(ctx, SE_CALLED);
                        rules::call_out(ctx.global(), unit);
                    }
                    1 => {
                        se_number(ctx, SE_SENT_BACK);
                        rules::send_back(ctx.global(), unit);
                    }
                    _ => {
                        se(ctx, SE_OK);
                        let u = ctx.global().party[unit].clone();
                        if u.flag & UNIT_STAYS != 0 {
                            let name = unit_name(ctx, &u);
                            self.set(ctx, V_NAME, name);
                            return self.say(ctx, M_STAYS);
                        }
                        self.ask(ctx, M_PART, None);
                        self.step = Step::Part;
                        return;
                    }
                }
                self.list_party(ctx);
                if self.units.is_empty() {
                    self.step = Step::Party;
                }
            }
            Some(Key::Cancel) => {
                self.unit = Cursor::default();
                self.back(ctx, Step::Party);
            }
            _ if moved => se(ctx, SE_CURSOR),
            _ => {}
        }
    }

    fn screen<C: EventHost>(&self, ctx: &mut C) -> CampScreen {
        let (title, entries, cursor) = match self.step {
            Step::ItemRoot => (T_ITEM, &ITEMS[..], Some(self.item_root.at)),
            Step::Items | Step::Discard => (T_ITEMS[self.item_root.at], &ITEMS[..], None),
            Step::SkillUser => (T_WHO, &ROOT[..], None),
            Step::Skills => (T_SKILL, &ROOT[..], None),
            Step::ItemTarget | Step::SkillTarget => (T_ON_WHOM, &ROOT[..], None),
            Step::Party => (T_PARTY, &PARTY[..], Some(self.party_root.at)),
            Step::Part | Step::Parted => (T_PARTY, &PARTY[..], None),
            Step::PartyUnit => (T_UNITS[self.party_root.at], &PARTY[..], None),
            Step::Stats => (T_STATS, &ROOT[..], None),
            Step::Root | Step::Over => (T_MENU, &ROOT[..], Some(self.root.at)),
            _ => (T_MENU, &SYSTEM[..], Some(self.system.at)),
        };
        let chosen = match self.step {
            Step::SkillUser | Step::Skills => Some(self.root.at),
            Step::PartyUnit | Step::Part | Step::Parted => Some(self.party_root.at),
            Step::Stats => Some(self.root.at),
            _ => cursor,
        };
        let entries = entries.iter().enumerate().map(|(i, &n)| Row {
            text: text(ctx, n),
            color: if chosen == Some(i) { CHOSEN } else { PLAIN },
            number: None,
        });
        let entries = entries.collect();
        let list = match self.step {
            Step::Items | Step::Discard | Step::ItemTarget => Some(self.item_rows(ctx)),
            Step::Skills | Step::SkillTarget => Some(self.skill_rows(ctx)),
            _ => None,
        };
        let free = matches!(self.step, Step::Items | Step::Skills) && !self.busy;
        let cursor = if list.is_some() { free.then_some(self.list.row) } else { cursor };
        let everybody = who::OUT | who::STOCK | who::THE_HERO | who::DEMONS;
        let shown = rules::units(ctx.global(), everybody | who::STOCK_OUT | who::HELD | who::FALLEN);
        let marked = self.marked(ctx);
        let out = shown.out.iter().map(|&u| unit_row(ctx, u, false, &marked)).collect();
        let stock = shown.stock.iter().map(|&u| unit_row(ctx, u, true, &marked)).collect();
        CampScreen {
            title: text(ctx, title),
            entries,
            cursor: cursor.filter(|_| list.is_none() || !self.items_missing()),
            list,
            macca: ctx.global().macca,
            out,
            stock,
        }
    }

    fn items_missing(&self) -> bool {
        self.list.len == 0
    }

    /// The units marked, and whether each is so among those out (else in the stock).
    fn marked<C: EventHost>(&self, ctx: &mut C) -> Vec<(usize, bool)> {
        let of = |list: &Units, at: usize| list.get(at).map(|u| (u, at < list.out.len()));
        match self.step {
            Step::SkillUser | Step::Skills | Step::Stats | Step::PartyUnit | Step::Part => {
                of(&self.units, self.unit.at).into_iter().collect()
            }
            Step::ItemTarget | Step::SkillTarget => {
                let (item, skill) = self.used(ctx);
                if rules::area(skill) == Area::All {
                    return self.reached(ctx, skill).into_iter().map(|u| (u, true)).collect();
                }
                let user = if item.is_none() { of(&self.units, self.unit.at) } else { None };
                user.into_iter().chain(of(&self.targets, self.target.at)).collect()
            }
            _ => Vec::new(),
        }
    }

    fn list_screen(&self, rows: Vec<Row>, help: Option<String>) -> ListScreen {
        let help = help.unwrap_or_default();
        let help = help.split("<AF_DEL>").next().unwrap_or_default();
        ListScreen {
            rows,
            help: help.split('\n').map(str::to_string).collect(),
            more: [self.list.top > 0, self.list.top + self.list.window() < self.list.len],
        }
    }

    fn item_rows<C: EventHost>(&self, ctx: &mut C) -> ListScreen {
        let shown = self.items.iter().enumerate().skip(self.list.top).take(ROWS);
        let mut rows = Vec::new();
        for (i, &item) in shown {
            let refused = match self.item_root.at {
                0 => !self.item_usable(ctx, item),
                1 => !rules::can_discard(item),
                _ => false,
            };
            let n = ctx.global().items[usize::from(item)].max(1);
            rows.push(Row {
                text: variable_text(ctx, VARIABLE_ITEM, item.into()).unwrap_or_default(),
                color: row_color(i == self.list.at(), refused),
                number: Some((n.into(), Number::Count)),
            });
        }
        let help = self.item().map(|i| ctx.localized(&format!("<DATITEMHELP_L{i:04}>")));
        self.list_screen(rows, help)
    }

    fn skill_rows<C: EventHost>(&self, ctx: &mut C) -> ListScreen {
        let u = self.user().map(|u| ctx.global().party[u].clone()).unwrap_or_default();
        let shown = u.skills.iter().enumerate().skip(self.list.top).take(ROWS);
        let mut rows = Vec::new();
        for (i, &skill) in shown {
            let skill = skill as u16;
            rows.push(Row {
                text: variable_text(ctx, VARIABLE_SKILL, skill.into()).unwrap_or_default(),
                color: row_color(i == self.list.at(), !rules::can_use(&u, skill)),
                number: Some(match rules::cost(&u, skill) {
                    Some((life, n)) => (n, if life { Number::Life } else { Number::Magic }),
                    None => (0, Number::ByItself),
                }),
            });
        }
        let help = u.skills.get(self.list.at()).map(|s| ctx.localized(&format!("<DATSKILLHELP_L{s:04}>")));
        self.list_screen(rows, help)
    }
}

/// Unit bit: a demon that can't be parted with.
const UNIT_STAYS: u32 = 0x800;

fn row_color(chosen: bool, refused: bool) -> u8 {
    match (refused, chosen) {
        (true, _) => REFUSED,
        (_, true) => CHOSEN,
        _ => PLAIN,
    }
}

/// What divining water says of a demon at `level`: `change` is the level it changes at and the new demon's.
fn change_words(change: Option<(i32, i32)>, level: i32, hero: i32) -> i32 {
    let Some((at, new)) = change else { return M_CHANGE[1] };
    if hero + 6 < new {
        return M_CHANGE[5];
    }
    match at - level {
        ..=1 => M_CHANGE[0],
        2 => M_CHANGE[2],
        3 => M_CHANGE[3],
        _ => M_CHANGE[4],
    }
}

/// A bar here shows 5 percent more or less than empty and full at least.
pub(crate) fn gauge(now: u16, most: u16) -> Gauge {
    let full = f32::from(now) / f32::from(most.max(1));
    let full = if full > 0.0 && full < 1.0 { full.clamp(0.05, 0.95) } else { full };
    Gauge { full, ..Gauge::new(now.into(), most.into()) }
}

fn unit_row<C: EventHost>(ctx: &mut C, k: usize, stock: bool, marked: &[(usize, bool)]) -> UnitRow {
    let u = ctx.global().party[k].clone();
    let chosen = marked.contains(&(k, !stock));
    let away = stock && u.flag & (SUMMONED | rules::HELD) != 0;
    let fallen = u.bad_status & DEAD != 0;
    UnitRow {
        name: unit_name(ctx, &u),
        color: match (fallen, away, chosen) {
            (true, ..) => FALLEN,
            (_, true, _) => REFUSED,
            (_, _, true) => CHOSEN,
            _ => PLAIN,
        },
        out: away.then(|| text(ctx, TEXT_OUT)),
        life: gauge(u.hp, u.max_hp),
        magic: gauge(u.mp, u.max_mp),
        level: u.level.into(),
        sign: if away { 0 } else { status_sign(u.bad_status & 0xFFF) },
        fallen,
        chosen,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_list_moves_under_its_cursor() {
        let mut l = List::new(12);
        for at in 1..12 {
            l.step(1);
            assert_eq!(l.at(), at);
        }
        assert_eq!((l.top, l.row, l.stop), (4, 7, 1));
        // Held at the end it stays; pressed again it goes round.
        l.step(1);
        assert_eq!((l.at(), l.stop), (11, 2));
        l.step(0);
        l.step(1);
        assert_eq!((l.at(), l.top), (0, 0));
        l.step(0);
        l.step(-1);
        assert_eq!((l.top, l.row), (4, 7));
        l.step(0);
        for _ in 0..6 {
            l.step(-1);
        }
        assert_eq!((l.top, l.row), (4, 1));
        l.step(-1);
        assert_eq!((l.top, l.row), (3, 1));
    }

    #[test]
    fn a_list_gets_shorter() {
        let mut l = List { top: 4, row: 7, ..List::new(12) };
        l.resize(11);
        assert_eq!((l.top, l.row, l.at()), (3, 7, 10));
        l.resize(8);
        l.resize(5);
        assert_eq!((l.top, l.at()), (0, 4));
        l.resize(0);
        assert_eq!(l.at(), 0);
    }

    #[test]
    fn divining_water_tells_how_far_a_change_is() {
        assert_eq!(change_words(None, 5, 5), 0x20);
        assert_eq!(change_words(Some((10, 12)), 9, 9), 0x1F);
        assert_eq!(change_words(Some((10, 12)), 7, 9), 0x22);
        assert_eq!(change_words(Some((10, 12)), 2, 9), 0x23);
        assert_eq!(change_words(Some((10, 30)), 9, 9), 0x24);
    }
}
