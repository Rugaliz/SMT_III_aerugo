//! What the battle shows of itself: the command menu, the party's panel, the press-turn icons and the cursor over the
//! targets. The battle fills a screen in each tick; the view draws it.

use crate::battle_menu;

/// Rows the menu shows at once.
pub const ROWS: usize = 4;
/// The canvas's half size, for the cursors.
const HALF: [f32; 2] = [960.0, 540.0];
/// The least and most a bar shows of neither an empty nor a full one.
const BAR_LEAST: f32 = 0.075;

/// How a row of the menu looks: plain, under the cursor, refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Plain,
    Chosen,
    Refused,
}

impl Look {
    pub fn of(refused: bool, chosen: bool) -> Self {
        match (refused, chosen) {
            (true, _) => Self::Refused,
            (_, true) => Self::Chosen,
            _ => Self::Plain,
        }
    }
}

/// What a skill costs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cost {
    Life(i32),
    Magic(i32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub text: String,
    pub look: Look,
    pub cost: Option<Cost>,
    /// How many of an item there are.
    pub count: Option<i32>,
}

/// The command menu.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuScreen {
    /// The tab, how many tabs with entries come before it, and how many there are.
    pub tab: usize,
    pub before: usize,
    pub tabs: usize,
    pub rows: Vec<Row>,
    /// The cursor's row, and whether there are entries above and below the rows (the arrows blink).
    pub cursor: Option<usize>,
    pub above: bool,
    pub below: bool,
    pub help: String,
    /// The number of its animation, and the summon tab's rows with whether it has grown.
    pub look: i32,
    pub stock: Option<(Vec<StockRow>, bool)>,
}

/// A unit of the stock in the summon tab.
#[derive(Clone, Debug, PartialEq)]
pub struct StockRow {
    pub name: String,
    pub look: Look,
    pub level: i32,
    pub fell: bool,
    pub life: Gauge,
    pub magic: Gauge,
    /// The name of its status's sign.
    pub status: Option<&'static str>,
}

/// The signs of the statuses, by name.
pub const SIGNS: [(u16, &str); 12] = [
    (1, "shock"),
    (2, "freeze"),
    (4, "sleep"),
    (8, "panic"),
    (0x10, "bind"),
    (0x20, "close"),
    (0x40, "poison"),
    (0x80, "charm"),
    (0x100, "palyze"),
    (0x200, "fly"),
    (0x400, "stone"),
    (0x800, "dead"),
];

/// The results screen: what was won and each member's row (its name with its numbers).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResultsScreen {
    pub exp: u32,
    pub macca: u32,
    pub items: Vec<(String, u8)>,
    pub rows: Vec<(crate::battle_rewards::Row, String)>,
}

/// A gauge of a party member: the number, its colour (0 white, 1 yellow, 2 red), and how full the bar is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gauge {
    pub now: i32,
    pub color: usize,
    pub full: f32,
}

impl Gauge {
    pub fn new(now: i32, most: i32) -> Self {
        let share = if most > 0 { now * 100 / most } else { 0 };
        let full = if most > 0 { now as f32 / most as f32 } else { 0.0 };
        let full = if full > 0.0 && full < 1.0 { full.clamp(BAR_LEAST, 1.0 - BAR_LEAST) } else { full };
        Self { now, color: if share < 25 { 2 } else { usize::from(share < 50) }, full }
    }
}

/// A row of the party's panel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Member {
    pub name: String,
    pub life: Gauge,
    pub magic: Gauge,
    /// The number of its status's sign (0: none).
    pub status: i32,
    /// How the row looks: 0 waiting, 1 a target, 2 acting, 3 acting and a target, 4 empty, 5 and 6 waiting and
    /// acting without a number.
    pub window: i32,
    /// Its place in the order (0: acting).
    pub order: Option<usize>,
}

/// A side's press-turn icons: all of them, the full ones, and whether the last ones went by a miss or a block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Icons {
    pub enemy: bool,
    pub total: i32,
    pub full: i32,
    pub lost: bool,
}

/// Words that rise from a unit: over a weak point, a critical hit, a miss and a block.
pub const WORD_WEAK: i32 = 1;
pub const WORD_CRITICAL: i32 = 2;
pub const WORD_MISS: i32 = 3;
pub const WORD_BLOCK: i32 = 4;
/// How far words stand over their point, by word.
const WORD_LIFT: [f32; 5] = [38.0, 18.0, 19.0, 18.0, 17.0];
/// What a number counts: life and magic lost, life and magic gained, and both at once.
pub const LIFE_LOST: i32 = 0;
pub const MAGIC_LOST: i32 = 1;
pub const LIFE_GAINED: i32 = 2;
pub const MAGIC_GAINED: i32 = 3;
pub const BOTH_LOST: i32 = 4;
pub const BOTH_GAINED: i32 = 5;
/// Their colours.
const WHITE: [f32; 3] = [1.0; 3];
const PURPLE: [f32; 3] = [1.0, 0.375, 1.0];
const GREEN: [f32; 3] = [0.375, 1.0, 0.375];
const CYAN: [f32; 3] = [0.25, 1.0, 1.0];
/// How many ticks early the upper of two numbers rises.
const UPPER_AHEAD: u32 = 12;

/// A number or a word rising from a unit, as the battle counts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rising {
    pub place: usize,
    /// Which of the unit's copies shows it (several actions' numbers at once).
    pub copy: usize,
    /// The word, or the number's kind.
    pub word: bool,
    pub kind: i32,
    pub values: [i32; 2],
    /// Ticks it has risen and has left.
    pub time: u32,
    pub left: i32,
}

impl Rising {
    /// How opaque it is: it fades at the end.
    pub fn alpha(&self) -> f32 {
        if self.time > 15 && self.left < 7 { (self.left * 0x15) as f32 / 128.0 } else { 1.0 }
    }
}

/// One of a unit's copies as shown: where, its number (with its colour) and its words, each with its opacity.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HitMark {
    pub place: usize,
    pub copy: usize,
    pub at: [f32; 2],
    pub number: Option<(i32, [f32; 3], f32)>,
    pub words: Vec<(i32, f32)>,
}

/// Put what rises from the points `at` (canvas) together, in the order it was set off: the last one places the copy.
pub fn hit_marks(rising: &[(Rising, [f32; 2])]) -> Vec<HitMark> {
    let mut out: Vec<HitMark> = Vec::new();
    let mut put = |place, copy, at: [f32; 2], set: &mut dyn FnMut(&mut HitMark)| {
        let i = out.iter().position(|m: &HitMark| (m.place, m.copy) == (place, copy)).unwrap_or_else(|| {
            out.push(HitMark { place, copy, ..HitMark::default() });
            out.len() - 1
        });
        out[i].at = at;
        set(&mut out[i]);
    };
    for (r, [x, y]) in rising {
        let (x, y) = (x.trunc(), y.trunc() + 2.0 * r.time as f32);
        let alpha = r.alpha();
        if r.word {
            let talk = r.kind == 0;
            let y = if talk { y - 2.0 * r.time as f32 } else { y } + WORD_LIFT[r.kind.clamp(0, 4) as usize];
            put(r.place, r.copy, [x, y], &mut |m| m.words.push((r.kind, alpha)));
            continue;
        }
        let (first, second) = match r.kind {
            MAGIC_LOST => (PURPLE, None),
            LIFE_GAINED => (GREEN, None),
            MAGIC_GAINED => (CYAN, None),
            BOTH_LOST => (WHITE, Some(PURPLE)),
            BOTH_GAINED => (GREEN, Some(CYAN)),
            _ => (WHITE, None),
        };
        let [a, b] = r.values;
        match second {
            None => put(r.place, r.copy, [x, y], &mut |m| m.number = Some((a, first, alpha))),
            Some(second) => {
                let over = y + 2.0 * UPPER_AHEAD as f32;
                put(r.place, 0, [x, over], &mut |m| m.number = Some((a, first, alpha)));
                put(r.place, 1, [x, y], &mut |m| m.number = Some((b, second, alpha)));
            }
        }
    }
    out
}

/// Whether a canvas point is where numbers may start: well inside the screen.
pub fn inside([x, y]: [f32; 2]) -> bool {
    let column = ((x + HALF[0]) * (8192.0 / (2.0 * HALF[0]))) as i32 >> 4;
    let row = ((y + HALF[1]) * (3584.0 / (2.0 * HALF[1]))) as i32 >> 3;
    (13..=499).contains(&column) && (75..=323).contains(&row)
}

/// What the banner says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Label {
    Skill(u16),
    Item(u16),
    /// A command, by the number of its name.
    Command(u8),
    /// An enemy or ally aimed at.
    Demon(u16),
    /// What happens in the battle, by the number of its message, and what the message speaks of.
    Message(u8, About),
}

/// What a message of the battle speaks of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum About {
    #[default]
    Nothing,
    /// A demon; 0 is the hero.
    Unit(u16),
    Number(i32),
}

/// Ticks the banner stays, for actions and for targets (renewed each tick), and how long the next one waits.
const BANNER_TICKS: u32 = 30;
const TARGET_TICKS: u32 = 2;
const MESSAGE_TICKS: u32 = 45;
const BANNER_WAIT: u8 = 2;

/// The banner naming what is done or aimed at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Banner {
    pub shown: Option<Label>,
    most: u32,
    frame: u32,
    wait: u8,
    next: Option<Label>,
}

impl Banner {
    pub fn show(&mut self, label: Label) {
        self.most = match label {
            Label::Demon(_) => TARGET_TICKS,
            Label::Message(..) => MESSAGE_TICKS,
            _ => BANNER_TICKS,
        };
        self.frame = 0;
        // A skill's or item's name waits for the one before it to go.
        if matches!(label, Label::Skill(_) | Label::Item(_))
            && self.shown.is_some_and(|s| s != label)
            && self.wait == 0
        {
            (self.wait, self.next) = (BANNER_WAIT, Some(label));
        } else {
            self.shown = Some(label);
        }
    }

    /// `label` at once, for this long.
    pub fn show_for(&mut self, label: Label, ticks: u32) {
        (self.shown, self.most, self.frame) = (Some(label), ticks, 0);
    }

    pub fn tick(&mut self) {
        if self.wait > 0 {
            self.wait -= 1;
            if self.wait == 0 {
                self.shown = self.next.take();
            }
        } else if self.shown.is_some() {
            self.frame += 1;
            if self.frame > self.most {
                self.shown = None;
            }
        }
    }
}

/// What Analyze shows of a demon (None: unknown).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Analysis {
    pub level: Option<i32>,
    pub race: String,
    pub name: String,
    /// Now and at most.
    pub life: Option<(i32, i32)>,
    pub magic: Option<(i32, i32)>,
    pub skills: Vec<String>,
    /// What it withstands and what it is weak to.
    pub feature: String,
}

/// All of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BattleScreen {
    pub hits: Vec<HitMark>,
    pub menu: Option<MenuScreen>,
    pub party: Vec<Member>,
    /// None while they are put away.
    pub icons: Option<Icons>,
    /// Auto battle is on.
    pub auto: bool,
    /// Where the target cursors stand (canvas, from its middle), by place.
    pub cursors: Vec<(usize, [f32; 2])>,
}

/// What draws it.
pub trait BattleView {
    /// Show the battle's interface as it is this tick, or hide it; what the banner says comes even without it.
    fn show_battle(&mut self, screen: Option<&BattleScreen>, banner: Option<&str>);
    /// Show the party's macca beside a talk, or put it away.
    fn show_macca(&mut self, macca: Option<i32>);
    /// Show what Analyze tells, or put it away.
    fn show_analysis(&mut self, screen: Option<&Analysis>);
    /// Show the results screen as it is this tick, or put it away.
    fn show_results(&mut self, screen: Option<&ResultsScreen>);
    /// Show the level ups' screen as it is this tick, or put it away.
    fn show_level_up(&mut self, screen: Option<&crate::level_up::LevelScreen>);
    /// The battle is over: put it away.
    fn end_battle(&mut self);
}

/// The number of a status's sign.
pub fn status_sign(status: u16) -> i32 {
    match status {
        0x800 => 5,
        0x400 => 13,
        0x200 => 7,
        0x100 => 8,
        0x80 => 2,
        0x40 => 10,
        0x20 => 3,
        0x10 => 1,
        8 => 9,
        4 => 12,
        2 => 6,
        1 => 11,
        _ => 0,
    }
}

/// The text ids of a menu entry other than a skill: what it is called, and what it does.
pub fn entry_texts(entry: u16) -> Option<(&'static str, &'static str)> {
    Some(match entry {
        battle_menu::ATTACK => ("<MISCACTION_L0000>", "<DATACTIONMISCHELP_L0001>"),
        battle_menu::ESCAPE => ("<MISCACTION_L0001>", "<DATACTIONMISCHELP_L0004>"),
        battle_menu::PASS => ("<MISCACTION_L0002>", "<DATACTIONMISCHELP_L0002>"),
        battle_menu::DISMISS => ("<MISCACTION_L0004>", "<DATACTIONMISCHELP_L0005>"),
        battle_menu::TALK => ("<MISCACTION_L0005>", "<DATACTIONMISCHELP_L0003>"),
        _ => return None,
    })
}

/// Where scene point `p` is on the canvas (from its middle), seen from `eye` along `direction` with the field of view
/// `fovy`; none behind the camera.
pub fn on_canvas(p: [f32; 3], eye: [f32; 3], direction: [f32; 3], fovy: f32) -> Option<[f32; 2]> {
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let unit = |v: [f32; 3]| {
        let l = dot(v, v).sqrt();
        v.map(|x| x / l)
    };
    // Heights grow downward in the scene.
    let d = [p[0] - eye[0], eye[1] - p[1], p[2] - eye[2]];
    let f = unit([direction[0], -direction[1], direction[2]]);
    let r = unit([f[2], 0.0, -f[0]]);
    let u = [f[1] * r[2] - f[2] * r[1], f[2] * r[0] - f[0] * r[2], f[0] * r[1] - f[1] * r[0]];
    let depth = dot(d, f);
    let scale = HALF[1] / (depth * (fovy * 0.5).tan());
    (depth > 0.0).then(|| [dot(d, r) * scale, dot(d, u) * scale])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_never_look_empty_or_full_too_early() {
        assert_eq!(Gauge::new(1, 300), Gauge { now: 1, color: 2, full: 0.075 });
        assert_eq!(Gauge::new(299, 300), Gauge { now: 299, color: 0, full: 0.925 });
        assert_eq!((Gauge::new(0, 300).full, Gauge::new(300, 300).full), (0.0, 1.0));
        assert_eq!(Gauge::new(149, 300).color, 1);
    }

    #[test]
    fn points_on_the_canvas() {
        // Straight ahead, then to the right and above.
        let see = |p| on_canvas(p, [0.0, -100.0, -500.0], [0.0, 0.0, 1.0], 1.0).unwrap();
        assert_eq!(see([0.0, -100.0, 0.0]), [0.0, 0.0]);
        let [x, y] = see([50.0, -150.0, 0.0]);
        assert!(x > 0.0 && y > 0.0 && (x - y).abs() < 0.01);
        assert_eq!(on_canvas([0.0; 3], [0.0, 0.0, 10.0], [0.0, 0.0, 1.0], 1.0), None);
    }

    #[test]
    fn numbers_rise_fade_and_pair_up() {
        let r =
            Rising { place: 4, copy: 0, word: false, kind: LIFE_LOST, values: [57, 0], time: 10, left: 35 };
        let word = Rising { word: true, kind: WORD_CRITICAL, ..r };
        let m = hit_marks(&[(r, [5.5, 100.0]), (word, [5.5, 100.0])]);
        assert_eq!((m.len(), m[0].at, m[0].number), (1, [5.0, 139.0], Some((57, WHITE, 1.0))));
        assert_eq!(m[0].words, vec![(WORD_CRITICAL, 1.0)]);
        let both = Rising { kind: BOTH_GAINED, values: [30, 12], time: 40, left: 3, ..r };
        let m = hit_marks(&[(both, [0.0, 0.0])]);
        assert_eq!((m[0].at[1], m[1].at[1]), (104.0, 80.0));
        assert_eq!(m[1].number, Some((12, CYAN, 63.0 / 128.0)));
    }

    #[test]
    fn numbers_start_inside_the_screen() {
        assert!(inside([0.0, 0.0]));
        assert!(!inside([-950.0, 0.0]) && !inside([0.0, -400.0]) && !inside([0.0, 300.0]));
    }

    #[test]
    fn a_skills_name_waits_for_the_one_before() {
        let mut b = Banner::default();
        b.show(Label::Demon(42));
        b.show(Label::Skill(1));
        assert_eq!(b.shown, Some(Label::Demon(42)));
        b.tick();
        b.tick();
        assert_eq!(b.shown, Some(Label::Skill(1)));
        for _ in 0..31 {
            b.tick();
        }
        assert_eq!(b.shown, None);
    }
}
