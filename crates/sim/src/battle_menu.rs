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
const SUMMON_TAB: usize = 3;
/// Rows shown at once per tab (the summon tab shows two, or three once grown).
const ROWS: [usize; TABS] = [4, 4, 4, 3, 4, 4];
const SUMMON_ROWS: usize = 2;
/// The plain Talk entry's skill number.
const TALK_SKILL: i32 = 0x180;

/// Buttons: confirm, cancel, left, right, up, down; in the menu's second context: pass at once, the help line.
pub const PAD_CONFIRM: u32 = 1;
pub const PAD_CANCEL: u32 = 3;
const PAD_LEFT: u32 = 4;
const PAD_RIGHT: u32 = 5;
const PAD_UP: u32 = 6;
const PAD_DOWN: u32 = 7;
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
    shown: String,
}

impl Menu {
    /// The menu of the hero (`hero`) or a demon: Attack and Pass first, Talk for the hero, Dismiss for demons, and
    /// Retreat (refused when the battle can't be left). Skills, items and summons are not listed yet.
    pub fn new(hero: bool, has_skills: bool, can_escape: bool) -> Self {
        if has_skills {
            log::warn!("battle menu: skills are not listed (not ported)");
        }
        let mut lists: [Vec<(u16, u8)>; TABS] = Default::default();
        lists[0] = vec![(ATTACK, 0), (PASS, 0)];
        let escape = (ESCAPE, if can_escape { 0 } else { 1 });
        if hero {
            lists[1] = vec![(TALK, 0)];
            log::debug!("battle menu: items and summons are not listed (not ported)");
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
            shown: String::new(),
        }
    }

    fn rows(&self, t: usize) -> usize {
        if t == SUMMON_TAB { SUMMON_ROWS } else { ROWS[t] }
    }

    /// The chosen command and its value: attack (0, 0), retreat (2, 0), pass (3, 0), dismiss (7, 0), talk (4, 0x180),
    /// a skill (1, skill).
    pub fn command(&self) -> (i32, i32) {
        let Some(&(e, _)) = self.lists[self.tab].get(self.cursor[self.tab]) else { return (0, 0) };
        match e {
            ATTACK => (0, 0),
            ESCAPE => (2, 0),
            PASS => (3, 0),
            DISMISS => (7, 0),
            TALK => (4, TALK_SKILL),
            skill => (if self.tab == 1 { 4 } else { 1 }, i32::from(skill)),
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
        // Choose, go back, or pass at once.
        if rep(PAD_CONFIRM) {
            if !self.refused() {
                self.stat = CHOSEN;
            } else if trig(PAD_CONFIRM) {
                se.push(SE_REFUSED);
            }
        } else if trig(PAD_CANCEL) {
            if (self.tab, self.cursor[0], self.top[0]) != (0, 0, 0) {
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

/// The cursor over the targets of one side (places, left to right).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Targets {
    pub list: Vec<usize>,
    pub no: usize,
    pub stat: u8,
}

impl Targets {
    /// Places to choose from, ordered by how far left they stand; the cursor starts on the first.
    pub fn new(mut places: Vec<(usize, f32)>) -> Self {
        // A stable sort: places standing level keep their order.
        places.sort_by(|a, b| a.1.total_cmp(&b.1));
        Self { list: places.into_iter().map(|p| p.0).collect(), no: 0, stat: TARGET_CHOOSING }
    }

    pub fn chosen(&self) -> Option<usize> {
        self.list.get(self.no).copied()
    }

    /// One tick: confirm, go back, or move (pressing wraps round the ends, holding stops at them). With one side to
    /// choose from, down and up move too.
    pub fn tick(&mut self, pad: Pad, se: &mut Vec<i32>) {
        if self.stat != TARGET_CHOOSING {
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
        let n = self.list.len();
        if n <= 1 {
            return;
        }
        let old = self.no;
        if trig(PAD_RIGHT) || trig(PAD_DOWN) {
            self.no = (self.no + 1) % n;
        } else if (rep(PAD_RIGHT) || rep(PAD_DOWN)) && self.no + 1 < n {
            self.no += 1;
        } else if trig(PAD_LEFT) || trig(PAD_UP) {
            self.no = (self.no + n - 1) % n;
        } else if (rep(PAD_LEFT) || rep(PAD_UP)) && self.no > 0 {
            self.no -= 1;
        }
        if self.no != old {
            se.push(SE_TARGET);
            log::debug!("battle target: place {}", self.list[self.no]);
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
        let mut m = Menu::new(true, false, true);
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
        let mut m = Menu::new(true, false, false);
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
        let mut m = Menu::new(false, false, true);
        let mut se = Vec::new();
        m.tick(&press(&[]), &mut se);
        m.tick(&|b, c, _| b == PAD_PASS && c == MENU_CONTEXT, &mut se);
        assert_eq!((m.stat, m.command(), se.len()), (CHOSEN, (3, 0), 1));
        m.tick(&press(&[]), &mut se);
        assert_eq!(se, vec![SE_CHOSEN, SE_CHOSEN]);
    }

    #[test]
    fn targets_left_to_right_and_wrap() {
        let mut t = Targets::new(vec![(4, 100.0), (5, -100.0)]);
        assert_eq!(t.list, vec![5, 4]);
        let mut se = Vec::new();
        t.tick(&press(&[PAD_LEFT]), &mut se);
        assert_eq!((t.chosen(), se.as_slice()), (Some(4), &[SE_TARGET][..]));
        t.tick(&press(&[PAD_CONFIRM]), &mut se);
        assert_eq!(t.stat, TARGET_CHOSEN);
    }
}
