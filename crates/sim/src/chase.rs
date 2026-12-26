//! The guest who hunts the player through the labyrinth: a map of cells with the ways between them, what he does from
//! tick to tick, and his shots. Angles are in degrees, and half a turn is 3.14 where the original has it so.

use anyhow::{Context, Result, ensure};

use crate::battle_camera::atan;
use crate::rng::Rng;

/// Bytes a suspended game keeps of him.
pub const KEPT_BYTES: usize = 0x68;
/// The field he hunts in, and its areas (from 0).
pub const FIELD: i32 = 43;
const LATER_AREAS: std::ops::RangeInclusive<i32> = 7..=10;
/// The flags: he is about, he moves.
pub const ABOUT_FLAG: i32 = 0xAF3;
pub const MOVES_FLAG: i32 = 0xAF4;
/// The flag that ends the chase as a whole, those that end it by area, and two that together hold him back in area 5.
const OVER_FLAG: i32 = 0x105;
const PAST_FIRST_FLAG: i32 = 0x7B9;
const PAST_SECOND_FLAG: i32 = 0x7BA;
const PAST_LAST_FLAG: i32 = 0x7BB;
const COUNTDOWN_FLAGS: [i32; 2] = [0x7B1, 0x7B2];
/// The battle when he catches the player, and the events of the field that follow it, by area.
pub const BATTLE: i32 = 0x40A;
/// He catches the player this near.
pub const CATCHES: f32 = 250.0;
/// The camera's lens while he is about.
pub const LENS: usize = 0x18;
/// Half a turn, as the original has it.
const HALF: f32 = 314.0 / 100.0;
const DEGREES: f32 = 180.0;
/// The size of a cell.
const CELL: f32 = 600.0;
/// He sees the player from afar within these (walking a way; coming near).
const HEARD_ON_WAY: f32 = 3000.0;
const HEARD_NEAR: f32 = 3600.0;
/// Nearer than this he comes no closer.
const CLOSE: f32 = 100.0;
/// Within this he may stand and shoot.
const SHOOTS_WITHIN: f32 = 900.0;
/// The frames of his motions his shots fall on, and the points of his body they leave from.
const WALKING_SHOTS: [(i32, u8); 3] = [(1, 20), (14, 21), (27, 20)];
const STANDING_SHOTS: [(i32, u8); 6] = [(30, 20), (38, 21), (46, 20), (64, 21), (72, 20), (80, 21)];
/// Shots hit this often (of a hundred). (The original asks for less from farther off first, but then for this anyway.)
const HITS: u32 = 50;
/// How far about the player a hit's sparks are.
const SPARKS: u32 = 40;
/// They are this high.
const CHEST: f32 = 140.0;
/// The doors he comes through: name, cell and the way he faces.
const DOORS: [(&str, [i16; 2], f32); 7] = [
    ("01d_04", [7, 1], 180.0),
    ("01d_03", [7, 4], 0.0),
    ("01d_02", [7, 9], 180.0),
    ("01d_01", [13, 11], 270.0),
    ("01d_03", [3, 0], 180.0),
    ("01d_04", [3, 7], 0.0),
    ("01d_02", [0, 10], 90.0),
];
/// South of this in the area he comes through the other door.
const SOUTH: f32 = -4000.0;

/// Whether he is about in area `area` (from 0) of the field.
pub fn about(area: i32, flag: impl Fn(i32) -> bool) -> bool {
    if flag(OVER_FLAG) {
        return false;
    }
    match area {
        3 => !flag(PAST_FIRST_FLAG),
        4 => !flag(PAST_SECOND_FLAG),
        5 => !flag(PAST_SECOND_FLAG) && !COUNTDOWN_FLAGS.iter().all(|&f| flag(f)),
        a if LATER_AREAS.contains(&a) => !flag(PAST_LAST_FLAG),
        _ => false,
    }
}

/// The event of the field that follows his battle in `area`.
pub fn event_after(area: i32) -> i32 {
    match area {
        3 => 200,
        4 | 5 => 201,
        _ => 202,
    }
}

/// An area's cells and the ways between them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ways {
    size: [usize; 2],
    /// Whether a cell can be stood on.
    open: Vec<bool>,
    /// From where to where, its first step and how many it has.
    routes: Vec<([u8; 4], usize, i32)>,
    /// Steps: a cell and the way to the next.
    steps: Vec<([u8; 2], u16)>,
}

impl Ways {
    pub fn parse(d: &[u8]) -> Result<Self> {
        let word = |at: usize| -> Result<usize> {
            let b = d.get(at..at + 4).context("the ways end early")?;
            Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
        };
        let half = |at: usize| -> Result<u16> {
            let b = d.get(at..at + 2).context("the ways end early")?;
            Ok(u16::from_le_bytes([b[0], b[1]]))
        };
        let (at, count, map) = (word(0)?, word(4)?, word(8)?);
        let first = if count > 0 { word(at + 8)? } else { 0 };
        let mut routes = Vec::new();
        for r in (0..count).map(|i| at + 16 * i) {
            let ends = d.get(r..r + 4).context("the ways end early")?;
            let start = word(r + 8)?.checked_sub(first).context("a way starts before the first")? / 4;
            routes.push(([ends[0], ends[1], ends[2], ends[3]], start, word(r + 12)? as i32));
        }
        let from = at + 16 * count;
        ensure!(from <= map, "the ways' steps end before they start");
        let mut steps = Vec::new();
        for s in (from..map.min(d.len())).step_by(4).filter(|s| s + 4 <= d.len()) {
            steps.push(([d[s], d[s + 1]], half(s + 2)?));
        }
        let size = [usize::from(half(map)?), usize::from(half(map + 2)?)];
        let cells = word(map + 4)?;
        let open = (0..size[0] * size[1])
            .map(|i| d.get(cells + 2 * i).map(|&b| b != 0).context("the cells end early"))
            .collect::<Result<_>>()?;
        Ok(Self { size, open, routes, steps })
    }

    fn route(&self, from: [i16; 2], to: [i16; 2]) -> Option<(usize, i32)> {
        let ends = [from[0], from[1], to[0], to[1]];
        self.routes.iter().find(|r| r.0.map(i16::from) == ends).map(|r| (r.1, r.2))
    }

    fn step(&self, i: usize) -> ([i16; 2], f32) {
        self.steps.get(i).map_or(([0; 2], 0.0), |s| (s.0.map(i16::from), f32::from(s.1)))
    }
}

/// What he is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Doing {
    #[default]
    Nothing,
    Stands,
    Waits,
    /// Comes straight at the player.
    Nears,
    /// Follows a player he lost, from cell to cell as they move.
    Follows,
    /// Walks a way, slowly.
    Stalks,
    /// Runs a way.
    Runs,
    ShootsWalking,
    ShootsStanding,
    /// Comes through his door.
    Enters,
}

impl Doing {
    const ALL: [Self; 10] = [
        Self::Nothing,
        Self::Stands,
        Self::Waits,
        Self::Nears,
        Self::Follows,
        Self::Stalks,
        Self::Runs,
        Self::ShootsWalking,
        Self::ShootsStanding,
        Self::Enters,
    ];
}

/// Whether the music is his.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Music {
    #[default]
    Field,
    Battle,
}

/// What a tick of his asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Music(Music),
    /// The door of this name opens.
    Door(&'static str),
    /// A shot leaves this point of his body.
    Shot(u8),
    /// The player is hit; sparks this far from them.
    Hit([f32; 3]),
}

/// What he sees of the world.
#[allow(missing_debug_implementations)]
pub struct Sight<'a> {
    pub player: [f32; 2],
    /// The way the camera looks, across the ground.
    pub camera: [f32; 2],
    /// Whether nothing stands between two places on the ground.
    pub clear: &'a dyn Fn([f32; 2], [f32; 2]) -> bool,
}

/// How far `to` is from `from`, and the way there (0 when next to it).
fn way(from: [f32; 2], to: [f32; 2]) -> (f32, f32) {
    let (x, z) = (to[0] - from[0], to[1] - from[1]);
    let len = (x * x + z * z).sqrt();
    (len, if len < 1.0 { 0.0 } else { atan2(x, z) * DEGREES / HALF })
}

fn atan2(x: f32, z: f32) -> f32 {
    if z == 0.0 && x == 0.0 {
        0.0
    } else if z > 0.0 {
        atan(x / z)
    } else if z < 0.0 {
        atan(x / z) + if x < 0.0 { -std::f32::consts::PI } else { std::f32::consts::PI }
    } else {
        std::f32::consts::FRAC_PI_2.copysign(x)
    }
}

/// `now` turned toward `goal`: a share of the way a tick, at least a degree.
fn turned(now: f32, goal: f32, share: f32) -> f32 {
    let way = crate::walk::turn_between(now, goal);
    let step = (way / share).abs().max(1.0);
    if way.abs() <= step { goal } else { now + step.copysign(way) }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chase {
    /// The area (from 0), its ways and where its cells are.
    area: i32,
    ways: Ways,
    origin: [f32; 2],
    pub doing: Doing,
    stance: i32,
    pub pos: [f32; 2],
    /// The way he faces as his model has it, and the way he goes.
    pub heading: f32,
    dir: f32,
    speed: f32,
    cell: [i16; 2],
    player: [i16; 2],
    goal: [i16; 2],
    /// The way he is on: its first step (none: no way), the step he is at and the last.
    way: Option<usize>,
    at: i32,
    last: i32,
    /// Ticks until what he does is over, and since it began.
    left: i32,
    since: i32,
    /// He cut a corner; he keeps to walking.
    short: bool,
    walks: bool,
    blocked: bool,
    /// His motion, and whether it starts now.
    pub motion: i32,
    pub starts: bool,
    pub music: Music,
    far: f32,
    toward: f32,
    /// How far the way he faces is from the camera's.
    pub aside: f32,
    frames: [i32; 2],
    door: Option<usize>,
    /// The area he was left in, where, and what he did there (none: he was not about).
    left_as: Option<Doing>,
    left_at: [i16; 2],
}

impl Chase {
    fn place_of(&self, cell: [i16; 2]) -> [f32; 2] {
        [CELL * f32::from(cell[0]) + self.origin[0], -CELL * f32::from(cell[1]) + self.origin[1]]
    }

    /// The open cell nearest to a place.
    fn cell_of(&self, at: [f32; 2]) -> [i16; 2] {
        let (mut best, mut near) = ([0; 2], 10000.0);
        for z in 0..self.ways.size[1] {
            for x in 0..self.ways.size[0] {
                if !self.ways.open[z * self.ways.size[0] + x] {
                    continue;
                }
                let c = [x as i16, z as i16];
                let p = self.place_of(c);
                let d = ((at[0] - p[0]).powi(2) + (at[1] - p[1]).powi(2)).sqrt();
                if d < near {
                    (best, near) = (c, d);
                }
            }
        }
        best
    }

    /// Begin in `area`, coming from `from`: where he is and what he does there. Whether he moves at once.
    pub fn enter(&mut self, area: i32, from: i32, ways: Ways, see: &Setting, rng: &mut Rng) -> bool {
        let last = std::mem::take(self);
        self.left_as = last.left_as;
        self.left_at = last.left_at;
        (self.area, self.ways) = (area, ways);
        let (origin, cell) = match area {
            3 => ([3950.0, 3100.0], [3, 10]),
            4 => ([200.0, 100.0], [7, 0]),
            5 => ([3300.0, -2100.0], [0, 0]),
            7 => ([-5250.0, 4050.0], [0, 0]),
            8 => ([-3500.0, -2900.0], [0, 0]),
            9 => ([300.0, 2100.0], [0, 0]),
            _ => ([-2700.0, -2700.0], [0, 0]),
        };
        (self.origin, self.cell) = (origin, cell);
        if area == 4 {
            self.player = [3, 2];
        }
        self.pos = self.place_of(cell);
        self.left = -0x14;
        match area {
            3 => self.set_stance(6, from, see, rng),
            4 => self.set_stance(2, from, see, rng),
            5 => self.set_stance(3, from, see, rng),
            _ => {
                self.does(Doing::Nothing, see.player, &|_, _| false, rng);
                return false;
            }
        };
        true
    }

    /// He is left behind; `through` a door to another area.
    pub fn leave(&mut self, through: bool) {
        self.left_as = through.then_some(self.doing);
        self.left_at = self.cell;
    }

    fn face_player(&mut self, player: [f32; 2]) {
        self.dir = way(self.pos, player).1;
        self.heading = -self.dir + DEGREES;
    }

    fn stand_at(&mut self, cell: [i16; 2]) {
        self.cell = cell;
        self.pos = self.place_of(cell);
    }

    /// Stand in door `d`.
    fn at_door(&mut self, d: usize) {
        let (_, cell, dir) = DOORS[d];
        self.door = Some(d);
        (self.dir, self.heading) = (dir, -dir + DEGREES);
        self.stand_at(cell);
    }

    /// What scripts tell him to do in an area, by number, coming from area `from`. Whether he stops moving by it.
    pub fn set_stance(&mut self, n: i32, from: i32, see: &Setting, rng: &mut Rng) -> bool {
        self.stance = n;
        self.blocked = false;
        let (player, clear) = (see.player, see.clear);
        // Those that go on from where he stands, and then face the player.
        let here = |s: &mut Self| s.cell = s.cell_of(s.pos);
        let next = match n {
            1 | 5 => {
                here(self);
                if n == 5 {
                    self.player = self.cell_of(player);
                }
                Doing::Runs
            }
            7 => {
                here(self);
                Doing::Stalks
            }
            4 | 0x68 => {
                here(self);
                Doing::Stands
            }
            2 => {
                self.face_player(player);
                if from == 4 && self.left_as != Some(Doing::Stands) {
                    self.stand_at(self.left_at);
                    self.does(Doing::Runs, player, clear, rng);
                    return false;
                }
                if see.counting {
                    return self.waits_behind(see, rng);
                }
                self.at_door(if from == 3 || player[1] >= SOUTH { 2 } else { 1 });
                self.does(Doing::Waits, player, clear, rng);
                return false;
            }
            3 | 6 => {
                self.face_player(player);
                if !see.restored {
                    self.at_door(match n {
                        6 => 6,
                        _ if player[1] < SOUTH => 4,
                        _ => 5,
                    });
                }
                self.does(Doing::Waits, player, clear, rng);
                return false;
            }
            9 => {
                if from == 7 && self.left_as != Some(Doing::Stands) {
                    self.stand_at(self.left_at);
                    self.does(Doing::Runs, player, clear, rng);
                    return false;
                }
                here(self);
                (self.dir, self.heading) = (180.0, 0.0);
                self.does(Doing::Stands, player, clear, rng);
                return false;
            }
            10 => return self.waits_behind(see, rng),
            11 | 12 => {
                self.at_door(2);
                self.does(Doing::Waits, player, clear, rng);
                return n == 11;
            }
            _ => return false,
        };
        self.does(next, player, clear, rng);
        self.face_player(player);
        false
    }

    /// He stands in the first door, to be lured out.
    fn waits_behind(&mut self, see: &Setting, rng: &mut Rng) -> bool {
        self.at_door(0);
        self.door = None;
        self.does(Doing::Stands, see.player, see.clear, rng);
        self.stance = 9;
        false
    }

    fn moves(&mut self, motion: i32) {
        (self.motion, self.starts) = (motion, true);
    }

    /// The way from his cell to the player's.
    fn find_way(&mut self) -> Option<(usize, i32)> {
        self.goal = self.player;
        self.ways.route(self.cell, self.player)
    }

    /// Do something else from now on.
    fn does(
        &mut self,
        what: Doing,
        player: [f32; 2],
        clear: &dyn Fn([f32; 2], [f32; 2]) -> bool,
        rng: &mut Rng,
    ) {
        (self.since, self.short) = (0, false);
        self.doing = what;
        let mut by_chance = |n: u32| ((rng.next_u32() >> 3) % n) as i32;
        match what {
            Doing::Nothing => (self.walks, self.left, self.speed) = (false, 0, 0.0),
            Doing::Stands | Doing::Waits => {
                (self.walks, self.left, self.speed) = (false, 0x1E, 0.0);
                self.moves(3);
            }
            Doing::Enters => {
                (self.left, self.speed) = (0x50, 10.0);
                self.moves(2);
            }
            Doing::Nears => {
                (self.left, self.speed) = (by_chance(0x28) + 0x28, 25.0);
                self.moves(0);
            }
            Doing::ShootsWalking => {
                (self.walks, self.left, self.speed) = (false, by_chance(0x3C) + 0x32, 8.0);
                self.moves(1);
            }
            Doing::ShootsStanding => {
                (self.walks, self.left, self.speed) = (false, 0x5A, 0.0);
                self.moves(4);
            }
            Doing::Runs | Doing::Stalks => {
                let slow = what == Doing::Stalks;
                self.walks = slow;
                self.cell = self.cell_of(self.pos);
                if slow {
                    self.player = self.cell_of(player);
                }
                match self.find_way() {
                    None => {
                        (self.way, self.at, self.last) = (None, 0, 0);
                        (self.left, self.dir, self.speed) = (0x14, 0.0, 0.0);
                    }
                    Some((first, count)) => {
                        (self.way, self.at, self.last) = (Some(first), 0, count - 1);
                        (self.left, self.speed) = if slow { (0x78, 5.0) } else { (0x1E, 20.0) };
                        self.dir = self.ways.step(first).1;
                    }
                }
                self.moves(if slow { 2 } else { 0 });
            }
            Doing::Follows => {
                self.cell = self.cell_of(self.pos);
                self.player = self.cell_of(player);
                let speed = if self.walks { 6.0 } else { 20.0 };
                match self.find_way() {
                    None => {
                        (self.at, self.last, self.left, self.dir, self.speed) = (0, 0, 0x14, 0.0, 0.0);
                        if self.cell == self.player {
                            self.speed = speed;
                            self.heads_for(self.place_of(self.cell));
                        }
                    }
                    Some((first, count)) => {
                        (self.at, self.last, self.speed) = (0, count - 1, speed);
                        self.first_step(first, count, clear);
                    }
                }
                self.moves(if self.walks { 2 } else { 0 });
            }
        }
    }

    /// Go straight to a place.
    fn heads_for(&mut self, to: [f32; 2]) {
        let (len, dir) = way(self.pos, to);
        (self.left, self.dir) = ((len / self.speed) as i32, dir);
    }

    /// Go to a way's first step, or its second when nothing is between. Whether it was the second.
    fn first_step(&mut self, first: usize, count: i32, clear: &dyn Fn([f32; 2], [f32; 2]) -> bool) -> bool {
        let second = self.place_of(self.ways.step(first + 1).0);
        let cuts = count > 1 && clear(self.pos, second);
        self.at += i32::from(cuts);
        self.heads_for(self.place_of(self.ways.step(first + usize::from(cuts)).0));
        cuts
    }

    /// A tick's step the way he goes.
    fn advance(&mut self) {
        let a = self.dir * HALF / DEGREES;
        self.pos[0] += crate::effects::sin(a) * self.speed;
        self.pos[1] += crate::effects::cos(a) * self.speed;
    }

    fn turns(&mut self, share: f32) {
        self.heading = turned(self.heading, -self.dir + DEGREES, share);
    }

    fn hears(&mut self, music: Music, asks: &mut Vec<Ask>) {
        if self.music != music {
            self.music = music;
            asks.push(Ask::Music(music));
        }
    }

    /// One tick. `frame` is where his motion is.
    pub fn tick(&mut self, see: &Sight, rng: &mut Rng, asks: &mut Vec<Ask>) {
        self.starts = false;
        self.decides(see, rng, asks);
        self.acts(see, rng, asks);
    }

    /// What a suspended game keeps of him.
    pub fn keep(&self) -> [u8; KEPT_BYTES] {
        let mut d = [0; KEPT_BYTES];
        let mut put = |at: usize, v: &[u8]| d[at..at + v.len()].copy_from_slice(v);
        let left_as = self.left_as.unwrap_or_default() as u8;
        put(
            0,
            &[
                self.music as u8,
                self.motion as u8,
                left_as,
                self.stance as u8,
                self.doing as u8,
                self.short.into(),
            ],
        );
        let door = self.door.map(|d| DOORS[d]);
        let cells = [self.left_at, door.map_or([0; 2], |d| d.1), self.goal, self.cell, self.player];
        for (i, v) in cells.iter().flatten().enumerate() {
            put(6 + 2 * i, &v.to_le_bytes());
        }
        put(0x1A, &i16::from(self.walks).to_le_bytes());
        let route = self.way.and_then(|w| self.ways.routes.iter().position(|r| r.1 == w));
        let first = self.way.map_or(0, |w| w as i32);
        let counts = [self.since, self.last, self.left, self.at, route.map_or(-1, |r| r as i32), first];
        for (i, v) in counts.into_iter().chain([self.blocked.into()]).enumerate() {
            put(0x1C + 4 * i, &v.to_le_bytes());
        }
        let frames = self.frames.map(|f| f as f32);
        let turns =
            [self.far, self.aside, self.toward, self.dir, door.map_or(0.0, |d| d.2), frames[1], frames[0]];
        for (i, v) in
            turns.into_iter().chain([self.speed, self.pos[0], 0.0, self.pos[1], self.heading]).enumerate()
        {
            put(0x38 + 4 * i, &v.to_le_bytes());
        }
        d
    }

    /// Go on as a suspended game kept him, in the area entered.
    pub fn take_up(&mut self, d: &[u8; KEPT_BYTES]) {
        let half = |i: usize| i16::from_le_bytes([d[6 + 2 * i], d[7 + 2 * i]]);
        let cell = |i: usize| [half(2 * i), half(2 * i + 1)];
        let word = |at: usize| [d[at], d[at + 1], d[at + 2], d[at + 3]];
        let count = |i: usize| i32::from_le_bytes(word(0x1C + 4 * i));
        let float = |i: usize| f32::from_le_bytes(word(0x38 + 4 * i));
        let doing = |n: u8| Doing::ALL.get(usize::from(n)).copied().unwrap_or_default();
        self.music = if d[0] == Music::Battle as u8 { Music::Battle } else { Music::Field };
        (self.motion, self.starts) = (d[1].into(), true);
        self.left_as = (d[2] != 0).then(|| doing(d[2]));
        (self.stance, self.doing, self.short) = (d[3].into(), doing(d[4]), d[5] != 0);
        let door;
        [self.left_at, door, self.goal, self.cell, self.player] = std::array::from_fn(cell);
        self.door = DOORS.iter().position(|x| x.1 == door && x.2 == float(4));
        self.walks = half(10) != 0;
        [self.since, self.last, self.left, self.at] = std::array::from_fn(count);
        self.way = usize::try_from(count(4)).ok().and_then(|r| self.ways.routes.get(r)).map(|r| r.1);
        self.blocked = count(6) & 1 != 0;
        [self.far, self.aside, self.toward, self.dir] = std::array::from_fn(float);
        self.frames = [float(6) as i32, float(5) as i32];
        (self.speed, self.pos, self.heading) = (float(7), [float(8), float(10)], float(11));
    }

    /// After his tick: the frame his motion is at now.
    pub fn at_frame(&mut self, frame: i32) {
        self.frames = if self.starts { [frame; 2] } else { [self.frames[1], frame] };
    }

    /// The frames of his motion: before this tick and now.
    pub fn frames(&self) -> [i32; 2] {
        self.frames
    }

    /// After all of it: the cell the player is in, as he will know it.
    pub fn sees_player_at(&mut self, player: [f32; 2]) {
        self.player = self.cell_of(player);
    }

    /// Whether he has the player: near, with nothing between.
    pub fn catches(&self, player: [f32; 2]) -> bool {
        !self.blocked && way(self.pos, player).0 < CATCHES
    }

    /// Whether he goes on to something else.
    fn decides(&mut self, see: &Sight, rng: &mut Rng, asks: &mut Vec<Ask>) {
        self.blocked = false;
        (self.far, self.toward) = way(self.pos, see.player);
        let (len, camera) = way([0.0; 2], see.camera);
        let camera = if len < 1.0 { 0.0 } else { camera };
        self.aside = crate::walk::turn_between(-camera + DEGREES, self.heading).abs();
        let next = self.next(see, rng, asks);
        if let Some(what) = next {
            self.does(what, see.player, see.clear, rng);
        }
    }

    fn next(&mut self, see: &Sight, rng: &mut Rng, asks: &mut Vec<Ask>) -> Option<Doing> {
        let mut chance = || (rng.next_u32() >> 3) % 100;
        match self.doing {
            Doing::Nothing => return None,
            Doing::Stands | Doing::Waits | Doing::Enters if self.left > 0 => return None,
            Doing::Waits => return Some(Doing::Enters),
            Doing::Enters => return Some(Doing::Runs),
            _ => {}
        }
        self.blocked = !(see.clear)(self.pos, see.player);
        if self.stance == 4 {
            if self.left > 0 {
                return None;
            }
            if !self.blocked && chance() < 30 {
                return (self.doing != Doing::ShootsStanding).then_some(Doing::ShootsStanding);
            }
            return (self.doing != Doing::Stands).then_some(Doing::Stands);
        }
        if self.stance == 9 {
            if self.left <= 0 && self.doing == Doing::Stands {
                return (!self.blocked && self.far < SHOOTS_WITHIN).then_some(Doing::Nears);
            }
            // Gone round behind him: he is back at his post.
            if self.area == 7 && (5..8).contains(&self.player[0]) && self.player[1] < 4 && self.cell[1] > 5 {
                self.stand_at([6, 8]);
                (self.dir, self.heading) = (180.0, 0.0);
                self.hears(Music::Field, asks);
                return Some(Doing::Stands);
            }
        }
        if self.blocked {
            let there = self.goal == self.player;
            return match self.doing {
                Doing::ShootsWalking if self.since < 0xF => None,
                Doing::ShootsStanding if self.since < 0x1E => None,
                Doing::Follows if self.left < 1 => Some(Doing::Runs),
                Doing::Follows | Doing::Runs | Doing::Stalks if there => None,
                Doing::Runs | Doing::Stalks if !self.short => Some(self.doing),
                _ => Some(Doing::Follows),
            };
        }
        match self.doing {
            Doing::Runs if self.left > 0 && self.since > 5 => self.left = 0,
            Doing::Stalks => self.left = 0,
            Doing::Follows if self.since >= 3 || self.left <= 2 => self.left = 0,
            _ => {}
        }
        if self.left > 0 {
            return None;
        }
        let bold = chance() + if matches!(self.stance, 7 | 9) { 50 } else { 0 };
        if bold < 80 {
            return (self.doing != Doing::Nears).then_some(Doing::Nears);
        }
        if self.far < SHOOTS_WITHIN && {
            let r = chance();
            !matches!(self.stance, 7 | 9) && r < 80
        } {
            return (self.doing != Doing::ShootsStanding).then_some(Doing::ShootsStanding);
        }
        (self.doing != Doing::ShootsWalking).then_some(Doing::ShootsWalking)
    }

    fn acts(&mut self, see: &Sight, rng: &mut Rng, asks: &mut Vec<Ask>) {
        if !matches!(self.doing, Doing::Nothing | Doing::Stands | Doing::Waits | Doing::Nears | Doing::Enters)
        {
            self.since = (self.since + 1).min(300);
        }
        if self.doing != Doing::Nothing {
            self.left = (self.left - 1).max(self.left.min(0));
        }
        match self.doing {
            Doing::Nothing | Doing::Stands => {}
            Doing::Waits => self.hears(Music::Field, asks),
            Doing::Nears => {
                self.dir = self.toward;
                self.turns(10.0);
                if self.far > CLOSE {
                    self.advance();
                }
                self.cell = self.cell_of(self.pos);
                self.hears(if self.far < HEARD_NEAR { Music::Battle } else { Music::Field }, asks);
            }
            Doing::Follows => {
                self.cell = self.cell_of(self.pos);
                self.player = self.cell_of(see.player);
                if let Some((first, count)) = self.find_way() {
                    (self.at, self.last) = (0, count - 1);
                    self.short |= self.first_step(first, count, see.clear);
                }
                self.turns(15.0);
                self.advance();
                self.cell = self.cell_of(self.pos);
                self.hears(Music::Battle, asks);
            }
            Doing::Runs | Doing::Stalks => self.goes_on(see, rng, asks),
            Doing::ShootsWalking | Doing::ShootsStanding => {
                self.dir = self.toward;
                self.turns(10.0);
                let shots = if self.doing == Doing::ShootsWalking {
                    if self.far > CLOSE {
                        self.advance();
                    }
                    &WALKING_SHOTS[..]
                } else {
                    &STANDING_SHOTS[..]
                };
                let [old, now] = if self.starts { [0; 2] } else { self.frames };
                for &(_, point) in shots.iter().filter(|s| old < s.0 && s.0 <= now) {
                    let hits = (rng.next_u32() >> 3) % 100 < HITS;
                    if hits && !self.blocked {
                        let mut off = || ((rng.next_u32() >> 3) % SPARKS) as f32 - 20.0;
                        asks.push(Ask::Hit([off(), off() - CHEST, off()]));
                    }
                    asks.push(Ask::Shot(point));
                }
                self.cell = self.cell_of(self.pos);
                self.hears(Music::Battle, asks);
            }
            Doing::Enters => {
                if self.left == 0x4E {
                    asks.push(Ask::Door(DOORS[self.door.unwrap_or(0)].0));
                }
                if self.left > 0x14 {
                    self.advance();
                } else if self.left == 0x14 {
                    self.moves(3);
                }
                self.cell = self.cell_of(self.pos);
            }
        }
    }

    /// A tick along a way, cutting corners when nothing is between.
    fn goes_on(&mut self, see: &Sight, rng: &mut Rng, asks: &mut Vec<Ask>) {
        let slow = self.doing == Doing::Stalks;
        if let Some(first) = self.way
            && self.at + 2 <= self.last
        {
            let to = self.place_of(self.ways.step(first + self.at as usize + 2).0);
            if (see.clear)(self.pos, to) {
                self.short = true;
                self.heads_for(to);
                self.at += 1;
            }
        }
        if self.left < 1 {
            if self.at < self.last {
                self.at += 1;
                self.left = if slow { 0x78 } else { 0x1E };
            }
            if let Some(first) = self.way {
                self.stand_at(self.ways.step(first + self.at as usize).0);
            }
            if self.player == self.cell {
                (self.way, self.at, self.last) = (None, 0, 0);
                (self.left, self.speed) = (0x14, 0.0);
            } else {
                self.does(self.doing, see.player, see.clear, rng);
            }
        } else {
            self.advance();
            self.turns(if slow { 15.0 } else { 10.0 });
        }
        let far = way(self.pos, see.player).0;
        self.hears(if far < HEARD_ON_WAY { Music::Battle } else { Music::Field }, asks);
    }
}

/// What a stance goes by: the player, sight, whether the field is rebuilt as it was and whether the countdown runs.
#[allow(missing_debug_implementations)]
pub struct Setting<'a> {
    pub player: [f32; 2],
    pub clear: &'a dyn Fn([f32; 2], [f32; 2]) -> bool,
    pub restored: bool,
    pub counting: bool,
}

/// The flags of the countdown.
pub fn counting(flag: impl Fn(i32) -> bool) -> bool {
    COUNTDOWN_FLAGS.iter().all(|&f| flag(f))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row of three cells with the ways along it.
    fn row() -> Ways {
        let step = |x, d| ([x, 0], d);
        Ways {
            size: [3, 1],
            open: vec![true; 3],
            routes: vec![([0, 0, 2, 0], 0, 3), ([1, 0, 2, 0], 1, 2)],
            steps: vec![step(0, 90), step(1, 90), step(2, 90)],
        }
    }

    fn hunter() -> Chase {
        Chase { ways: row(), ..Chase::default() }
    }

    #[test]
    fn a_suspended_hunter_goes_on() {
        let ways = Ways {
            size: [2, 1],
            open: vec![true; 2],
            routes: vec![([0; 4], 0, 1), ([0, 0, 1, 0], 4, 2)],
            steps: vec![],
        };
        let c = Chase {
            ways: ways.clone(),
            area: 4,
            doing: Doing::Runs,
            stance: 7,
            pos: [12.5, -40.0],
            heading: 30.0,
            dir: 150.0,
            speed: 20.0,
            cell: [1, 0],
            player: [3, 4],
            goal: [5, 6],
            way: Some(4),
            at: 1,
            last: 2,
            left: 9,
            since: 3,
            blocked: true,
            motion: 2,
            music: Music::Battle,
            door: Some(2),
            left_as: Some(Doing::Stands),
            left_at: [-1, 8],
            frames: [6, 7],
            ..Chase::default()
        };
        let mut back = Chase { ways, area: 4, ..Chase::default() };
        back.take_up(&c.keep());
        assert_eq!(back, Chase { starts: true, ..c });
    }

    #[test]
    fn ways_are_read() {
        let mut d = Vec::new();
        for w in [16u32, 1, 40, 0] {
            d.extend(w.to_le_bytes());
        }
        d.extend([0, 0, 1, 0]);
        for w in [0u32, 32, 2] {
            d.extend(w.to_le_bytes());
        }
        d.extend([0, 0, 90, 0, 1, 0, 90, 0]);
        d.extend([2, 0, 1, 0]);
        d.extend(56u32.to_le_bytes());
        d.extend([0; 8]);
        d.extend([4, 0, 64, 0]);
        let w = Ways::parse(&d).unwrap();
        assert_eq!((w.route([0, 0], [1, 0]), w.route([1, 0], [0, 0])), (Some((0, 2)), None));
        assert_eq!((w.step(1), &w.open), (([1, 0], 90.0), &vec![true, true]));
    }

    #[test]
    fn runs_a_way_round_a_corner_to_the_player() {
        let mut c = hunter();
        let mut rng = Rng::seeded(5);
        let player = [1200.0, 0.0];
        c.player = [2, 0];
        let walls = |_: [f32; 2], _: [f32; 2]| false;
        c.does(Doing::Runs, player, &walls, &mut rng);
        let see = Sight { player, camera: [0.0, 1.0], clear: &walls };
        let mut asks = Vec::new();
        for _ in 0..200 {
            c.tick(&see, &mut rng, &mut asks);
            c.sees_player_at(player);
        }
        assert!((c.pos[0] - 1200.0).abs() < 60.0 && c.pos[1].abs() < 60.0, "{:?} {:?}", c.pos, c.doing);
        assert!(asks.contains(&Ask::Music(Music::Battle)));
        // A wall is between: he is near but does not have the player.
        assert!(!c.catches(player));
    }

    #[test]
    fn comes_through_his_door_and_shoots_when_he_sees_the_player() {
        let mut c = hunter();
        let mut rng = Rng::seeded(5);
        let open = |_: [f32; 2], _: [f32; 2]| true;
        let player = [900.0, 0.0];
        c.door = Some(1);
        c.does(Doing::Waits, player, &open, &mut rng);
        let see = Sight { player, camera: [0.0, 1.0], clear: &open };
        let (mut asks, mut did, mut frame) = (Vec::new(), Vec::new(), 0);
        for _ in 0..3000 {
            c.tick(&see, &mut rng, &mut asks);
            frame = if c.starts { 0 } else { (frame + 1) % 90 };
            c.at_frame(frame);
            c.sees_player_at(player);
            if did.last() != Some(&c.doing) {
                did.push(c.doing);
            }
        }
        assert_eq!(did[..3], [Doing::Waits, Doing::Enters, Doing::Runs]);
        assert!(asks.contains(&Ask::Door("01d_03")));
        let shots = asks.iter().filter(|a| matches!(a, Ask::Shot(_))).count();
        let hits = asks.iter().filter(|a| matches!(a, Ask::Hit(_))).count();
        assert!(shots > 10 && hits * 3 > shots && hits * 3 < shots * 2, "{hits} of {shots}");
    }

    #[test]
    fn he_is_about_until_the_flags_say_otherwise() {
        assert!(about(3, |_| false) && about(9, |_| false) && !about(1, |_| false));
        assert!(!about(3, |f| f == PAST_FIRST_FLAG) && !about(5, |f| COUNTDOWN_FLAGS.contains(&f)));
        assert!(about(5, |f| f == COUNTDOWN_FLAGS[0]) && !about(4, |f| f == OVER_FLAG));
    }
}
