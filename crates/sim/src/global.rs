//! The game's global work: script variables, event flags and names.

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
}

/// Room for owned magatama.
pub const MAGATAMA: usize = 64;
/// The ordinary magatama are numbered from 1 to this; owning all of them sets [`ALL_MAGATAMA_FLAG`].
const ORDINARY_MAGATAMA: u8 = 24;
const ALL_MAGATAMA_FLAG: i32 = 0x860;

/// Number of kinds of items.
pub const ITEMS: usize = 256;
/// Items numbered below this are counted; the others are flags from [`ITEM_FLAGS`] on.
const COUNTED_ITEMS: i32 = 0x70;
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
    /// Give the party `n` of item `id` (or take them, when negative).
    pub fn add_item(&mut self, id: i32, n: i32) {
        match usize::try_from(id).ok().and_then(|i| self.items.get_mut(i)) {
            Some(have) if id < COUNTED_ITEMS => *have = (i32::from(*have) + n).clamp(0, MOST) as u8,
            _ => self.set_flag(ITEM_FLAGS + id),
        }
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
        log::info!(
            "magatama {id}: skill counters, default skills and the collection record are not ported yet"
        );
        true
    }

    /// Wear magatama `id` (none owned, or already worn: nothing).
    pub fn wear_magatama(&mut self, id: i32) {
        if self.magatama_count == 0 || i32::from(self.magatama_worn) == id {
            return;
        }
        self.magatama_worn = id as u8;
        log::info!("magatama {id} worn: stat changes are not ported yet");
    }

    /// Take off the worn magatama (none owned: nothing).
    pub fn remove_magatama(&mut self) {
        if self.magatama_count == 0 {
            return;
        }
        self.magatama_worn = 0;
        log::info!("magatama taken off: stat changes are not ported yet");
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
    fn items_are_counted_or_flags() {
        let mut g = GlobalWork::default();
        g.add_item(15, 98);
        g.add_item(15, 5);
        assert_eq!(g.items[15], 99);
        g.add_item(0x80, 1);
        assert!(g.stored_flag(0x3E0));
    }
}
