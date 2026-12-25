//! What scripts switch on and off in each area of each field, kept in the save: models hidden, their animation
//! stopped, collision off, effect groups hidden or stopped (and the animation each plays), people away, and moving
//! pieces left at their path's end. Each holds a bit per block (0 to 15) of an area.

/// Fields and areas with room in the save, and the bytes of one area's state.
pub const FIELDS: usize = 40;
pub const AREAS: usize = 32;
pub const BLOCK_BYTES: usize = 30;
/// Blocks of an area, and effect groups with an animation number.
pub const BLOCKS: i32 = 16;
const GROUPS: usize = 16;
/// Fields without state (their rooms serve fields 40 to 45), and the first field past the state.
const NO_STATE: [i32; 6] = [2, 5, 7, 9, 10, 30];
const LAST_FIELD: i32 = 600;
/// Fields 40 to 45 use the rooms of fields without state.
const HIGH_FIELDS: i32 = 40;
const HIGH_ROOMS: [usize; 6] = [2, 5, 7, 9, 10, 30];
/// An effect group with no animation number.
const NO_ANIMATION: u8 = 0xFF;

/// The bits kept per area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    ModelOff,
    AnimationOff,
    CollisionOff,
    EffectOff,
    EffectAnimationOff,
    PersonOff,
    AtPathEnd,
}

/// One area's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    pub bits: [u16; 7],
    pub effect_animation: [u8; GROUPS],
}

impl Default for Block {
    fn default() -> Self {
        Self { bits: [0; 7], effect_animation: [NO_ANIMATION; GROUPS] }
    }
}

impl Block {
    /// The state as the save keeps it (little-endian words; the animation numbers after the fifth).
    pub fn parse(d: &[u8]) -> Self {
        let word = |o: usize| u16::from_le_bytes([d[o], d[o + 1]]);
        let mut b = Self::default();
        for (i, o) in [0, 2, 4, 6, 8, 26, 28].into_iter().enumerate() {
            b.bits[i] = word(o);
        }
        b.effect_animation.copy_from_slice(&d[10..10 + GROUPS]);
        b
    }

    /// Write the state as [`Block::parse`] reads it.
    pub fn write(&self, d: &mut [u8]) {
        for (i, o) in [0, 2, 4, 6, 8, 26, 28].into_iter().enumerate() {
            d[o..o + 2].copy_from_slice(&self.bits[i].to_le_bytes());
        }
        d[10..10 + GROUPS].copy_from_slice(&self.effect_animation);
    }
}

/// Every field's and area's state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blocks(pub Vec<Block>);

impl Default for Blocks {
    fn default() -> Self {
        Self(vec![Block::default(); FIELDS * AREAS])
    }
}

/// The room of `field`'s state while the player is in `current` (None: the field keeps none).
fn room(current: i32, field: i32) -> Option<usize> {
    if NO_STATE.contains(&field) || !(0..LAST_FIELD).contains(&field) {
        return None;
    }
    if current < HIGH_FIELDS {
        return Some((field % 100) as usize);
    }
    Some(high_room(field))
}

/// The room of a field when the player is in fields 40 and up.
fn high_room(field: i32) -> usize {
    if field < HIGH_FIELDS {
        return (field % 100) as usize;
    }
    usize::try_from(field - HIGH_FIELDS).ok().and_then(|i| HIGH_ROOMS.get(i)).copied().unwrap_or(0)
}

impl Blocks {
    fn block(&mut self, current: i32, field: i32, area: i32) -> Option<&mut Block> {
        let r = room(current, field)?;
        let a = usize::try_from(area).ok().filter(|&a| a < AREAS)?;
        self.0.get_mut(r * AREAS + a)
    }

    /// Set or clear bit `n` of `kind` for an area (`current`: the field the player is in).
    pub fn set(&mut self, current: i32, (field, area): (i32, i32), kind: Kind, n: i32, on: bool) {
        if let Some(b) = self.block(current, field, area) {
            let bit = 1u16 << (n & 0xF);
            let v = &mut b.bits[kind as usize];
            *v = if on { *v | bit } else { *v & !bit };
        }
    }

    pub fn get(&mut self, current: i32, (field, area): (i32, i32), kind: Kind, n: i32) -> bool {
        self.block(current, field, area)
            .is_some_and(|b| u32::from(b.bits[kind as usize]) >> (n & 0x1F) & 1 != 0)
    }

    /// Set the animation number of effect group `group`.
    pub fn set_effect_animation(&mut self, current: i32, (field, area): (i32, i32), group: i32, n: i32) {
        if let Some(b) = self.block(current, field, area)
            && let Some(v) = usize::try_from(group).ok().and_then(|g| b.effect_animation.get_mut(g))
        {
            *v = n as u8;
        }
    }

    /// The animation number of effect group `group` (-1: none).
    pub fn effect_animation(&mut self, current: i32, (field, area): (i32, i32), group: i32) -> i32 {
        let b = self.block(current, field, area);
        match b.and_then(|b| usize::try_from(group).ok().and_then(|g| b.effect_animation.get(g)).copied()) {
            Some(n) if n != NO_ANIMATION => i32::from(n),
            _ => -1,
        }
    }
}

/// The block a field model belongs to: the two digits that end a name with "hoji" in it (`md_hoji_02`: 2), else 0.
pub fn block_of(name: &str) -> i32 {
    let b = name.as_bytes();
    if !name.contains("hoji") || b.len() < 4 {
        return 0;
    }
    let (c1, c2) = (i32::from(b[b.len() - 2]), i32::from(b[b.len() - 1]));
    c2 + (c1 + (c1 - 0x42) * 4) * 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_give_their_two_digits() {
        assert_eq!(block_of("md_hoji_02"), 2);
        assert_eq!(block_of("md_hoji_12"), 12);
        assert_eq!(block_of("md_01all_01"), 0);
    }

    #[test]
    fn fields_without_state_keep_nothing_and_lend_their_rooms() {
        let mut b = Blocks::default();
        b.set(11, (11, 1), Kind::ModelOff, 2, true);
        assert!(b.get(11, (11, 1), Kind::ModelOff, 2));
        assert!(!b.get(11, (11, 1), Kind::ModelOff, 3));
        b.set(11, (5, 1), Kind::ModelOff, 2, true);
        assert!(!b.get(11, (5, 1), Kind::ModelOff, 2));
        // From field 41 on, field 41's state lives in field 5's room.
        b.set(41, (41, 1), Kind::PersonOff, 0, true);
        assert!(b.0[5 * AREAS + 1].bits[Kind::PersonOff as usize] & 1 != 0);
        assert_eq!(b.effect_animation(11, (11, 1), 3), -1);
        b.set_effect_animation(11, (11, 1), 3, 4);
        assert_eq!(b.effect_animation(11, (11, 1), 3), 4);
    }
}
