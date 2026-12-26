//! The button hints at the bottom of the screen: a named set of buttons and what they do. Most stay while their screen is
//! up; those of the field come when the player stands still for a while.

/// How long the player stands still before the field's hints come (ticks).
const WAIT: i32 = 90;

/// What its animator is told.
pub const HIDDEN: i32 = 0;
pub const COMES: i32 = 1;
pub const SHOWN: i32 = 2;
pub const GOES: i32 = 3;

/// What the rest of the game asks of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuideOp {
    /// Show set `name` now; `context`: the one the keys are looked up in.
    Show { name: &'static str, context: i32 },
    /// Show it once the player stands still.
    Idle(&'static str),
    /// The player moves.
    Moved,
    /// It goes, if it is up.
    Out,
    /// Take it away at once.
    Off,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Guide {
    pub name: &'static str,
    pub context: i32,
    pub animation: i32,
    timed: bool,
    since: i32,
}

impl Guide {
    /// Do what is asked, at `now` (ticks played).
    pub fn ask(&mut self, op: GuideOp, now: i32) {
        match op {
            GuideOp::Show { name, context } => {
                if name == self.name && self.animation == SHOWN {
                    return;
                }
                *self = Self { name, context, animation: SHOWN, timed: false, since: now };
            }
            GuideOp::Idle(name) => {
                *self = Self { name, context: 1, animation: HIDDEN, timed: true, since: now }
            }
            GuideOp::Moved if self.timed => {
                if self.animation != HIDDEN {
                    self.animation = GOES;
                }
                self.since = now;
            }
            GuideOp::Moved => {}
            GuideOp::Out => {
                if !matches!(self.animation, HIDDEN | GOES) {
                    self.animation = GOES;
                }
                self.timed = false;
            }
            GuideOp::Off => (self.animation, self.timed) = (HIDDEN, false),
        }
    }

    /// One tick; `controlled`: the player walks about freely.
    pub fn tick(&mut self, now: i32, controlled: bool) {
        if !self.timed {
            return;
        }
        if !controlled {
            self.since = now;
        }
        if self.since + WAIT < now && !matches!(self.animation, COMES | SHOWN) {
            self.animation = COMES;
        }
    }
}

/// The hint of a screen that has one for each of its steps: asked for as the step changes, so that what is asked
/// about in between keeps its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StepHint(Option<Option<&'static str>>);

impl StepHint {
    /// The step's hint is `name`; what to do about it, if anything.
    pub fn step(&mut self, name: Option<&'static str>) -> Option<GuideOp> {
        if self.0.replace(name) == Some(name) {
            return None;
        }
        Some(name.map_or(GuideOp::Out, |name| GuideOp::Show { name, context: 0 }))
    }
}

/// The hints of a field.
pub fn of_field(field: i32) -> Option<&'static str> {
    Some(match field {
        1 => "FLD01",
        _ if field < 10 => "FLD02",
        11 | 14 => "MAP01",
        15..=99 => "MAP02",
        _ => return None,
    })
}

/// The pictures of the sets, by number from 1.
const ICONS: [&str; 46] = [
    "a", "b", "x", "y", "l", "r", "zl", "zr", "sl", "sr", "dir_u", "dir_d", "dir_r", "dir_l", "rou_pls",
    "rou_mns", "pls", "mns", "home", "cap", "cros", "cros_u", "cros_d", "cros_l", "cros_r", "cros_ud",
    "cros_lr", "stk", "stk_l", "stk_r", "srot_r", "srot_rl", "srot_rr", "srot_l", "srot_ll", "srot_lr",
    "spush", "spush_l", "spush_r", "4", "4_r", "4_d", "4_u", "4_l", "4_ud", "4_lr",
];

/// The buttons picture `n` stands for: one, or a direction pad's or stick's ways.
pub fn buttons(n: i32) -> Vec<String> {
    let Some(&name) = usize::try_from(n - 1).ok().and_then(|n| ICONS.get(n)) else { return Vec::new() };
    let ways: &[&str] = match name {
        "stk" | "4" | "cros" | "stk_l" | "stk_r" => &["_u", "_d", "_l", "_r"],
        "4_ud" | "cros_ud" => &["_u", "_d"],
        "4_lr" | "cros_lr" => &["_l", "_r"],
        _ => return vec![name.to_string()],
    };
    ways.iter().map(|w| format!("{name}{w}")).collect()
}

/// Rows of the keyboard's settings the hints read by themselves.
const ROW_X: usize = 0x24;
const ROW_Y: usize = 0x12;
const ROW_L: usize = 0x1C;
const ROW_R: usize = 0x1E;
const ROW_MENU: usize = 0x20;
const ROW_FIELD_MENU: usize = 0xC;
const KEY_PRESET: usize = 1;

/// The number of a button in the settings' table.
fn number(button: &str) -> i32 {
    match button {
        "4_u" | "cros_u" | "dir_u" => 1,
        "4_d" | "cros_d" | "dir_d" => 2,
        "4_l" | "cros_l" | "dir_l" => 3,
        "4_r" | "cros_r" | "dir_r" => 4,
        "stk_r_u" => 5,
        "stk_r_d" => 6,
        "stk_r_l" => 7,
        "stk_r_r" => 8,
        "b" => 9,
        "a" => 10,
        // The pad's names for these two are the other way round.
        "x" => 0xB,
        "y" => 0xC,
        "l" => 0xD,
        "zl" => 0xE,
        "r" => 0xF,
        "zr" => 0x10,
        "spush_l" => 0x11,
        "spush_r" => 0x12,
        "stk_l_u" => 0x15,
        "stk_l_d" => 0x16,
        "stk_l_l" => 0x17,
        "stk_l_r" => 0x18,
        "rou_mns" | "mns" => 0x19,
        "rou_pls" | "pls" => 0x1A,
        _ => 0,
    }
}

/// The key that stands for a button in `context`, by the keyboard's settings `keys` (0: none).
pub fn key(button: &str, context: i32, keys: &[i32]) -> i32 {
    let row = |at: usize| keys.get(at).copied().unwrap_or(0);
    let other = row(KEY_PRESET) == 1;
    match (button, context) {
        ("x", 0) => return row(ROW_X),
        ("y", 0) => return row(ROW_Y),
        ("l", _) => return row(ROW_L),
        ("r", _) => return row(ROW_R),
        ("zl", 1) => return if other { 0x23 } else { 0x27 },
        ("zr", 1) => return if other { 0x2A } else { 0x29 },
        _ => {}
    }
    let n = match number(button) {
        n @ 0x15..=0x18 => n - 0x14,
        n => n,
    };
    let find = |context: i32| {
        crate::input::KEY_PAD_MAP
            .iter()
            .position(|r| r[0] == context && r[1] != -1 && r[3] != -1 && r[3] == n)
    };
    if let Some(at) = find(context) {
        return if context == 1 && at == ROW_MENU { row(ROW_FIELD_MENU) } else { row(at) };
    }
    if let Some(at) = find(0).filter(|_| context != 0) {
        return row(at);
    }
    match n {
        1 => 0x22,
        2 => 0x30,
        3 => 0x2F,
        4 => 0x31,
        9 => 0x3E,
        10 => 0x4C,
        0xB => 0x42,
        0xC => 0x32,
        0xD => 0x21,
        0xE => 0x27,
        0xF => 0x23,
        0x10 => 0x29,
        0x11 => 0x26,
        0x12 => 0x28,
        0x19 | 0x1A => 0x34,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::KEYBOARD_PRESETS;

    #[test]
    fn field_hints_come_when_standing_still() {
        let mut g = Guide::default();
        g.ask(GuideOp::Idle("MAP02"), 100);
        g.tick(190, true);
        assert_eq!(g.animation, HIDDEN);
        g.tick(191, true);
        assert_eq!(g.animation, COMES);
        g.ask(GuideOp::Moved, 200);
        assert_eq!(g.animation, GOES);
        // Without control the time does not run.
        g.tick(250, false);
        g.tick(330, true);
        assert_eq!(g.animation, GOES);
        g.tick(341, true);
        assert_eq!(g.animation, COMES);
        g.ask(GuideOp::Show { name: "EVENT01", context: 0 }, 342);
        g.ask(GuideOp::Moved, 343);
        assert_eq!((g.name, g.animation), ("EVENT01", SHOWN));
        g.ask(GuideOp::Off, 344);
        g.tick(999, true);
        assert_eq!(g.animation, HIDDEN);
    }

    #[test]
    fn pictures_stand_for_keys() {
        let keys = &KEYBOARD_PRESETS[0];
        assert_eq!(buttons(29), ["stk_l_u", "stk_l_d", "stk_l_l", "stk_l_r"]);
        let of = |n: i32| buttons(n).iter().map(|b| key(b, 0, keys)).collect::<Vec<_>>();
        // W, S, A, D; Space confirms and C cancels; H is done.
        assert_eq!(of(29), [34, 48, 47, 49]);
        assert_eq!((of(1), of(15)), (vec![76], vec![52]));
        assert_eq!(buttons(0), Vec::<String>::new());
    }

    #[test]
    fn steps_ask_for_their_hint_once() {
        let mut h = StepHint::default();
        let root = GuideOp::Show { name: "SHOP01", context: 0 };
        assert_eq!([h.step(Some("SHOP01")), h.step(Some("SHOP01"))], [Some(root), None]);
        assert_eq!([h.step(None), h.step(None)], [Some(GuideOp::Out), None]);
        let mut g = Guide::default();
        g.ask(root, 1);
        g.ask(GuideOp::Out, 2);
        assert_eq!(g.animation, GOES);
    }
}
