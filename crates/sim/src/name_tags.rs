//! The message ids of demons', skills' and races' names. A few have two names, one for each edition of the game
//! (a guest demon and his skills); an event flag picks the edition.

/// The flag that picks the plain names over the other edition's.
pub const EDITION_FLAG: i32 = 0xE80;

/// Demons numbered apart (for the other edition), and the demon each stands for.
const OTHER_DEMONS: [(i32, i32); 28] = [
    (0x170, 0x28),
    (0x171, 0x2A),
    (0x172, 0xB2),
    (0x173, 0x88),
    (0x174, 0x5E),
    (0x175, 0x81),
    (0x176, 0x67),
    (0x177, 0x31),
    (0x178, 0x7C),
    (0x179, 0x5F),
    (0x17A, 0x14),
    (0x17B, 0x1D),
    (0x17C, 0x46),
    (0x17D, 0x45),
    (0x180, 0x29),
    (0x181, 0x2B),
    (0x182, 0x84),
    (0x183, 0x89),
    (0x184, 0x76),
    (0x185, 0x7D),
    (0x186, 0x78),
    (0x187, 0x77),
    (0x188, 0x6C),
    (0x189, 0x7A),
    (0x18A, 0x75),
    (0x18B, 0x1D),
    (0x18C, 0x51),
    (0x18D, 0x72),
];
/// Demons with names (by number), and those named for the other edition while the flag is clear.
const DEMONS: i32 = 385;
const TWO_NAMED_DEMONS: [i32; 4] = [0xC0, 0x153, 0x154, 0x155];
/// Skills named for the other edition while the flag is clear.
const TWO_NAMED_SKILLS: [i32; 10] = [0x106, 0x107, 0x108, 0x10A, 0x10B, 0x10C, 0x10D, 0x112, 0x168, 0x169];
/// The race named for the other edition while the flag is clear (its own id), else as another race.
const TWO_NAMED_RACE: (i32, i32) = (0x28, 38);

/// The demon a number stands for.
pub fn demon(n: i32) -> i32 {
    OTHER_DEMONS.iter().find(|d| d.0 == n).map_or(n, |d| d.1)
}

/// The id of demon `n`'s name (`plain`: the edition flag is set); None past the names.
pub fn demon_tag(n: i32, plain: bool) -> Option<String> {
    let n = demon(n);
    if !(0..DEMONS).contains(&n) {
        return None;
    }
    let other = TWO_NAMED_DEMONS.contains(&n) && !plain;
    Some(format!("<DEVIL{}_L{n:04}>", if other { "MC" } else { "" }))
}

pub fn skill_tag(n: i32, plain: bool) -> String {
    if !plain && TWO_NAMED_SKILLS.contains(&n) {
        return format!("SKILLMC_L{n:04}");
    }
    format!("<SKILL_L{n:04}>")
}

pub fn race_tag(n: i32, plain: bool) -> String {
    match n {
        n if n == TWO_NAMED_RACE.0 && !plain => format!("<RACEMC_L{n:04}>"),
        n if n == TWO_NAMED_RACE.0 => format!("<RACE_L{:04}>", TWO_NAMED_RACE.1),
        n => format!("<RACE_L{n:04}>"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_edition_flag() {
        assert_eq!(demon_tag(1, false).as_deref(), Some("<DEVIL_L0001>"));
        assert_eq!(demon_tag(0xC0, false).as_deref(), Some("<DEVILMC_L0192>"));
        assert_eq!(demon_tag(0xC0, true).as_deref(), Some("<DEVIL_L0192>"));
        // Numbered apart: the demon it stands for.
        assert_eq!(demon_tag(0x170, true).as_deref(), Some("<DEVIL_L0040>"));
        assert_eq!(demon_tag(400, true), None);
        assert_eq!(skill_tag(0x106, false), "SKILLMC_L0262");
        assert_eq!(skill_tag(0x106, true), "<SKILL_L0262>");
        assert_eq!(race_tag(0x28, false), "<RACEMC_L0040>");
        assert_eq!(race_tag(0x28, true), "<RACE_L0038>");
        assert_eq!(race_tag(3, false), "<RACE_L0003>");
    }
}
