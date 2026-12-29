//! The map: the uncovered blocks of the field seen from above, a floor at a time, with marks for doors, stairs and
//! places, and the player.

use anyhow::{Context as _, Result};

use crate::automap::AutoMap;
use crate::event::EventHost;
use crate::guide::GuideOp;
use crate::input::Check;

/// Buttons (number, context): the map's own, back, the floor above and below, the other floors, seeing farther.
pub const MAP: (u32, i32) = (2, 1);
const CANCEL: (u32, i32) = (3, 0);
const UPPER: (u32, i32) = (8, 1);
const LOWER: (u32, i32) = (10, 1);
const OTHERS: (u32, i32) = (9, 0);
const FAR: (u32, i32) = (0xB, 0);
const LEFT: u32 = 4;
const RIGHT: u32 = 5;
const UP: u32 = 6;
const DOWN: u32 = 7;
/// Sounds: opening, back to the player, another floor.
const OPEN_SOUND: i32 = 0xE;
const BACK_SOUND: i32 = 10;
const FLOOR_SOUND: i32 = 2;
/// Hints: as it opens, and once it was moved.
const HINT: GuideOp = GuideOp::Show { name: "AUTO01", context: 1 };
const HINT_MOVED: GuideOp = GuideOp::Show { name: "AUTO02", context: 1 };
/// It can be moved after so many ticks, this far at a time, and this far past what is uncovered.
const STILL: i32 = 10;
const STEP: i32 = 1000;
/// Half the height seen, near and far, and the size of the marks then.
const NEAR: (f32, f32) = (65.0, 1.0);
const FARTHER: (f32, f32) = (136.5, 0.4);
/// Floor names slide in from this far, this much a tick.
const SLIDE: i32 = 24;
const SLIDE_STEP: i32 = 4;
/// Floors that have names, and the shortest name shown.
const NAMED_FLOORS: std::ops::RangeInclusive<i32> = 1..=40;
const SHORTEST: usize = 2;
/// Fields with a map.
const FIELDS: std::ops::RangeInclusive<i32> = 10..=199;
/// The optional labyrinth marks its places from a list of its own.
const LABYRINTH: std::ops::RangeInclusive<i32> = 60..=61;
/// An area whose blocks change with a flag: field, area (from 0), flag, and the blocks not shown without it and with it.
const CHANGING: (i32, usize, i32, [&[usize]; 2]) = (20, 7, 0x4EB, [&[2, 4], &[0]]);

/// A block: its object in the area's model, its floor (from 1), two opposite corners (east, north) and the kinds
/// of its marks.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub object: usize,
    pub floor: i32,
    pub corners: [[f32; 2]; 2],
    pub marks: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MapArea {
    pub pos: [f32; 2],
    pub blocks: Vec<Block>,
}

/// Read a field's map file.
pub fn parse(d: &[u8]) -> Result<Vec<MapArea>> {
    let word = |at: usize| -> Result<u32> {
        let b = at.checked_add(4).and_then(|end| d.get(at..end)).context("map file cut short")?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let at = |a: usize| word(a).map(|v| v as usize);
    let flat =
        |a: usize| -> Result<[f32; 2]> { Ok([f32::from_bits(word(a)?), f32::from_bits(word(a + 8)?)]) };
    let (areas, count) = (at(0x18)?, at(0x1C)?);
    let mut out = Vec::new();
    for i in 0..count {
        let a = areas + i * 0x14;
        let (blocks, n) = (at(a + 4)?, at(a + 8)?);
        let mut area = MapArea { pos: flat(at(a + 0x10)?)?, blocks: Vec::new() };
        for b in (0..n).map(|k| blocks + k * 0x1C) {
            let marks = at(b + 8)?;
            let marks = (0..at(b + 0xC)?).map(|k| word(marks + k * 8)).collect::<Result<_>>()?;
            area.blocks.push(Block {
                object: at(b + 4)?,
                floor: word(b + 0x10)? as i32 + 1,
                corners: [flat(at(b + 0x14)?)?, flat(at(b + 0x18)?)?],
                marks,
            });
        }
        out.push(area);
    }
    Ok(out)
}

/// The part of a field's map (its file's appendix) that area `area` (from 1) is on.
pub fn part(field: i32, area: i32) -> &'static str {
    match (field, area) {
        (25, 17..) | (34, 4..=10) => "b",
        (34, 11..=18) => "c",
        (34, 19..) => "d",
        _ => "",
    }
}

/// Whether area `area` (from 1) of `field` has a map to look at.
pub fn offered(field: i32, area: i32) -> bool {
    FIELDS.contains(&field) && !matches!((field, area), (44, 12..=27 | 31) | (45, 30 | 31))
}

/// What is shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapShown {
    pub field: i32,
    pub part: &'static str,
    /// The middle of the picture (east, north), half the height seen and the size of the marks.
    pub middle: [i32; 2],
    pub half_height: f32,
    pub mark_size: f32,
    /// Blocks of this floor, and of the ones above and below when asked for: area and object.
    pub blocks: Vec<(usize, usize)>,
    pub others: Vec<(usize, usize)>,
    /// Marks: area, object and kind.
    pub marks: Vec<(usize, usize, u32)>,
    /// The player on this floor: where, and the ways they and the camera face.
    pub player: Option<([f32; 2], f32, f32)>,
    /// All but what is around the player is covered.
    pub dark: bool,
    /// It can be moved north, south, west and east.
    pub ways: [bool; 4],
    /// There are floors above and below.
    pub floors: [bool; 2],
    pub title: String,
    /// The names of the floor left and the one shown, how far each is from its place, and how opaque.
    pub names: [(String, i32, f32); 2],
    /// What the buttons for the floors say.
    pub floor_help: [String; 2],
}

#[derive(Clone, Debug)]
pub struct MapScreen {
    areas: Vec<MapArea>,
    field: i32,
    part: &'static str,
    title: String,
    help: [String; 2],
    /// Where the player is, on which floor, and which ways they and the camera face.
    player: ([f32; 2], f32, f32),
    dark: bool,
    home: ([i32; 2], i32),
    middle: [i32; 2],
    floor: i32,
    left_floor: i32,
    /// How far the names of the floor shown and the one left still are, with their way.
    slide: [i32; 2],
    ticks: i32,
    moved: bool,
    hinted: bool,
}

/// Where the map's player is: field, area and block (from 1), place on the ground, heading and camera.
#[derive(Clone, Copy, Debug)]
pub struct Whereabouts {
    pub field: i32,
    pub area: i32,
    pub block: i32,
    pub pos: [f32; 2],
    pub heading: f32,
    pub camera: f32,
    /// The place is dark.
    pub dark: bool,
}

fn whole_steps(v: f32) -> i32 {
    (v / STEP as f32) as i32 * STEP
}

impl MapScreen {
    fn new(areas: Vec<MapArea>, at: Whereabouts, title: String, help: [String; 2]) -> Self {
        let area = usize::try_from(at.area - 1).ok().and_then(|a| areas.get(a));
        let block = usize::try_from(at.block - 1).ok();
        let floor = area.and_then(|a| a.blocks.get(block?)).map_or(1, |b| b.floor);
        let origin = area.map_or([0.0; 2], |a| a.pos);
        let pos = [origin[0] + at.pos[0], origin[1] + at.pos[1]];
        let home = pos.map(|v| v as i32);
        Self {
            areas,
            field: at.field,
            part: part(at.field, at.area),
            title,
            help,
            player: (pos, at.heading, at.camera),
            dark: at.dark,
            home: (home, floor),
            middle: home,
            floor,
            left_floor: 0,
            slide: [0; 2],
            ticks: 0,
            moved: false,
            hinted: false,
        }
    }

    /// The uncovered blocks: area, number and block.
    fn open<'a>(&'a self, map: &'a AutoMap) -> impl Iterator<Item = (usize, usize, &'a Block)> {
        self.areas.iter().enumerate().flat_map(move |(a, area)| {
            let open = move |b: &usize| map.get(self.field, a as i32 + 1, *b as i32 + 1);
            (0..area.blocks.len()).filter(open).map(move |b| (a, b, &area.blocks[b]))
        })
    }

    /// The nearest floor above or below with something uncovered; the same one without.
    fn next_floor(&self, map: &AutoMap, up: bool) -> i32 {
        let floors = self.open(map).map(|(_, _, b)| b.floor);
        let next = if up {
            floors.filter(|&f| f > self.floor).min()
        } else {
            floors.filter(|&f| f < self.floor).max()
        };
        next.unwrap_or(self.floor)
    }

    /// How far the middle can go: west, south, east and north.
    fn limits(&self, map: &AutoMap) -> [i32; 4] {
        let (mut low, mut high) = ([0f32; 2], [0f32; 2]);
        for c in self.open(map).flat_map(|(_, _, b)| b.corners) {
            for k in 0..2 {
                low[k] = low[k].min(c[k]);
                high[k] = high[k].max(c[k]);
            }
        }
        let step = STEP as f32;
        // Sideways it goes past what is uncovered, up and down it stays inside.
        [
            whole_steps(low[0] - step),
            whole_steps(low[1] + step),
            whole_steps(high[0] + step),
            whole_steps(high[1] - step),
        ]
    }

    /// Bring the names of the floors a tick nearer.
    fn slide_names(&mut self) {
        let step = -self.slide[0].signum() * SLIDE_STEP;
        self.slide = self.slide.map(|s| s + step);
    }

    fn change_floor(&mut self, to: i32, from: i32) {
        self.left_floor = std::mem::replace(&mut self.floor, to);
        self.slide = [from, 0];
    }

    fn keep_inside(&mut self, map: &AutoMap) {
        let [west, south, east, north] = self.limits(map);
        self.middle = [self.middle[0].max(west).min(east), self.middle[1].max(south).min(north)];
    }

    fn shown(&self, map: &AutoMap, changed: bool, far: bool, others: bool, names: [String; 2]) -> MapShown {
        let (field, area, _, hidden) = CHANGING;
        let hidden = |a: usize, b: usize| {
            self.field == field && a == area && hidden[usize::from(changed)].contains(&b)
        };
        let mut s = MapShown {
            dark: self.dark,
            field: self.field,
            part: self.part,
            middle: self.middle,
            title: self.title.clone(),
            floor_help: self.help.clone(),
            ..MapShown::default()
        };
        (s.half_height, s.mark_size) = if far { FARTHER } else { NEAR };
        for (a, n, b) in self.open(map) {
            if b.floor == self.floor {
                if !hidden(a, n) {
                    s.blocks.push((a, b.object));
                }
                if !LABYRINTH.contains(&(self.field % 100)) {
                    s.marks.extend(b.marks.iter().map(|&m| (a, b.object, m)));
                }
            } else if others && (b.floor - self.floor).abs() == 1 {
                s.others.push((a, b.object));
            }
        }
        s.player = (self.floor == self.home.1).then_some(self.player);
        let [west, south, east, north] = self.limits(map);
        let [x, z] = self.middle;
        s.ways = [z < north, south < z, west < x, x < east];
        s.floors = [true, false].map(|up| self.next_floor(map, up) != self.floor);
        let [left, now] = names;
        let opaque = |far: i32| 1.0 - far.abs() as f32 / SLIDE as f32;
        let [now_far, left_far] = self.slide;
        s.names = [(left, left_far, opaque(left_far)), (now, now_far, opaque(now_far))];
        if now_far == 0 {
            s.names[0].0.clear();
        }
        s
    }
}

/// Open the map of where the player is. `None` (with a complaint) without its file.
pub fn open<C: EventHost>(ctx: &mut C, at: Whereabouts) -> Option<MapScreen> {
    let name = format!("{}{}.amb", crate::field::key(at.field), part(at.field, at.area));
    let file = crate::field::file(ctx, at.field, &name);
    let areas = file.and_then(|d| parse(&d).inspect_err(|e| log::error!("{name}: {e:#}")).ok());
    let Some(areas) = areas else {
        log::error!("no map {name}");
        return None;
    };
    if LABYRINTH.contains(&(at.field % 100)) {
        log::warn!("the labyrinth's marks on the map are not shown");
    }
    let (sounds, backend) = ctx.sounds();
    sounds.play_effect(backend, OPEN_SOUND);
    ctx.guide(HINT);
    let title = ctx.name_of_field(at.field % 100);
    let help = ["AUTOMAP_L0001", "AUTOMAP_L0002"].map(|id| ctx.localized(&format!("<{id}>")));
    Some(MapScreen::new(areas, at, title, help))
}

/// One tick. False when it closes.
pub fn tick<C: EventHost>(ctx: &mut C, m: &mut MapScreen) -> bool {
    let trigger = |ctx: &C, (b, c): (u32, i32)| ctx.name_pad(b, c, Check::Trigger);
    let held = |ctx: &C, (b, c): (u32, i32)| ctx.name_pad(b, c, Check::Press);
    if trigger(ctx, MAP) {
        return false;
    }
    m.ticks += 1;
    if trigger(ctx, CANCEL) {
        if !m.moved {
            return false;
        }
        play(ctx, BACK_SOUND);
        (m.middle, m.floor) = m.home;
        (m.moved, m.hinted) = (false, false);
        ctx.guide(HINT);
    }
    if m.ticks > STILL {
        let [left, right, up, down] = [LEFT, RIGHT, UP, DOWN].map(|b| ctx.name_pad(b, 0, Check::Press));
        let again = |ctx: &C, b: u32| ctx.name_pad(b, 0, Check::Repeat);
        // Aslant, the button for up or down sets the pace.
        let aslant = (left || right) && (up || down);
        let [x, z] = if aslant {
            let go = again(ctx, if down { DOWN } else { UP });
            [if right { 1 } else { -1 }, if down { -1 } else { 1 }].map(|v| if go { v } else { 0 })
        } else if again(ctx, RIGHT) {
            [1, 0]
        } else if again(ctx, LEFT) {
            [-1, 0]
        } else if again(ctx, DOWN) {
            [0, -1]
        } else {
            [0, i32::from(again(ctx, UP))]
        };
        if (x, z) != (0, 0) {
            m.middle = [m.middle[0] + x * STEP, m.middle[1] + z * STEP];
            m.moved = true;
        }
    }
    if m.moved && !m.hinted {
        ctx.guide(HINT_MOVED);
        m.hinted = true;
    }
    let map = ctx.global().automap.clone();
    m.keep_inside(&map);
    for (button, up) in [(UPPER, true), (LOWER, false)] {
        let to = m.next_floor(&map, up);
        if trigger(ctx, button) && to != m.floor {
            play(ctx, FLOOR_SOUND);
            m.change_floor(to, if up { -SLIDE } else { SLIDE });
        }
    }
    m.slide_names();
    let names = [m.left_floor, m.floor].map(|f| {
        let name = if NAMED_FLOORS.contains(&f) {
            ctx.localized(&format!("<FLOOR{:03}_L{f:04}>", m.field))
        } else {
            String::new()
        };
        if name.chars().count() < SHORTEST { String::new() } else { name }
    });
    let (far, others) = (held(ctx, FAR), held(ctx, OTHERS));
    let changed = ctx.global().flag(CHANGING.2);
    let shown = m.shown(&map, changed, far, others, names);
    ctx.field_view().show_map(Some(&shown));
    true
}

fn play<C: EventHost>(ctx: &mut C, sound: i32) {
    let (sounds, backend) = ctx.sounds();
    sounds.play_effect(backend, sound);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(floors: &[i32]) -> (MapScreen, AutoMap) {
        let block = |(i, &floor): (usize, &i32)| Block {
            object: i,
            floor,
            corners: [[-2500.0, 3600.0], [1500.0, -1200.0]],
            marks: vec![4],
        };
        let areas =
            vec![MapArea { pos: [100.0, 200.0], blocks: floors.iter().enumerate().map(block).collect() }];
        let at = Whereabouts {
            field: 15,
            area: 1,
            block: 1,
            pos: [10.0, -20.0],
            heading: 90.0,
            camera: 0.0,
            dark: false,
        };
        let mut map = AutoMap::default();
        for b in 0..floors.len() {
            map.set(15, 1, b as i32 + 1, true);
        }
        (MapScreen::new(areas, at, String::new(), Default::default()), map)
    }

    #[test]
    fn a_map_file_is_read() {
        let mut d = vec![0u8; 0x80];
        let mut put = |at: usize, v: u32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
        for (at, v) in [(0x18, 0x20), (0x1C, 1), (0x24, 0x34), (0x28, 1), (0x30, 0x50)] {
            put(at, v);
        }
        for (at, v) in [(0x38, 7), (0x3C, 0x5C), (0x40, 1), (0x44, 2), (0x48, 0x50), (0x4C, 0x64)] {
            put(at, v);
        }
        for (at, v) in [(0x50, 1.5f32.to_bits()), (0x58, (-2f32).to_bits()), (0x5C, 10), (0x64, 0), (0x6C, 0)]
        {
            put(at, v);
        }
        let a = parse(&d).unwrap();
        assert_eq!(a[0].pos, [1.5, -2.0]);
        let b = &a[0].blocks[0];
        assert_eq!((b.object, b.floor, &b.marks[..]), (7, 3, &[10][..]));
        assert_eq!(b.corners, [[1.5, -2.0], [0.0, 0.0]]);
        assert!(parse(&d[..0x60]).is_err());
    }

    #[test]
    fn floors_are_the_nearest_uncovered_ones() {
        let (mut m, mut map) = screen(&[2, 5, 3, 1]);
        assert_eq!((m.floor, m.next_floor(&map, true), m.next_floor(&map, false)), (2, 3, 1));
        map.set(15, 1, 3, false);
        assert_eq!(m.next_floor(&map, true), 5);
        m.floor = 5;
        assert_eq!(m.next_floor(&map, true), 5);
    }

    #[test]
    fn it_stays_near_what_is_uncovered() {
        let (mut m, map) = screen(&[1]);
        assert_eq!(m.middle, [110, 180]);
        m.middle = [90000, 90000];
        m.keep_inside(&map);
        assert_eq!(m.middle, [2000, 2000]);
        m.middle = [-90000, -90000];
        m.keep_inside(&map);
        assert_eq!(m.middle, [-3000, 0]);
    }

    #[test]
    fn names_slide_for_six_ticks() {
        let (mut m, map) = screen(&[1, 2]);
        m.change_floor(2, -SLIDE);
        m.slide_names();
        assert_eq!(m.slide, [-20, 4]);
        for _ in 0..8 {
            m.slide_names();
        }
        assert_eq!(m.slide, [0, 24]);
        let s = m.shown(&map, false, false, false, ["a".into(), "b".into()]);
        assert_eq!(s.names, [(String::new(), 24, 0.0), ("b".into(), 0, 1.0)]);
        assert_eq!((s.blocks, s.player, s.floors), (vec![(0, 1)], None, [false, true]));
    }
}
