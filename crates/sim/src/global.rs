//! The game's global work: script variables, event flags and names.

use crate::blocks::Blocks;
use crate::names::Names;
use crate::script::GLOBAL_VARIABLES;

/// Number of 32-bit words of event flags (4096 flags).
pub const EVENT_FLAG_WORDS: usize = 0x80;

/// Word holding the flags that change how some other flags read.
const SPECIAL_WORD: usize = 0x74;
/// In the special word: flags 0x74F (and the group below) read as stored.
const SPECIAL_STORED: u32 = 0x40;
/// In the special word: the group below reads as stored.
const SPECIAL_GROUP_STORED: u32 = 0x01;

/// Global variables and event flags.
#[derive(Clone, Debug)]
pub struct GlobalWork {
    pub ints: [i32; GLOBAL_VARIABLES],
    pub floats: [f32; GLOBAL_VARIABLES],
    pub event_flags: [u32; EVENT_FLAG_WORDS],
    pub names: Names,
    /// How many of each item the party carries.
    pub items: [u8; ITEMS],
    /// The magatama the hero owns, in the order found, and the one worn (0: none).
    pub magatama: [u8; MAGATAMA],
    pub magatama_count: u8,
    pub magatama_worn: u8,
    /// Per magatama: how many of its skills it has given (and 0x80 once mastered), which, and what it adds to the
    /// stats beyond the usual.
    pub magatama_given: [u8; MAGATAMA],
    pub magatama_skills: [[u16; MAGATAMA_SKILLS]; MAGATAMA_KINDS],
    pub magatama_raises: [[i8; 6]; MAGATAMA_KINDS],
    pub moon: Moon,
    /// Macca, and the spells in effect (Estoma, Riberama, Liftoma, Lightoma: bits 1, 2, 4, 8).
    pub macca: i32,
    pub spells: u32,
    /// The units of the party's stock (the hero and demons), how many demons the stock holds, and the stock's
    /// order (units by index) with its length.
    pub party: Vec<Unit>,
    pub max_stock: i32,
    pub stock_list: [i32; crate::party::UNITS],
    pub stock_count: i32,
    /// The demons registered in the compendium.
    pub compendium: crate::party::Compendium,
    /// What scripts switched on and off in each area of each field.
    pub blocks: Blocks,
    /// What the automap has uncovered.
    pub automap: crate::automap::AutoMap,
    /// Treasures taken: a bit per treasure number, below 0x100 and from 0x100 on.
    pub treasure: [u8; TREASURE_BYTES],
    pub treasure_high: [u8; TREASURE_HIGH_BYTES],
    /// How far the party walked toward the next random encounter.
    pub encounters: crate::encounter::Counters,
    /// Which variant of the battle music comes next (moves on with each result screen; not saved).
    pub battle_music: u32,
    /// Records of the boss rush: the fewest icons used, and the last.
    pub rush_records: [[i32; 2]; 40],
    pub talks: Talks,
    /// The guest hunting the player when the game was suspended (zeros: none), as [`crate::chase::Chase::keep`] writes.
    pub chase: [u8; crate::chase::KEPT_BYTES],
    /// How far a puzzle has come, as its scripts keep it: where, and whether it goes on.
    pub puzzle: [i32; 2],
    /// The terminal used last: whether it is a small one, and its number.
    pub terminal: (bool, i32),
    /// How long the game was played (ticks).
    pub play_time: i32,
    /// Times the game was finished, and whether it now stands finished, to start over from.
    pub clears: i32,
    pub cleared: bool,
}

/// Bytes of treasure bits, the first number of the second set, and the treasures whose taking also sets an event flag
/// (the flag is the number plus `TREASURE_FLAGS_BASE`).
pub const TREASURE_BYTES: usize = 32;
pub const TREASURE_HIGH_BYTES: usize = 12;
const TREASURE_HIGH: u32 = 0x100;
const FLAGGED_TREASURES: std::ops::Range<u32> = 0xF0..0x100;
const TREASURE_FLAGS_BASE: i32 = 0x610;

/// What a finished game leaves to the next: the flags of the endings seen, of the full compendium and of the boss rush's
/// battles (every other flag).
const KEPT_FLAGS: [i32; 10] = [0x8A0, 0x8A1, 0x8A2, 0x8A3, 0x8A4, 0x8A5, 0x8A6, 0x8A7, 0x913, 0xA2];
const RUSH_FLAGS: std::ops::Range<i32> = 0xA01..0xA30;

impl GlobalWork {
    /// Forget the game there was.
    pub fn clear(&mut self, names: Names) {
        *self = Self { names, battle_music: self.battle_music, ..Self::default() };
    }

    /// Begin a game. After a finished one, its endings, clears, time, compendium and boss rush records stay.
    pub fn begin(&mut self, names: Names) {
        let mut old = std::mem::take(self);
        self.battle_music = old.battle_music;
        self.names = names;
        crate::party::new_game(self);
        if !old.cleared {
            return;
        }
        for f in KEPT_FLAGS.into_iter().chain(RUSH_FLAGS.step_by(2)).filter(|&f| old.flag(f)) {
            self.set_flag(f);
        }
        (self.clears, self.play_time) = (old.clears, old.play_time);
        self.compendium = std::mem::take(&mut old.compendium);
        self.rush_records = old.rush_records;
    }

    /// The byte and bit of treasure `n` (None past the bits).
    fn treasure_bit(&mut self, n: u32) -> Option<(&mut u8, u8)> {
        let (bits, n) = if n < TREASURE_HIGH {
            (&mut self.treasure[..], n)
        } else {
            (&mut self.treasure_high[..], n - TREASURE_HIGH)
        };
        bits.get_mut((n >> 3) as usize).map(|b| (b, 1u8 << (n & 7)))
    }

    /// Whether treasure `n` was taken.
    pub fn treasure_taken(&mut self, n: u32) -> bool {
        self.treasure_bit(n).is_some_and(|(b, bit)| *b & bit != 0)
    }

    /// Mark treasure `n` taken.
    pub fn take_treasure(&mut self, n: u32) {
        if let Some((b, bit)) = self.treasure_bit(n) {
            *b |= bit;
        }
        if FLAGGED_TREASURES.contains(&n) {
            self.set_flag(n as i32 + TREASURE_FLAGS_BASE);
        }
    }
}

/// A unit of the party's stock: its state bits (1 in use, 2 summoned, 0x400 a unique demon), demon number, life and
/// magic (now and most), bad status, experience and level, stats (strength, -, magic, vitality, agility, luck) and
/// what skills and the spirits add to them, its unique number, the skills it knows, the stats its level-ups added, the
/// skills and attributes it inherited, and the demon (and its experience) it was before it changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unit {
    pub flag: u32,
    pub id: u16,
    pub hp: u16,
    pub max_hp: u16,
    pub mp: u16,
    pub max_mp: u16,
    pub bad_status: u16,
    pub exp: u32,
    pub level: u16,
    pub stats: [i8; 6],
    pub skill_stats: [i8; 6],
    pub unique: u16,
    pub skills: Vec<i32>,
    pub spirit_stats: [i8; 6],
    pub level_stats: [i8; 6],
    pub inherited: [u16; 24],
    pub inherited_kinds: [u8; 24],
    pub before: u16,
    pub before_exp: u32,
    /// What it did last in battle.
    pub last: LastCommand,
}

/// A command a unit chose in battle: its number and value, and the side (own, other) and place it was aimed at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LastCommand {
    pub command: i32,
    pub index: i32,
    pub target: Option<(usize, usize)>,
}

/// What talks with demons leave behind: loans taken from each race, questions asked of each kind, and how far answers
/// have spoken for each belief (from 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Talks {
    pub loans: [u8; 64],
    pub questions: [u8; 4],
    pub beliefs: [u8; 4],
}

impl Default for Talks {
    fn default() -> Self {
        Self { loans: [0; 64], questions: [0; 4], beliefs: [0; 4] }
    }
}

/// The most macca the party carries.
pub(crate) const MOST_MACCA: i32 = 9_999_999;
/// Spells that wear off at a new moon, and the field flag each sets then: Estoma, Riberama, Liftoma, Lightoma.
const SPELLS: [(u32, u32); 4] = [(1, 8), (2, 4), (4, 2), (8, 1)];

/// The moon over the Vortex World: whether it moves with the player's steps and is shown, its age, how far the
/// player has walked under it, and what its changes count.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moon {
    pub state: i32,
    pub age: i32,
    pub treasure: i32,
    pub public: i32,
    pub walked: f32,
    /// A digging count that grows with the moon's changes.
    pub digging: i32,
}

/// Moon state bits: it moves with steps; it is shown.
pub const MOON_MOVES: i32 = 1;
pub const MOON_SHOWN: i32 = 2;
/// Ages of a cycle, the distance between ages, and the most the treasure counter reaches.
const MOON_AGES: i32 = 16;
const MOON_STEP: f32 = 4500.0;
const MOON_TREASURE: i32 = 12;
/// Digging: counted while the first flag is set, kept while the third is, under way at the given count, counted up to
/// the most; and the counts it is done at, for a weak digger and a strong one.
const DIGGING_ON: i32 = 0x502;
pub const DIGGER_STRONG: i32 = 0x504;
const DIGGING_KEPT: i32 = 0x503;
const DIGGING_FLAG: i32 = 0x505;
const DIGGING_DONE: i32 = 0x506;
const DIGGING_FLAG_AT: i32 = 0x30;
const DIGGING_MOST: i32 = 0xF0;
const DIGGING_ENDS: [i32; 2] = [0xA0, 0x70];

impl Moon {
    /// Set the age (of 16); the walk to the next one starts again.
    pub fn set_age(&mut self, age: i32) {
        self.age = age % MOON_AGES;
        self.walked = 0.0;
    }

    /// The phase shown: 0 (new) up to 8 (full) and back.
    pub fn phase(&self) -> i32 {
        if self.age > 8 { 8 - (self.age & 7) } else { self.age }
    }
}

/// The flag of the downloadable story.
const DOWNLOADED_STORY: i32 = 0xE80;
/// Room for owned magatama.
pub const MAGATAMA: usize = 64;
/// The kinds records are kept of, and the skills in each.
pub const MAGATAMA_KINDS: usize = 32;
pub const MAGATAMA_SKILLS: usize = 12;
/// The ordinary magatama are numbered from 1 to this; owning all of them sets [`ALL_MAGATAMA_FLAG`].
const ORDINARY_MAGATAMA: u8 = 24;
const ALL_MAGATAMA_FLAG: i32 = 0x860;

/// Number of kinds of items.
pub const ITEMS: usize = 256;
/// Items numbered below this are counted; the others are flags from [`ITEM_FLAGS`] on.
const COUNTED_ITEMS: i32 = 0x70;
const COUNTED_TOO: i32 = 0x8D;
const MAGATAMA_ITEMS: std::ops::RangeInclusive<i32> = 0x40..=0x58;
const ITEM_FLAGS: i32 = 0x360;
/// The most the party carries of an item.
const MOST: i32 = 99;

/// Access to the game's global work.
pub trait GlobalHost {
    fn global(&mut self) -> &mut GlobalWork;
}

impl Default for GlobalWork {
    fn default() -> Self {
        Self {
            ints: [0; GLOBAL_VARIABLES],
            floats: [0.0; GLOBAL_VARIABLES],
            event_flags: [0; EVENT_FLAG_WORDS],
            names: Names::default(),
            items: [0; ITEMS],
            magatama: [0; MAGATAMA],
            magatama_count: 0,
            magatama_worn: 0,
            magatama_given: [0; MAGATAMA],
            magatama_skills: [[0; MAGATAMA_SKILLS]; MAGATAMA_KINDS],
            magatama_raises: [[0; 6]; MAGATAMA_KINDS],
            moon: Moon::default(),
            macca: 0,
            spells: 0,
            party: Vec::new(),
            max_stock: 0,
            stock_list: [0; crate::party::UNITS],
            stock_count: 0,
            compendium: crate::party::Compendium::default(),
            blocks: Blocks::default(),
            automap: crate::automap::AutoMap::default(),
            treasure: [0; TREASURE_BYTES],
            treasure_high: [0; TREASURE_HIGH_BYTES],
            encounters: crate::encounter::Counters::default(),
            battle_music: 0,
            rush_records: [[0; 2]; 40],
            talks: Talks::default(),
            chase: [0; crate::chase::KEPT_BYTES],
            puzzle: [0; 2],
            terminal: (false, 0),
            play_time: 0,
            clears: 0,
            cleared: false,
        }
    }
}

/// Word and bit of flag `n` (the original's arithmetic shift for negative numbers).
fn flag_position(n: i32) -> (i32, u32) {
    let bias = (n >> 31) & 0x1F;
    let word = (n + bias) >> 5;
    let bit = (((n + bias) & 0x1F) - bias) & 0x1F;
    (word, bit as u32)
}

impl GlobalWork {
    /// Give the party `n` of item `id` (or take them, when negative). Some are magatama.
    pub fn add_item(&mut self, id: i32, n: i32) {
        if MAGATAMA_ITEMS.contains(&id) {
            self.add_magatama(id - MAGATAMA_ITEMS.start() + 1);
            return;
        }
        let count = |have: u8| (i32::from(have) + n).clamp(0, MOST) as u8;
        match usize::try_from(id).ok().and_then(|i| self.items.get_mut(i)) {
            Some(have) if id < COUNTED_ITEMS => *have = count(*have),
            have => {
                // One of the others is counted too, and gone with the last.
                let gone = match have {
                    Some(have) if id == COUNTED_TOO => {
                        *have = count(*have);
                        *have == 0 && n < 0
                    }
                    _ => false,
                };
                if gone { self.clear_flag(ITEM_FLAGS + id) } else { self.set_flag(ITEM_FLAGS + id) }
            }
        }
    }

    /// Whether the party has item `id`, one of those there is only one of.
    pub fn item_owned(&self, id: i32) -> bool {
        self.flag(ITEM_FLAGS + id)
    }

    /// Whether the downloadable story is on.
    pub fn downloaded_story(&self) -> bool {
        self.flag(DOWNLOADED_STORY)
    }

    /// Whether the hero owns magatama `id`.
    pub fn owns_magatama(&self, id: u8) -> bool {
        self.magatama[..usize::from(self.magatama_count)].contains(&id)
    }

    /// Give the hero magatama `id` (nothing if already owned); whether it was new.
    pub fn add_magatama(&mut self, id: i32) -> bool {
        let id = id as u8;
        if self.owns_magatama(id) {
            return false;
        }
        let Some(slot) = self.magatama.get_mut(usize::from(self.magatama_count)) else { return false };
        *slot = id;
        self.magatama_count += 1;
        if (1..=ORDINARY_MAGATAMA).all(|m| self.owns_magatama(m)) {
            self.set_flag(ALL_MAGATAMA_FLAG);
        }
        // (None has a skill it gives at once.)
        if let Some(given) = self.magatama_given.get_mut(usize::from(id)) {
            *given = 0;
        }
        true
    }

    /// Wear magatama `id` (none owned, or already worn: nothing).
    pub fn wear_magatama(&mut self, id: i32) {
        if self.magatama_count == 0 || i32::from(self.magatama_worn) == id {
            return;
        }
        self.remove_magatama();
        self.magatama_worn = id as u8;
        self.magatama_stats(1);
        log::info!("magatama {id} worn");
    }

    /// Take off the worn magatama (none owned: nothing).
    pub fn remove_magatama(&mut self) {
        if self.magatama_count == 0 {
            return;
        }
        self.magatama_stats(-1);
        self.magatama_worn = 0;
        // Once more without it, as the original does.
        self.keep_shares();
    }

    /// The worn magatama's share comes to the hero's stats (1) or leaves them (-1).
    fn magatama_stats(&mut self, sign: i32) {
        let adds = crate::level_rules::magatama_adds(self);
        if let Some(hero) = self.party.first_mut() {
            for (s, a) in hero.stats.iter_mut().zip(adds) {
                *s = (i32::from(*s) + a * sign) as i8;
            }
        }
        if sign > 0 {
            self.keep_shares();
        }
    }

    /// The hero's most life and magic by the stats now, with as large a share of them left as before.
    fn keep_shares(&mut self) {
        let Some(hero) = self.party.first_mut() else { return };
        let (hp, mp) = crate::party::max_hp_mp(hero);
        let share = |now: u16, was: u16, most: u16| match was {
            0 => 0,
            _ => ((u32::from(most) * ((u32::from(now) << 10) / u32::from(was))) >> 10) as u16,
        };
        (hero.hp, hero.mp) = (share(hero.hp, hero.max_hp, hp), share(hero.mp, hero.max_mp, mp));
        (hero.max_hp, hero.max_mp) = (hp, mp);
    }

    /// Add `n` macca (or take them away), within what the party can carry.
    pub fn add_macca(&mut self, n: i32) {
        self.macca = (self.macca + n).clamp(0, MOST_MACCA);
    }

    /// The player walked `distance` under the moon: past each step it ages. The field flags of the spells that
    /// wore off with a new moon (0: none).
    pub fn moon_walked(&mut self, distance: f32) -> u32 {
        let m = &mut self.moon;
        if m.state & MOON_MOVES == 0 {
            return 0;
        }
        m.walked += distance;
        if m.walked <= MOON_STEP {
            return 0;
        }
        m.walked = 0.0;
        m.set_age((m.age + 1) % MOON_AGES);
        let mut ended = 0;
        if m.phase() == 0 {
            for (spell, flag) in SPELLS {
                if self.spells & spell != 0 {
                    self.spells &= !spell;
                    ended |= flag;
                }
            }
        }
        let m = &mut self.moon;
        m.treasure += 1;
        if m.treasure > MOON_TREASURE {
            m.treasure = 0;
        }
        if self.flag(DIGGING_ON) {
            if self.moon.digging < DIGGING_MOST {
                self.moon.digging += 1;
            }
            let digging = self.moon.digging;
            if digging == DIGGING_FLAG_AT {
                self.set_flag(DIGGING_FLAG);
            }
            if digging == DIGGING_ENDS[usize::from(self.flag(DIGGER_STRONG))] {
                self.set_flag(DIGGING_DONE);
            }
        } else if !self.flag(DIGGING_KEPT) {
            self.moon.digging = 0;
        }
        ended
    }

    /// Event flag `n` as stored.
    pub fn stored_flag(&self, n: i32) -> bool {
        let (word, bit) = flag_position(n);
        usize::try_from(word).ok().and_then(|w| self.event_flags.get(w)).is_some_and(|v| v >> bit & 1 != 0)
    }

    /// Event flag `n` as scripts read it: until the special flags are set some flags read fixed values.
    pub fn flag(&self, n: i32) -> bool {
        let special = self.event_flags[SPECIAL_WORD];
        if special & SPECIAL_STORED == 0 {
            if special & SPECIAL_GROUP_STORED == 0 {
                if (0x750..0x800).contains(&n) || matches!(n, 0x106 | 0x109 | 0x116 | 0x126) {
                    return false;
                }
                if n == 0x74F {
                    return true;
                }
            }
        } else if n == 0x74F {
            return false;
        }
        if (0x100..0x200).contains(&n) {
            // The original also tells the sound bundle manager about these flags; sound bundles are not
            // ported yet.
            log::debug!("event flag {n:#x}: sound bundle notification not ported");
        }
        self.stored_flag(n)
    }

    pub fn set_flag(&mut self, n: i32) {
        let (word, bit) = flag_position(n);
        if let Some(w) = usize::try_from(word).ok().and_then(|w| self.event_flags.get_mut(w)) {
            *w |= 1 << bit;
        }
        if n == 0x423 || n == 0x43E {
            log::info!("event flag {n:#x}: purchase bookkeeping is not ported yet");
        }
    }

    /// Set flag `n`, or clear it.
    pub fn put_flag(&mut self, n: i32, on: bool) {
        if on { self.set_flag(n) } else { self.clear_flag(n) }
    }

    pub fn clear_flag(&mut self, n: i32) {
        let (word, bit) = flag_position(n);
        if let Some(w) = usize::try_from(word).ok().and_then(|w| self.event_flags.get_mut(w)) {
            *w &= !(1 << bit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finished_game_leaves_some_things_to_the_next() {
        let mut g = GlobalWork { clears: 2, play_time: 99, macca: 5, ..GlobalWork::default() };
        g.rush_records[3] = [7, 8];
        for f in [0x8A3, 0xA2, 0xA2F, 0xA02, 0x100] {
            g.set_flag(f);
        }
        g.items[15] = 3;
        let mut next = g.clone();
        next.cleared = true;
        next.begin(Names::default());
        assert!([0x8A3, 0xA2, 0xA2F].iter().all(|&f| next.flag(f)));
        assert!(![0xA02, 0x100].iter().any(|&f| next.flag(f)));
        assert_eq!((next.clears, next.play_time, next.macca, next.items[15]), (2, 99, 0, 0));
        assert_eq!((next.rush_records[3], next.cleared), ([7, 8], false));
        g.begin(Names::default());
        assert!(!g.flag(0x8A3));
        assert_eq!((g.clears, g.play_time, g.rush_records[3]), (0, 0, [0, 0]));
    }

    #[test]
    fn strong_diggers_are_done_sooner() {
        for (strong, steps) in [(false, 0xA0), (true, 0x70)] {
            let mut g = GlobalWork::default();
            g.moon.state = MOON_MOVES;
            g.set_flag(DIGGING_ON);
            if strong {
                g.set_flag(DIGGER_STRONG);
            }
            let step = |g: &mut GlobalWork| g.moon_walked(MOON_STEP + 1.0);
            for _ in 1..steps {
                step(&mut g);
            }
            assert!(g.flag(DIGGING_FLAG) && !g.flag(DIGGING_DONE));
            step(&mut g);
            assert!(g.flag(DIGGING_DONE));
        }
    }

    #[test]
    fn a_magatama_changes_the_heros_stats_and_leaves_none_behind() {
        let hero = crate::global::Unit { flag: 7, level: 5, stats: [4, 3, 3, 4, 3, 3], ..Default::default() };
        let (hp, mp) = crate::party::max_hp_mp(&hero);
        let hero = crate::global::Unit { max_hp: hp, hp: hp / 2, max_mp: mp, mp, ..hero };
        let mut g = GlobalWork { party: vec![hero.clone()], ..GlobalWork::default() };
        assert!(g.add_magatama(1) && g.add_magatama(2));
        g.wear_magatama(1);
        // Strength 2, vitality 2, and so on; life keeps its share (a half).
        assert_eq!(g.party[0].stats, [6, 2, 4, 6, 4, 4]);
        assert_eq!((g.party[0].max_hp, g.party[0].hp, g.party[0].mp), (66, 33, g.party[0].max_mp));
        g.wear_magatama(2);
        g.remove_magatama();
        assert_eq!((g.party[0].stats, g.party[0].max_hp), (hero.stats, hero.max_hp));
    }

    #[test]
    fn the_moon_ages_with_steps_while_it_moves() {
        let mut g = GlobalWork::default();
        assert_eq!(g.moon_walked(5000.0), 0);
        g.moon.state = MOON_MOVES;
        assert_eq!(g.moon_walked(4500.0), 0);
        g.moon_walked(0.5);
        assert_eq!((g.moon.age, g.moon.walked, g.moon.treasure), (1, 0.0, 1));
        g.moon.set_age(15);
        g.moon.walked = 4600.0;
        g.spells = 5;
        // A new moon: Estoma and Liftoma wear off.
        assert_eq!(g.moon_walked(0.0), 8 | 2);
        assert_eq!(g.spells, 0);
        assert_eq!((g.moon.age, g.moon.phase()), (0, 0));
        g.moon.set_age(9);
        assert_eq!(g.moon.phase(), 7);
        g.moon.set_age(8);
        assert_eq!(g.moon.phase(), 8);
    }

    #[test]
    fn magatama_are_owned_once_and_worn_only_when_some_are_owned() {
        let mut g = GlobalWork::default();
        g.wear_magatama(1);
        assert_eq!(g.magatama_worn, 0);
        assert!(g.add_magatama(1));
        assert!(!g.add_magatama(1));
        g.wear_magatama(1);
        assert_eq!((g.magatama_count, g.magatama_worn), (1, 1));
        g.remove_magatama();
        assert_eq!(g.magatama_worn, 0);
        for m in 2..=24 {
            assert!(!g.stored_flag(ALL_MAGATAMA_FLAG));
            g.add_magatama(m);
        }
        assert!(g.stored_flag(ALL_MAGATAMA_FLAG));
    }

    #[test]
    fn flags_set_clear_and_special_reads() {
        let mut g = GlobalWork::default();
        assert!(!g.flag(18));
        g.set_flag(18);
        assert!(g.flag(18));
        assert_eq!(g.event_flags[0], 1 << 18);
        g.clear_flag(18);
        assert!(!g.flag(18));
        // Fixed reads until the special flags are set.
        g.set_flag(0x760);
        assert!(!g.flag(0x760));
        assert!(g.flag(0x74F));
        g.set_flag(0x74 * 32);
        assert!(g.flag(0x760));
        assert!(!g.flag(0x74F));
        g.set_flag(0x74 * 32 + 6);
        assert!(!g.flag(0x74F));
        g.set_flag(0x74F);
        assert!(!g.flag(0x74F));
        assert!(g.stored_flag(0x74F));
    }

    #[test]
    fn some_items_are_counted_apart() {
        let mut g = GlobalWork::default();
        g.add_item(0x8D, 2);
        assert!(g.items[0x8D] == 2 && g.item_owned(0x8D));
        g.add_item(0x8D, -1);
        assert!(g.items[0x8D] == 1 && g.item_owned(0x8D));
        g.add_item(0x8D, -1);
        assert!(g.items[0x8D] == 0 && !g.item_owned(0x8D));
        g.add_item(0x42, 1);
        assert!(g.owns_magatama(3) && g.items[0x42] == 0);
    }

    #[test]
    fn items_are_counted_or_flags() {
        let mut g = GlobalWork::default();
        g.add_item(15, 98);
        g.add_item(15, 5);
        assert_eq!(g.items[15], 99);
        g.add_item(0x80, 1);
        assert!(g.stored_flag(0x3E0));
    }
}
