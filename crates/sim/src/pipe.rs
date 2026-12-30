//! The Amala pipes' rules: the flight through a tube of magatsuhi, what comes along it, the hero's drifting and
//! striking, and what is won and lost. Everything has a place along the tube (one step of its table a tick at the
//! slowest) and a place across it, from its axis.

use anyhow::{Result, ensure};

use crate::rng::Rng;

pub type V2 = [f32; 2];

/// How many things there can be at once.
const PLACES: usize = 150;
/// The tube's half width.
const RADIUS: f32 = 500.0;
/// The hero stays this far from the axis at the start.
const EARLY_RADIUS: f32 = 490.0;
/// From here on the hero is seen, moves on his own, and is seen from behind.
pub const APPEARS: i32 = 0x2A8;
pub const FADED_IN: i32 = 0x2C5;
pub const FLIES: i32 = 800;
const START: i32 = 10;
const SPEED: i32 = 7;
/// This long before the tube's end it fades, and ends; and the hero loses hold a little after the first.
const FADES: i32 = 0x600;
const ENDS: i32 = 0x400;
const LETS_GO: i32 = 256;
/// Things are made this far ahead, and are gone this far behind.
const AHEAD: i32 = 500;
const BEHIND: i32 = 60;
/// Those that come from behind: how much farther back they are made, and where they are gone.
const FROM_BEHIND: i32 = 0x230;
const PASSED: i32 = 100;
/// Pieces of the tube: made this far ahead, gone this far behind, at most so many a tick.
const PIECES_AHEAD: i32 = 0x5F0;
const PIECES_BEHIND: i32 = 400;
const PIECES_A_TICK: i32 = 5;
/// A step along the tube, in units.
const STEP: f32 = 40.0;

/// Kinds of things.
pub const BIG: u8 = 1;
pub const SMALL: u8 = 2;
pub const MAGATSUHI: u8 = 5;
pub const MUCH: u8 = 6;
pub const RED: u8 = 9;
pub const BOX: u8 = 10;
pub const LOST_MAGATSUHI: u8 = 11;
pub const LOST_BOX: u8 = 12;
pub const HERO: u8 = 0x80;

/// What marks do: things won, a box, a hurt, things lost, a strike (sounds); striking, no new strike, hurt so
/// that he drifts little, dying, already struck, holds a red one.
pub const WON: u16 = 1;
pub const WON_RED: u16 = 2;
pub const WON_BOX: u16 = 4;
pub const HURT: u16 = 8;
pub const LOST: u16 = 0x10;
pub const STRUCK: u16 = 0x40;
const SOUNDS: u16 = 0x5F;
const STRIKING: u16 = 0x100;
const BUSY: u16 = 0x200;
const SHAKEN: u16 = 0x400;
const SLOWED: u16 = 0x800;
pub const BURSTS: u16 = 0x1000;
const DYING: u16 = 0x2000;
const HOLDS_RED: u16 = 0x4000;

/// What things do.
const RESTS: u8 = 0;
const THROWN: u8 = 17;
const DIES: u8 = 20;
const RED_COMES: u8 = 21;
const SPREADS: u8 = 26;
const ABSORBED: u8 = 100;

const KINDS: [(u8, f32); 11] = [
    (HERO, 50.0),
    (BIG, 150.0),
    (SMALL, 80.0),
    (MAGATSUHI, 80.0),
    (MUCH, 80.0),
    (7, 80.0),
    (8, 80.0),
    (RED, 80.0),
    (BOX, 80.0),
    (LOST_MAGATSUHI, 1.0),
    (LOST_BOX, 1.0),
];
/// How many of a kind can be shown at once.
fn most(id: u8) -> usize {
    match id {
        RED | LOST_BOX => 2,
        BOX => 10,
        LOST_MAGATSUHI => 4,
        HERO => 1,
        _ => 50,
    }
}
/// The ways of a ring of sixteen.
const RING: [u8; 16] = [95, 99, 88, 86, 93, 82, 91, 84, 57, 48, 59, 46, 53, 42, 51, 44];
/// A row's value: a ring, and one that holds a red one.
const A_RING: u8 = 100;
const A_RED: u8 = 101;

/// How long a piece is (ticks), by kind: straight or bent, narrow or wide.
const PIECE_TICKS: [i32; 4] = [240, 188, 240, 377];

/// A piece of the tube: the ways it comes from and goes to (1 to 6), and whether it is a wide one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    pub from: u8,
    pub to: u8,
    pub wide: bool,
}

impl Piece {
    pub fn straight(self) -> bool {
        self.from + self.to == 7
    }

    fn ticks(self) -> i32 {
        PIECE_TICKS[usize::from(!self.straight()) + 2 * usize::from(self.wide)]
    }
}

/// A row of what comes: where, what, which way from the axis, what it does, and its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Row {
    offset: i32,
    id: u8,
    way: u8,
    action: u8,
    value: u8,
}

/// A tube: its axis step by step (the place, and which way is up), what comes, and its pieces.
#[derive(Clone, Debug, Default)]
pub struct Tube {
    pub axis: Vec<([f32; 3], [f32; 3])>,
    rows: Vec<Row>,
    pub pieces: Vec<Piece>,
}

impl Tube {
    /// A bare axis (for tests).
    #[cfg(test)]
    pub(crate) fn along(axis: Vec<([f32; 3], [f32; 3])>) -> Self {
        Self { axis, ..Self::default() }
    }

    pub fn parse(d: &[u8]) -> Result<Self> {
        let int = |at: usize| -> Result<i32> {
            let b = d.get(at..at + 4);
            ensure!(b.is_some(), "tube file too short");
            Ok(b.map_or(0, |b| i32::from_le_bytes([b[0], b[1], b[2], b[3]])))
        };
        let head: Vec<usize> =
            (0..6).map(|i| int(4 * i).map(|v| v.max(0) as usize)).collect::<Result<_>>()?;
        let float = |at: usize| int(at).map(|v| f32::from_bits(v as u32));
        let three = |at: usize| -> Result<[f32; 3]> { Ok([float(at)?, float(at + 4)?, float(at + 8)?]) };
        let axis = (0..head[0])
            .map(|i| Ok((three(head[1] + 32 * i)?, three(head[1] + 32 * i + 16)?)))
            .collect::<Result<_>>()?;
        let rows = (0..head[2])
            .map(|i| {
                let at = head[3] + 8 * i;
                let [id, way, action, value] = int(at + 4)?.to_le_bytes();
                Ok(Row { offset: int(at)?, id, way, action, value })
            })
            .collect::<Result<_>>()?;
        let ways = d.get(head[5]..head[5] + head[4]);
        ensure!(ways.is_some_and(|w| !w.is_empty()), "tube file without pieces");
        let mut pieces: Vec<Piece> = Vec::new();
        for &v in ways.unwrap_or_default() {
            let wide = v >= 11;
            let to = if wide { v - 10 } else { v };
            pieces.push(match pieces.last() {
                // (The first comes from the first way.)
                None => Piece { from: 1, to: if to == 0 { 6 } else { to }, wide },
                Some(last) => Piece { from: 7 - last.to, to, wide },
            });
        }
        Ok(Self { axis, rows, pieces })
    }

    /// How many steps it has.
    pub fn len(&self) -> i32 {
        self.axis.len() as i32
    }

    pub fn is_empty(&self) -> bool {
        self.axis.is_empty()
    }

    /// The place `across` from the axis at step `offset`.
    pub fn point(&self, offset: i32, [x, y]: V2) -> [f32; 3] {
        let i = (offset.max(0) as usize).min(self.axis.len().saturating_sub(2));
        let (Some(&(at, up)), Some(&(next, _))) = (self.axis.get(i), self.axis.get(i + 1)) else {
            return [0.0; 3];
        };
        let side = unit(cross(sub(next, at), up));
        std::array::from_fn(|k| at[k] - side[k] * x + up[k] * y)
    }
}

pub fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}

pub fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// `v` made of length 1 (unchanged when of no length).
pub fn unit<const N: usize>(v: [f32; N]) -> [f32; N] {
    let n = v.iter().map(|k| k * k).sum::<f32>().sqrt();
    if n == 0.0 { v } else { v.map(|k| k / n) }
}

fn length([x, y]: V2) -> f32 {
    (x * x + y * y).sqrt()
}

/// `v` turned about the axis by degrees.
fn turned([x, y]: V2, degrees: f32) -> V2 {
    turned_by([x, y], degrees.to_radians())
}

fn turned_by([x, y]: V2, angle: f32) -> V2 {
    let (s, c) = angle.sin_cos();
    [x * c + y * s, y * c - x * s]
}

fn kept_within(p: V2, radius: f32) -> V2 {
    if p[0] * p[0] + p[1] * p[1] > radius * radius { unit(p).map(|v| v * radius) } else { p }
}

/// Something in the tube.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thing {
    pub id: u8,
    /// Which of its kind's models shows it.
    pub slot: usize,
    pub offset: i32,
    pub pos: V2,
    pub drift: V2,
    half: f32,
    action: u8,
    count: i32,
    pub marks: u16,
    pub scale: f32,
    /// Its opacity (128: whole).
    pub alpha: i32,
}

impl Thing {
    fn new(id: u8, offset: i32, pos: V2, action: u8) -> Self {
        let half = KINDS.iter().find(|k| k.0 == id).map_or(0.0, |k| k.1);
        let from_behind = id & 0xF0 == 0 && [6, 15, 16].contains(&action);
        Self {
            id,
            slot: 0,
            offset: if from_behind { offset - FROM_BEHIND } else { offset },
            pos,
            drift: [0.0; 2],
            half,
            action,
            count: 0,
            marks: 0,
            scale: 1.0,
            alpha: 128,
        }
    }

    /// Turn about the axis.
    fn circle(&mut self) {
        let by = if self.action < 3 { -4.0 } else { 8.0 };
        self.pos = turned(self.pos, if self.action & 1 == 0 { -by } else { by });
    }

    /// Toward the hero, or away from him.
    fn follow(&mut self, hero: V2) {
        let by = if self.action > 9 { 8.0 } else { 4.0 };
        let by = if [7, 9].contains(&self.action) { -by } else { by };
        let way = unit([hero[0] - self.pos[0], hero[1] - self.pos[1]]);
        self.pos = [self.pos[0] + way[0] * by, self.pos[1] + way[1] * by];
        if [8, 10].contains(&self.action) {
            self.pos = kept_within(self.pos, RADIUS);
        }
    }

    /// To and fro.
    fn slide(&mut self) {
        let axis = usize::from([12, 14].contains(&self.action));
        let by = if [13, 14].contains(&self.action) { 32.0 } else { 16.0 };
        self.pos[axis] += if self.count != 0 { -by } else { by };
        if self.pos[0] * self.pos[0] + self.pos[1] * self.pos[1] > RADIUS * RADIUS {
            self.count ^= 1;
        }
    }

    /// Thrown along its drift, back from the tube's wall.
    fn bounce(&mut self) {
        let (step, most) = if self.id == HERO { (30, 150) } else { (10, 50) };
        let by = if self.count < 6 { self.count * step } else { most } as f32;
        let way = unit(self.drift);
        self.pos = [self.pos[0] + way[0] * by, self.pos[1] + way[1] * by];
        if self.pos[0] * self.pos[0] + self.pos[1] * self.pos[1] > RADIUS * RADIUS {
            let (p, d) = (self.pos, self.drift);
            let (a, b) = (unit([p[0], p[1], 0.1]), unit([d[0], d[1], 0.1]));
            let angle = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]).acos();
            let angle = if d[1] / d[0] <= p[1] / p[0] { angle } else { -angle };
            self.drift = turned_by(d, angle + angle).map(|v| -v);
            self.pos = unit(p).map(|v| v * RADIUS);
        }
        self.count = (self.count - 1).max(0);
    }

    /// Drawn to the hero.
    fn absorbed(&mut self, (offset, hero): (i32, V2)) {
        self.come(self.count, hero, 16.666_666);
        self.offset = offset;
        self.scale = self.count as f32 / 100.0;
    }

    fn come(&mut self, left: i32, hero: V2, step: f32) {
        self.pos =
            std::array::from_fn(|k| (left as f32 * self.pos[k] + (100 - left) as f32 * hero[k]) / 100.0);
        if self.count > 0 {
            self.count = ((self.count as f32 - step) as i32).max(0);
        }
    }

    /// A red one comes to the hero.
    fn red_comes(&mut self, (offset, hero): (i32, V2)) {
        let left = self.count.min(100);
        self.come(left, hero, 8.333_333);
        self.offset = offset;
        let left = left as f32;
        if (50.0..=66.666_67).contains(&left) {
            self.scale = (left - 50.0) / 16.666_672 * 0.8 + 0.2;
        }
    }
}

/// How the hero's strength, agility and luck count here (0 to 2 each).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Skill {
    pub strength: u8,
    pub agility: u8,
    pub luck: u8,
}

impl Skill {
    pub fn new(strength: i32, agility: i32, luck: i32) -> Self {
        let step = |v: i32, a: i32, b: i32| u8::from(v >= a) + u8::from(v >= b);
        Self {
            strength: step(strength, 15, 25),
            // (Never below 0.)
            agility: step(agility, 0, 15),
            luck: step(luck, 10, 20),
        }
    }
}

/// How steering goes: the lean a tick, the most drift, what a tick adds to it and what it loses.
const STEERING: [(f32, f32, f32, f32); 3] =
    [(2.0, 20.0, 4.0, 1.0), (2.5, 36.0, 6.0, 2.0), (3.0, 56.0, 36.0, 14.0)];
const MOST_LEAN: f32 = 10.0;
const LEAN_BACK: f32 = 0.5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Keys {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    pub strike: bool,
}

/// The hero's motions.
pub const GLIDES: i32 = 1;
pub const STRIKES: i32 = 2;
pub const IS_HURT: i32 = 3;
pub const STRIKES_HARD: i32 = 4;

/// Effects and what else the rules ask to be shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Show {
    /// The hero is hurt; something bursts; a hard strike.
    Hurt(i32, V2),
    Burst(i32, V2),
    Strike(i32, V2),
    /// The hero's motion.
    Motion(i32),
    /// So much magatsuhi was won, by a red one or not, after so many red ones.
    Won {
        value: i32,
        red: bool,
        reds: i32,
    },
}

/// A piece of the tube that stands: which, and where it begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Standing {
    pub piece: usize,
    pub offset: i32,
}

/// A flight through a tube.
#[derive(Clone, Debug)]
pub struct Flight {
    pub tube: Tube,
    skill: Skill,
    pub offset: i32,
    slow: i32,
    slow_ticks: i32,
    made: Vec<bool>,
    pub things: Vec<Option<Thing>>,
    /// Where the search for what is touched goes on.
    search: usize,
    pub standing: Vec<Standing>,
    next_piece: usize,
    next_offset: i32,
    /// How the hero leans (degrees): up or down, and aside. (Reckoned, but his motion hides it.)
    pub lean: V2,
    strikes: i32,
    pub magatsuhi: i32,
    pub boxes: i32,
    /// How often he was hurt by a big one and by a small one.
    pub hurt: (i32, i32),
    reds: i32,
    /// What there was to win.
    there: (i32, i32),
    /// The shake of the camera under way (ticks left; the camera counts it down).
    pub quake: i32,
    pub show: Vec<Show>,
}

impl Flight {
    pub fn new(tube: Tube, skill: Skill) -> Self {
        let made = vec![false; tube.rows.len()];
        let mut things = vec![None; PLACES];
        things[PLACES - 1] = Some(Thing::new(HERO, START, [0.0; 2], RESTS));
        Self {
            tube,
            skill,
            offset: START,
            slow: 0,
            slow_ticks: 0,
            made,
            things,
            search: PLACES,
            standing: Vec::new(),
            next_piece: 0,
            next_offset: 0,
            lean: [0.0; 2],
            strikes: 0,
            magatsuhi: 0,
            boxes: 0,
            hurt: (0, 0),
            reds: 0,
            there: (0, 0),
            quake: 0,
            show: vec![Show::Motion(GLIDES)],
        }
    }

    pub fn hero(&self) -> Option<&Thing> {
        self.things.iter().flatten().find(|t| t.id == HERO)
    }

    fn hero_at(&self) -> (i32, V2) {
        self.hero().map_or((self.offset, [0.0; 2]), |h| (h.offset, h.pos))
    }

    /// Whether it begins to fade, and whether it is over.
    pub fn fades(&self) -> bool {
        self.offset > self.tube.len() - FADES
    }

    pub fn over(&self) -> bool {
        self.offset > self.tube.len() - ENDS
    }

    /// Move on along the tube.
    pub fn advance(&mut self) {
        self.offset += SPEED + self.slow;
        self.slow = match self.slow_ticks {
            0 => 0,
            n if n > 0 => {
                self.slow_ticks -= 1;
                -3
            }
            _ => {
                self.slow_ticks += 1;
                3
            }
        };
        if self.offset < 0 {
            self.offset = START;
        }
    }

    /// One tick of everything in the tube. `ended`: the hero's motion has played to its end.
    pub fn tick(&mut self, keys: Keys, ended: bool, rng: &mut Rng) {
        self.appear(rng);
        for i in (0..PLACES).rev() {
            let Some(t) = self.things[i] else { continue };
            if t.id & 0xF0 == 0 {
                self.move_thing(i, rng);
            } else if t.id == HERO {
                self.move_hero(i, keys, ended);
            }
        }
        self.touch(rng);
    }

    fn add(&mut self, mut t: Thing) {
        if t.id == MAGATSUHI {
            self.there.0 += if t.action == SPREADS { 5 } else { 1 };
        }
        if t.marks & HOLDS_RED != 0 {
            self.there.1 += 1;
        }
        let Some(place) = self.things.iter().rposition(Option::is_none) else { return };
        // (Both kinds of plain magatsuhi share their models.)
        let family = |id: u8| if id == MUCH { MAGATSUHI } else { id };
        let taken =
            |n: usize| self.things.iter().flatten().any(|o| family(o.id) == family(t.id) && o.slot == n);
        let Some(slot) = (0..most(t.id)).find(|&n| !taken(n)) else { return };
        t.slot = slot;
        self.things[place] = Some(t);
    }

    /// What comes into view, and the pieces of the tube.
    fn appear(&mut self, rng: &mut Rng) {
        for i in 0..self.tube.rows.len() {
            let row = self.tube.rows[i];
            if self.made[i] || row.offset > self.offset + AHEAD {
                continue;
            }
            self.made[i] = true;
            self.make_row(row, rng);
        }
        let mut left = PIECES_A_TICK;
        while left > 0 && self.next_piece + 1 < self.tube.pieces.len() {
            if self.next_offset >= self.offset - PIECES_BEHIND {
                if self.next_offset > self.offset + PIECES_AHEAD {
                    break;
                }
                self.standing.push(Standing { piece: self.next_piece, offset: self.next_offset });
                left -= 1;
            }
            self.next_offset += self.tube.pieces[self.next_piece].ticks();
            self.next_piece += 1;
        }
        let gone = self.offset - PIECES_BEHIND;
        self.standing.retain(|s| s.offset >= gone);
    }

    fn make_row(&mut self, row: Row, rng: &mut Rng) {
        let n = (row.offset as u32).wrapping_add(rng.next_u32());
        let (mut far, mut way) = (i32::from(row.way / 10), i32::from(row.way % 10));
        if far > 9 {
            far = (n % 9) as i32 + 1;
        }
        if way == 0 {
            let mut n = n;
            way = (n % 9) as i32 + 1;
            while way == 5 {
                n = n.wrapping_add(n >> 1);
                way = (n % 9) as i32 + 1;
            }
        }
        let mut t = Thing::new(row.id, row.offset, across(way, (far * 60) as f32), row.action);
        if row.id & 0x10 != 0 {
            t.count = i32::from(row.value) * 10;
        }
        if t.action == SPREADS {
            return self.spread(t, rng);
        }
        if t.id & 0xF0 != 0 {
            return;
        }
        let value = row.value;
        if t.id == BOX {
            let r = rng.next_u32();
            let there = match self.skill.luck {
                0 => u32::from(value) + 0x80 <= r & 0xFF,
                1 => u32::from(value) <= r & 0xFF,
                _ => u32::from(value) <= r & 0x1FF,
            };
            if there {
                self.add(t);
            }
        } else if value < A_RING {
            self.add(t);
            // More of the same behind it, in a line or a spiral.
            for n in (1..=value).rev() {
                if [20, 40, 60, 80].contains(&n) {
                    break;
                }
                t.offset += 30;
                let by = match n {
                    0..20 => 0.0,
                    20..40 => 10.0,
                    40..60 => -10.0,
                    60..80 => 5.0,
                    _ => -5.0,
                };
                if by != 0.0 {
                    t.pos = turned(t.pos, by);
                }
                self.add(t);
            }
        } else if value == A_RING {
            for way in RING {
                let at = across(i32::from(way % 10), f32::from(way / 10) * 100.0 + 150.0);
                self.add(Thing::new(t.id, t.offset, at, t.action));
            }
        } else if value == A_RED {
            t.marks |= HOLDS_RED;
            self.add(t);
        }
    }

    /// Five magatsuhi spread about a place.
    fn spread(&mut self, from: Thing, rng: &mut Rng) {
        // (The place it is first given does not count, but takes two random numbers.)
        rng.next_u32();
        rng.next_u32();
        for _ in 0..5 {
            let mut some = |n: u32| (rng.next_u32() % n) as i32 as f32;
            let pos = [some(200) + from.pos[0] - 100.0, some(200) + from.pos[1] - 100.0];
            let further = some(5) as i32;
            let drift = [some(10) - 5.0, some(10) - 5.0];
            let mut t = Thing::new(MAGATSUHI, from.offset + further, pos, RESTS);
            t.drift = drift;
            self.add(t);
        }
    }

    /// One tick of something that is not the hero.
    fn move_thing(&mut self, i: usize, rng: &mut Rng) {
        let Some(mut t) = self.things[i] else { return };
        let mut gone = false;
        if [6, 15, 16].contains(&t.action) {
            if self.offset + PASSED < t.offset && t.marks & HOLDS_RED != 0 {
                self.reds = 0;
                t.marks &= !HOLDS_RED;
            }
            gone |= self.offset + AHEAD < t.offset;
        } else if t.offset < self.offset - BEHIND {
            if t.marks & HOLDS_RED != 0 {
                self.reds = 0;
            }
            gone = true;
        }
        let hero = self.hero_at();
        if [LOST_MAGATSUHI, LOST_BOX].contains(&t.id) {
            (t.offset, t.pos) = (self.offset, hero.1);
            t.count -= 1;
            gone |= t.count == 0;
        }
        match t.action {
            1..=4 => t.circle(),
            5 => t.offset -= 7,
            6 => t.offset += 9,
            7..=10 => t.follow(hero.1),
            11..=14 => t.slide(),
            15 | 16 => {
                t.offset += 9;
                t.circle();
            }
            THROWN => {
                self.crush(i, &mut t);
                t.bounce();
                if t.count == 0 {
                    (t.action, t.count) = (DIES, 5);
                }
            }
            18 => {
                self.crush(i, &mut t);
                t.bounce();
                // (The place it is first given does not count, but takes two random numbers.)
                rng.next_u32();
                rng.next_u32();
                self.add(Thing::new(MAGATSUHI, t.offset, t.pos, RESTS));
                gone |= t.count == 0;
            }
            19 => {
                t.bounce();
                if t.count == 0 {
                    t.action = RESTS;
                }
            }
            DIES => {
                self.die(&mut t, rng);
                gone |= t.count == 0;
            }
            RED_COMES => {
                t.red_comes(hero);
                gone |= t.marks & WON_RED != 0;
            }
            25 => {
                self.crush(i, &mut t);
                gone |= t.count == 0;
            }
            SPREADS => gone = true,
            60..=63 => t.offset += i32::from(t.action) - 59,
            ABSORBED if t.count == 0 => gone = true,
            ABSORBED => t.absorbed(hero),
            _ => {}
        }
        t.offset = t.offset.min(self.tube.len() - 2);
        self.things[i] = (!gone).then_some(t);
    }

    fn die(&mut self, t: &mut Thing, rng: &mut Rng) {
        t.marks &= !BURSTS;
        if t.count != 0 {
            t.count -= 0x20;
        } else if t.marks & DYING == 0 {
            self.show.push(Show::Burst(t.offset, t.pos));
            t.marks |= BURSTS | DYING;
            t.count = 0x80;
            if t.marks & HOLDS_RED != 0 {
                // (The place it is first given does not count, but takes two random numbers.)
                rng.next_u32();
                rng.next_u32();
                let mut red = Thing::new(RED, t.offset + 0x28, t.pos, RED_COMES);
                red.count = 0xA0;
                self.add(red);
            }
        }
        t.offset += 6;
        t.alpha = t.count & 0xFF;
    }

    /// Something thrown throws what it meets.
    fn crush(&mut self, i: usize, t: &mut Thing) {
        t.offset += 11;
        self.things[i] = Some(*t);
        while let Some(n) = self.touched(t, 0.0) {
            let Some(o) = &mut self.things[n] else { break };
            let away = unit([o.pos[0] - t.pos[0], o.pos[1] - t.pos[1], 1.0]);
            if o.id < 3 {
                (o.action, o.count) = (THROWN, 0x32);
                o.drift = [away[0], away[1]];
            }
        }
        if t.count != 0 {
            t.count -= 1;
        }
    }

    /// The next thing (of another kind) within `more` of touching `t`; none: all have been looked at, and the
    /// search begins again.
    fn touched(&mut self, t: &Thing, more: f32) -> Option<usize> {
        while self.search > 0 {
            self.search -= 1;
            let Some(o) = &self.things[self.search] else { continue };
            if o.id == t.id {
                continue;
            }
            let near = o.half + t.half + more;
            let along = near + if o.action == 5 { o.half } else { 0.0 };
            if (o.offset - t.offset).abs() as f32 * STEP > along {
                continue;
            }
            let (x, y) = (t.pos[0] - o.pos[0], t.pos[1] - o.pos[1]);
            if x * x + y * y <= near * near {
                return Some(self.search);
            }
        }
        self.search = PLACES;
        None
    }

    fn move_hero(&mut self, i: usize, keys: Keys, ended: bool) {
        let Some(mut t) = self.things[i] else { return };
        t.offset = self.offset;
        if self.offset > APPEARS {
            self.act(&mut t, keys, ended);
        }
        t.pos = kept_within(t.pos, if self.offset > FLIES - 1 { RADIUS } else { EARLY_RADIUS });
        self.things[i] = Some(t);
    }

    fn act(&mut self, t: &mut Thing, keys: Keys, ended: bool) {
        match t.action {
            1 => {
                t.count -= 1;
                set(t, STRIKING, (6..25).contains(&t.count));
                if self.skill.strength != 0 && t.count == 0x15 {
                    self.show.push(Show::Strike(t.offset, [t.pos[0] - 16.0, t.pos[1] - 48.0]));
                }
                if [1, 2].contains(&self.strikes) {
                    set(t, BUSY, !(8..17).contains(&t.count));
                }
                if t.count < 2 || ended {
                    set(t, BUSY, false);
                    self.strikes = 0;
                }
                if t.count == 0 || ended {
                    set(t, STRIKING, false);
                    self.glide(t);
                }
            }
            2 => {
                t.count -= 1;
                set(t, SHAKEN, (21..30).contains(&t.count));
                if t.count < 20 {
                    set(t, BUSY, false);
                }
                if t.count == 0 || ended {
                    self.glide(t);
                }
            }
            _ => {}
        }
        if self.offset > self.tube.len() - FADES + LETS_GO {
            set(t, BUSY, true);
        }
        self.steer(t, keys);
    }

    fn glide(&mut self, t: &mut Thing) {
        self.show.push(Show::Motion(GLIDES));
        (t.action, t.count) = (RESTS, 0);
        self.strikes = 0;
    }

    fn steer(&mut self, t: &mut Thing, keys: Keys) {
        if keys.strike && t.marks & BUSY == 0 {
            self.show.push(Show::Motion(if self.skill.strength == 0 { STRIKES } else { STRIKES_HARD }));
            (t.action, t.count) = (1, 0x1B);
            t.marks |= BUSY | STRUCK;
            self.strikes += 1;
        }
        let agility = if t.marks & SHAKEN != 0 { 0 } else { usize::from(self.skill.agility) };
        let (turn, most, push, drag) = STEERING[agility];
        // Up and down first (up is less), then aside.
        for (k, less, more) in [(1, keys.up, keys.down), (0, keys.left, keys.right)] {
            let way = if less {
                -1.0
            } else if more {
                1.0
            } else {
                continue;
            };
            let lean = &mut self.lean[1 - k];
            *lean += way * turn;
            if lean.abs() > MOST_LEAN {
                *lean = way * MOST_LEAN;
            }
            t.drift[k] += way * push;
            if t.drift[k] * way > most {
                t.drift[k] = way * most;
            }
        }
        let back = |lean: &mut f32| {
            if *lean != 0.0 {
                *lean += if *lean <= 0.0 { LEAN_BACK } else { -LEAN_BACK };
            }
            if lean.abs() < LEAN_BACK {
                *lean = 0.0;
            }
        };
        let less = |v: f32| if v <= 0.0 { v + drag } else { v - drag };
        back(&mut self.lean[0]);
        if t.drift[1] != 0.0 {
            t.drift[1] = less(t.drift[1]);
            self.lean[0] = t.drift[1];
        }
        if t.drift[1].abs() < drag {
            t.drift[1] = 0.0;
        }
        back(&mut self.lean[1]);
        if t.drift[0] != 0.0 {
            t.drift[0] = less(t.drift[0]);
        }
        if t.drift[0].abs() < drag {
            t.drift[0] = 0.0;
        }
        let far = length(t.drift).min(if t.marks & SLOWED != 0 { 8.0 } else { most });
        let way = unit(t.drift);
        t.pos = [t.pos[0] + way[0] * far, t.pos[1] + way[1] * far];
    }

    /// What the hero comes near and touches.
    fn touch(&mut self, rng: &mut Rng) {
        let Some(me) = self.things.iter().position(|t| t.is_some_and(|t| t.id == HERO)) else { return };
        let Some(hero) = self.things[me] else { return };
        while let Some(n) = self.touched(&hero, 35.0) {
            let Some(o) = &mut self.things[n] else { break };
            if [MAGATSUHI, MUCH, BOX].contains(&o.id) && o.action != ABSORBED {
                (o.action, o.count) = (ABSORBED, 100);
                o.half *= 1.5;
                o.drift = o.pos;
            }
        }
        let striking = hero.marks & STRIKING != 0;
        while let Some(n) = self.touched(&hero, 0.0) {
            let Some(mut o) = self.things[n] else { break };
            let mut won = 0;
            let mut big = false;
            let mut small = false;
            match o.id {
                MAGATSUHI | MUCH if o.marks & WON == 0 => {
                    let n = if o.id == MUCH { 100 } else { 5 };
                    self.magatsuhi += n;
                    self.show.push(Show::Won { value: n, red: false, reds: self.reds });
                    won = WON;
                }
                RED if o.marks & WON_RED == 0 && o.action == RED_COMES && o.count == 0 => {
                    let n = if self.reds < 7 { 100 << self.reds } else { 9999 };
                    self.show.push(Show::Won { value: n, red: true, reds: self.reds });
                    self.reds += i32::from(self.reds < 7);
                    self.magatsuhi += n;
                    won = WON_RED;
                }
                BOX if o.marks & WON_BOX == 0 => {
                    self.boxes += 1;
                    won = WON_BOX;
                }
                BIG if o.marks & DYING == 0 => {
                    big = !striking || self.skill.strength == 0;
                    if !big {
                        (o.action, o.count) = (DIES, 0);
                    }
                }
                SMALL if o.marks & DYING == 0 => {
                    small = !striking;
                    if !small {
                        (o.action, o.count) = (DIES, 0);
                    }
                }
                _ => {}
            }
            o.marks |= won;
            self.things[n] = Some(o);
            self.mark_hero(me, won);
            if (big || small) && self.quake == 0 {
                self.hit(me, big, rng);
            }
        }
    }

    fn mark_hero(&mut self, me: usize, marks: u16) {
        if let Some(h) = &mut self.things[me] {
            h.marks |= marks;
        }
    }

    /// The hero is hurt, and loses some of what he holds.
    fn hit(&mut self, me: usize, big: bool, rng: &mut Rng) {
        let Some(mut h) = self.things[me] else { return };
        self.quake = 6;
        self.show.push(Show::Motion(IS_HURT));
        self.show.push(Show::Hurt(h.offset, h.pos));
        (h.action, h.count) = (2, 0x1E);
        h.marks |= BUSY | HURT;
        self.strikes = 0;
        let (share, odds) = if big {
            self.hurt.0 += 1;
            (0.25, 0xA6)
        } else {
            self.hurt.1 += 1;
            (0.1, 0xCD)
        };
        let loses = match (self.magatsuhi != 0, self.boxes != 0) {
            (false, false) => None,
            (true, false) => Some(true),
            (false, true) => Some(false),
            (true, true) => Some(rng.next_u32() & 0xFF < odds),
        };
        let at = |id| {
            let mut t = Thing::new(id, h.offset, h.pos, RESTS);
            t.count = 0x1D;
            t
        };
        // (The place it is first given does not count, but takes two random numbers.)
        let lost = loses.map(|magatsuhi| {
            rng.next_u32();
            rng.next_u32();
            if magatsuhi {
                let m = self.magatsuhi as f32;
                self.magatsuhi = ((m - m * share) as i32).max(0);
                h.marks |= LOST;
                at(LOST_MAGATSUHI)
            } else {
                self.boxes -= 1;
                at(LOST_BOX)
            }
        });
        self.things[me] = Some(h);
        if let Some(t) = lost {
            self.add(t);
        }
    }

    /// The hero's marks for sounds, taken.
    pub fn take_sounds(&mut self) -> u16 {
        let hero = self.things.iter_mut().flatten().find(|t| t.id == HERO);
        hero.map_or(0, |h| {
            let m = h.marks & SOUNDS;
            h.marks &= !SOUNDS;
            m
        })
    }

    /// Whether all the magatsuhi there was has been won.
    pub fn complete(&self) -> bool {
        let (plain, reds) = self.there;
        let all = if reds < 8 { ((20 << reds) - 20 + plain) * 5 } else { reds * 9999 + plain * 5 - 0xDFCD };
        all == self.magatsuhi
    }
}

fn set(t: &mut Thing, mark: u16, on: bool) {
    if on {
        t.marks |= mark;
    } else {
        t.marks &= !mark;
    }
}

/// A place `far` from the axis, the way a key stands on a number pad (5: the axis's own height and side).
fn across(way: i32, far: f32) -> V2 {
    let far = if way & 1 != 0 { far * std::f32::consts::FRAC_1_SQRT_2 } else { far };
    let y = match way {
        ..4 => far,
        4..7 => 0.0,
        _ => -far,
    };
    let x = match way {
        1 | 4 | 7 => -far,
        3 | 6 | 9 => far,
        _ => 0.0,
    };
    [x, y]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: V2, b: V2) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 2e-3)
    }

    fn thing(id: u8, pos: V2, action: u8) -> Thing {
        Thing::new(id, 1000, pos, action)
    }

    #[test]
    fn things_move_as_they_should() {
        let at = [300.0, 120.0];
        for (action, to) in
            [(1, [290.898, 140.635]), (2, [307.64, 98.781]), (3, [313.781, 77.08]), (4, [280.38, 160.584])]
        {
            let mut t = thing(BIG, at, action);
            t.circle();
            assert!(near(t.pos, to), "{action}: {:?}", t.pos);
        }
        for (action, to) in [(7, [303.441, 122.039]), (8, [296.559, 117.961]), (10, [293.118, 115.922])] {
            let mut t = thing(BIG, at, action);
            t.follow([30.0, -40.0]);
            assert!(near(t.pos, to), "{action}: {:?}", t.pos);
        }
        for (action, to) in [(11, [316.0, 120.0]), (12, [300.0, 136.0]), (13, [332.0, 120.0])] {
            let mut t = thing(BIG, at, action);
            t.slide();
            assert!(near(t.pos, to));
        }
    }

    #[test]
    fn things_come_back_from_the_wall() {
        let cases = [
            (BIG, [480.0, 120.0], [0.6, 0.8], 3, [480.323, 138.889], [0.614, -0.789], [485.082, 121.224]),
            (BIG, [480.0, 120.0], [0.9, -0.1], 50, [488.717, 105.622], [-0.636, 0.645], [453.619, 141.234]),
            (
                SMALL,
                [-300.0, 420.0],
                [-0.6, 0.8],
                20,
                [-291.454, 406.269],
                [0.749, -0.662],
                [-253.991, 373.155],
            ),
            (
                HERO,
                [-300.0, -420.0],
                [-0.1, -0.9],
                20,
                [-243.061, -436.946],
                [-0.591, 0.686],
                [-341.016, -323.346],
            ),
        ];
        for (id, pos, drift, count, first, away, second) in cases {
            let mut t = thing(id, pos, 0);
            (t.drift, t.count) = (drift, count);
            t.bounce();
            assert!(near(t.pos, first) && near(t.drift, away), "{:?} {:?}", t.pos, t.drift);
            t.bounce();
            assert!(near(t.pos, second), "{:?}", t.pos);
        }
    }

    #[test]
    fn things_are_drawn_to_the_hero() {
        let hero = (1234, [30.0, -40.0]);
        let mut t = thing(MAGATSUHI, [300.0, 120.0], ABSORBED);
        t.count = 100;
        for (to, left) in [([300.0, 120.0], 83), ([254.1, 92.8], 66), ([177.906, 47.648], 49)] {
            t.absorbed(hero);
            assert!(near(t.pos, to) && t.count == left, "{:?} {}", t.pos, t.count);
        }
        let mut t = thing(RED, [300.0, 120.0], RED_COMES);
        t.count = 160;
        (0..9).for_each(|_| t.red_comes(hero));
        assert!(near(t.pos, [260.472, 96.576]) && t.count == 79, "{:?} {}", t.pos, t.count);
        (0..4).for_each(|_| t.red_comes(hero));
        assert!(near(t.pos, [70.427, -16.043]) && t.count == 43, "{:?} {}", t.pos, t.count);
    }

    #[test]
    fn the_hero_steers() {
        let seen = [
            (0, 5, [58.284, -58.284], [18.0, -18.0], [-18.0, 9.0]),
            (0, 9, [119.171, -83.433], [14.0, -2.0], [-2.0, 7.0]),
            (0, 19, [140.171, -84.433], [-12.0, 0.0], [0.0, -6.0]),
            (0, 39, [74.171, -84.433], [0.0, 0.0], [0.0, 0.0]),
            (1, 6, [106.0, -100.0], [22.0, -16.0], [-16.0, 9.0]),
            (1, 22, [96.0, -108.0], [-14.0, 0.0], [0.0, -6.5]),
            (2, 1, [61.598, -61.598], [42.0, -42.0], [-42.0, 5.0]),
            (2, 8, [261.99, -155.99], [0.0, 42.0], [42.0, 8.0]),
            (2, 22, [-12.01, -113.99], [0.0, 0.0], [0.0, -8.0]),
        ];
        for agility in 0..3 {
            let mut f = Flight::new(Tube::default(), Skill { agility, ..Skill::default() });
            let mut t = thing(HERO, [0.0; 2], 0);
            for i in 0..40 {
                let keys = Keys {
                    up: i < 6,
                    right: i < 6,
                    down: (6..9).contains(&i),
                    left: (14..20).contains(&i),
                    strike: false,
                };
                f.steer(&mut t, keys);
                for (a, n, pos, drift, lean) in seen {
                    if (a, n) == (agility, i) {
                        assert!(
                            near(t.pos, pos) && near(t.drift, drift) && near(f.lean, lean),
                            "{a} {n}: {:?} {:?} {:?}",
                            t.pos,
                            t.drift,
                            f.lean
                        );
                    }
                }
            }
        }
    }
}
