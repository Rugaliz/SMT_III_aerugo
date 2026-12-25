//! What is traded for gems. Generated; do not edit.

/// An item and the gems it takes: each with how many.
pub type ItemTrade = (u16, &'static [(u16, i32)]);

/// A demon and the gems it takes. With `own`, its level, stats and skills are these and not its kind's.
#[derive(Clone, Copy, Debug)]
pub struct DemonTrade {
    pub id: u16,
    pub own: bool,
    pub level: u8,
    pub stats: [i8; 6],
    pub skills: &'static [u16],
    pub gems: &'static [(u16, i32)],
}

#[rustfmt::skip]
pub static ITEMS: [ItemTrade; 25] = [
    (0, &[]),
    (5, &[(111, 3)]),
    (7, &[(98, 2)]),
    (8, &[(96, 1)]),
    (9, &[(103, 1)]),
    (14, &[(97, 1)]),
    (27, &[(100, 1)]),
    (28, &[(100, 2)]),
    (32, &[(99, 1), (110, 1)]),
    (34, &[(102, 1), (108, 1)]),
    (35, &[(102, 1), (105, 1)]),
    (36, &[(106, 1), (110, 1)]),
    (37, &[(106, 1), (111, 1)]),
    (52, &[(106, 1), (105, 1)]),
    (53, &[(110, 1), (105, 1)]),
    (56, &[(108, 1), (111, 1)]),
    (0, &[]),
    (0, &[]),
    (0, &[]),
    (0, &[]),
    (0, &[]),
    (0, &[]),
    (0, &[]),
    (0, &[]),
    (0, &[]),
];

/// The items on offer.
#[rustfmt::skip]
pub static OFFERED: &[u8] = &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];

/// The elementals.
#[rustfmt::skip]
pub static SPIRITS: [DemonTrade; 21] = [
    DemonTrade { id: 0, own: false, level: 99, stats: [40, 40, 40, 40, 40, 40], skills: &[], gems: &[] },
    DemonTrade { id: 36, own: false, level: 20, stats: [10, 0, 12, 6, 6, 7], skills: &[4, 300], gems: &[(97, 1), (110, 1)] },
    DemonTrade { id: 36, own: true, level: 21, stats: [10, 0, 13, 6, 6, 7], skills: &[4, 300, 67], gems: &[(97, 1), (106, 1)] },
    DemonTrade { id: 36, own: true, level: 22, stats: [11, 0, 13, 6, 6, 7], skills: &[4, 300, 67, 39], gems: &[(97, 1), (108, 1)] },
    DemonTrade { id: 36, own: true, level: 21, stats: [11, 0, 12, 6, 6, 7], skills: &[4, 300, 10], gems: &[(97, 1), (105, 1)] },
    DemonTrade { id: 36, own: true, level: 22, stats: [11, 0, 12, 6, 6, 8], skills: &[4, 300, 10, 37], gems: &[(97, 1), (111, 1)] },
    DemonTrade { id: 37, own: false, level: 15, stats: [6, 0, 10, 6, 6, 8], skills: &[65, 318], gems: &[(104, 1), (111, 2)] },
    DemonTrade { id: 37, own: true, level: 16, stats: [6, 0, 10, 6, 6, 9], skills: &[65, 318, 10], gems: &[(104, 2), (111, 2)] },
    DemonTrade { id: 37, own: true, level: 17, stats: [6, 0, 11, 6, 6, 9], skills: &[65, 318, 10, 321], gems: &[(104, 3), (111, 2)] },
    DemonTrade { id: 37, own: true, level: 16, stats: [6, 0, 11, 6, 6, 8], skills: &[65, 318, 325], gems: &[(104, 2), (111, 3)] },
    DemonTrade { id: 37, own: true, level: 17, stats: [7, 0, 11, 6, 6, 8], skills: &[65, 318, 331, 332], gems: &[(104, 3), (111, 3)] },
    DemonTrade { id: 38, own: false, level: 11, stats: [5, 0, 8, 6, 8, 5], skills: &[36, 13], gems: &[(104, 1), (105, 2)] },
    DemonTrade { id: 38, own: true, level: 12, stats: [5, 0, 8, 6, 9, 5], skills: &[36, 13, 210], gems: &[(104, 2), (105, 2)] },
    DemonTrade { id: 38, own: true, level: 13, stats: [5, 0, 9, 6, 9, 5], skills: &[36, 13, 210, 62], gems: &[(104, 3), (105, 2)] },
    DemonTrade { id: 38, own: true, level: 12, stats: [6, 0, 8, 6, 8, 5], skills: &[36, 13, 60], gems: &[(104, 2), (105, 3)] },
    DemonTrade { id: 38, own: true, level: 13, stats: [6, 0, 8, 6, 8, 6], skills: &[36, 13, 44, 39], gems: &[(104, 3), (105, 3)] },
    DemonTrade { id: 39, own: false, level: 7, stats: [6, 0, 5, 8, 4, 5], skills: &[13, 43], gems: &[(104, 1), (108, 2)] },
    DemonTrade { id: 39, own: true, level: 8, stats: [5, 0, 5, 9, 5, 5], skills: &[13, 43, 66], gems: &[(104, 2), (108, 2)] },
    DemonTrade { id: 39, own: true, level: 9, stats: [5, 0, 5, 10, 5, 5], skills: &[13, 43, 66, 320], gems: &[(104, 3), (108, 2)] },
    DemonTrade { id: 39, own: true, level: 8, stats: [5, 0, 5, 10, 4, 5], skills: &[13, 43, 64], gems: &[(104, 2), (108, 3)] },
    DemonTrade { id: 39, own: true, level: 9, stats: [5, 0, 5, 11, 4, 5], skills: &[13, 43, 64, 67], gems: &[(104, 3), (108, 3)] },
];

/// The mitama.
#[rustfmt::skip]
pub static SOULS: [DemonTrade; 21] = [
    DemonTrade { id: 0, own: false, level: 99, stats: [40, 40, 40, 40, 40, 40], skills: &[], gems: &[] },
    DemonTrade { id: 40, own: false, level: 35, stats: [10, 0, 11, 10, 11, 20], skills: &[60, 400, 71], gems: &[(101, 1), (98, 1)] },
    DemonTrade { id: 40, own: true, level: 36, stats: [10, 0, 12, 10, 11, 20], skills: &[60, 400, 71, 23], gems: &[(101, 1), (98, 2)] },
    DemonTrade { id: 40, own: true, level: 37, stats: [10, 0, 11, 10, 11, 22], skills: &[60, 400, 71, 23, 40], gems: &[(101, 1), (98, 3)] },
    DemonTrade { id: 40, own: true, level: 36, stats: [10, 0, 11, 10, 11, 21], skills: &[60, 400, 71, 21], gems: &[(101, 2), (98, 1)] },
    DemonTrade { id: 40, own: true, level: 37, stats: [11, 0, 11, 10, 11, 21], skills: &[60, 400, 71, 23, 38], gems: &[(101, 2), (98, 2)] },
    DemonTrade { id: 41, own: false, level: 32, stats: [9, 0, 18, 8, 12, 12], skills: &[65, 57, 71], gems: &[(101, 1), (102, 1)] },
    DemonTrade { id: 41, own: true, level: 33, stats: [9, 0, 19, 8, 12, 12], skills: &[65, 57, 71, 317], gems: &[(101, 1), (102, 2)] },
    DemonTrade { id: 41, own: true, level: 34, stats: [9, 0, 20, 8, 12, 12], skills: &[65, 57, 71, 317, 315], gems: &[(101, 1), (102, 3)] },
    DemonTrade { id: 41, own: true, level: 33, stats: [9, 0, 18, 8, 13, 12], skills: &[65, 57, 71, 327], gems: &[(101, 2), (102, 1)] },
    DemonTrade { id: 41, own: true, level: 34, stats: [9, 0, 18, 9, 13, 12], skills: &[65, 57, 71, 327, 325], gems: &[(101, 2), (102, 2)] },
    DemonTrade { id: 42, own: false, level: 29, stats: [10, 0, 10, 10, 16, 10], skills: &[54, 413, 71], gems: &[(101, 1), (103, 1)] },
    DemonTrade { id: 42, own: true, level: 30, stats: [10, 0, 10, 10, 17, 10], skills: &[54, 413, 71, 309], gems: &[(101, 1), (103, 2)] },
    DemonTrade { id: 42, own: true, level: 31, stats: [10, 0, 11, 10, 17, 10], skills: &[54, 413, 71, 309, 311], gems: &[(101, 1), (103, 3)] },
    DemonTrade { id: 42, own: true, level: 30, stats: [11, 0, 10, 10, 16, 10], skills: &[54, 413, 71, 324], gems: &[(101, 2), (103, 1)] },
    DemonTrade { id: 42, own: true, level: 31, stats: [10, 0, 11, 10, 16, 11], skills: &[54, 413, 71, 324, 326], gems: &[(101, 2), (103, 2)] },
    DemonTrade { id: 43, own: false, level: 25, stats: [12, 0, 10, 10, 10, 10], skills: &[64, 300, 71], gems: &[(101, 1), (100, 1)] },
    DemonTrade { id: 43, own: true, level: 26, stats: [13, 0, 10, 10, 10, 10], skills: &[64, 300, 71, 346], gems: &[(101, 1), (100, 2)] },
    DemonTrade { id: 43, own: true, level: 27, stats: [13, 0, 10, 11, 10, 10], skills: &[64, 300, 71, 346, 349], gems: &[(101, 1), (100, 3)] },
    DemonTrade { id: 43, own: true, level: 26, stats: [12, 0, 11, 10, 10, 10], skills: &[64, 300, 71, 347], gems: &[(101, 2), (100, 1)] },
    DemonTrade { id: 43, own: true, level: 27, stats: [12, 0, 11, 11, 10, 10], skills: &[64, 300, 71, 347, 350], gems: &[(101, 2), (100, 2)] },
];

/// Always on offer of each kind.
pub static ALWAYS: [u8; 4] = [1, 6, 11, 16];

/// Others are drawn: up to which of 256 each variant is, and each kind's variants.
#[rustfmt::skip]
pub static CHANCES: [u8; 7] = [64, 128, 192, 255, 255, 255, 255];
#[rustfmt::skip]
pub static VARIANTS: [[u8; 7]; 4] = [[2, 3, 4, 5, 0, 0, 0], [7, 8, 9, 10, 0, 0, 0], [12, 13, 14, 15, 0, 0, 0], [17, 18, 19, 20, 0, 0, 0]];
