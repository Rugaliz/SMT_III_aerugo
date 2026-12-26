//! The healing fountains: life, status and curses mended for macca.
//!
//! Not ported: the mouse.

use crate::battle_panel::status_sign;
use crate::battle_rules::{CLOSE, DEAD, PARALYZE, POISON};
use crate::camp::{List as Window, gauge, unit_name};
use crate::config::Cursor;
use crate::event::EventHost;
use crate::facility::{
    self, Keeper, Key, List, NO, Patient, Place, PlaceKind, PlaceScreen, Rows, SAID, Se, TALK, Visit, se,
};
use crate::global::{GlobalWork, Unit};
use crate::guide::GuideOp;
use crate::level_rules::SUMMONED;
use crate::level_up::CURSE;
use crate::process::{ProcessFn, ProcessId, Scheduler};
use crate::sequence::{CallData, SequenceHooks};

pub const SEQUENCE: i32 = 0x1F;
const PROCESS: &str = "recover";
const PRIORITY: u32 = 0x401;
const PLACE: Place = Place { event: 0x321, bundle: "e801", music: "SHOPSND2_BGM00" };
const SCRIPT: &str = "dds3data/facility/scr/recover/message.bf.bytes";
const ROWS: usize = 9;

/// Procedures of its script.
const GREETING: usize = 0;
const WHO: usize = 1;
const DISPEL: usize = 2;
const WHOM_TO_RAISE: usize = 3;
const THANKS: usize = 4;
const ANYTHING_ELSE: usize = 5;
const CHAT: usize = 6;
const GOODBYE: usize = 7;
const NOBODY_HURT: usize = 8;
const NOT_CURSED: usize = 9;
const NOBODY_FALLEN: usize = 10;
const TOO_POOR: usize = 11;

const PRICE_CURSE: i32 = 400;
const PRICE_RAISE: i32 = 400;
const PRICE_STATUS: i32 = 100;
/// Macca for a point of magic; one for a point of life.
const PRICE_MAGIC: f32 = 2.5;
const MENDED: u16 = CLOSE | POISON | PARALYZE;

const SE_HEAL: &str = "SHOPSND2_SE00";
const SE_RAISE: &str = "SHOPSND2_SE01";
const SE_DISPEL: &str = "SHOPSND2_SE02";

/// The entries shown (two more are never there), with their texts' numbers.
const ENTRIES: [Entry; 5] = [Entry::Heal, Entry::Raise, Entry::Dispel, Entry::Talk, Entry::Leave];
const TEXTS: [i32; 5] = [5, 8, 9, 10, 11];
/// The titles of the entries' lists.
const TITLES: [i32; 3] = [0, 3, 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    Heal,
    Raise,
    Dispel,
    Talk,
    Leave,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Step {
    #[default]
    Root,
    /// Choosing whom to heal, or to raise.
    List {
        raise: bool,
    },
    Dispel,
    /// Something is said, then the menu comes again; whether it is about too little macca.
    Said(bool),
    Goodbye,
}

#[derive(Clone, Debug, Default)]
struct Fountain {
    keeper: Keeper,
    step: Step,
    greeted: bool,
    root: Cursor,
    /// The words before the list were said.
    ready: bool,
    units: Vec<(usize, i32)>,
    at: Window,
}

pub fn hooks<C: EventHost>() -> SequenceHooks<C> {
    SequenceHooks { start: Some(start::<C>), end: Some(end::<C>), check: Some(check::<C>) }
}

/// Entering: the call data is the visit.
fn start<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, _back: bool, data: Option<CallData>) -> i32 {
    let visit = data.as_ref().and_then(|d| d.downcast_ref::<Visit>()).copied().unwrap_or_default();
    log::info!("healing fountain {}", visit.number);
    facility::enter(ctx, &PLACE, visit);
    let appendix = ctx.language_appendix();
    ctx.load_event_bundle(&format!("{}{appendix}", PLACE.bundle));
    ctx.load_more_text(PLACE.bundle, "RECOVER_MES_DATA");
    let w = Fountain { keeper: Keeper::new(ctx, PLACE.bundle, SCRIPT), ..Fountain::default() };
    s.start(PROCESS, PRIORITY, 1, 1, Some(ProcessFn(run::<C>)), None, Some(Box::new(w)));
    1
}

fn check<C: EventHost>(_: &mut C, s: &mut Scheduler<C>) -> i32 {
    i32::from(s.find_by_name(PROCESS).is_none())
}

fn end<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>) -> i32 {
    facility::leave(ctx, s, &PLACE, PROCESS)
}

fn run<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    let mut w = s.data_mut(id)?.downcast_mut::<Fountain>()?.clone();
    if w.keeper.closed(ctx) {
        ctx.guide(GuideOp::Off);
        w.keeper.say(ctx, s, None);
        ctx.field_view().show_place(None);
        s.request_end(id);
        return None;
    }
    if w.keeper.shows(ctx) && !w.greeted {
        w.greeted = true;
        w.keeper.say(ctx, s, Some(GREETING));
    }
    if w.keeper.open(ctx, s, &PLACE) {
        w.tick(ctx, s);
    }
    if w.keeper.shows(ctx) {
        let hint = w.hint();
        w.keeper.hint(ctx, hint);
    }
    let screen = w.keeper.shows(ctx).then(|| w.screen(ctx));
    ctx.field_view().show_place(screen.as_ref());
    if let Some(d) = s.data_mut(id).and_then(|d| d.downcast_mut::<Fountain>()) {
        *d = w;
    }
    None
}

/// What healing a unit wholly costs.
fn price_of_healing(u: &Unit) -> i32 {
    let fallen = u.bad_status & DEAD != 0;
    let (most, most_magic) = crate::party::max_hp_mp(u);
    let magic = f32::from(i16::try_from(i32::from(most_magic) - i32::from(u.mp)).unwrap_or(0));
    // Raising gives a tenth of its life, which isn't paid for again.
    let given = if fallen { (i32::from(most) + 9) / 10 } else { 0 };
    let life = (f32::from(most) + magic * PRICE_MAGIC) as i32 - i32::from(u.hp) - given;
    let status = if u.bad_status & MENDED != 0 { PRICE_STATUS } else { 0 };
    life + status + if fallen { PRICE_RAISE } else { 0 }
}

fn hurt(u: &Unit) -> bool {
    let (life, magic) = crate::party::max_hp_mp(u);
    u.hp < life || u.mp < magic || u.bad_status & (MENDED | DEAD) != 0
}

/// Those that can be healed, or raised, and what it costs.
fn patients(g: &GlobalWork, raise: bool) -> Vec<(usize, i32)> {
    let order = g.stock_list.iter().take(usize::try_from(g.stock_count).unwrap_or(0));
    let known = order.filter_map(|&i| usize::try_from(i).ok()).filter(|&i| i < g.party.len());
    let (out, stock): (Vec<_>, Vec<_>) = known.partition(|&i| g.party[i].flag & SUMMONED != 0);
    let mut list = Vec::new();
    for k in out.into_iter().chain(stock) {
        let u = &g.party[k];
        if raise && u.bad_status & DEAD != 0 {
            list.push((k, PRICE_RAISE));
        } else if !raise && hurt(u) {
            list.push((k, price_of_healing(u)));
        }
    }
    list
}

fn raise(u: &mut Unit) {
    u.bad_status &= !DEAD;
    u.hp = (crate::party::max_hp_mp(u).0).div_ceil(10);
}

fn heal(u: &mut Unit) {
    u.bad_status &= !(DEAD | MENDED);
    (u.hp, u.mp) = crate::party::max_hp_mp(u);
}

impl Fountain {
    /// The button hints of where it stands.
    fn hint(&self) -> Option<&'static str> {
        Some(match self.step {
            Step::Root => "REC01",
            Step::List { raise } if self.ready => ["REC02", "REC03"][usize::from(raise)],
            Step::Dispel => "REC04",
            _ => return None,
        })
    }

    fn tick<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        match self.step {
            Step::Root => self.root(ctx, s),
            Step::List { raise } => self.list(ctx, s, raise),
            Step::Dispel => {
                if self.keeper.speaks(s) {
                    return;
                }
                if ctx.field().facility.signals[NO] {
                    return self.come_back(ctx, s);
                }
                let paid = ctx.global().macca >= PRICE_CURSE;
                if paid {
                    ctx.global().add_macca(-PRICE_CURSE);
                    ctx.global().party[0].bad_status &= !CURSE;
                    facility::se_named(ctx, SE_DISPEL);
                }
                self.tell(ctx, s, if paid { THANKS } else { TOO_POOR }, !paid);
            }
            Step::Said(_) => {
                ctx.field().facility.values[TALK] = 0;
                if !self.keeper.speaks(s) {
                    ctx.field().facility.values[TALK] = 2;
                    self.come_back(ctx, s);
                }
            }
            Step::Goodbye => {
                if !self.keeper.speaks(s) {
                    self.keeper.close(ctx);
                }
            }
        }
    }

    fn come_back<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        self.keeper.say(ctx, s, Some(ANYTHING_ELSE));
        self.step = Step::Root;
    }

    fn tell<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>, words: usize, poor: bool) {
        self.keeper.say(ctx, s, Some(words));
        self.step = Step::Said(poor);
    }

    fn goodbye<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        self.root.at = ENTRIES.len() - 1;
        self.keeper.say(ctx, s, Some(GOODBYE));
        self.step = Step::Goodbye;
    }

    fn root<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        ctx.field().facility.values[TALK] = 0;
        match facility::key(ctx, false) {
            Some(Key::Ok) => {
                se(ctx, Se::Ok);
                match ENTRIES[self.root.at] {
                    e @ (Entry::Heal | Entry::Raise) => {
                        let raise = e == Entry::Raise;
                        if !self.list_units(ctx, raise) {
                            let words = if raise { NOBODY_FALLEN } else { NOBODY_HURT };
                            return self.tell(ctx, s, words, false);
                        }
                        self.ready = false;
                        self.keeper.say(ctx, s, Some(if raise { WHOM_TO_RAISE } else { WHO }));
                        self.step = Step::List { raise };
                    }
                    Entry::Dispel => {
                        if ctx.global().party[0].bad_status & CURSE == 0 {
                            return self.tell(ctx, s, NOT_CURSED, false);
                        }
                        ctx.field().facility.signals[NO] = false;
                        self.keeper.say(ctx, s, Some(DISPEL));
                        self.step = Step::Dispel;
                    }
                    Entry::Talk => {
                        ctx.field().facility.values[TALK] = 1;
                        self.tell(ctx, s, CHAT, false);
                    }
                    Entry::Leave => self.goodbye(ctx, s),
                }
            }
            Some(Key::Cancel) => {
                se(ctx, Se::Cancel);
                self.goodbye(ctx, s);
            }
            Some(Key::Row(by)) => {
                self.root.step(by, ENTRIES.len());
                if self.root.stop != 2 {
                    se(ctx, Se::Cursor);
                }
            }
            _ if !facility::held(ctx) => self.root.step(0, ENTRIES.len()),
            _ => {}
        }
    }

    /// List those the entry is for; whether there are any.
    fn list_units<C: EventHost>(&mut self, ctx: &mut C, raise: bool) -> bool {
        self.units = patients(ctx.global(), raise);
        self.at = Window::in_window(self.units.len(), ROWS);
        !self.units.is_empty()
    }

    fn list<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>, raises: bool) {
        if !self.ready {
            if ctx.field().facility.signals[SAID] {
                self.ready = true;
                self.keeper.say(ctx, s, None);
            }
            return;
        }
        match facility::key(ctx, false) {
            Some(Key::Ok) => {
                let Some(&(k, price)) = self.units.get(self.at.at()) else { return };
                if ctx.global().macca < price {
                    return se(ctx, Se::Refused);
                }
                se(ctx, Se::Ok);
                ctx.global().add_macca(-price);
                let u = &mut ctx.global().party[k];
                if raises {
                    raise(u)
                } else {
                    heal(u)
                }
                log::info!("unit {k} {} for {price} macca", if raises { "raised" } else { "healed" });
                facility::se_named(ctx, if raises { SE_RAISE } else { SE_HEAL });
                if !self.list_units(ctx, raises) {
                    self.come_back(ctx, s);
                }
            }
            Some(Key::Cancel) => {
                se(ctx, Se::Cancel);
                self.come_back(ctx, s);
            }
            Some(Key::Row(by)) => {
                self.at.step(by);
                if self.at.stop != 2 {
                    se(ctx, Se::Cursor);
                }
            }
            _ if !facility::held(ctx) => self.at.step(0),
            _ => {}
        }
    }

    fn screen<C: EventHost>(&self, ctx: &mut C) -> PlaceScreen {
        let text = |ctx: &C, n: i32| ctx.localized(&format!("<RECOVER_L{n:04}>"));
        let macca = ctx.global().macca;
        let said = ctx.field().facility.signals[SAID];
        let list = match self.step {
            Step::List { raise } => {
                let mut rows = Vec::new();
                for (i, &(k, price)) in self.units.iter().enumerate().skip(self.at.top).take(ROWS) {
                    let u = ctx.global().party[k].clone();
                    let (life, magic) = crate::party::max_hp_mp(&u);
                    let fallen = u.bad_status == DEAD;
                    rows.push(Patient {
                        name: unit_name(ctx, &u),
                        color: facility::color(self.ready && i == self.at.at(), macca < price),
                        life: gauge(u.hp, life),
                        magic: gauge(u.mp, magic),
                        most: [life.into(), magic.into()],
                        sign: status_sign(u.bad_status),
                        fallen,
                    });
                }
                Some(List {
                    title: text(ctx, TITLES[usize::from(raise)]),
                    rows: Some(Rows::Patients(rows)),
                    row: self.at.row,
                    cursor: self.ready,
                    more: [self.at.top > 0, self.at.top + ROWS < self.units.len()],
                })
            }
            Step::Dispel | Step::Said(true) => {
                let title = text(ctx, TITLES[2]);
                Some(List { title, rows: None, row: 0, cursor: false, more: [false; 2] })
            }
            _ => None,
        };
        let entries = list.is_none().then(|| {
            let ids = TEXTS.map(|n| format!("<RECOVER_L{n:04}>"));
            let cursor = (self.step == Step::Root && said).then_some(self.root.at);
            (facility::entries(ctx, &ids, self.root.at), cursor)
        });
        let fee = match self.step {
            Step::List { .. } => self.units.get(self.at.at()).map_or(0, |u| u.1),
            _ => PRICE_CURSE,
        };
        let fee_shown = match self.step {
            Step::List { .. } => self.ready,
            s => matches!(s, Step::Dispel | Step::Said(true)),
        };
        PlaceScreen { kind: PlaceKind::Fountain, entries, list, macca, fee, fee_shown }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level_rules::HERO;

    fn unit(hp: u16, mp: u16, bad_status: u16) -> Unit {
        let mut u =
            Unit { flag: 1 | HERO | SUMMONED, level: 10, stats: [5; 6], bad_status, ..Unit::default() };
        (u.max_hp, u.max_mp) = crate::party::max_hp_mp(&u);
        (u.hp, u.mp) = (u.max_hp - hp, u.max_mp - mp);
        u
    }

    #[test]
    fn healing_costs_what_is_missing() {
        assert_eq!(price_of_healing(&unit(0, 0, 0)), 0);
        assert_eq!(price_of_healing(&unit(7, 0, 0)), 7);
        assert_eq!(price_of_healing(&unit(7, 4, 0)), 17);
        assert_eq!(price_of_healing(&unit(0, 0, POISON | CLOSE)), 100);
        let mut u = unit(0, 0, DEAD);
        let most = i32::from(u.max_hp);
        u.hp = 0;
        assert_eq!(price_of_healing(&u), most - (most + 9) / 10 + 400);
    }

    #[test]
    fn the_fallen_are_raised_with_a_tenth() {
        let mut u = unit(0, 3, DEAD);
        u.hp = 0;
        raise(&mut u);
        assert_eq!((u.bad_status, u.hp), (0, u.max_hp.div_ceil(10)));
        u.bad_status = POISON | CURSE;
        heal(&mut u);
        assert_eq!((u.bad_status, u.hp, u.mp), (CURSE, u.max_hp, u.max_mp));
        assert!(!hurt(&u));
    }
}
