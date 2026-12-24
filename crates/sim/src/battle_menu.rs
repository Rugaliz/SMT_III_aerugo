//! The battle's command menu and target choice: the tabs and their entries, moving the cursor, choosing, going back,
//! and the cursor over the targets. Logic only; the menu is not drawn yet.

use crate::input::Check;

/// Menu entries other than skills: Attack, Retreat, Pass, Dismiss, Talk.
pub const ATTACK: u16 = 0x8000;
pub const ESCAPE: u16 = 0x8001;
pub const PASS: u16 = 0x8002;
pub const DISMISS: u16 = 0x8003;
pub const TALK: u16 = 0x8004;
/// Tabs: commands, talk, items, summon, dismiss, retreat.
pub const TABS: usize = 6;
pub const ITEM_TAB: usize = 2;
pub const SUMMON_TAB: usize = 3;
/// Rows shown at once per tab (the summon tab shows two, or three once grown).
const ROWS: [usize; TABS] = [4, 4, 4, 3, 4, 4];
const SUMMON_ROWS: usize = 2;
/// Ticks the menu waits while its summon tab grows.
const GROWS: u8 = 10;
/// The menu's animation: its usual tabs, the summon tab, that tab growing, and grown.
const LOOK_USUAL: i32 = 1;
const LOOK_SUMMON: i32 = 2;
const LOOK_GROWS: i32 = 3;
const LOOK_GROWN: i32 = 4;
/// The plain Talk entry's skill number.
const TALK_SKILL: i32 = 0x180;

/// Buttons: confirm, cancel, left, right, up, down; in the menu's second context: pass at once, the help line.
pub const PAD_CONFIRM: u32 = 1;
pub const PAD_CANCEL: u32 = 3;
const PAD_LEFT: u32 = 4;
const PAD_RIGHT: u32 = 5;
const PAD_UP: u32 = 6;
pub const PAD_DOWN: u32 = 7;
const PAD_PASS: u32 = 0;
const PAD_HELP: u32 = 13;
const MENU_CONTEXT: i32 = 2;

/// Sounds: target moved, menu moved, chosen, gone back, refused.
pub const SE_TARGET: i32 = 3;
pub const SE_MOVE: i32 = 4;
pub const SE_CHOSEN: i32 = 8;
pub const SE_BACK: i32 = 10;
pub const SE_REFUSED: i32 = 13;

/// The menu's state: opening, choosing, chosen, closing.
pub const OPENING: u8 = 1;
pub const CHOOSING: u8 = 2;
pub const CHOSEN: u8 = 3;
pub const CLOSING: u8 = 4;

/// What the pad answers: (button, context, check).
pub type Pad<'a> = &'a dyn Fn(u32, i32, Check) -> bool;

/// The command menu of one unit: per tab its entries (with a reason each is refused, 0 for none), cursor and first
/// row shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Menu {
    pub lists: [Vec<(u16, u8)>; TABS],
    pub tab: usize,
    pub cursor: [usize; TABS],
    pub top: [usize; TABS],
    pub stat: u8,
    /// Ticks until the chosen sound plays (the pass shortcut plays it again a tick later).
    pub wait_se: u8,
    /// The summon tab shows a row more, and the ticks it still grows; the number of the menu's animation.
    pub grown: bool,
    growing: u8,
    pub look: i32,
    /// Auto battle chooses.
    pub auto: bool,
    shown: String,
}

impl Menu {
    /// The menu of the hero (`hero`) or a demon: Attack, its skills (with the reason each is refused) and Pass; Talk,
    /// items and the stock's units for the hero, Dismiss for demons; and Retreat (refused when the battle can't be left).
    /// `talks` are the skills for talking.
    pub fn new(
        hero: bool,
        skills: Vec<(u16, u8)>,
        talks: Vec<(u16, u8)>,
        items: Vec<(u16, u8)>,
        stock: Vec<(u16, u8)>,
        can_escape: bool,
        mute: u8,
    ) -> Self {
        let mut lists: [Vec<(u16, u8)>; TABS] = Default::default();
        lists[0] = std::iter::once((ATTACK, 0)).chain(skills).chain([(PASS, 0)]).collect();
        let escape = (ESCAPE, if can_escape { 0 } else { 1 });
        lists[1] = talks;
        if hero {
            lists[1].insert(0, (TALK, mute));
            lists[ITEM_TAB] = items;
            lists[SUMMON_TAB] = stock;
        } else {
            lists[4] = vec![(DISMISS, 0)];
        }
        lists[5] = vec![escape];
        Self {
            lists,
            tab: 0,
            cursor: [0; TABS],
            top: [0; TABS],
            stat: OPENING,
            wait_se: 0,
            grown: false,
            growing: 0,
            look: 0,
            auto: false,
            shown: String::new(),
        }
    }

    pub fn rows(&self, t: usize) -> usize {
        if t == SUMMON_TAB && !self.grown { SUMMON_ROWS } else { ROWS[t] }
    }

    /// The chosen command and its value: attack (0, 0), retreat (2, 0), pass (3, 0), dismiss (7, 0), talk (4, 0x180),
    /// a skill (1, skill), an item (5, item), a unit of the stock (6, unit).
    pub fn command(&self) -> (i32, i32) {
        let Some(&(e, _)) = self.lists[self.tab].get(self.cursor[self.tab]) else { return (0, 0) };
        match e {
            ATTACK => (0, 0),
            ESCAPE => (2, 0),
            PASS => (3, 0),
            DISMISS => (7, 0),
            TALK => (4, TALK_SKILL),
            item if self.tab == ITEM_TAB => (5, i32::from(item)),
            unit if self.tab == SUMMON_TAB => (6, i32::from(unit)),
            skill => (if self.tab == 1 { 4 } else { 1 }, i32::from(skill)),
        }
    }

    /// Move to the entry of a command (its value a skill, for one); where it is refused, back to the first entry.
    pub fn recall(&mut self, command: i32, index: i32) {
        for t in 0..TABS {
            for i in 0..self.lists[t].len() {
                let (e, refused) = self.lists[t][i];
                let same = match e {
                    ATTACK => command == 0,
                    PASS => command == 3,
                    ESCAPE | DISMISS | TALK => false,
                    skill => t == 0 && command == 1 && index == i32::from(skill),
                };
                if !same {
                    continue;
                }
                (self.tab, self.cursor[t]) = (t, i);
                self.top[t] = i.min(self.lists[t].len().saturating_sub(self.rows(t)));
                if refused != 0 {
                    (self.tab, self.cursor[t], self.top[t]) = (0, 0, 0);
                }
            }
        }
    }

    /// Whether the entry under the cursor is refused (or the tab is empty).
    fn refused(&self) -> bool {
        self.lists[self.tab].get(self.cursor[self.tab]).is_none_or(|e| e.1 >= 1)
    }

    /// Close the menu once a command is settled.
    pub fn close(&mut self) {
        self.stat = CLOSING;
    }

    /// One tick of the menu.
    pub fn tick(&mut self, pad: Pad, se: &mut Vec<i32>) {
        if self.wait_se != 0 {
            self.wait_se -= 1;
            if self.wait_se == 0 {
                se.push(SE_CHOSEN);
            }
        }
        match self.stat {
            OPENING => self.stat = CHOOSING,
            CHOOSING if self.auto => {
                if !self.refused() {
                    self.stat = CHOSEN;
                }
            }
            CHOOSING => self.choose(pad, se),
            _ => {}
        }
        self.log();
    }

    /// What the menu shows, at debug level when it changes.
    fn log(&mut self) {
        if self.stat > CHOSEN {
            return;
        }
        let row = |&(e, off): &(u16, u8)| {
            let name = match e {
                ATTACK => "Attack".to_string(),
                ESCAPE => "Retreat".to_string(),
                PASS => "Pass".to_string(),
                DISMISS => "Dismiss".to_string(),
                TALK => "Talk".to_string(),
                s if self.tab == ITEM_TAB => format!("item {s}"),
                s if self.tab == SUMMON_TAB => format!("unit {s}"),
                s => format!("skill {s:#x}"),
            };
            if off != 0 { format!("({name})") } else { name }
        };
        let t = self.tab;
        let items: Vec<String> = self.lists[t]
            .iter()
            .enumerate()
            .map(|(i, e)| if i == self.cursor[t] { format!("[{}]", row(e)) } else { row(e) })
            .collect();
        let line =
            format!("tab {t}: {}{}", items.join(" "), if self.stat == CHOSEN { " chosen" } else { "" });
        if line != self.shown {
            log::debug!("battle menu {line}");
            self.shown = line;
        }
    }

    fn choose(&mut self, pad: Pad, se: &mut Vec<i32>) {
        let trig = |b| pad(b, 0, Check::Trigger);
        let rep = |b| pad(b, 0, Check::Repeat);
        let t = self.tab;
        let n = self.lists[t].len();
        // The summon tab grows by a row as the cursor would leave its two, with confirm or cancel pressed as well.
        if t == SUMMON_TAB && !self.grown && (trig(PAD_CONFIRM) || trig(PAD_CANCEL)) {
            let below = self.cursor[t].wrapping_sub(self.top[t]);
            if rep(PAD_UP) && below == 0 || rep(PAD_DOWN) && below == 1 {
                (self.grown, self.growing, self.look) = (true, GROWS, LOOK_GROWS);
            }
        }
        if self.growing > 0 {
            self.growing -= 1;
            return;
        }
        let rows = self.rows(t);
        // Up and down.
        if n > 1 {
            let (mut c, mut top) = (self.cursor[t], self.top[t]);
            let moved = if rep(PAD_UP) {
                if c == 0 {
                    if trig(PAD_UP) {
                        (c, top) = (n - 1, n.saturating_sub(rows));
                    }
                } else {
                    c -= 1;
                    if c <= top + 1 && rows > 3 {
                        top = top.saturating_sub(1);
                    } else if c < top {
                        top -= 1;
                    }
                }
                true
            } else if rep(PAD_DOWN) {
                if c == n - 1 {
                    if trig(PAD_DOWN) {
                        (c, top) = (0, 0);
                    }
                } else {
                    c += 1;
                    if c + 2 >= top + rows && rows > 3 {
                        top = (top + 1).min(n.saturating_sub(rows));
                    } else if c >= top + rows {
                        top += 1;
                    }
                }
                true
            } else {
                false
            };
            if moved && (c, top) != (self.cursor[t], self.top[t]) {
                (self.cursor[t], self.top[t]) = (c, top);
                se.push(SE_MOVE);
            }
        }
        // Tabs: the next one with entries; holding moves only away from the wrap.
        let step = |forward: bool| {
            (1..=TABS)
                .map(|k| if forward { (t + k) % TABS } else { (t + TABS * 2 - k) % TABS })
                .find(|&u| !self.lists[u].is_empty())
        };
        if rep(PAD_LEFT) {
            if let Some(u) = step(false).filter(|&u| u != t && (trig(PAD_LEFT) || u < t)) {
                self.tab = u;
                se.push(SE_MOVE);
            }
        } else if rep(PAD_RIGHT)
            && let Some(u) = step(true).filter(|&u| u != t && (trig(PAD_RIGHT) || u > t))
        {
            self.tab = u;
            se.push(SE_MOVE);
        }
        if self.tab != t {
            if self.tab == SUMMON_TAB {
                self.look = if self.grown { LOOK_GROWN } else { LOOK_SUMMON };
            } else if t == SUMMON_TAB {
                self.look = LOOK_USUAL;
            }
        }
        // Choose, go back, or pass at once.
        if rep(PAD_CONFIRM) {
            if !self.refused() {
                self.stat = CHOSEN;
            } else if trig(PAD_CONFIRM) {
                se.push(SE_REFUSED);
            }
        } else if trig(PAD_CANCEL) {
            if (self.tab, self.cursor[0], self.top[0]) != (0, 0, 0) {
                if self.tab == SUMMON_TAB {
                    self.look = LOOK_USUAL;
                }
                (self.tab, self.cursor[0], self.top[0]) = (0, 0, 0);
                se.push(SE_BACK);
            }
        } else if pad(PAD_PASS, MENU_CONTEXT, Check::Trigger) {
            self.tab = 0;
            if let Some(i) = self.lists[0].iter().position(|e| e.0 == PASS) {
                self.cursor[0] = i;
            }
            self.stat = CHOSEN;
            se.push(SE_CHOSEN);
            self.wait_se = 1;
        }
        if pad(PAD_HELP, MENU_CONTEXT, Check::Trigger) {
            log::debug!("battle menu: the help line toggle is not ported");
        }
    }
}

/// Target choice: choosing, chosen, gone back.
pub const TARGET_CHOSEN: u8 = 0;
pub const TARGET_CHOOSING: u8 = 1;
pub const TARGET_BACK: u8 = 2;

/// The cursor over the targets: the own side's places and the other's (left to right). One is chosen, the whole side,
/// or everyone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Targets {
    /// 0: one, 1: a side, 2: all.
    kind: u8,
    sides: [Vec<usize>; 2],
    side: usize,
    no: usize,
    pub stat: u8,
    /// Auto battle chooses.
    pub auto: bool,
}

impl Targets {
    /// Places to choose from; the others' are ordered by how far left they stand. The cursor starts on the first of
    /// the own side, if there is one.
    pub fn new(kind: u8, own: Vec<usize>, mut others: Vec<(usize, f32)>) -> Self {
        // A stable sort: places standing level keep their order.
        others.sort_by(|a, b| a.1.total_cmp(&b.1));
        let side = usize::from(own.is_empty());
        let sides = [own, others.into_iter().map(|p| p.0).collect()];
        Self { kind, sides, side, no: 0, stat: TARGET_CHOOSING, auto: false }
    }

    /// The side and the place under the cursor.
    pub fn at(&self) -> Option<(usize, usize)> {
        self.sides[self.side].get(self.no).map(|&i| (self.side, i))
    }

    /// Start from a place chosen before, if it may be chosen: else from its side's first.
    pub fn recall(&mut self, last: Option<(usize, usize)>) {
        let Some((side, place)) = last.filter(|l| !self.sides[l.0].is_empty()) else { return };
        self.side = side;
        self.no = self.sides[side].iter().position(|&i| i == place).unwrap_or(0);
    }

    /// Every place that may be chosen, a bit each.
    pub fn all(&self) -> u16 {
        self.sides.iter().flatten().fold(0, |m, &i| m | 1 << i)
    }

    /// Whether one place is chosen (not a side or everyone).
    pub fn one(&self) -> bool {
        self.kind == 0
    }

    /// The places under the cursor, a bit each.
    pub fn chosen(&self) -> u16 {
        let bits = |v: &[usize]| v.iter().fold(0, |m, &i| m | 1 << i);
        match self.kind {
            0 => self.sides[self.side].get(self.no).map_or(0, |&i| 1 << i),
            1 => bits(&self.sides[self.side]),
            _ => bits(&self.sides[0]) | bits(&self.sides[1]),
        }
    }

    /// One tick: confirm, go back, or move (pressing wraps round the ends, holding stops at them). With both sides to
    /// choose from, down and up change sides; with one, they move too.
    pub fn tick(&mut self, pad: Pad, se: &mut Vec<i32>) {
        if self.stat != TARGET_CHOOSING {
            return;
        }
        if self.auto {
            self.stat = TARGET_CHOSEN;
            return;
        }
        let trig = |b| pad(b, 0, Check::Trigger);
        let rep = |b| pad(b, 0, Check::Repeat);
        if rep(PAD_CONFIRM) {
            self.stat = TARGET_CHOSEN;
            return;
        }
        if trig(PAD_CANCEL) {
            self.stat = TARGET_BACK;
            se.push(SE_BACK);
            return;
        }
        if self.kind == 2 {
            return;
        }
        let both = self.sides.iter().all(|s| !s.is_empty());
        let n = self.sides[self.side].len();
        let old = (self.side, self.no);
        if n > 1 {
            if trig(PAD_RIGHT) || !both && trig(PAD_DOWN) {
                self.no = (self.no + 1) % n;
            } else if rep(PAD_RIGHT) || !both && rep(PAD_DOWN) {
                self.no = (self.no + 1).min(n - 1);
            } else if trig(PAD_LEFT) || !both && trig(PAD_UP) {
                self.no = (self.no + n - 1) % n;
            } else if rep(PAD_LEFT) || !both && rep(PAD_UP) {
                self.no = self.no.saturating_sub(1);
            }
        }
        if both && (trig(PAD_UP) || trig(PAD_DOWN)) {
            (self.side, self.no) = (1 - self.side, 0);
        }
        if (self.side, self.no) != old {
            se.push(SE_TARGET);
            log::debug!("battle target: places {:#x}", self.chosen());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(held: &'static [u32]) -> impl Fn(u32, i32, Check) -> bool {
        move |b, c, _| c == 0 && held.contains(&b)
    }

    #[test]
    fn menu_moves_wraps_and_chooses() {
        let mut m = Menu::new(true, Vec::new(), Vec::new(), Vec::new(), Vec::new(), true, 0);
        let mut se = Vec::new();
        m.tick(&press(&[]), &mut se);
        assert_eq!(m.stat, CHOOSING);
        m.tick(&press(&[PAD_DOWN]), &mut se);
        assert_eq!((m.cursor[0], se.as_slice()), (1, &[SE_MOVE][..]));
        // Down at the last entry wraps to the first.
        m.tick(&press(&[PAD_DOWN]), &mut se);
        assert_eq!(m.cursor[0], 0);
        // Left from the first tab wraps to Retreat (pressed), and choosing it gives the retreat command.
        m.tick(&press(&[PAD_LEFT]), &mut se);
        assert_eq!(m.tab, 5);
        m.tick(&press(&[PAD_CONFIRM]), &mut se);
        assert_eq!((m.stat, m.command()), (CHOSEN, (2, 0)));
    }

    #[test]
    fn menu_cancel_and_refused_retreat() {
        let mut m = Menu::new(true, Vec::new(), Vec::new(), Vec::new(), Vec::new(), false, 0);
        let mut se = Vec::new();
        m.tick(&press(&[]), &mut se);
        m.tick(&press(&[PAD_RIGHT]), &mut se);
        assert_eq!(m.tab, 1);
        // Back goes to the first tab's first entry with its sound.
        se.clear();
        m.tick(&press(&[PAD_CANCEL]), &mut se);
        assert_eq!((m.tab, se.as_slice()), (0, &[SE_BACK][..]));
        m.tab = 5;
        se.clear();
        m.tick(&press(&[PAD_CONFIRM]), &mut se);
        assert_eq!((m.stat, se.as_slice()), (CHOOSING, &[SE_REFUSED][..]));
    }

    #[test]
    fn pass_shortcut_plays_twice() {
        let mut m = Menu::new(false, Vec::new(), Vec::new(), Vec::new(), Vec::new(), true, 0);
        let mut se = Vec::new();
        m.tick(&press(&[]), &mut se);
        m.tick(&|b, c, _| b == PAD_PASS && c == MENU_CONTEXT, &mut se);
        assert_eq!((m.stat, m.command(), se.len()), (CHOSEN, (3, 0), 1));
        m.tick(&press(&[]), &mut se);
        assert_eq!(se, vec![SE_CHOSEN, SE_CHOSEN]);
    }

    #[test]
    fn targets_left_to_right_and_wrap() {
        let mut t = Targets::new(0, Vec::new(), vec![(4, 100.0), (5, -100.0)]);
        assert_eq!(t.chosen(), 1 << 5);
        let mut se = Vec::new();
        t.tick(&press(&[PAD_LEFT]), &mut se);
        assert_eq!((t.chosen(), se.as_slice()), (1 << 4, &[SE_TARGET][..]));
        t.tick(&press(&[PAD_CONFIRM]), &mut se);
        assert_eq!(t.stat, TARGET_CHOSEN);
    }

    #[test]
    fn targets_on_both_sides() {
        let mut se = Vec::new();
        let mut t = Targets::new(0, vec![0, 1], vec![(4, 0.0), (5, 50.0)]);
        assert_eq!(t.chosen(), 1);
        t.tick(&press(&[PAD_RIGHT]), &mut se);
        assert_eq!(t.chosen(), 2);
        t.tick(&press(&[PAD_UP]), &mut se);
        assert_eq!(t.chosen(), 1 << 4);
        // A whole side, and everyone (who cannot be moved off).
        assert_eq!(Targets::new(1, Vec::new(), vec![(4, 0.0), (5, 50.0)]).chosen(), 0x30);
        let mut t = Targets::new(2, vec![0], vec![(4, 0.0)]);
        t.tick(&press(&[PAD_UP]), &mut se);
        assert_eq!((t.chosen(), se.len()), (0x11, 2));
    }

    #[test]
    fn skills_stand_between_attack_and_pass() {
        let m = Menu::new(true, vec![(1, 0), (0x24, 3)], Vec::new(), vec![(2, 0)], Vec::new(), true, 0);
        assert_eq!(m.lists[0], vec![(ATTACK, 0), (1, 0), (0x24, 3), (PASS, 0)]);
        assert_eq!(Menu { tab: 2, ..m }.command(), (5, 2));
    }

    #[test]
    fn the_menu_goes_to_what_was_done_last() {
        let mut m = Menu::new(true, Vec::new(), Vec::new(), Vec::new(), Vec::new(), true, 0);
        m.recall(3, 0);
        assert_eq!((m.tab, m.cursor[0]), (0, 1));
        // Retreats are never gone back to, nor skills it no longer has.
        m.recall(2, 0);
        m.recall(1, 0x1B);
        assert_eq!((m.tab, m.cursor[0]), (0, 1));
        // Auto battle chooses it without a key.
        m.auto = true;
        let mut se = Vec::new();
        (0..2).for_each(|_| m.tick(&press(&[]), &mut se));
        assert_eq!((m.stat, m.command(), se.len()), (CHOSEN, (3, 0), 0));
    }

    #[test]
    fn targets_start_from_the_last_one() {
        let mut t = Targets::new(0, Vec::new(), vec![(5, 0.0), (4, 1.0), (6, 2.0)]);
        t.recall(Some((1, 6)));
        assert_eq!(t.at(), Some((1, 6)));
        // Gone: the first of its side. A side without targets: no change.
        t.recall(Some((1, 7)));
        assert_eq!(t.at(), Some((1, 5)));
        t.recall(Some((0, 2)));
        assert_eq!(t.at(), Some((1, 5)));
    }
}
