//! The shop that takes gems: items and demons for them.
//!
//! Not ported: the mouse.

use crate::camp::{List as Window, Shown};
use crate::config::Cursor;
use crate::event::EventHost;
use crate::facility::{
    self, Gem, Keeper, Key, List, NO, Offer, Place, PlaceKind, PlaceScreen, Rows, SAID, Se, TALK, Visit, se,
};
use crate::field::{VARIABLE_DEMON, VARIABLE_ITEM, variable_text};
use crate::global::{GlobalWork, Unit};
use crate::guide::GuideOp;
use crate::level_up::StatusScreen;
use crate::party;
use crate::process::{ProcessFn, ProcessId, Scheduler};
use crate::rng::Rng;
use crate::sequence::{CallData, SequenceHooks};
use crate::shop::{give, magatama, owned};
use crate::trade_tables::{ALWAYS, CHANCES, DemonTrade, ITEMS, OFFERED, SOULS, SPIRITS, VARIANTS};

pub const SEQUENCE: i32 = 0x1E;
const PROCESS: &str = "rag";
const PRIORITY: u32 = 0x403;
const PLACE: Place = Place { event: 0x323, bundle: "e803", music: "SHOPSN10_BGM00" };
const SCRIPT: &str = "dds3data/facility/scr/rag/message.bf.bytes";
const SE_WELCOME: &str = "SHOPSN10_SE00";
const ROWS: usize = 10;

/// Procedures of its script; what is asked first follows the greeting, by kind.
const GREETING: usize = 0;
const NO_ROOM: usize = 4;
const HAVE_IT: usize = 5;
const STOCK_FULL: usize = 6;
const TOO_STRONG: usize = 7;
const CONFIRM: usize = 8;
const THANKS: usize = 9;
const ANYTHING_ELSE: usize = 10;
const CHAT: usize = 11;
const GOODBYE: usize = 12;

/// Values its scripts read: magatama on offer, what is traded, and whether it is a demon.
const V_MAGATAMA: usize = 4;
const V_NUMBER: usize = 8;
const V_DEMON: usize = 9;

const MOST: u8 = 99;
const TEXTS: [i32; 5] = [3, 4, 5, 6, 7];
const TALKS: usize = 3;
const LEAVE: usize = 4;
/// Exchanges drawn while shuffling.
const SHUFFLES: usize = 16;
/// The most demons listed of a kind (the drawn ones are fewer).
const LISTED: usize = 8;
const UNITS_FROM: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Kind {
    #[default]
    Item,
    Spirit,
    Soul,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Step {
    #[default]
    Root,
    List,
    /// The demon's stats, until it is taken.
    Stats,
    Confirm,
    Thanks,
    /// Something is wrong; whether the stats are open.
    Wrong(bool),
    Said,
    Goodbye,
}

#[derive(Clone, Debug, Default)]
struct Trade {
    keeper: Keeper,
    step: Step,
    greeted: bool,
    root: Cursor,
    kind: Kind,
    ready: bool,
    items: Vec<u8>,
    spirits: Vec<u8>,
    souls: Vec<u8>,
    at: Window,
    demon: Unit,
    /// Its stats are on the screen, the shop's scene put aside.
    aside: bool,
    status: StatusScreen,
}

pub fn hooks<C: EventHost>() -> SequenceHooks<C> {
    SequenceHooks { start: Some(start::<C>), end: Some(end::<C>), check: Some(check::<C>) }
}

/// Entering: the call data is the visit.
fn start<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, _back: bool, data: Option<CallData>) -> i32 {
    let visit = data.as_ref().and_then(|d| d.downcast_ref::<Visit>()).copied().unwrap_or_default();
    log::info!("gem shop {}", visit.number);
    facility::enter(ctx, &PLACE, visit);
    let appendix = ctx.language_appendix();
    ctx.load_event_bundle(&format!("{}{appendix}", PLACE.bundle));
    for (bundle, name) in [(PLACE.bundle, "RAG_MES_DATA"), ("common", "CAMP"), ("common", "DATITEMHELP")] {
        ctx.load_more_text(bundle, name);
    }
    let mut w = Trade { keeper: Keeper::new(ctx, PLACE.bundle, SCRIPT), ..Trade::default() };
    w.list_items(ctx);
    let mut rng = *ctx.generator();
    w.spirits = draw(&mut rng);
    w.souls = draw(&mut rng);
    *ctx.generator() = rng;
    s.start(PROCESS, PRIORITY, 1, 1, Some(ProcessFn(run::<C>)), None, Some(Box::new(w)));
    1
}

fn check<C: EventHost>(_: &mut C, s: &mut Scheduler<C>) -> i32 {
    i32::from(s.find_by_name(PROCESS).is_none())
}

fn end<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>) -> i32 {
    ctx.field_view().show_camp(None);
    facility::leave(ctx, s, &PLACE, PROCESS)
}

fn run<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    let mut w = s.data_mut(id)?.downcast_mut::<Trade>()?.clone();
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
    let first = !w.keeper.started();
    if w.keeper.open(ctx, s, &PLACE) {
        w.tick(ctx, s);
    }
    if w.keeper.shows(ctx) {
        let hint = w.hint();
        w.keeper.hint(ctx, hint);
    }
    if first {
        facility::se_named(ctx, SE_WELCOME);
    }
    if w.aside {
        let screen = w.status.show_unit(ctx, &w.demon);
        ctx.field_view().show_place(None);
        ctx.field_view().show_camp(Some(Shown::Status(&screen)));
    } else {
        let screen = w.keeper.shows(ctx).then(|| w.screen(ctx));
        ctx.field_view().show_place(screen.as_ref());
    }
    if let Some(d) = s.data_mut(id).and_then(|d| d.downcast_mut::<Trade>()) {
        *d = w;
    }
    None
}

/// The demons of a kind on offer this time: some always, and others drawn.
fn draw(rng: &mut Rng) -> Vec<u8> {
    let left = LISTED - ALWAYS.len();
    let count = rng.below(left as u32) as usize;
    let mut order: Vec<usize> = (0..left).collect();
    for _ in 0..SHUFFLES {
        let (a, b) = (rng.below(left as u32) as usize, rng.below(left as u32) as usize);
        order.swap(a, b);
    }
    let mut list = ALWAYS.to_vec();
    for &k in &order[..count] {
        let r = rng.below(u32::from(CHANCES[CHANCES.len() - 1]) + 1);
        list.push(CHANCES.iter().position(|&c| r <= c.into()).map_or(0, |v| VARIANTS[k][v]));
    }
    list.sort_unstable();
    list
}

/// The demon of an offer.
fn demon(g: &GlobalWork, d: &DemonTrade) -> Unit {
    let mut u = party::demon_unit(g, d.id);
    if d.own {
        u.level = d.level.into();
        u.stats = d.stats;
        u.skills = d.skills.iter().map(|&s| s.into()).collect();
        u.exp = crate::battle_rewards::exp_at(&u, d.level.into()) as u32;
    }
    (u.max_hp, u.max_mp) = party::max_hp_mp(&u);
    (u.hp, u.mp) = (u.hp.min(u.max_hp), u.mp.min(u.max_mp));
    u
}

fn have(g: &GlobalWork, gems: &[(u16, i32)]) -> bool {
    gems.iter().all(|&(i, n)| i32::from(g.items[usize::from(i)]) >= n)
}

/// Take the demon into the stock, whole, and record it.
pub(crate) fn join(g: &mut GlobalWork, u: &Unit) {
    let Some(k) = (UNITS_FROM..g.party.len()).find(|&k| g.party[k].flag == 0) else { return };
    g.party[k] = Unit { hp: u.max_hp, mp: u.max_mp, ..u.clone() };
    let count = usize::try_from(g.stock_count).unwrap_or(0);
    if let Some(slot) = g.stock_list.get_mut(count) {
        *slot = k as i32;
    }
    g.stock_count += 1;
    let u = g.party[k].clone();
    party::record(g, &u, false);
}

pub(crate) fn stock_full(g: &GlobalWork) -> bool {
    let most = usize::try_from(g.max_stock).unwrap_or(0);
    g.party.iter().skip(UNITS_FROM).take(most).all(|u| u.flag != 0)
}

impl Trade {
    /// The button hints of where it stands.
    fn hint(&self) -> Option<&'static str> {
        Some(match self.step {
            Step::Root => "RAG01",
            Step::List if self.ready => match self.kind {
                Kind::Item => "RAG02",
                Kind::Spirit => "RAG04",
                Kind::Soul => "RAG06",
            },
            Step::Stats => "RAG05",
            Step::Confirm => "RAG03",
            _ => return None,
        })
    }

    fn list_items<C: EventHost>(&mut self, ctx: &mut C) {
        let g = ctx.global();
        self.items = OFFERED.iter().copied().filter(|&i| !owned(g, ITEMS[usize::from(i)].0)).collect();
        self.items.sort_unstable();
        let any = self.items.iter().any(|&i| magatama(ITEMS[usize::from(i)].0).is_some());
        ctx.field().facility.values[V_MAGATAMA] = any.into();
    }

    fn list(&self) -> &[u8] {
        match self.kind {
            Kind::Item => &self.items,
            Kind::Spirit => &self.spirits,
            Kind::Soul => &self.souls,
        }
    }

    fn demons(&self) -> &'static [DemonTrade] {
        if self.kind == Kind::Soul { &SOULS } else { &SPIRITS }
    }

    /// What an offer takes.
    fn gems(&self, i: u8) -> &'static [(u16, i32)] {
        match self.kind {
            Kind::Item => ITEMS[usize::from(i)].1,
            _ => self.demons()[usize::from(i)].gems,
        }
    }

    fn chosen(&self) -> Option<u8> {
        self.list().get(self.at.at()).copied()
    }

    fn what<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        self.close_stats(ctx);
        self.ready = false;
        self.keeper.say(ctx, s, Some(1 + self.kind as usize));
        self.step = Step::List;
    }

    fn close_stats<C: EventHost>(&mut self, ctx: &mut C) {
        if std::mem::take(&mut self.aside) {
            ctx.field_view().show_camp(None);
            ctx.set_scene_aside(false);
        }
    }

    fn come_back<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        self.keeper.say(ctx, s, Some(ANYTHING_ELSE));
        self.step = Step::Root;
    }

    fn wrong<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>, words: usize) {
        self.keeper.say(ctx, s, Some(words));
        self.step = Step::Wrong(self.aside);
    }

    fn confirm<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>, number: u16) {
        let f = &mut ctx.field().facility;
        f.signals[NO] = false;
        (f.values[V_NUMBER], f.values[V_DEMON]) = (number.into(), (self.kind != Kind::Item).into());
        self.keeper.say(ctx, s, Some(CONFIRM));
        self.step = Step::Confirm;
    }

    fn goodbye<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        self.root.at = LEAVE;
        self.keeper.say(ctx, s, Some(GOODBYE));
        self.step = Step::Goodbye;
    }

    fn tick<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        match self.step {
            Step::Root => self.root(ctx, s),
            Step::List => self.choose(ctx, s),
            Step::Stats => match facility::key(ctx, false) {
                Some(Key::Ok) => {
                    se(ctx, Se::Ok);
                    if self.demon.level > ctx.global().party[0].level {
                        return self.wrong(ctx, s, TOO_STRONG);
                    }
                    self.confirm(ctx, s, self.demon.id);
                }
                Some(Key::Cancel) => {
                    se(ctx, Se::Cancel);
                    self.what(ctx, s);
                }
                _ => {}
            },
            Step::Confirm => {
                if self.keeper.speaks(s) {
                    return;
                }
                if ctx.field().facility.signals[NO] {
                    return self.what(ctx, s);
                }
                let Some(i) = self.chosen() else { return };
                // (The original asks for a sound here that the game does not have.)
                match self.kind {
                    Kind::Item => give(ctx.global(), ITEMS[usize::from(i)].0, 1),
                    _ => join(ctx.global(), &self.demon),
                }
                for &(gem, n) in self.gems(i) {
                    ctx.global().add_item(gem.into(), -n);
                }
                log::info!("{:?} {i} traded", self.kind);
                self.keeper.say(ctx, s, Some(THANKS));
                self.step = Step::Thanks;
            }
            Step::Thanks => {
                if !self.keeper.speaks(s) {
                    self.what(ctx, s);
                }
            }
            Step::Wrong(_) => {
                if !self.keeper.speaks(s) {
                    self.enter(ctx, s);
                }
            }
            Step::Said => {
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

    /// Open the list of the entry chosen; that of items is made anew.
    fn enter<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        self.list_items(ctx);
        if self.kind == Kind::Item {
            self.at = Window::to_its_ends(self.items.len(), ROWS);
        }
        self.what(ctx, s);
    }

    fn root<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        ctx.field().facility.values[TALK] = 0;
        match facility::key(ctx, false) {
            Some(Key::Ok) => {
                se(ctx, Se::Ok);
                self.kind = match self.root.at {
                    0 => Kind::Item,
                    1 => Kind::Spirit,
                    2 => Kind::Soul,
                    TALKS => {
                        ctx.field().facility.values[TALK] = 1;
                        self.keeper.say(ctx, s, Some(CHAT));
                        self.step = Step::Said;
                        return;
                    }
                    _ => return self.goodbye(ctx, s),
                };
                self.at = Window::to_its_ends(self.list().len(), ROWS);
                self.enter(ctx, s);
            }
            Some(Key::Cancel) => {
                se(ctx, Se::Cancel);
                self.goodbye(ctx, s);
            }
            Some(Key::Row(by)) => {
                self.root.step(by, TEXTS.len());
                if self.root.stop != 2 {
                    se(ctx, Se::Cursor);
                }
            }
            _ if !facility::held(ctx) => self.root.step(0, TEXTS.len()),
            _ => {}
        }
    }

    fn choose<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        if !self.ready {
            if ctx.field().facility.signals[SAID] {
                self.ready = true;
                self.keeper.say(ctx, s, None);
            }
            return;
        }
        match facility::key(ctx, false) {
            Some(Key::Ok) => {
                let Some(i) = self.chosen() else { return };
                if !have(ctx.global(), self.gems(i)) {
                    return se(ctx, Se::Refused);
                }
                if self.kind == Kind::Item {
                    let item = ITEMS[usize::from(i)].0;
                    if owned(ctx.global(), item) {
                        return se(ctx, Se::Refused);
                    }
                    se(ctx, Se::Ok);
                    if ctx.global().items[usize::from(item)] >= MOST {
                        return self.wrong(ctx, s, NO_ROOM);
                    }
                    return self.confirm(ctx, s, item);
                }
                se(ctx, Se::Ok);
                self.demon = demon(ctx.global(), &self.demons()[usize::from(i)]);
                if stock_full(ctx.global()) {
                    return self.wrong(ctx, s, STOCK_FULL);
                }
                if ctx.global().party.iter().any(|u| u.flag != 0 && u.id == self.demon.id) {
                    return self.wrong(ctx, s, HAVE_IT);
                }
                self.keeper.say(ctx, s, None);
                self.status = StatusScreen::default();
                self.aside = true;
                ctx.set_scene_aside(true);
                self.step = Step::Stats;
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
        let said = ctx.field().facility.signals[SAID];
        let list = matches!(self.step, Step::List | Step::Confirm | Step::Thanks | Step::Wrong(_));
        let list = list.then(|| self.list_screen(ctx));
        let entries = list.is_none().then(|| {
            let ids = TEXTS.map(|n| format!("<RAG_L{n:04}>"));
            let cursor = (self.step == Step::Root && said).then_some(self.root.at);
            (facility::entries(ctx, &ids, self.root.at), cursor)
        });
        let macca = ctx.global().macca;
        PlaceScreen { kind: PlaceKind::Trade, entries, list, macca, fee: 0, fee_shown: false }
    }

    fn list_screen<C: EventHost>(&self, ctx: &mut C) -> List {
        let choosing = self.step == Step::List && self.ready;
        let mut rows = Vec::new();
        for (n, &i) in self.list().iter().enumerate().skip(self.at.top).take(ROWS) {
            let there = have(ctx.global(), self.gems(i));
            let (name, level, refused) = if self.kind == Kind::Item {
                let item = ITEMS[usize::from(i)].0;
                let name = variable_text(ctx, VARIABLE_ITEM, item.into());
                (name, None, !there || owned(ctx.global(), item))
            } else {
                let d = &self.demons()[usize::from(i)];
                let usual = party::demon_unit(ctx.global(), d.id).level;
                let level = (i32::from(d.level), u16::from(d.level) > usual);
                (variable_text(ctx, VARIABLE_DEMON, d.id.into()), Some(level), !there)
            };
            let color = facility::color(choosing && n == self.at.at(), refused);
            rows.push(Offer { name: name.unwrap_or_default(), color, level });
        }
        let gems = self.chosen().map_or(&[][..], |i| self.gems(i));
        let mut taken = Vec::new();
        for &(gem, n) in gems {
            taken.push(Gem {
                name: variable_text(ctx, VARIABLE_ITEM, gem.into()).unwrap_or_default(),
                takes: n,
                held: ctx.global().items[usize::from(gem)].into(),
            });
        }
        let help = self.chosen().filter(|_| self.kind == Kind::Item).map(|i| {
            let item = ITEMS[usize::from(i)].0;
            let g = ctx.global();
            let held = match magatama(item) {
                Some(_) => owned(g, item).into(),
                None => g.items[usize::from(item)].into(),
            };
            (facility::item_help(ctx, item), held)
        });
        List {
            title: ctx.localized(&format!("<RAG_L{:04}>", self.kind as i32)),
            rows: Some(Rows::Offers { rows, help, gems: taken }),
            row: self.at.row,
            cursor: self.ready,
            more: [self.at.top > 0, self.at.top + ROWS < self.list().len()],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn some_demons_are_always_there() {
        let mut rng = Rng::seeded(7);
        let mut sizes = std::collections::BTreeSet::new();
        for _ in 0..200 {
            let list = draw(&mut rng);
            assert!(ALWAYS.iter().all(|a| list.contains(a)));
            assert!(list.is_sorted() && list.iter().all(|&i| i > 0 && usize::from(i) < SPIRITS.len()));
            // The others are of different kinds.
            let kinds: std::collections::BTreeSet<_> =
                list.iter().filter(|i| !ALWAYS.contains(i)).map(|&i| SPIRITS[usize::from(i)].id).collect();
            assert_eq!(kinds.len(), list.len() - ALWAYS.len());
            sizes.insert(list.len());
        }
        assert_eq!(sizes.into_iter().collect::<Vec<_>>(), [4, 5, 6, 7]);
    }

    #[test]
    fn a_traded_demon_has_its_own_stats_and_joins_whole() {
        let mut g = GlobalWork::default();
        party::new_game(&mut g);
        let d = SPIRITS.iter().find(|d| d.own).unwrap();
        let u = demon(&g, d);
        assert_eq!((u.id, u.level, u.stats, u.skills.len()), (d.id, d.level.into(), d.stats, d.skills.len()));
        assert!(!stock_full(&g));
        join(&mut g, &u);
        let k = party::find_demon(&g, d.id.into()).unwrap();
        assert_eq!((g.stock_count, g.stock_list[1], g.party[k].hp), (2, k as i32, u.max_hp));
        g.max_stock = 1;
        assert!(stock_full(&g));
    }

    #[test]
    fn gems_have_to_be_there() {
        let mut g = GlobalWork::default();
        assert!(!have(&g, ITEMS[1].1));
        for &(i, n) in ITEMS[1].1 {
            g.items[usize::from(i)] = n as u8;
        }
        assert!(have(&g, ITEMS[1].1));
    }
}
