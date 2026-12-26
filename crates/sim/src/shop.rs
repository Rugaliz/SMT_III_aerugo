//! The shops: buying and selling items, and the presents their tickets are good for.
//!
//! Not ported: the mouse, and the voice of one keeper.

use crate::camp::{GRIMOIRES_CONTENT, List as Window};
use crate::config::Cursor;
use crate::event::EventHost;
use crate::facility::{
    self, Goods, Keeper, Key, List, NO, Place, PlaceKind, PlaceScreen, Rows, SAID, SE_PAY, Se, TALK, Visit,
    se,
};
use crate::field::{VARIABLE_ITEM, variable_text};
use crate::global::{GlobalWork, MOST_MACCA};
use crate::guide::GuideOp;
use crate::item_tables::ITEMS;
use crate::process::{ProcessFn, ProcessId, Scheduler};
use crate::rng::Rng;
use crate::script_process::CONFIG_DIFFICULTY;
use crate::sequence::{CallData, SequenceHooks};
use crate::shop_tables::{GOODS, PRESENTS, SHOPS};

pub const SEQUENCE: i32 = 0x1D;
const PROCESS: &str = "shop";
const PRIORITY: u32 = 0x402;
const PLACE: Place = Place { event: 0x322, bundle: "e802", music: "SHOPSND3_BGM00" };
const ROWS: usize = 9;

/// The words of a shop's keeper: the usual one, the frost's before it goes on its journey, and the collector's.
const USUAL: (&str, &str) = ("message", "SHOP_MES_DATA");
const FROST: (&str, &str) = ("mes_f", "MES_F");
const COLLECTOR: (&str, &str) = ("mes_g", "MES_GARAKUTA");
const FROST_SHOP: i16 = 1;
const FROST_GONE: i32 = 0x931;
const COLLECTOR_SHOP: i16 = 5;
/// Set while the collector's shop is visited.
const AT_COLLECTOR: i32 = 0xAFC;

/// Procedures of its script.
const GREETING: usize = 0;
const BUY_WHAT: usize = 1;
const BUY_COUNT: usize = 2;
const SELL_WHAT: usize = 3;
const SELL_COUNT: usize = 4;
const NO_ROOM: usize = 5;
const CONFIRM: usize = 6;
const THANKS: usize = 7;
const ANYTHING_ELSE: usize = 8;
const CHAT: usize = 9;
const GOODBYE: usize = 10;
const TICKET: usize = 11;
const PRESENT: usize = 12;

/// Values its scripts read: the price, the shop, what the presents are, magatama for sale, and too much macca.
const V_PRICE: usize = 0;
const V_SHOP: usize = 3;
const V_MAGATAMA: usize = 4;
const V_PRESENTS: usize = 4;
const V_TOO_RICH: usize = 7;
/// Signals: the second and the third present was chosen.
const SECOND: usize = 4;
const THIRD: usize = 5;

/// What one visit's shopping has to come to for a ticket, and how many a present takes.
const TICKET_WORTH: i32 = 1000;
const TICKET_ITEM: usize = 0x3D;
const PRESENT_TICKETS: u8 = 10;
/// The parts the price is paid in.
const PAY_PARTS: i32 = 20;

const MOST: i32 = 99;
/// The items that are magatama, and those sold only without their downloadable content's use.
const MAGATAMA: std::ops::RangeInclusive<u16> = 0x40..=0x58;
const GRIMOIRES: std::ops::RangeInclusive<u16> = 0x59..=0x5D;
const SELLABLE: std::ops::RangeInclusive<u16> = 1..=0x8F;
const KEPT: u8 = 2;
const HARD: i32 = 2;

const TEXTS: [i32; 4] = [2, 3, 4, 5];
const BUY: usize = 0;
const SELL: usize = 1;
const CHATS: usize = 2;
const LEAVE: usize = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Step {
    #[default]
    Root,
    /// Choosing an item, how many, answering, and paying.
    What,
    HowMany,
    Confirm,
    Pay,
    Thanks,
    NoRoom,
    Said,
    Ticket,
    Present,
    Goodbye,
}

#[derive(Clone, Debug, Default)]
struct Shop {
    keeper: Keeper,
    number: i16,
    step: Step,
    greeted: bool,
    root: Cursor,
    selling: bool,
    /// The words before the list were said.
    ready: bool,
    items: Vec<u16>,
    at: Window,
    count: i32,
    pay: i32,
    /// Part of the price paid each tick, and what was spent here.
    part: i32,
    spent: i32,
}

pub fn hooks<C: EventHost>() -> SequenceHooks<C> {
    SequenceHooks { start: Some(start::<C>), end: Some(end::<C>), check: Some(check::<C>) }
}

/// Entering: the call data is the visit.
fn start<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, _back: bool, data: Option<CallData>) -> i32 {
    let visit = data.as_ref().and_then(|d| d.downcast_ref::<Visit>()).copied().unwrap_or_default();
    log::info!("shop {}", visit.number);
    facility::enter(ctx, &PLACE, visit);
    let appendix = ctx.language_appendix();
    ctx.load_event_bundle(&format!("{}{appendix}", PLACE.bundle));
    ctx.load_more_text("common", "DATITEMHELP");
    ctx.global().clear_flag(AT_COLLECTOR);
    let (script, texts) = match visit.number {
        FROST_SHOP if !ctx.global().flag(FROST_GONE) => FROST,
        COLLECTOR_SHOP => {
            ctx.global().set_flag(AT_COLLECTOR);
            COLLECTOR
        }
        _ => USUAL,
    };
    ctx.load_more_text(PLACE.bundle, texts);
    ctx.field().facility.values[V_SHOP] = visit.number.into();
    let keeper = Keeper::new(ctx, PLACE.bundle, &format!("dds3data/facility/scr/shop/{script}.bf.bytes"));
    let w = Shop { keeper, number: visit.number, ..Shop::default() };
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
    let mut w = s.data_mut(id)?.downcast_mut::<Shop>()?.clone();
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
    if let Some(d) = s.data_mut(id).and_then(|d| d.downcast_mut::<Shop>()) {
        *d = w;
    }
    None
}

/// The magatama an item is.
pub(crate) fn magatama(item: u16) -> Option<u8> {
    MAGATAMA.contains(&item).then(|| (item - MAGATAMA.start() + 1) as u8)
}

pub(crate) fn owned(g: &GlobalWork, item: u16) -> bool {
    magatama(item).is_some_and(|m| g.owns_magatama(m))
}

/// The goods of a shop now, with their percentages.
fn goods(g: &GlobalWork, shop: i16) -> impl Iterator<Item = (u16, u32)> + use<> {
    let (flag, packs) = SHOPS.get(usize::try_from(shop).unwrap_or(0)).copied().unwrap_or(SHOPS[0]);
    let pack = packs[usize::from(flag >= 0 && g.flag(flag))];
    let (rate, items) = GOODS[usize::from(pack)];
    items.iter().map(move |&(i, own)| (i, if own != 0 { own } else { rate }))
}

/// What buying an item costs.
fn price(g: &GlobalWork, shop: i16, item: u16, difficulty: i32) -> i32 {
    let rate = goods(g, shop).find(|x| x.0 == item).map_or(0, |x| x.1);
    let price = (rate * ITEMS[usize::from(item)].price / 100) as i32;
    if difficulty == HARD { price * 3 } else { price }
}

/// How many can be bought at most.
fn room(g: &GlobalWork, item: u16, price: i32) -> i32 {
    let most = if price < 1 { -1 } else { (g.macca / price).min(MOST) };
    let most = most.min(MOST - i32::from(g.items[usize::from(item)]));
    if magatama(item).is_some() { most.min(1) } else { most }
}

pub(crate) fn give(g: &mut GlobalWork, item: u16, n: i32) {
    match magatama(item) {
        Some(m) => {
            g.add_magatama(m.into());
        }
        None => g.add_item(item.into(), n),
    }
}

/// One of a present's items, but no magatama already there.
fn present(g: &GlobalWork, items: &[(u32, u16)], rng: &mut Rng) -> u16 {
    let left: Vec<_> = items.iter().filter(|i| !owned(g, i.1)).collect();
    let all: u32 = left.iter().map(|i| i.0).sum();
    if all == 0 {
        return 0;
    }
    let (r, mut sum) = (rng.below(all), 0);
    let chosen = left.iter().find(|i| {
        sum += i.0;
        r < sum
    });
    chosen.map_or(0, |i| i.1)
}

impl Shop {
    /// The button hints of where it stands.
    fn hint(&self) -> Option<&'static str> {
        Some(match self.step {
            Step::Root => "SHOP01",
            Step::What if self.ready => ["SHOP02", "SHOP05"][usize::from(self.selling)],
            Step::HowMany if self.ready => ["SHOP03", "SHOP06"][usize::from(self.selling)],
            Step::Confirm => "SHOP04",
            _ => return None,
        })
    }

    fn item(&self) -> Option<u16> {
        self.items.get(self.at.at()).copied()
    }

    /// Items the shop does not take.
    fn refused<C: EventHost>(&self, ctx: &C, item: u16) -> bool {
        GRIMOIRES.contains(&item) && !ctx.has_content(GRIMOIRES_CONTENT)
    }

    fn unit_price<C: EventHost>(&self, ctx: &mut C, item: u16) -> i32 {
        if self.selling {
            (ITEMS[usize::from(item)].price / 2) as i32
        } else {
            let difficulty = ctx.config_value(CONFIG_DIFFICULTY);
            price(ctx.global(), self.number, item, difficulty)
        }
    }

    /// The most of the chosen item that can change hands.
    fn most<C: EventHost>(&self, ctx: &mut C, item: u16) -> i32 {
        if self.selling {
            return ctx.global().items[usize::from(item)].into();
        }
        let price = self.unit_price(ctx, item);
        room(ctx.global(), item, price)
    }

    fn list_items<C: EventHost>(&mut self, ctx: &mut C) {
        let g = ctx.global();
        self.items = if self.selling {
            let sold = |&i: &u16| g.items[usize::from(i)] != 0 && ITEMS[usize::from(i)].flag & KEPT == 0;
            SELLABLE.filter(sold).collect()
        } else {
            goods(g, self.number).map(|x| x.0).filter(|&i| !owned(g, i)).collect()
        };
        if !self.selling {
            let any = self.items.iter().any(|&i| magatama(i).is_some());
            ctx.field().facility.values[V_MAGATAMA] = any.into();
        }
    }

    fn say_first<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>, words: usize) {
        self.ready = false;
        self.keeper.say(ctx, s, Some(words));
    }

    fn what<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        self.count = 1;
        self.say_first(ctx, s, if self.selling { SELL_WHAT } else { BUY_WHAT });
        self.step = Step::What;
    }

    fn how_many<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        self.say_first(ctx, s, if self.selling { SELL_COUNT } else { BUY_COUNT });
        self.step = Step::HowMany;
    }

    fn come_back<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        self.keeper.say(ctx, s, Some(ANYTHING_ELSE));
        self.step = Step::Root;
    }

    fn goodbye<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        self.root.at = LEAVE;
        self.keeper.say(ctx, s, Some(GOODBYE));
        self.step = Step::Goodbye;
    }

    /// Leaving: with enough spent a ticket is given, and with enough tickets a present.
    fn go<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        self.root.at = LEAVE;
        let mut rng = *ctx.generator();
        for (i, items) in PRESENTS.iter().enumerate() {
            let item = present(ctx.global(), items, &mut rng);
            ctx.field().facility.values[V_PRESENTS + i] = item.into();
        }
        *ctx.generator() = rng;
        let f = &mut ctx.field().facility;
        (f.signals[SECOND], f.signals[THIRD]) = (false, false);
        if self.number != FROST_SHOP || ctx.global().flag(FROST_GONE) {
            if self.spent >= TICKET_WORTH {
                ctx.global().add_item(TICKET_ITEM as i32, 1);
                self.keeper.say(ctx, s, Some(TICKET));
                self.step = Step::Ticket;
                return;
            }
            if ctx.global().items[TICKET_ITEM] >= PRESENT_TICKETS {
                self.keeper.say(ctx, s, Some(PRESENT));
                self.step = Step::Present;
                return;
            }
        }
        self.goodbye(ctx, s);
    }

    fn tick<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        match self.step {
            Step::Root => self.root(ctx, s),
            Step::What => self.choose(ctx, s),
            Step::HowMany => self.count(ctx, s),
            Step::Confirm => {
                if self.keeper.speaks(s) {
                    return;
                }
                if ctx.field().facility.signals[NO] {
                    return self.how_many(ctx, s);
                }
                self.part = (self.pay / PAY_PARTS).max(1);
                self.step = Step::Pay;
            }
            Step::Pay => {
                if self.pay > 0 {
                    let part = self.part.min(self.pay);
                    ctx.global().add_macca(if self.selling { part } else { -part });
                    if !self.selling {
                        self.spent += part;
                    }
                    self.pay -= part;
                    return facility::se_named(ctx, SE_PAY);
                }
                if let Some(item) = self.item() {
                    let n = if self.selling { -self.count } else { self.count };
                    give(ctx.global(), item, n);
                    log::info!("item {item}: {n:+}");
                }
                self.keeper.say(ctx, s, Some(THANKS));
                self.step = Step::Thanks;
            }
            Step::Thanks => {
                if self.keeper.speaks(s) {
                    return;
                }
                if self.selling {
                    self.list_items(ctx);
                    self.at.resize(self.items.len());
                    if self.items.is_empty() {
                        return self.come_back(ctx, s);
                    }
                }
                self.what(ctx, s);
            }
            Step::NoRoom => {
                if !self.keeper.speaks(s) {
                    self.what(ctx, s);
                }
            }
            Step::Said => {
                ctx.field().facility.values[TALK] = 0;
                if !self.keeper.speaks(s) {
                    ctx.field().facility.values[TALK] = 2;
                    self.come_back(ctx, s);
                }
            }
            Step::Ticket => {
                if self.keeper.speaks(s) {
                } else if ctx.global().items[TICKET_ITEM] < PRESENT_TICKETS {
                    self.goodbye(ctx, s);
                } else {
                    self.keeper.say(ctx, s, Some(PRESENT));
                    self.step = Step::Present;
                }
            }
            Step::Present => {
                if self.keeper.speaks(s) {
                    return;
                }
                let f = &ctx.field().facility;
                let n = match (f.signals[SECOND], f.signals[THIRD]) {
                    (_, true) => 2,
                    (true, false) => 1,
                    _ => 0,
                };
                let item = f.values[V_PRESENTS + n] as u16;
                give(ctx.global(), item, 1);
                ctx.global().add_item(TICKET_ITEM as i32, -i32::from(PRESENT_TICKETS));
                self.goodbye(ctx, s);
            }
            Step::Goodbye => {
                if !self.keeper.speaks(s) {
                    self.keeper.close(ctx);
                }
            }
        }
    }

    fn root<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        ctx.field().facility.values[TALK] = 0;
        match facility::key(ctx, false) {
            Some(Key::Ok) => {
                se(ctx, Se::Ok);
                match self.root.at {
                    entry @ (BUY | SELL) => {
                        self.selling = entry == SELL;
                        self.list_items(ctx);
                        self.at = Window::in_window(self.items.len(), ROWS);
                        if self.selling && self.items.is_empty() {
                            return;
                        }
                        self.what(ctx, s);
                    }
                    CHATS => {
                        ctx.field().facility.values[TALK] = 1;
                        self.keeper.say(ctx, s, Some(CHAT));
                        self.step = Step::Said;
                    }
                    _ => self.go(ctx, s),
                }
            }
            Some(Key::Cancel) => {
                se(ctx, Se::Cancel);
                self.go(ctx, s);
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

    /// Whether the words before are said; then they go.
    fn listens<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) -> bool {
        if self.ready {
            return true;
        }
        if ctx.field().facility.signals[SAID] {
            self.ready = true;
            self.keeper.say(ctx, s, None);
        }
        false
    }

    fn choose<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        if !self.listens(ctx, s) {
            return;
        }
        match facility::key(ctx, false) {
            Some(Key::Ok) => {
                let Some(item) = self.item() else { return };
                if self.selling {
                    if self.refused(ctx, item) {
                        return se(ctx, Se::Refused);
                    }
                } else if self.most(ctx, item) > 0 {
                    if owned(ctx.global(), item) {
                        return se(ctx, Se::Refused);
                    }
                } else if i32::from(ctx.global().items[usize::from(item)]) < MOST {
                    return se(ctx, Se::Refused);
                } else {
                    se(ctx, Se::Ok);
                    self.keeper.say(ctx, s, Some(NO_ROOM));
                    self.step = Step::NoRoom;
                    return;
                }
                se(ctx, Se::Ok);
                self.pay = self.unit_price(ctx, item);
                self.how_many(ctx, s);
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

    fn count<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        if !self.listens(ctx, s) {
            return;
        }
        let Some(item) = self.item() else { return };
        let was = self.count;
        match facility::key(ctx, true) {
            Some(Key::Ok) => {
                se(ctx, Se::Ok);
                let too_rich = self.selling && ctx.global().macca + self.pay > MOST_MACCA;
                let f = &mut ctx.field().facility;
                f.signals[NO] = false;
                (f.values[V_PRICE], f.values[V_TOO_RICH]) = (self.pay, too_rich.into());
                self.keeper.say(ctx, s, Some(CONFIRM));
                self.step = Step::Confirm;
                return;
            }
            Some(Key::Cancel) => {
                se(ctx, Se::Cancel);
                return self.what(ctx, s);
            }
            // Up is more.
            Some(Key::Row(by)) => self.count -= by,
            Some(Key::Ten(by)) => self.count += 10 * by,
            None => return,
        }
        let wanted = self.count;
        self.count = wanted.min(self.most(ctx, item)).max(1);
        // Going past an end is silent.
        if wanted == self.count && wanted != was {
            se(ctx, Se::Number);
        }
        self.pay = self.unit_price(ctx, item) * self.count;
    }

    fn screen<C: EventHost>(&self, ctx: &mut C) -> PlaceScreen {
        let text = |ctx: &C, n: i32| ctx.localized(&format!("<SHOP_L{n:04}>"));
        let (macca, said) = (ctx.global().macca, ctx.field().facility.signals[SAID]);
        let list = matches!(
            self.step,
            Step::What | Step::HowMany | Step::Confirm | Step::Pay | Step::Thanks | Step::NoRoom
        );
        let list = list.then(|| self.list(ctx, macca, text(ctx, i32::from(self.selling))));
        let entries = list.is_none().then(|| {
            let ids = TEXTS.map(|n| format!("<SHOP_L{n:04}>"));
            let cursor = (self.step == Step::Root && said).then_some(self.root.at);
            (facility::entries(ctx, &ids, self.root.at), cursor)
        });
        let fee_shown = matches!(self.step, Step::HowMany | Step::Confirm | Step::Pay | Step::Thanks);
        PlaceScreen { kind: PlaceKind::Shop, entries, list, macca, fee: self.pay, fee_shown }
    }

    fn list<C: EventHost>(&self, ctx: &mut C, macca: i32, title: String) -> List {
        let choosing = self.step == Step::What && self.ready;
        let mut rows = Vec::new();
        for (i, &item) in self.items.iter().enumerate().skip(self.at.top).take(ROWS) {
            let price = self.unit_price(ctx, item);
            let refused = if self.selling {
                self.refused(ctx, item)
            } else {
                macca < price || owned(ctx.global(), item)
            };
            rows.push(Goods {
                name: variable_text(ctx, VARIABLE_ITEM, item.into()).unwrap_or_default(),
                color: facility::color(choosing && i == self.at.at(), refused),
                price: Some(price).filter(|&p| p != 0 && !(self.selling && refused)),
            });
        }
        let item = self.item().unwrap_or(0);
        let help = facility::item_help(ctx, item);
        let g = ctx.global();
        let have =
            if magatama(item).is_some() { owned(g, item).into() } else { g.items[usize::from(item)].into() };
        let held = (!self.refused(ctx, item)).then_some(have);
        let counting = match self.step {
            Step::HowMany => self.ready,
            s => matches!(s, Step::Confirm | Step::Pay | Step::Thanks),
        };
        let count = counting.then(|| {
            let most = self.most(ctx, item);
            let free = self.step == Step::HowMany;
            (self.count, [free && self.count < most, free && self.count > 1])
        });
        List {
            title,
            rows: Some(Rows::Goods { rows, selling: self.selling, help, held, count }),
            row: self.at.row,
            cursor: self.ready,
            more: [self.at.top > 0, self.at.top + ROWS < self.items.len()],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_follow_the_goods_and_the_difficulty() {
        let g = GlobalWork::default();
        assert_eq!((price(&g, 0, 2, 0), price(&g, 0, 2, HARD)), (100, 300));
        assert_eq!(price(&g, 0, 21, 0), 0);
        let ids = |g: &GlobalWork, shop| goods(g, shop).map(|x| x.0).collect::<Vec<_>>();
        assert_eq!(ids(&g, 0), [2, 13, 16, 17, 19, 67, 68]);
        let mut g = GlobalWork::default();
        assert!(ids(&g, 2).contains(&66));
        g.set_flag(2352);
        assert!(!ids(&g, 2).contains(&66));
    }

    #[test]
    fn no_more_than_there_is_room_and_macca_for() {
        let mut g = GlobalWork { macca: 1000, ..GlobalWork::default() };
        assert_eq!((room(&g, 2, 100), room(&g, 2, 5), room(&g, 67, 100)), (10, 99, 1));
        g.items[2] = 95;
        assert_eq!((room(&g, 2, 5), room(&g, 2, 2000)), (4, 0));
    }

    #[test]
    fn magatama_are_sold_once() {
        let mut g = GlobalWork::default();
        assert_eq!((magatama(0x40), magatama(0x58), magatama(0x59)), (Some(1), Some(25), None));
        give(&mut g, 67, 1);
        assert!(owned(&g, 67) && g.owns_magatama(4));
        let mut rng = Rng::default();
        assert_eq!(present(&g, &[(1, 67), (1, 3)], &mut rng), 3);
    }
}
