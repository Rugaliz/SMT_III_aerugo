//! What the automap has uncovered, kept in the save: a bit per block of each area of each field. Walking onto a
//! floor that names a block uncovers it; scripts uncover and cover blocks. Blocks 1 to 32 and 33 to 64 are kept apart
//! (the second set came with a later save version).

/// Areas per field, and the fields kept: 10 to 39, 40 to 47, and 60 and 61.
pub const AREAS: usize = 32;
pub const MAIN_FIELDS: usize = 30;
pub const HIGH_FIELDS: usize = 8;
pub const EXTRA_FIELDS: usize = 2;
/// Field banks below this have no automap.
const FIRST_FIELD: i32 = 10;
const HIGH_FIRST: i32 = 40;
const EXTRA_FIRST: i32 = 60;
/// Bits per word of blocks.
const BLOCKS_PER_SET: u32 = 32;

/// One set of blocks: per field, per area, a bit per block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blocks {
    pub main: Vec<[u32; AREAS]>,
    pub high: Vec<[u32; AREAS]>,
    pub extra: Vec<[u32; AREAS]>,
}

impl Default for Blocks {
    fn default() -> Self {
        Self {
            main: vec![[0; AREAS]; MAIN_FIELDS],
            high: vec![[0; AREAS]; HIGH_FIELDS],
            extra: vec![[0; AREAS]; EXTRA_FIELDS],
        }
    }
}

impl Blocks {
    /// The fields `field` (by its bank: the number past the hundreds) is kept with, and its place among them.
    fn kept(&self, field: i32) -> Option<(&[[u32; AREAS]], usize)> {
        let f = field % 100;
        let (bank, first) = match f - FIRST_FIELD {
            0..30 => (&self.main, FIRST_FIELD),
            30..40 => (&self.high, HIGH_FIRST),
            50 | 51 => (&self.extra, EXTRA_FIRST),
            _ => return None,
        };
        Some((bank, usize::try_from(f - first).ok()?))
    }

    fn areas(&mut self, field: i32) -> Option<&mut [u32; AREAS]> {
        let f = field % 100;
        let index = |first: i32| usize::try_from(f - first).ok();
        match f - FIRST_FIELD {
            0..30 => index(FIRST_FIELD).and_then(|i| self.main.get_mut(i)),
            30..40 => index(HIGH_FIRST).and_then(|i| self.high.get_mut(i)),
            50 | 51 => index(EXTRA_FIRST).and_then(|i| self.extra.get_mut(i)),
            _ => None,
        }
    }
}

/// Both sets of blocks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AutoMap {
    pub low: Blocks,
    pub high: Blocks,
}

impl AutoMap {
    /// Uncover (or cover) block `block` (from 1) of area `area` (from 1) of `field`. Fields and areas not kept are
    /// left alone (the original fails on areas past its own).
    pub fn set(&mut self, field: i32, area: i32, block: i32, on: bool) {
        let n = (block as u32).wrapping_sub(1);
        let set = if n < BLOCKS_PER_SET { &mut self.low } else { &mut self.high };
        let Some(areas) = set.areas(field) else {
            if (field % 100) >= FIRST_FIELD {
                log::warn!("automap of field {field}: not kept");
            }
            return;
        };
        let Some(w) = usize::try_from(area - 1).ok().and_then(|a| areas.get_mut(a)) else {
            log::warn!("automap of field {field}: no area {area}");
            return;
        };
        let bit = 1u32 << (n & (BLOCKS_PER_SET - 1));
        *w = if on { *w | bit } else { *w & !bit };
    }

    /// How many blocks are uncovered in all.
    pub fn uncovered(&self) -> u32 {
        [&self.low, &self.high]
            .iter()
            .flat_map(|b| b.main.iter().chain(&b.high).chain(&b.extra))
            .flat_map(|areas| areas.iter())
            .map(|w| w.count_ones())
            .sum()
    }

    pub fn get(&self, field: i32, area: i32, block: i32) -> bool {
        let n = (block as u32).wrapping_sub(1);
        let set = if n < BLOCKS_PER_SET { &self.low } else { &self.high };
        let w = set
            .kept(field)
            .and_then(|(bank, i)| usize::try_from(area - 1).ok().and_then(|a| bank.get(i)?.get(a)).copied());
        w.is_some_and(|w| w >> (n & (BLOCKS_PER_SET - 1)) & 1 != 0)
    }
}

/// Fields whose blocks show in other areas too: walking area (from 0) `from` uncovers the block also in area (from 1)
/// `to`.
const LINKED_AREAS: [(i32, &[(i32, i32)]); 2] = [
    (
        0x19,
        &[
            (0, 0x11),
            (0x10, 1),
            (1, 0x12),
            (0x11, 2),
            (2, 0x13),
            (0x12, 3),
            (3, 0x14),
            (0x13, 4),
            (4, 0x15),
            (0x14, 5),
        ],
    ),
    (0x22, &[(1, 3), (2, 2)]),
];

/// A door uncovers block `block` in area `area` (from 1) of `field`: the room it leads to.
pub fn door_uncovers(map: &mut AutoMap, field: i32, area: i32, block: i32) {
    if (1..=32).contains(&block) && field % 100 >= FIRST_FIELD {
        map.set(field, area, block, true);
    }
}

/// Walking onto a floor that names block `block` in area `area` (from 1) of `field` (whose bank is past the
/// overview's) uncovers it, and in some fields the same block of a linked area.
pub fn walked_onto(map: &mut AutoMap, field: i32, area: i32, block: i32) {
    if block < 1 || field % 100 < FIRST_FIELD {
        return;
    }
    if !map.get(field, area, block) {
        log::debug!("automap: field {field} area {area} block {block} uncovered");
    }
    map.set(field, area, block, true);
    if let Some((_, links)) = LINKED_AREAS.iter().find(|l| l.0 == field) {
        for &(_, to) in links.iter().filter(|l| l.0 == area - 1) {
            map.set(field, to, block, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_are_kept_per_field_area_and_set() {
        let mut m = AutoMap::default();
        m.set(15, 1, 3, true);
        assert!(m.get(15, 1, 3) && !m.get(15, 1, 4) && !m.get(15, 2, 3));
        assert_eq!(m.low.main[5][0], 4);
        // Blocks past 32 go to the second set.
        m.set(42, 2, 33, true);
        assert_eq!(m.high.high[2][1], 1);
        m.set(61, 1, 1, true);
        assert_eq!(m.low.extra[1][0], 1);
        m.set(15, 1, 3, false);
        assert!(!m.get(15, 1, 3));
        // The overview and banks not kept are left alone.
        m.set(5, 1, 1, true);
        m.set(50, 1, 1, true);
        assert_eq!(m, {
            let mut e = AutoMap::default();
            e.high.high[2][1] = 1;
            e.low.extra[1][0] = 1;
            e
        });
    }

    #[test]
    fn doors_uncover_the_room_they_lead_to() {
        let mut m = AutoMap::default();
        door_uncovers(&mut m, 17, 3, 10);
        assert!(m.get(17, 3, 10));
        // (No room named, or the overview.)
        door_uncovers(&mut m, 17, 3, 0);
        door_uncovers(&mut m, 2, 1, 4);
        assert_eq!(m.uncovered(), 1);
    }

    #[test]
    fn some_fields_uncover_linked_areas() {
        let mut m = AutoMap::default();
        walked_onto(&mut m, 0x19, 1, 4);
        assert!(m.get(0x19, 1, 4) && m.get(0x19, 0x11, 4));
        walked_onto(&mut m, 0x22, 3, 2);
        assert!(m.get(0x22, 3, 2) && m.get(0x22, 2, 2));
        walked_onto(&mut m, 15, 1, 0);
        assert!(!m.get(15, 1, 0));
    }
}
