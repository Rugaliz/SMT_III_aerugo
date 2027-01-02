//! The camera models of the guest's skills: each runs for a while from a tick of the skill on; the nodes of the model the
//! camera looks at and stands in, and those for some bosses. Made by a script.

#[derive(Clone, Copy, Debug)]
pub struct GuestCamera {
    pub skill: usize,
    pub from: i32,
    pub ticks: i32,
    pub model: u32,
    pub points: [usize; 2],
    pub others: [usize; 2],
}

#[rustfmt::skip]
pub const GUEST_CAMERAS: [GuestCamera; 13] = [
    GuestCamera { skill: 0x107, from: 0, ticks: 102, model: 0, points: [2, 1], others: [2, 1] },
    GuestCamera { skill: 0x107, from: 60, ticks: 70, model: 1, points: [2, 1], others: [2, 1] },
    GuestCamera { skill: 0x107, from: 118, ticks: 90, model: 2, points: [1, 2], others: [1, 2] },
    GuestCamera { skill: 0x108, from: 0, ticks: 40, model: 0, points: [5, 6], others: [3, 4] },
    GuestCamera { skill: 0x108, from: 29, ticks: 20, model: 1, points: [5, 6], others: [3, 4] },
    GuestCamera { skill: 0x108, from: 38, ticks: 50, model: 2, points: [6, 5], others: [4, 3] },
    GuestCamera { skill: 0x10b, from: 0, ticks: 50, model: 0, points: [1, 2], others: [1, 2] },
    GuestCamera { skill: 0x10b, from: 40, ticks: 50, model: 1, points: [2, 1], others: [2, 1] },
    GuestCamera { skill: 0x10d, from: 0, ticks: 50, model: 1, points: [1, 2], others: [3, 4] },
    GuestCamera { skill: 0x10d, from: 44, ticks: 30, model: 2, points: [1, 2], others: [3, 4] },
    GuestCamera { skill: 0x10d, from: 63, ticks: 50, model: 3, points: [1, 2], others: [3, 4] },
    GuestCamera { skill: 0x10d, from: 106, ticks: 70, model: 4, points: [1, 2], others: [3, 4] },
    GuestCamera { skill: 0x10d, from: 163, ticks: 50, model: 5, points: [2, 1], others: [4, 3] },
];
