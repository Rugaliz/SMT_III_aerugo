//! Which music a field plays and the numbers of its sounds.

use crate::global::GlobalWork;

/// Fields with music and sounds of their own (from 0).
pub const MUSIC_FIELDS: i32 = 0x46;
/// The sound bank of each field (the high half of its sounds' numbers).
pub const SOUND_BANKS: [u8; 62] = [
    0x47, 0x40, 0x41, 0x41, 0x41, 0x41, 0x41, 0x42, 0x41, 0x41, 0x47, 0x43, 0x44, 0x45, 0x46, 0x47, 0x49,
    0x48, 0x4a, 0x4b, 0x4c, 0x4d, 0x4e, 0x4f, 0x50, 0x51, 0x52, 0x53, 0x4a, 0x54, 0x4a, 0x57, 0x58, 0x59,
    0x5a, 0x5b, 0x5c, 0x5d, 0x5e, 0x5f, 0x68, 0x69, 0x6a, 0x6b, 0x6c, 0x6d, 0x47, 0x47, 0x47, 0x47, 0x60,
    0x61, 0x62, 0x63, 0x64, 0x65, 0x66, 0x60, 0x60, 0x60, 0x70, 0x71,
];
/// Banks some music and sounds borrow (by their place in [`SOUND_BANKS`]).
const BANK_SPECIAL_A: usize = 0x32;
const BANK_SPECIAL_B: usize = 0x33;
const BANK_SPECIAL_C: usize = 0x34;
const BANK_SPECIAL_D: usize = 0x35;
const BANK_SPECIAL_E: usize = 0x36;
const BANK_SPECIAL_F: usize = 0x38;
const BANK_AREAS: usize = 0x37;
/// Music numbers from here on are special.
const SPECIAL_MUSIC: i32 = 0x80;
/// Two special pieces are named; two have fixed numbers.
const NAMED_MUSIC: [(i32, &str); 2] = [(0x8A, "F060_01"), (0x8B, "F061_01")];
const FIXED_MUSIC: [(i32, i32); 2] = [(0x8C, 0x6E_0000), (0x8D, 0x6E_0001)];
/// Field 14 plays its second piece once this flag is set.
const SECOND_PIECE: (i32, i32) = (14, 5);
/// Field 20: a place without its own music, and areas (from 0) taking music and sounds from another bank (always, as a
/// bit mask of areas below 25, or with a flag).
const SILENT_PLACE: (i32, i32) = (20, 2);
const BORROWING_FIELD: i32 = 20;
const BORROWING_AREAS: u32 = 0x100_E120;
const BORROWING_AREA_LIMIT: i32 = 25;
const BORROWING_WITH_FLAG: (i32, i32) = (12, 0x16);
/// Field 35 area 9 plays another piece with two flags set and a third clear, unless coming from fields 5 or 35.
const OTHER_PIECE: (i32, i32, [i32; 2], i32, [i32; 2]) = (35, 9, [0x44, 0x57], 0x3F, [5, 0x23]);
/// Field 20's areas whose sounds come from the other bank (always, and the one with the flag).
const BORROWING_SOUND_AREAS: [i32; 6] = [5, 8, 0x0D, 0x0E, 0x0F, 0x18];
/// The field with a crossfade between two pieces on suspending (not ported).
const CROSSFADE_FIELD: i32 = 43;
/// Sounds with fixed numbers, and sounds all fields share (by their low half): played from the shared bank.
const FIXED_SOUNDS: [(i32, i32); 4] =
    [(0x80, 0x66_0060), (0x81, 0x66_0061), (0x82, 0x66_0064), (0x83, 0x6E_0001)];
const SHARED_SOUNDS: [i32; 16] =
    [0x20, 0x21, 0x22, 0x23, 0x24, 0x26, 0x27, 0x29, 0x2A, 0x2B, 0x2D, 0x37, 0x38, 0x39, 0x124, 0x137];
const SHARED_BANK: i32 = 0x40_0000;
/// Field 35 plays two shared sounds as others; the overview plays one shared sound as another.
const OTHER_SHARED: (i32, [i32; 2], i32) = (0x23, [0x24, 0x37], 0x100);
const OVERVIEW_SOUND: (i32, i32) = (0x22, 0x40_0040);
const OVERVIEW_FIELDS: i32 = 10;
/// Sounds start from this number.
const FIRST_SOUND: i32 = 0x10;
/// Motion sounds: bank from this, and the one without a number.
const MOTION_BANK: i32 = 0x900;
const MOTION_DEFAULT: i32 = 0x901_0000;

/// Fields whose areas each have their music: (field, flag choosing the second list, music by area (from 0) without and
/// with the flag).
const AREA_MUSIC: [(i32, i32, [u8; 32], [u8; 32]); 9] = [
    (
        32,
        0x0,
        [0, 1, 1, 1, 0, 1, 1, 0, 1, 1, 0, 1, 1, 0, 2, 2, 2, 2, 2, 2, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    ),
    (
        34,
        0x6a7,
        [0, 1, 4, 4, 2, 2, 2, 2, 2, 3, 2, 0, 2, 2, 2, 2, 2, 2, 2, 0, 0, 2, 2, 3, 3, 2, 0, 0, 0, 0, 0, 0],
        [0, 1, 4, 4, 2, 2, 2, 2, 2, 3, 2, 0, 3, 3, 3, 3, 3, 3, 3, 0, 0, 2, 2, 3, 3, 2, 0, 0, 0, 0, 0, 0],
    ),
    (
        36,
        0x0,
        [0, 3, 3, 3, 3, 3, 3, 3, 0, 0, 0, 0, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    ),
    (
        37,
        0x0,
        [0, 1, 0, 0, 1, 1, 1, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 5, 0, 0, 0, 0],
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    ),
    (
        41,
        0x0,
        [0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2, 1, 1, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    ),
    (
        42,
        0x0,
        [0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2, 1, 1, 1],
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    ),
    (
        43,
        0x0,
        [0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    ),
    (
        44,
        0x0,
        [0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2, 1, 1, 1, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    ),
    (
        45,
        0x0,
        [0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2, 1, 1, 1, 1, 1, 1, 1, 1],
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    ),
];

/// The base number of bank `i` of [`SOUND_BANKS`].
fn bank(i: usize) -> i32 {
    SOUND_BANKS.get(i).map_or(0, |&b| i32::from(b) << 16)
}

/// A special music number's piece: its number, or a name to look up (`None` for numbers below the special ones).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Special {
    Number(i32),
    Named(&'static str),
}

pub fn special_music(id: i32) -> Option<Special> {
    let b = |i: usize, n: i32| Some(Special::Number(bank(i) + n));
    match id {
        0x80 => b(BANK_SPECIAL_A, 1),
        0x81 => b(BANK_SPECIAL_B, 1),
        0x82 => b(BANK_SPECIAL_C, 1),
        0x83 => b(BANK_SPECIAL_B, 2),
        0x84 => b(BANK_SPECIAL_D, 1),
        0x85 => b(BANK_SPECIAL_D, 2),
        0x86 => b(BANK_SPECIAL_E, 1),
        0x87 => b(BANK_SPECIAL_F, 1),
        0x88 => b(BANK_SPECIAL_F, 2),
        0x89 => b(BANK_SPECIAL_F, 3),
        _ => NAMED_MUSIC
            .iter()
            .find(|m| m.0 == id)
            .map(|m| Special::Named(m.1))
            .or_else(|| FIXED_MUSIC.iter().find(|m| m.0 == id).map(|m| Special::Number(m.1)))
            .or_else(|| (id >= SPECIAL_MUSIC).then_some(Special::Number(-1))),
    }
}

/// What a field plays: the music number (or what the special number gives), the music id kept, and the base of its
/// sounds. `None`: the place plays nothing new.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub music: Option<Special>,
    pub kept: i32,
    pub sounds: Option<i32>,
}

/// The music of `field`, area `area` (from 0), for music id `id`, coming from field `old`.
pub fn choose(g: &GlobalWork, field: i32, area: i32, old: i32, id: i32) -> Option<Choice> {
    choose_for(g, field, area, old, id, false)
}

/// As [`choose`], for the music that goes on after a battle: the silent place and the other piece are not
/// considered.
pub fn choose_resumed(g: &GlobalWork, field: i32, area: i32, old: i32, id: i32) -> Option<Choice> {
    choose_for(g, field, area, old, id, true)
}

fn choose_for(g: &GlobalWork, field: i32, area: i32, old: i32, id: i32, resume: bool) -> Option<Choice> {
    if (field, area) == SILENT_PLACE && !resume {
        return None;
    }
    let mut music = special_music(id);
    let mut kept = id;
    if !(0..MUSIC_FIELDS).contains(&field) {
        return Some(Choice { music, kept, sounds: None });
    }
    let fb = bank(field as usize);
    let (mut number, mut sounds) = (fb + id, fb);
    if field == SECOND_PIECE.0 {
        if g.flag(SECOND_PIECE.1) {
            (kept, number) = (1, fb + 1);
        }
    } else if field == BORROWING_FIELD {
        let masked = (0..BORROWING_AREA_LIMIT).contains(&area) && BORROWING_AREAS >> area & 1 != 0;
        if masked || (area == BORROWING_WITH_FLAG.0 && g.flag(BORROWING_WITH_FLAG.1)) {
            sounds = bank(BANK_AREAS);
            number = sounds + kept;
        }
    } else if !resume {
        let (f, a, set, clear, from) = OTHER_PIECE;
        if field == f && area == a && set.iter().all(|&n| g.flag(n)) && !g.flag(clear) && !from.contains(&old)
        {
            music = Some(Special::Number(bank(BANK_SPECIAL_B) + 1));
        }
    }
    if let Some(row) = AREA_MUSIC.iter().find(|r| r.0 == field) {
        let list = if g.flag(row.1) { &row.3 } else { &row.2 };
        kept = usize::try_from(area).ok().and_then(|a| list.get(a)).map_or(0, |&v| i32::from(v));
        sounds = fb;
        number = fb + kept;
        if field == CROSSFADE_FIELD {
            log::warn!("field {field}: the crossfade of its music on suspending is not ported");
        }
    }
    Some(Choice { music: Some(music.unwrap_or(Special::Number(number))), kept, sounds: Some(sounds) })
}

/// The id field sound `n` plays with (`sounds`: the base of the field's sounds), as the sound manager gets it:
/// `(true, id)` for an id, `(false, number)` for a number to look up. `None`: nothing plays.
pub fn sound(field: i32, area: i32, sounds: i32, n: i32, g: &GlobalWork) -> Option<(bool, i32)> {
    if !(0..MUSIC_FIELDS).contains(&field) || n < FIRST_SOUND {
        return None;
    }
    let mut id = match FIXED_SOUNDS.iter().find(|s| s.0 == n) {
        Some(s) => s.1,
        None => {
            let borrows = field == BORROWING_FIELD
                && (BORROWING_SOUND_AREAS.contains(&area)
                    || (area == BORROWING_WITH_FLAG.0 && g.flag(BORROWING_WITH_FLAG.1)));
            (if borrows { bank(BANK_AREAS) } else { sounds }) + n
        }
    };
    let (f, low, mark) = OTHER_SHARED;
    if field == f && low.contains(&(id & 0xFFFF)) {
        id |= mark;
    }
    let low = id & 0xFFFF;
    if SHARED_SOUNDS.contains(&low) {
        if field < OVERVIEW_FIELDS && low == OVERVIEW_SOUND.0 {
            return Some((true, OVERVIEW_SOUND.1));
        }
        return Some((true, low + SHARED_BANK));
    }
    Some((false, id))
}

/// Sounds stopped by fixed numbers.
const FIXED_STOPS: [(i32, i32); 3] = [(0x100, 0x66_0060), (0x101, 0x66_0061), (0x102, 0x66_0064)];

/// The id or number (as for [`sound`]) stopping field sound `n`.
pub fn stop(field: i32, area: i32, sounds: i32, n: i32, g: &GlobalWork) -> Option<(bool, i32)> {
    if !(0..MUSIC_FIELDS).contains(&field) {
        return None;
    }
    let id = match FIXED_STOPS.iter().find(|s| s.0 == n) {
        Some(s) => s.1,
        None => {
            let borrows = field == BORROWING_FIELD
                && (BORROWING_SOUND_AREAS.contains(&area)
                    || (area == BORROWING_WITH_FLAG.0 && g.flag(BORROWING_WITH_FLAG.1)));
            (if borrows { bank(BANK_AREAS) } else { sounds }) + n
        }
    };
    let low = id & 0xFFFF;
    // (Stopping uses the shared bank for all of them but the two field 35 changes.)
    if SHARED_SOUNDS[..14].contains(&low) {
        return Some((true, low + SHARED_BANK));
    }
    Some((false, id))
}

/// The id of motion sound `n`, `sub`.
pub fn motion_sound(n: i32, sub: i32) -> i32 {
    if n == 0 { MOTION_DEFAULT } else { ((n + MOTION_BANK) << 16) + sub }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_choose_their_music() {
        let mut g = GlobalWork::default();
        let c = choose(&g, 15, 0, 14, 1).unwrap();
        assert_eq!((c.music, c.kept, c.sounds), (Some(Special::Number(0x47_0001)), 1, Some(0x47_0000)));
        g.set_flag(5);
        let c = choose(&g, 14, 0, 11, 2).unwrap();
        assert_eq!((c.music, c.kept), (Some(Special::Number(0x46_0001)), 1));
        // Field 32 area 1 (from 0) has its own piece.
        let c = choose(&g, 32, 1, 31, 1).unwrap();
        assert_eq!((c.music, c.kept), (Some(Special::Number(0x58_0001)), 1));
        assert_eq!(choose(&g, 15, 0, 14, 0x8C).unwrap().music, Some(Special::Number(0x6E_0000)));
        assert!(choose(&g, 20, 2, 19, 1).is_none());
    }

    #[test]
    fn shared_sounds_come_from_the_shared_bank() {
        let g = GlobalWork::default();
        assert_eq!(sound(15, 0, 0x47_0000, 0x20, &g), Some((true, 0x40_0020)));
        assert_eq!(sound(3, 0, 0x41_0000, 0x22, &g), Some((true, 0x40_0040)));
        assert_eq!(sound(15, 0, 0x47_0000, 0x40, &g), Some((false, 0x47_0040)));
        assert_eq!(sound(15, 0, 0x47_0000, 0x0F, &g), None);
        assert_eq!(stop(15, 0, 0x47_0000, 0x100, &g), Some((false, 0x66_0060)));
        assert_eq!(motion_sound(0, 3), 0x901_0000);
        assert_eq!(motion_sound(2, 3), 0x902_0003);
    }
}
