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
}

/// The command menu.
#[derive(Clone, Debug, PartialEq, Eq)]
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

/// All of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BattleScreen {
    pub menu: Option<MenuScreen>,
    pub party: Vec<Member>,
    pub icons: Icons,
    /// Where the target cursors stand (canvas, from its middle), by place.
    pub cursors: Vec<(usize, [f32; 2])>,
}

/// What draws it.
pub trait BattleView {
    /// Show the battle's interface as it is this tick, or hide it.
    fn show_battle(&mut self, screen: Option<&BattleScreen>);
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
}
