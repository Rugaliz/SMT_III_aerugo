//! The compendium: the party's demons are registered as they are, and those registered can be called again for macca.
//!
//! Not ported: a demon's profile and the free view of its model.

use crate::camp::List as Window;
use crate::event::EventHost;
use crate::facility::{self, BookRow, Keeper, Key, List, NO, Named, Records, Rows, SAID, Se, se};
use crate::field::{VARIABLE_DEMON, VARIABLE_NUMBER, VARIABLE_RACE, variable_text};
use crate::fusion;
use crate::global::{GlobalWork, Unit};
use crate::input::Check;
use crate::level_up::{Extras, LevelScreen, StatusScreen};
use crate::party;
use crate::process::Scheduler;
use crate::trade::{join, stock_full};

/// Procedures of the cathedral's script: whom to register, whether this one, a call and why there is none, and
/// whether to register all.
const WHOM: usize = 15;
const THIS_ONE: usize = 16;
const CALL: usize = 17;
const NO_CALL: usize = 18;
const ALL: usize = 19;
/// The value they read: the only one was registered, or what stands against a call.
const V_WHY: usize = 8;
const POOR: i32 = 0;
const HAVE_IT: i32 = 1;
const FULL: i32 = 2;
const TOO_STRONG: i32 = 3;

const SE_CALLED: &str = "COMSE_SE11";
const REGISTER_ROWS: usize = 12;
const READ_ROWS: usize = 9;
const FIRST: usize = 4;
const PLACES: usize = 16;
const IN_USE: u32 = 1;
const AWAY: u32 = 0x10;
const FALLEN: u16 = 0x800;
/// What of a unit's flags is recorded.
const KEPT_FLAGS: u32 = 0x240;
/// Two that come with downloads (left out), and one demon in two forms.
const DOWNLOADED: [u16; 2] = [0xBF, 0xC0];
const TWO_FORMS: [u16; 2] = [0xC2, 0xCF];
/// The stats a price is made of.
const PRICED: [usize; 5] = [0, 2, 3, 4, 5];
const STAT_MOST: i32 = 40;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Register,
    RegisterAll,
    /// A unit as it is, or as it was registered; and whether it is asked about.
    Compare {
        before: bool,
        asked: bool,
    },
    Read,
    Stats,
    /// The call is talked about; whether it is possible, and done.
    Call {
        can: bool,
        done: bool,
    },
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Compendium {
    page: Page,
    /// The units that are not as they were registered.
    units: Vec<usize>,
    ready: bool,
    /// The entries by race and by level, and which order is on.
    orders: [Vec<usize>; 2],
    by_level: usize,
    at: Window,
    aside: bool,
    status: StatusScreen,
}

/// The unit's entry.
fn entry(g: &GlobalWork, id: u16) -> Option<&Unit> {
    g.compendium.entries.iter().find(|e| e.id == id)
}

/// Whether a unit is not as it was registered (the order of its skills doesn't matter).
fn changed(u: &Unit, e: &Unit) -> bool {
    let stats =
        |u: &Unit| PRICED.map(|i| (u.stats[i], u.skill_stats[i], u.spirit_stats[i], u.level_stats[i]));
    let plain = |u: &Unit| (u.max_hp, u.max_mp, u.exp, u.level, u.before, u.before_exp, u.skills.len());
    e.flag != u.flag & KEPT_FLAGS
        || plain(u) != plain(e)
        || stats(u) != stats(e)
        || e.skills.iter().any(|s| !u.skills.iter().any(|t| *t as u16 == *s as u16))
}

/// The units that can be registered: those that changed (one never registered is, without a word).
fn to_register(g: &mut GlobalWork) -> Vec<usize> {
    let mut list = Vec::new();
    for k in FIRST..PLACES.min(g.party.len()) {
        let u = g.party[k].clone();
        if u.flag & IN_USE == 0 || u.flag & AWAY != 0 || u.bad_status & FALLEN != 0 {
            continue;
        }
        match entry(g, u.id) {
            None => {
                party::record(g, &u, false);
            }
            Some(e) if changed(&u, e) => list.push(k),
            Some(_) => {}
        }
    }
    list
}

pub(crate) fn can_register(g: &mut GlobalWork) -> bool {
    !to_register(g).is_empty()
}

fn stat(u: &Unit, i: usize) -> i32 {
    let all = [u.stats[i], u.skill_stats[i], u.spirit_stats[i], u.level_stats[i]];
    all.iter().map(|&s| i32::from(s)).sum::<i32>().clamp(1, STAT_MOST)
}

/// What calling a registered demon costs: half when the compendium is complete.
fn price(e: &Unit, complete: bool) -> i32 {
    let sum: i32 = PRICED.iter().map(|&i| stat(e, i)).sum();
    let price = sum * sum / 20 * 100;
    if complete { price / 2 } else { price }
}

/// What stands against calling an entry.
fn against(g: &GlobalWork, e: &Unit, price: i32) -> Option<i32> {
    let there = |id: u16| party::find_demon(g, id.into()).is_some();
    let other = TWO_FORMS.contains(&e.id) && TWO_FORMS.iter().any(|&id| there(id));
    if there(e.id) || other {
        Some(HAVE_IT)
    } else if stock_full(g) {
        Some(FULL)
    } else if e.level > g.party[0].level {
        Some(TOO_STRONG)
    } else if g.macca < price {
        Some(POOR)
    } else {
        None
    }
}

/// The demon as it was registered, whole.
fn recorded(e: &Unit) -> Unit {
    Unit { flag: e.flag | IN_USE, hp: e.max_hp, mp: e.max_mp, ..e.clone() }
}

fn orders(g: &GlobalWork) -> [Vec<usize>; 2] {
    let entries = &g.compendium.entries;
    let mut by_race: Vec<usize> =
        (0..entries.len()).filter(|&i| !DOWNLOADED.contains(&entries[i].id)).collect();
    let mut by_level = by_race.clone();
    let level = |i: usize| std::cmp::Reverse(entries[i].level);
    by_race.sort_by_key(|&i| (fusion::race(entries[i].id), level(i)));
    by_level.sort_by_key(|&i| (level(i), fusion::race(entries[i].id)));
    [by_race, by_level]
}

impl Compendium {
    /// Open it to register units.
    pub(crate) fn register<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, keeper: &mut Keeper) -> Self {
        let mut w = Self::default();
        w.list_units(ctx, s, keeper);
        w
    }

    /// Open it to look at the entries.
    pub(crate) fn read<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, keeper: &mut Keeper) -> Self {
        keeper.say(ctx, s, None);
        let orders = orders(ctx.global());
        let at = Window::in_window(orders[0].len(), READ_ROWS);
        Self { page: Page::Read, orders, at, ..Self::default() }
    }

    fn list_units<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>, keeper: &mut Keeper) {
        self.close_stats(ctx);
        self.units = to_register(ctx.global());
        let at = self.at.at();
        self.at = Window::in_window(self.units.len(), REGISTER_ROWS);
        self.at.go_to(at.min(self.units.len().saturating_sub(1)));
        self.ready = false;
        self.page = Page::Register;
        keeper.say(ctx, s, Some(WHOM));
    }

    pub(crate) fn close_stats<C: EventHost>(&mut self, ctx: &mut C) {
        if std::mem::take(&mut self.aside) {
            ctx.field_view().show_camp(None);
            ctx.set_scene_aside(false);
        }
    }

    fn open_stats<C: EventHost>(&mut self, ctx: &mut C, page: Page) {
        self.page = page;
        self.status = StatusScreen::default();
        self.aside = true;
        ctx.set_scene_aside(true);
    }

    fn chosen<'a>(&self, g: &'a GlobalWork) -> Option<&'a Unit> {
        let i = *self.orders[self.by_level].get(self.at.at())?;
        g.compendium.entries.get(i)
    }

    fn cost<C: EventHost>(ctx: &mut C, e: &Unit) -> i32 {
        price(e, party::completion(ctx.global()) >= 100)
    }

    /// The button hints of the page.
    pub(crate) fn hint(&self) -> Option<&'static str> {
        Some(match self.page {
            Page::Register => "CMB11",
            Page::RegisterAll => "CMB12",
            Page::Compare { .. } => "CMB13",
            Page::Read => "CMB15",
            Page::Stats => "CMB16",
            _ => return None,
        })
    }

    /// One tick; whether it was closed.
    pub(crate) fn tick<C: EventHost>(
        &mut self,
        ctx: &mut C,
        s: &mut Scheduler<C>,
        keeper: &mut Keeper,
    ) -> bool {
        match self.page {
            Page::Register => return self.choose_unit(ctx, s, keeper),
            Page::RegisterAll if !keeper.speaks(s) => {
                if !ctx.field().facility.signals[SAID] {
                    self.list_units(ctx, s, keeper);
                    return false;
                }
                for &k in &self.units {
                    let u = ctx.global().party[k].clone();
                    party::record(ctx.global(), &u, true);
                }
                log::info!("{} units registered", self.units.len());
                return true;
            }
            Page::Compare { before, asked: false } => self.compare(ctx, s, keeper, before),
            Page::Compare { asked: true, .. } if !keeper.speaks(s) => {
                if ctx.field().facility.signals[SAID] {
                    let u = ctx.global().party[self.units[self.at.at()]].clone();
                    party::record(ctx.global(), &u, true);
                    log::info!("demon {} registered", u.id);
                    if self.units.len() < 2 {
                        self.close_stats(ctx);
                        return true;
                    }
                }
                self.list_units(ctx, s, keeper);
            }
            Page::Read => return self.choose_entry(ctx),
            Page::Stats => self.look(ctx, s, keeper),
            Page::Call { can, done } => {
                if can && !done && ctx.field().facility.signals[SAID] {
                    let Some(e) = self.chosen(ctx.global()).cloned() else { return false };
                    let cost = Self::cost(ctx, &e);
                    ctx.global().macca -= cost;
                    join(ctx.global(), &recorded(&e));
                    log::info!("demon {} called for {cost}", e.id);
                    facility::se_named(ctx, SE_CALLED);
                    self.page = Page::Call { can, done: true };
                } else if !keeper.speaks(s) {
                    if done {
                        self.close_stats(ctx);
                        self.page = Page::Read;
                    } else {
                        self.page = Page::Stats;
                    }
                }
            }
            _ => {}
        }
        false
    }

    /// Move the list's cursor.
    fn step<C: EventHost>(&mut self, ctx: &mut C, key: Option<Key>, pages: bool) {
        let page = |b| pages && ctx.name_pad(b, 0, Check::Repeat);
        let held = pages && (ctx.name_pad(4, 0, Check::Press) || ctx.name_pad(5, 0, Check::Press));
        let turn = i32::from(page(5)) - i32::from(page(4));
        match key {
            Some(Key::Row(by)) => {
                self.at.step(by);
                if self.at.stop != 2 {
                    se(ctx, Se::Cursor);
                }
            }
            _ if turn != 0 => {
                if self.at.page(turn) {
                    se(ctx, Se::Cursor);
                }
            }
            _ if !held && !facility::held(ctx) => self.at.step(0),
            _ => {}
        }
    }

    fn choose_unit<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>, keeper: &mut Keeper) -> bool {
        if !self.ready {
            if ctx.field().facility.signals[SAID] {
                self.ready = true;
                keeper.say(ctx, s, None);
            }
            return false;
        }
        match facility::key(ctx, false) {
            Some(Key::Ok) => {
                se(ctx, Se::Ok);
                self.open_stats(ctx, Page::Compare { before: false, asked: false });
            }
            Some(Key::Cancel) => {
                se(ctx, Se::Cancel);
                return true;
            }
            _ if ctx.name_pad(0, 1, Check::Trigger) => {
                se(ctx, Se::Ok);
                keeper.say(ctx, s, Some(ALL));
                self.page = Page::RegisterAll;
            }
            key => self.step(ctx, key, false),
        }
        false
    }

    fn compare<C: EventHost>(
        &mut self,
        ctx: &mut C,
        s: &mut Scheduler<C>,
        keeper: &mut Keeper,
        before: bool,
    ) {
        let side = |b| ctx.name_pad(b, 1, Check::Trigger);
        match facility::key(ctx, false) {
            Some(Key::Ok) => {
                se(ctx, Se::Ok);
                ctx.field().facility.values[V_WHY] = (self.units.len() < 2).into();
                keeper.say(ctx, s, Some(THIS_ONE));
                self.show(Page::Compare { before: false, asked: true });
            }
            Some(Key::Cancel) => {
                se(ctx, Se::Cancel);
                self.list_units(ctx, s, keeper);
            }
            Some(Key::Row(by)) => self.next(ctx, by),
            _ if side(8) || side(10) => {
                se(ctx, Se::Cursor);
                self.show(Page::Compare { before: !before, asked: false });
            }
            _ => {}
        }
    }

    fn show(&mut self, page: Page) {
        if self.page != page {
            self.status = StatusScreen::default();
        }
        self.page = page;
    }

    /// The next demon of the list, while its stats are shown.
    fn next<C: EventHost>(&mut self, ctx: &mut C, by: i32) {
        let at = self.at.at();
        self.at.step(0);
        self.at.step(by);
        if self.at.at() != at {
            self.status = StatusScreen::default();
        }
        se(ctx, Se::Cursor);
    }

    fn choose_entry<C: EventHost>(&mut self, ctx: &mut C) -> bool {
        let side = |b| ctx.name_pad(b, 1, Check::Trigger);
        if side(8) || side(10) {
            let entry = self.orders[self.by_level].get(self.at.at()).copied();
            self.by_level ^= 1;
            if let Some(i) = self.orders[self.by_level].iter().position(|&e| Some(e) == entry) {
                self.at.go_to(i);
            }
            se(ctx, Se::Cursor);
            return false;
        }
        match facility::key(ctx, false) {
            Some(Key::Ok) if self.chosen(ctx.global()).is_some() => {
                se(ctx, Se::Ok);
                self.open_stats(ctx, Page::Stats);
            }
            Some(Key::Cancel) => {
                se(ctx, Se::Cancel);
                return true;
            }
            key => self.step(ctx, key, true),
        }
        false
    }

    fn look<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>, keeper: &mut Keeper) {
        let side = |b| ctx.name_pad(b, 1, Check::Trigger);
        match facility::key(ctx, false) {
            Some(Key::Ok) => {
                let Some(e) = self.chosen(ctx.global()).cloned() else { return };
                se(ctx, Se::Ok);
                let cost = Self::cost(ctx, &e);
                let why = against(ctx.global(), &e, cost);
                let f = &mut ctx.field().facility;
                f.signals[NO] = false;
                f.values[V_WHY] = why.unwrap_or(0);
                keeper.say(ctx, s, Some(if why.is_none() { CALL } else { NO_CALL }));
                for (n, kind, value) in [(0, VARIABLE_NUMBER, cost), (1, VARIABLE_DEMON, e.id.into())] {
                    let text = variable_text(ctx, kind, value).unwrap_or_default();
                    keeper.tell(ctx, s, n, text);
                }
                self.page = Page::Call { can: why.is_none(), done: false };
            }
            Some(Key::Cancel) => {
                se(ctx, Se::Cancel);
                self.close_stats(ctx);
                self.page = Page::Read;
            }
            Some(Key::Row(by)) => self.next(ctx, by),
            _ if side(8) || side(10) => log::warn!("a demon's profile and free view are not ported"),
            _ => {}
        }
    }

    /// The stats, while they are open.
    pub(crate) fn stats<C: EventHost>(&mut self, ctx: &mut C) -> Option<LevelScreen> {
        if !self.aside {
            return None;
        }
        let (u, tabs, tab) = if let Page::Compare { before, .. } = self.page {
            let u = ctx.global().party[self.units[self.at.at()]].clone();
            let old = entry(ctx.global(), u.id).filter(|_| before).map(recorded);
            (old.unwrap_or(u), &[23, 24][..], usize::from(!before))
        } else {
            (recorded(self.chosen(ctx.global())?), &[27, 28, 29][..], 1)
        };
        let tabs = tabs.iter().map(|n| ctx.localized(&format!("<COMBINE_L{n:04}>"))).collect();
        Some(self.status.show_with(ctx, &u, Extras { tabs, tab, ..Extras::default() }))
    }

    /// The list.
    pub(crate) fn list<C: EventHost>(&self, ctx: &mut C) -> List {
        let registering = matches!(self.page, Page::Register | Page::RegisterAll);
        let (len, window) = if registering {
            (self.units.len(), REGISTER_ROWS)
        } else {
            (self.orders[self.by_level].len(), READ_ROWS)
        };
        let cursor = !registering || self.ready && self.page == Page::Register;
        let ratio = party::completion(ctx.global());
        let mut rows: Vec<BookRow> = Vec::new();
        let mut group = None;
        for i in (self.at.top..len).take(window) {
            let u = if registering {
                ctx.global().party[self.units[i]].clone()
            } else {
                ctx.global().compendium.entries[self.orders[self.by_level][i]].clone()
            };
            let race = fusion::race(u.id);
            let own = if self.by_level == 1 { u.level / 10 } else { race.into() };
            let begins = group.replace(own).is_some_and(|g| g != own);
            rows.push(BookRow {
                unit: Named {
                    race: variable_text(ctx, VARIABLE_RACE, race.into()).unwrap_or_default(),
                    name: variable_text(ctx, VARIABLE_DEMON, u.id.into()).unwrap_or_default(),
                    level: u.level.into(),
                    color: facility::color(cursor && i == self.at.at(), false),
                },
                most: [u.max_hp.into(), u.max_mp.into()],
                price: price(&u, ratio >= 100),
                begins: begins && !registering,
            });
        }
        let sorts = [25, 26].map(|n| ctx.localized(&format!("<COMBINE_L{n:04}>")));
        let title = ctx.localized(&format!("<FCLETC_L{:04}>", i32::from(!registering)));
        List {
            title,
            rows: Some(Rows::Records(Records {
                rows,
                registering,
                ratio,
                sorts,
                by_level: self.by_level == 1,
            })),
            row: self.at.row,
            cursor,
            more: [self.at.top > 0, self.at.top + window < len],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(ids: &[u16]) -> GlobalWork {
        let mut g = GlobalWork::default();
        party::new_game(&mut g);
        g.party[0].level = 60;
        g.macca = 1_000_000;
        for &id in ids {
            let u = party::demon_unit(&g, id);
            join(&mut g, &u);
        }
        g
    }

    #[test]
    fn only_units_that_changed_are_registered() {
        let mut g = game(&[40, 60]);
        assert_eq!(to_register(&mut g), []);
        let k = party::find_demon(&g, 60).unwrap();
        g.party[k].exp += 10;
        assert_eq!(to_register(&mut g), [k]);
        let u = g.party[k].clone();
        party::record(&mut g, &u, true);
        assert!(!can_register(&mut g));
        // Skills in another order are the same skills.
        g.party[k].skills.reverse();
        assert!(!can_register(&mut g));
    }

    #[test]
    fn a_price_follows_the_stats() {
        let g = game(&[]);
        let mut u = party::demon_unit(&g, 40);
        u.stats = [4, 0, 4, 4, 4, 4];
        [u.skill_stats, u.spirit_stats, u.level_stats] = [[0; 6]; 3];
        assert_eq!((price(&u, false), price(&u, true)), (2000, 1000));
        u.stats = [40, 0, 40, 40, 40, 40];
        u.spirit_stats = [9; 6];
        assert_eq!(price(&u, false), 200_000);
    }

    #[test]
    fn what_stands_against_a_call() {
        let mut g = game(&[40]);
        let e = |g: &GlobalWork, id| party::demon_unit(g, id);
        assert_eq!(against(&g, &e(&g, 40), 0), Some(HAVE_IT));
        assert_eq!(against(&g, &e(&g, 60), 1_000_001), Some(POOR));
        assert_eq!(against(&g, &e(&g, 60), 100), None);
        g.party[0].level = 1;
        assert_eq!(against(&g, &e(&g, 60), 100), Some(TOO_STRONG));
        g.max_stock = 1;
        assert_eq!(against(&g, &e(&g, 60), 100), Some(FULL));
    }

    #[test]
    fn entries_go_by_race_or_by_level() {
        let g = game(&[40, 60, 80, 100, 120]);
        let [by_race, by_level] = orders(&g);
        let e = |i: &usize| &g.compendium.entries[*i];
        assert!(by_race.is_sorted_by_key(|i| fusion::race(e(i).id)));
        assert!(by_level.is_sorted_by_key(|i| std::cmp::Reverse(e(i).level)));
    }
}
