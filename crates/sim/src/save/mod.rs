//! The game's save file: twenty slots and one for suspended games.

pub mod cipher;

use anyhow::{Context, Result, ensure};

use crate::automap::{self, AutoMap};
use crate::blocks::{self, Block, Blocks};
use crate::global::{self, EVENT_FLAG_WORDS, GlobalWork, ITEMS, MAGATAMA, Moon, Unit};
use crate::names::PEOPLE;
use crate::script::GLOBAL_VARIABLES;

/// What the original encrypts its save file with.
const KEY: &[u8; cipher::BLOCK] = b"GN9lmeVOjQxuGiRHWi0n_g0n3qswWabY";
const IV: &[u8; cipher::BLOCK] = b"NYdOfUi1oY-lxiDhN6AIc7vCcjSv_5Ir";

pub const SLOTS: usize = 20;
/// The version of the file; a file of another is ignored.
const VERSION: i32 = 2;
const SLOT_BYTES: usize = 91150;
/// The slot versions that miss a part of the slot's end: those before this one.
const FULL_SLOT_VERSION: u16 = 6;
const MAP_EXTRA_BYTES: usize = 256;
/// After the slots and the suspended game: what goes with that game, the system's, and then what newer slots add.
const ADDITION_BYTES: usize = 72;
const SYSTEM_BYTES: usize = 28;
/// Among the system's: contents whose message was shown, and where that is noted.
const CONTENT_FLAGS: [(i32, usize); 5] = [(1, 0), (2, 1), (9, 8), (10, 9), (11, 10)];
const EXTRA_BYTES: usize = 5596;

/// Places in a slot.
mod at {
    pub const VERSION: usize = 3;
    pub const TERMINAL_KIND: usize = 5;
    pub const TERMINAL: usize = 7;
    pub const LEVEL: usize = 9;
    pub const DIFFICULTY: usize = 0xB;
    pub const PLAY_TIME: usize = 0xD;
    pub const CLEARS: usize = 0x11;
    pub const CLEARED: usize = 0x13;
    pub const NAME: usize = 0x15;
    pub const NAME_UNITS: usize = 16;
    pub const NAME_LENGTH: usize = 0x35;
    pub const STORY: usize = 0x55;
    pub const ENDINGS: usize = 0x57;
    pub const INTS: usize = 102;
    pub const FLOATS: usize = 1126;
    pub const FLAGS: usize = 2150;
    pub const ITEMS: usize = 7082;
    pub const LOANS: usize = 7562;
    pub const QUESTIONS: usize = 7626;
    pub const BELIEFS: usize = 7630;
    pub const MOON: usize = 2662;
    pub const MACCA: usize = 2682;
    pub const MAX_STOCK: usize = 2690;
    pub const UNITS: usize = 2694;
    pub const STOCK_LIST: usize = 7014;
    pub const STOCK_COUNT: usize = 7078;
    pub const COMPENDIUM: usize = 57470;
    pub const BLOCKS: usize = 8026;
    pub const TREASURE: usize = 50266;
    /// The automap: fields 10 to 39, 40 to 47, 60 and 61 (the last missing from slots of old versions); blocks 33 to 64
    /// at the same places in the later version's part.
    pub const AUTOMAP: usize = 46426;
    pub const AUTOMAP_HIGH: usize = 89870;
    pub const AUTOMAP_EXTRA: usize = 90894;
    pub const EXTRA_AUTOMAP: usize = 0;
    pub const EXTRA_AUTOMAP_HIGH: usize = 3840;
    pub const EXTRA_AUTOMAP_EXTRA: usize = 4864;
    pub const TREASURE_HIGH: usize = 50306;
    pub const SPELLS: usize = 2686;
    /// The distance (f32) and count (u16) toward the next random encounter.
    pub const ENCOUNTER_DISTANCE: usize = 7638;
    pub const ENCOUNTER_COUNT: usize = 7642;
    pub const DIGGING: usize = 50302;
    pub const MAGATAMA_WORN: usize = 7644;
    pub const MAGATAMA: usize = 7645;
    pub const MAGATAMA_GIVEN: usize = 7709;
    pub const MAGATAMA_COUNT: usize = 7773;
    pub const MAGATAMA_SKILLS: usize = 56510;
    pub const MAGATAMA_RAISES: usize = 57278;
    pub const NAME_COUNTS: usize = 7774;
    pub const NAMES: usize = 7782;
    pub const NICKNAMES: usize = 7942;
    pub const NICKNAME_COUNTS: usize = 8022;
    pub const SAVED_KIND: usize = 50298;
    pub const SAVED_TERMINAL: usize = 50300;
}

/// The party's stock: units and their bytes, and where a unit keeps its fields.
const UNITS: usize = 16;
const UNIT_BYTES: usize = 270;
mod unit {
    pub const FLAG: usize = 0;
    pub const ID: usize = 4;
    pub const HP: usize = 6;
    pub const MAX_HP: usize = 8;
    pub const MP: usize = 10;
    pub const MAX_MP: usize = 12;
    pub const BAD_STATUS: usize = 14;
    pub const EXP: usize = 16;
    pub const LEVEL: usize = 20;
    pub const STATS: usize = 22;
    pub const SKILL_STATS: usize = 28;
    pub const UNIQUE: usize = 34;
    pub const SKILL_COUNT: usize = 48;
    pub const SKILLS: usize = 52;
    pub const SKILL_SLOTS: usize = 24;
    /// What it did last in battle: the command, its value, the side its target was on (1 its own, 2 the other) and
    /// the target's place.
    pub const LAST_COMMAND: usize = 156;
    pub const LAST_INDEX: usize = 158;
    pub const LAST_SIDE: usize = 160;
    pub const LAST_PLACE: usize = 162;
    pub const SPIRIT_STATS: usize = 164;
    pub const LEVEL_STATS: usize = 170;
    pub const INHERITED: usize = 176;
    pub const INHERITED_KINDS: usize = 224;
    pub const BEFORE: usize = 248;
    pub const BEFORE_EXP: usize = 258;
}

/// The compendium: its count, then its entries and where an entry keeps its fields.
const COMPENDIUM_ENTRIES: usize = 184;
const ENTRY_BYTES: usize = 176;
mod entry {
    pub const ID: usize = 0;
    pub const MAX_HP: usize = 4;
    pub const MAX_MP: usize = 6;
    pub const EXP: usize = 8;
    pub const LEVEL: usize = 12;
    pub const STATS: usize = 14;
    pub const SKILL_STATS: usize = 20;
    pub const SKILL_COUNT: usize = 26;
    pub const SKILLS: usize = 28;
    pub const SPIRIT_STATS: usize = 76;
    pub const LEVEL_STATS: usize = 82;
    pub const INHERITED: usize = 88;
    pub const INHERITED_KINDS: usize = 136;
    pub const BEFORE: usize = 160;
    pub const FLAG: usize = 164;
    pub const BEFORE_EXP: usize = 172;
}

/// Items a slot has counts of, and UTF-16 units a person's names and nickname have.
const SAVED_ITEMS: usize = 160;
const NAME_UNITS: usize = 20;
const NICKNAME_UNITS: usize = 10;
pub const ENDINGS: usize = 7;

/// Places in what newer slots add.
const SAVE_TIME: usize = 5296;
const NAME_LANGUAGE: usize = 5449;

/// What the list of saves shows of a slot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Header {
    /// Where it was saved: at a small terminal, and its number.
    pub small_terminal: bool,
    pub terminal: i32,
    pub level: i32,
    pub difficulty: i32,
    /// In ticks; 0: the slot is empty.
    pub play_time: i32,
    /// Times the game was finished.
    pub clears: i32,
    /// Saved after finishing the game, to start over.
    pub cleared: bool,
    pub name: String,
    pub name_length: i32,
    /// Which downloadable story it is of (0: none).
    pub story: i32,
    pub endings: [bool; ENDINGS],
    /// When it was saved (100 ns steps), and the language of its names.
    pub time: i64,
    pub name_language: i32,
}

#[derive(Clone, Debug)]
pub struct Slot {
    pub header: Header,
    data: Vec<u8>,
    /// The later version's part of the slot (empty when the file has none).
    extra: Vec<u8>,
}

/// Where a game was suspended.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub field: i32,
    pub area: i32,
    /// Music number.
    pub music: i32,
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub camera: u8,
    pub camera_mode: u8,
    /// Name of the place in the field.
    pub name: i32,
}

impl Place {
    fn read(d: &[u8]) -> Self {
        let f = |at: usize| f32::from_bits(u32_at(d, at));
        Self {
            field: i32_at(d, 0),
            area: i32_at(d, 4),
            music: i32_at(d, 12),
            pos: [f(20), f(24), f(28)],
            rot: [f(36), f(40), f(44), f(48)],
            camera: d[52],
            camera_mode: d[61],
            name: i32_at(d, 53),
        }
    }
}

/// A save file. `Debug` shows the slots' headers.
#[derive(Clone)]
pub struct SaveFile {
    slots: Vec<Slot>,
    /// The suspended game, and where the player was.
    suspended: Slot,
    pub suspended_at: Place,
    /// Downloadable contents whose message was shown.
    pub contents: Vec<i32>,
}

impl std::fmt::Debug for SaveFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.slots.iter().map(|s| &s.header)).finish()
    }
}

fn u16_at(d: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([d[at], d[at + 1]])
}

fn i16_at(d: &[u8], at: usize) -> i32 {
    i32::from(u16_at(d, at) as i16)
}

fn u32_at(d: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]])
}

fn i32_at(d: &[u8], at: usize) -> i32 {
    u32_at(d, at) as i32
}

/// UTF-16 units.
fn units_at(d: &[u8], at: usize, n: usize) -> Vec<u16> {
    (0..n).map(|i| u16_at(d, at + i * 2)).collect()
}

/// The text up to its end mark.
fn text_at(d: &[u8], at: usize, n: usize) -> String {
    let u = units_at(d, at, n);
    let end = u.iter().position(|&u| u == 0).unwrap_or(n);
    String::from_utf16_lossy(&u[..end])
}

impl SaveFile {
    /// Read a save file as the original writes it.
    pub fn open(file: &[u8]) -> Result<Self> {
        Self::parse(&cipher::decrypt(file, KEY, IV).context("not a save file")?)
    }

    fn parse(d: &[u8]) -> Result<Self> {
        ensure!(d.len() >= 4 && i32_at(d, 0) == VERSION, "save file of another version");
        let mut data = Vec::with_capacity(SLOTS + 1);
        let mut start = 4;
        // The slots and the suspended game.
        for _ in 0..=SLOTS {
            let rest = d.get(start..).unwrap_or_default();
            ensure!(rest.len() >= SLOT_BYTES - MAP_EXTRA_BYTES, "save file too short");
            let short = u16_at(rest, at::VERSION) < FULL_SLOT_VERSION;
            let n = if short { SLOT_BYTES - MAP_EXTRA_BYTES } else { SLOT_BYTES };
            data.push(rest.get(..n).context("save file too short")?.to_vec());
            start += n;
        }
        let addition = d.get(start..start + ADDITION_BYTES).context("save file too short")?;
        let suspended_at = Place::read(addition);
        start += ADDITION_BYTES;
        let seen = |i: usize| d.get(start + i).is_some_and(|&b| b != 0);
        let contents = CONTENT_FLAGS.into_iter().filter(|c| seen(c.1)).map(|c| c.0).collect();
        start += SYSTEM_BYTES;
        let mut slots: Vec<Slot> = data
            .into_iter()
            .enumerate()
            .map(|(i, data)| {
                let extra = d.get(start + i * EXTRA_BYTES..).and_then(|d| d.get(..EXTRA_BYTES));
                Slot {
                    header: Header::read(&data, extra),
                    data,
                    extra: extra.map(<[u8]>::to_vec).unwrap_or_default(),
                }
            })
            .collect();
        let suspended = slots.pop().context("save file too short")?;
        Ok(Self { slots, suspended, suspended_at, contents })
    }

    pub fn slot(&self, i: usize) -> Option<&Slot> {
        self.slots.get(i)
    }

    /// The suspended game, if there is one.
    pub fn suspended(&self) -> Option<&Slot> {
        Some(&self.suspended).filter(|s| s.header.play_time > 0)
    }
}

/// A set of automap blocks at `places` (main, high and extra fields) of `d`; what `d` does not hold stays covered.
fn automap_blocks(d: &[u8], places: [usize; 3]) -> automap::Blocks {
    let mut b = automap::Blocks::default();
    let read = |fields: &mut Vec<[u32; automap::AREAS]>, at: usize| {
        for (f, areas) in fields.iter_mut().enumerate() {
            for (a, w) in areas.iter_mut().enumerate() {
                let o = at + 4 * (f * automap::AREAS + a);
                if let Some(v) = d.get(o..o + 4) {
                    *w = u32::from_le_bytes(v.try_into().unwrap_or_default());
                }
            }
        }
    };
    read(&mut b.main, places[0]);
    read(&mut b.high, places[1]);
    read(&mut b.extra, places[2]);
    b
}

impl Header {
    fn read(d: &[u8], extra: Option<&[u8]>) -> Self {
        Self {
            small_terminal: u16_at(d, at::TERMINAL_KIND) != 0,
            terminal: i32::from(u16_at(d, at::TERMINAL)),
            level: i32::from(u16_at(d, at::LEVEL)),
            difficulty: i32::from(u16_at(d, at::DIFFICULTY)),
            play_time: i32_at(d, at::PLAY_TIME),
            clears: i16_at(d, at::CLEARS),
            cleared: i16_at(d, at::CLEARED) != 0,
            name: text_at(d, at::NAME, at::NAME_UNITS),
            name_length: i32::from(u16_at(d, at::NAME_LENGTH)),
            story: i32::from(u16_at(d, at::STORY)),
            endings: std::array::from_fn(|i| d[at::ENDINGS + i] == 1),
            time: extra
                .map_or(0, |e| i64::from(u32_at(e, SAVE_TIME)) | i64::from(u32_at(e, SAVE_TIME + 4)) << 32),
            name_language: extra.map_or(0, |e| i32_at(e, NAME_LANGUAGE)),
        }
    }
}

impl Slot {
    /// The terminal it was saved at: whether it is a small one, and its number.
    pub fn terminal(&self) -> (bool, i32) {
        (i16_at(&self.data, at::SAVED_KIND) != 0, i16_at(&self.data, at::SAVED_TERMINAL))
    }

    /// Put the game's state back as it was saved.
    pub fn restore(&self, g: &mut GlobalWork) {
        let d = &self.data;
        for i in 0..GLOBAL_VARIABLES {
            g.ints[i] = i32_at(d, at::INTS + i * 4);
            g.floats[i] = f32::from_bits(u32_at(d, at::FLOATS + i * 4));
        }
        for i in 0..EVENT_FLAG_WORDS {
            g.event_flags[i] = u32_at(d, at::FLAGS + i * 4);
        }
        g.items = [0; ITEMS];
        g.items[..SAVED_ITEMS].copy_from_slice(&d[at::ITEMS..at::ITEMS + SAVED_ITEMS]);
        g.magatama.copy_from_slice(&d[at::MAGATAMA..at::MAGATAMA + MAGATAMA]);
        g.magatama_given.copy_from_slice(&d[at::MAGATAMA_GIVEN..at::MAGATAMA_GIVEN + MAGATAMA]);
        for (h, (skills, raises)) in g.magatama_skills.iter_mut().zip(&mut g.magatama_raises).enumerate() {
            let row = at::MAGATAMA_SKILLS + h * 2 * skills.len();
            for (i, s) in skills.iter_mut().enumerate() {
                *s = u16_at(d, row + 2 * i);
            }
            for (i, r) in raises.iter_mut().enumerate() {
                *r = d[at::MAGATAMA_RAISES + h * 6 + i] as i8;
            }
        }
        (g.magatama_count, g.magatama_worn) = (d[at::MAGATAMA_COUNT], d[at::MAGATAMA_WORN]);
        let moon = |i: usize| i32_at(d, at::MOON + 4 * i);
        g.moon = Moon {
            state: moon(0),
            age: moon(1),
            treasure: moon(2),
            public: moon(3),
            walked: f32::from_bits(u32_at(d, at::MOON + 16)),
            digging: i32_at(d, at::DIGGING),
        };
        (g.macca, g.spells) = (i32_at(d, at::MACCA), u32_at(d, at::SPELLS));
        g.blocks = Blocks(
            (0..blocks::FIELDS * blocks::AREAS)
                .map(|i| Block::parse(&d[at::BLOCKS + i * blocks::BLOCK_BYTES..]))
                .collect(),
        );
        g.treasure.copy_from_slice(&d[at::TREASURE..at::TREASURE + global::TREASURE_BYTES]);
        g.automap = AutoMap {
            low: automap_blocks(d, [at::AUTOMAP, at::AUTOMAP_HIGH, at::AUTOMAP_EXTRA]),
            high: automap_blocks(
                &self.extra,
                [at::EXTRA_AUTOMAP, at::EXTRA_AUTOMAP_HIGH, at::EXTRA_AUTOMAP_EXTRA],
            ),
        };
        log::debug!("automap: {} blocks uncovered", g.automap.uncovered());
        g.treasure_high
            .copy_from_slice(&d[at::TREASURE_HIGH..at::TREASURE_HIGH + global::TREASURE_HIGH_BYTES]);
        g.party = (0..UNITS)
            .map(|n| {
                let u = at::UNITS + n * UNIT_BYTES;
                let count =
                    usize::try_from(i32_at(d, u + unit::SKILL_COUNT)).unwrap_or(0).min(unit::SKILL_SLOTS);
                let h = |o: usize| u16_at(d, u + o);
                let b = |o: usize| -> [i8; 6] { std::array::from_fn(|i| d[u + o + i] as i8) };
                Unit {
                    flag: u32_at(d, u + unit::FLAG),
                    id: h(unit::ID),
                    hp: h(unit::HP),
                    max_hp: h(unit::MAX_HP),
                    mp: h(unit::MP),
                    max_mp: h(unit::MAX_MP),
                    bad_status: h(unit::BAD_STATUS),
                    exp: u32_at(d, u + unit::EXP),
                    level: h(unit::LEVEL),
                    stats: b(unit::STATS),
                    skill_stats: b(unit::SKILL_STATS),
                    unique: h(unit::UNIQUE),
                    skills: (0..count).map(|i| i32_at(d, u + unit::SKILLS + 4 * i)).collect(),
                    spirit_stats: b(unit::SPIRIT_STATS),
                    level_stats: b(unit::LEVEL_STATS),
                    inherited: std::array::from_fn(|i| h(unit::INHERITED + 2 * i)),
                    inherited_kinds: std::array::from_fn(|i| d[u + unit::INHERITED_KINDS + i]),
                    before: h(unit::BEFORE),
                    before_exp: u32_at(d, u + unit::BEFORE_EXP),
                    last: crate::global::LastCommand {
                        command: h(unit::LAST_COMMAND).into(),
                        index: h(unit::LAST_INDEX).into(),
                        target: match (h(unit::LAST_SIDE), usize::from(h(unit::LAST_PLACE))) {
                            (side @ 1..=2, place) => Some((usize::from(side) - 1, place)),
                            _ => None,
                        },
                    },
                }
            })
            .collect();
        g.max_stock = i32_at(d, at::MAX_STOCK);
        g.stock_list = std::array::from_fn(|i| i32_at(d, at::STOCK_LIST + 4 * i));
        g.stock_count = i32_at(d, at::STOCK_COUNT);
        g.talks = crate::global::Talks {
            loans: std::array::from_fn(|i| d[at::LOANS + i]),
            questions: std::array::from_fn(|i| d[at::QUESTIONS + i]),
            beliefs: std::array::from_fn(|i| d[at::BELIEFS + i]),
        };
        g.encounters = crate::encounter::Counters {
            distance: f32::from_bits(u32_at(d, at::ENCOUNTER_DISTANCE)),
            count: u16_at(d, at::ENCOUNTER_COUNT),
            threshold: 0,
        };
        let c = at::COMPENDIUM;
        let count = usize::try_from(i32_at(d, c)).unwrap_or(0).min(COMPENDIUM_ENTRIES);
        g.compendium.entries = (0..count)
            .map(|n| {
                let e = c + 16 + n * ENTRY_BYTES;
                let h = |o: usize| u16_at(d, e + o);
                let b = |o: usize| -> [i8; 6] { std::array::from_fn(|i| d[e + o + i] as i8) };
                let skills = usize::from(h(entry::SKILL_COUNT)).min(unit::SKILL_SLOTS);
                Unit {
                    flag: u32_at(d, e + entry::FLAG),
                    id: h(entry::ID),
                    max_hp: h(entry::MAX_HP),
                    max_mp: h(entry::MAX_MP),
                    exp: u32_at(d, e + entry::EXP),
                    level: h(entry::LEVEL),
                    stats: b(entry::STATS),
                    skill_stats: b(entry::SKILL_STATS),
                    skills: (0..skills).map(|i| i32::from(h(entry::SKILLS + 2 * i))).collect(),
                    spirit_stats: b(entry::SPIRIT_STATS),
                    level_stats: b(entry::LEVEL_STATS),
                    inherited: std::array::from_fn(|i| h(entry::INHERITED + 2 * i)),
                    inherited_kinds: std::array::from_fn(|i| d[e + entry::INHERITED_KINDS + i]),
                    before: h(entry::BEFORE),
                    before_exp: u32_at(d, e + entry::BEFORE_EXP),
                    ..Unit::default()
                }
            })
            .collect();
        log::debug!(
            "party: {:?}",
            g.party
                .iter()
                .filter(|u| u.flag & 1 != 0)
                .map(|u| (u.flag, u.id, u.level, u.hp, u.stats, &u.skills))
                .collect::<Vec<_>>()
        );
        log::debug!(
            "stock: {:?}; compendium: {} entries",
            &g.stock_list[..usize::try_from(g.stock_count).unwrap_or(0).min(UNITS)],
            g.compendium.entries.len()
        );
        for who in 0..PEOPLE {
            let counts = [0, 1].map(|i| usize::from(d[at::NAME_COUNTS + who * 2 + i]));
            let units = units_at(d, at::NAMES + who * NAME_UNITS * 2, NAME_UNITS);
            let last = counts[0].min(NAME_UNITS);
            let end = (last + counts[1]).min(NAME_UNITS);
            g.names.set_names(who, &units[..last], &units[last..end]);
            let nick = units_at(d, at::NICKNAMES + who * NICKNAME_UNITS * 2, NICKNAME_UNITS);
            let n = usize::from(d[at::NICKNAME_COUNTS + who]).min(NICKNAME_UNITS);
            g.names.set_nickname_of(who, &nick[..n]);
        }
        g.names.language = usize::try_from(self.header.name_language).unwrap_or(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXTRAS: usize = 4 + (SLOTS + 1) * SLOT_BYTES + ADDITION_BYTES + SYSTEM_BYTES;

    /// A file with one save in its second slot.
    fn sample() -> SaveFile {
        SaveFile::parse(&sample_bytes()).unwrap()
    }

    fn sample_bytes() -> Vec<u8> {
        let mut d = vec![0; EXTRAS + (SLOTS + 1) * EXTRA_BYTES + 300];
        d[..4].copy_from_slice(&VERSION.to_le_bytes());
        for i in 0..=SLOTS {
            d[4 + i * SLOT_BYTES + at::VERSION] = 7;
        }
        let s = 4 + SLOT_BYTES;
        let mut put = |at: usize, b: &[u8]| d[at..at + b.len()].copy_from_slice(b);
        put(s, b"VER\x07\x00\x01\x00\x28\x00\x05\x00\x02\x00");
        put(s + at::PLAY_TIME, &3661i32.to_le_bytes());
        for (i, c) in "Ayu".encode_utf16().enumerate() {
            put(s + at::NAME + i * 2, &c.to_le_bytes());
            put(s + at::NAMES + i * 2, &c.to_le_bytes());
        }
        put(s + at::NAME_LENGTH, &[3]);
        put(s + at::NAME_COUNTS, &[2, 1]);
        put(s + at::FLAGS, &[2]);
        put(s + at::INTS + 4, &7i32.to_le_bytes());
        put(s + at::ITEMS + 15, &[3]);
        put(s + at::UNITS + unit::LAST_COMMAND, &[1, 0, 71, 0, 2, 0, 4, 0]);
        put(s + at::SAVED_KIND, &[1, 0, 40, 0]);
        put(EXTRAS + EXTRA_BYTES + SAVE_TIME, &638_175_152_865_377_687i64.to_le_bytes());
        put(EXTRAS + EXTRA_BYTES + NAME_LANGUAGE, &[1]);
        d
    }

    #[test]
    fn reads_a_slot() {
        let f = sample();
        assert_eq!(f.slot(0).unwrap().header, Header::default());
        let s = f.slot(1).unwrap();
        let h = &s.header;
        assert_eq!((h.small_terminal, h.terminal, h.level, h.difficulty), (true, 40, 5, 2));
        assert_eq!((h.play_time, h.name.as_str(), h.time), (3661, "Ayu", 638_175_152_865_377_687));
        assert_eq!(s.terminal(), (true, 40));
        let mut g = GlobalWork::default();
        s.restore(&mut g);
        assert!(g.stored_flag(1));
        let last = crate::global::LastCommand { command: 1, index: 71, target: Some((1, 4)) };
        assert_eq!(g.party[0].last, last);
        assert_eq!((g.ints[1], g.items[15], g.names.language), (7, 3, 1));
        let text = |id: &str| id.to_string();
        assert_eq!(g.names.text(crate::names::NameKind::Last, 0, 1, &text), "Ay");
        assert_eq!(g.names.text(crate::names::NameKind::Given, 0, 1, &text), "u");
    }

    #[test]
    fn rejects_other_versions_and_short_files() {
        let mut d = sample_bytes();
        d[0] = 1;
        assert!(SaveFile::parse(&d).is_err());
        assert!(SaveFile::parse(&sample_bytes()[..1000]).is_err());
        assert!(SaveFile::open(&sample_bytes()[..1024]).is_err());
    }

    #[test]
    fn suspended_game() {
        let mut d = sample_bytes();
        assert!(SaveFile::parse(&d).unwrap().suspended().is_none());
        let s = 4 + SLOTS * SLOT_BYTES;
        d[s + at::PLAY_TIME] = 9;
        let a = s + SLOT_BYTES;
        d[a] = 11;
        d[a + 4] = 1;
        d[a + 24..a + 28].copy_from_slice(&2.5f32.to_le_bytes());
        d[a + 53] = 7;
        d[a + 61] = 3;
        let f = SaveFile::parse(&d).unwrap();
        assert_eq!(f.suspended().unwrap().header.play_time, 9);
        let p = &f.suspended_at;
        assert_eq!((p.field, p.area, p.pos[1], p.name, p.camera_mode), (11, 1, 2.5, 7, 3));
    }
}
