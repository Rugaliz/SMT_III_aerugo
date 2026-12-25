//! The magatama's screen of the camp menu: the places they lie in, the cursor over them, and what each does.

use crate::event::EventHost;
use crate::global::{GlobalWork, Unit};
use crate::input::Check;
use crate::level_rules::{self, ROWS};

pub const PLACES: usize = 25;
/// The place in the middle, there only once its magatama is owned.
const EXTRA: usize = 24;
const ACROSS: usize = 8;
/// The kind of each place's magatama, by its look.
const KINDS: [u8; PLACES] = [1, 2, 0, 0, 1, 2, 2, 0, 1, 1, 0, 2, 0, 2, 1, 2, 0, 1, 0, 2, 1, 0, 1, 2, 3];
const TITLE: i32 = 15;
const STATS: [i32; 5] = [49, 50, 51, 52, 53];
/// The name and the help come and go over this many ticks.
const SHADE_TICKS: u8 = 8;

/// A magatama in its place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub owned: bool,
    pub mastered: bool,
    pub kind: u8,
    /// How lively it is: 2 when its next skill comes with the next level, 1 when it is near.
    pub lively: i32,
}

/// The screen as it is one tick.
#[derive(Clone, Debug, PartialEq)]
pub struct MagatamaScreen {
    pub title: String,
    pub places: [Place; PLACES],
    pub worn: Option<usize>,
    pub at: usize,
    pub cursor: bool,
    /// Its name; none when it isn't owned (the last one fades).
    pub name: Option<String>,
    pub help: Vec<String>,
    pub shade: f32,
    pub stats: [String; 5],
    /// What it adds to each stat, when owned.
    pub adds: Option<[i32; 5]>,
}

#[derive(Clone, Debug, Default)]
pub struct Magatama {
    pub at: usize,
    shade: u8,
    /// The hero and what was worn before another was put on for show.
    before: Option<(Unit, u8)>,
}

/// The magatama that lies in a place.
fn id_at(place: usize) -> u8 {
    place as u8 + 1
}

fn there(g: &GlobalWork) -> bool {
    g.owns_magatama(id_at(EXTRA))
}

/// The place reached from `at`, `x` and `y` places away.
fn go(at: usize, x: i32, y: i32, extra: bool) -> usize {
    if at == EXTRA {
        return match (x, y) {
            (_, 1) => 3,
            (1, _) => 0x14,
            _ => 0x13,
        };
    }
    let (row, column) = (at / ACROSS, at % ACROSS);
    if x != 0 {
        return row * ACROSS + (column as i32 + x).rem_euclid(ACROSS as i32) as usize;
    }
    let past = if y < 0 { row == 0 } else { row == 2 };
    if past && extra && (3..=4).contains(&column) {
        return EXTRA;
    }
    (row as i32 + y).rem_euclid(3) as usize * ACROSS + column
}

/// The arrow pressed, as a way across and down.
pub fn arrow<C: EventHost>(ctx: &C) -> Option<(i32, i32)> {
    [(6, (0, -1)), (7, (0, 1)), (4, (-1, 0)), (5, (1, 0))]
        .into_iter()
        .find(|&(b, _)| ctx.name_pad(b, 0, Check::Repeat))
        .map(|(_, way)| way)
}

impl Magatama {
    /// The screen opened, on the magatama worn.
    pub fn new(g: &GlobalWork) -> Self {
        Self { at: usize::from(g.magatama_worn.saturating_sub(1)).min(EXTRA), shade: 0, before: None }
    }

    pub fn step(&mut self, g: &GlobalWork, way: (i32, i32)) {
        self.at = go(self.at, way.0, way.1, there(g));
    }

    pub fn id(&self) -> u8 {
        id_at(self.at)
    }

    /// The one worn before trying another on.
    pub fn worn_before(&self) -> u8 {
        self.before.as_ref().map_or(0, |b| b.1)
    }

    /// Wear the chosen one for show. Whether the hero owns it.
    pub fn try_on(&mut self, g: &mut GlobalWork) -> bool {
        if !g.owns_magatama(self.id()) {
            return false;
        }
        let Some(hero) = g.party.first().cloned() else { return false };
        self.before = Some((hero, g.magatama_worn));
        g.wear_magatama(self.id().into());
        if let Some(hero) = g.party.first_mut() {
            (hero.hp, hero.mp) = (hero.hp.max(1), hero.mp.max(1));
        }
        true
    }

    /// Everything as it was before trying it on.
    pub fn put_back(&mut self, g: &mut GlobalWork) {
        if let Some((hero, worn)) = self.before.take() {
            g.party[0] = hero;
            g.magatama_worn = worn;
        }
    }

    /// It stays on.
    pub fn keep(&mut self) {
        self.before = None;
    }

    /// The screen this tick.
    pub fn screen<C: EventHost>(&mut self, ctx: &mut C, cursor: bool) -> MagatamaScreen {
        let id = self.id();
        let g = ctx.global();
        let places = std::array::from_fn(|i| place(g, i));
        let worn = usize::from(g.magatama_worn).checked_sub(1);
        let owned = places[self.at].owned;
        let adds = owned.then(|| {
            let all = level_rules::adds_of(g, id.into());
            ROWS.map(|r| all[r])
        });
        self.shade = if owned { (self.shade + 1).min(SHADE_TICKS) } else { self.shade.saturating_sub(1) };
        let help = if owned { ctx.localized(&format!("<DATHEARTSHELP_L{id:04}>")) } else { String::new() };
        let help = help.split("<AF_DEL>").next().unwrap_or_default();
        MagatamaScreen {
            title: ctx.localized(&format!("<CAMP_L{TITLE:04}>")),
            places,
            worn,
            at: self.at,
            cursor,
            name: owned.then(|| ctx.localized(&format!("<HEARTS_L{id:04}>"))),
            help: help.split('\n').map(str::to_string).collect(),
            shade: f32::from(self.shade) / f32::from(SHADE_TICKS),
            stats: STATS.map(|n| ctx.localized(&format!("<CAMP_L{n:04}>"))),
            adds,
        }
    }
}

fn place(g: &GlobalWork, i: usize) -> Place {
    let id = id_at(i);
    if !g.owns_magatama(id) {
        return Place { kind: KINDS[i], ..Place::default() };
    }
    Place {
        owned: true,
        mastered: level_rules::mastered(g, id.into()),
        kind: KINDS[i],
        lively: level_rules::next_skill_near(g, id.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cursor_goes_round_the_places() {
        assert_eq!((go(0, -1, 0, false), go(7, 1, 0, false), go(15, 1, 0, false)), (7, 0, 8));
        assert_eq!((go(1, 0, -1, true), go(17, 0, 1, true), go(1, 0, 1, true)), (17, 1, 9));
        // The one in the middle only once it is there.
        assert_eq!((go(3, 0, -1, false), go(0x14, 0, 1, false)), (0x13, 4));
        assert_eq!((go(3, 0, -1, true), go(4, 0, -1, true), go(0x14, 0, 1, true)), (EXTRA, EXTRA, EXTRA));
        assert_eq!((go(EXTRA, 0, -1, true), go(EXTRA, 0, 1, true)), (0x13, 3));
        assert_eq!((go(EXTRA, -1, 0, true), go(EXTRA, 1, 0, true)), (0x13, 0x14));
    }

    #[test]
    fn trying_one_on_can_be_undone() {
        let hero = Unit { flag: level_rules::HERO, level: 5, stats: [5; 6], ..Unit::default() };
        let mut g = GlobalWork { party: vec![hero], ..GlobalWork::default() };
        g.add_magatama(1);
        g.add_magatama(3);
        g.wear_magatama(1);
        let (stats, worn) = (g.party[0].stats, g.magatama_worn);
        let mut m = Magatama::new(&g);
        assert_eq!(m.at, 0);
        m.at = 1;
        assert!(!m.try_on(&mut g));
        m.at = 2;
        assert!(m.try_on(&mut g));
        assert_eq!((m.worn_before(), g.magatama_worn), (1, 3));
        assert!(g.party[0].stats != stats && g.party[0].hp >= 1);
        m.put_back(&mut g);
        assert_eq!((g.party[0].stats, g.magatama_worn), (stats, worn));
    }
}
