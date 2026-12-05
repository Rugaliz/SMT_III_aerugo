//! Riding a lift: the floors passed, the panel that tells them, and how the camera sways.

use crate::field_files::{LIFT_FLOORS, Lift};

/// Floors above this number are roofs.
const ROOF: i32 = 1000;
/// Ticks a floor is told, by how many floors away the nearer end of the ride is.
const FLOOR_TICKS: [i32; 6] = [50, 45, 30, 20, 15, 15];

/// The sway: how fast and far while starting, while moving and while stopping.
#[allow(clippy::approx_constant)]
const HALF_TURN: f32 = 3.14;
const START: (f32, f32) = (0.2, 2.5);
const MOVING: (f32, f32) = (0.02, 2.0);
const STOPPING: (f32, f32) = (0.2, 2.0);
const STOPPED: f32 = 0.01;
const STOP_OFFSET: f32 = 11.0;

/// A ride.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ride {
    from: i32,
    to: i32,
    now: i32,
    /// The roofs among them.
    roofs: [Option<i32>; 2],
    ticks: Option<i32>,
    cancelled: bool,
}

/// What a ride has come to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RideEnd {
    Moving,
    Arrived,
    Cancelled,
}

impl Ride {
    /// From one floor to another; the same floor only tells it.
    pub fn new(from: i32, to: i32) -> Self {
        let roof = |f: i32| (f > ROOF).then_some(f);
        let number = |f: i32| if f > ROOF { f % ROOF } else { f };
        Self {
            from: number(from),
            to: number(to),
            now: number(from),
            roofs: [roof(to), roof(from)],
            ticks: (from != to).then_some(1),
            cancelled: false,
        }
    }

    /// Whether it goes up.
    pub fn up(&self) -> bool {
        self.from < self.to
    }

    /// Whether it goes anywhere.
    pub fn moves(&self) -> bool {
        self.ticks.is_some()
    }

    /// One tick (`cancel`: the player stops it). The floor to tell.
    pub fn tick(&mut self, cancel: bool) -> i32 {
        if let Some(ticks) = &mut self.ticks {
            *ticks += 1;
            let left = (self.from - self.now).abs().min((self.to - self.now).abs()).min(5);
            if *ticks > FLOOR_TICKS[left as usize] {
                *ticks = 0;
                let step = (self.to - self.now).signum();
                self.now += step;
                // There is no floor 0.
                if self.now == 0 {
                    self.now += step;
                }
            }
        }
        self.cancelled |= cancel;
        let roof = self.roofs.into_iter().flatten().next();
        roof.filter(|r| r % ROOF == self.now).unwrap_or(self.now)
    }

    /// What it has come to.
    pub fn end(&self) -> RideEnd {
        if self.cancelled {
            RideEnd::Cancelled
        } else if self.moves() && self.now == self.to {
            RideEnd::Arrived
        } else {
            RideEnd::Moving
        }
    }
}

/// The camera sways while a lift moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sway {
    up: bool,
    stopping: bool,
    /// The height it sways around.
    base: f32,
    angle: f32,
}

impl Sway {
    /// Begin, around the height `base`.
    pub fn new(up: bool, stopping: bool, base: f32) -> Self {
        Self { up, stopping, base, angle: 0.0 }
    }

    /// One tick: the camera's height, when it changes.
    pub fn tick(&mut self) -> Option<f32> {
        let sign = if self.up { 1.0 } else { -1.0 };
        let at = |a: f32, far: f32| Some((sign * a).sin() * far + self.base);
        if self.stopping {
            let mut a = self.angle + STOP_OFFSET;
            let mut height = None;
            if a > 0.0 {
                a -= 1.0;
            } else if a > -HALF_TURN {
                a -= STOPPING.0;
                height = at(a, STOPPING.1);
            } else {
                a -= STOPPED;
            }
            self.angle = a - STOP_OFFSET;
            return height;
        }
        let (step, far) = if self.angle < HALF_TURN { START } else { MOVING };
        self.angle += step;
        at(self.angle, far)
    }
}

impl Lift {
    /// The number of the floor `select` (from the top); out of range: `height` is told.
    pub fn floor(&self, select: i32, height: i32) -> i32 {
        let count = i32::from(self.count);
        if select > count - 1 {
            return count - height - 1;
        }
        let i = usize::try_from(count - select - 1).unwrap_or(LIFT_FLOORS);
        self.floors.get(i).map_or(0, |&f| i32::from(f))
    }

    /// Entry `n` of its table, for scripts; `height`: the floor the player is on, counted from the lowest.
    pub fn entry(&self, n: i32, height: i32) -> i32 {
        let at = |t: &[i16; LIFT_FLOORS], i: i32| t.get(i as usize).map_or(0, |&v| i32::from(v));
        match n {
            0 => i32::from(self.count),
            1 => i32::from(self.sound),
            2..=7 => at(&self.floors, n - 2),
            8..=13 => at(&self.blocks, n - 8),
            14 => i32::from(self.count) - height - 1,
            _ => 0,
        }
    }
}

/// The name of floor `floor` in language `language`.
pub fn floor_name(floor: i32, language: usize) -> String {
    let western = (1..=5).contains(&language);
    let digits = |n: i32| -> String {
        let wide = |c: char| c.to_digit(10).and_then(|d| char::from_u32('０' as u32 + d)).unwrap_or(c);
        let s = n.to_string();
        if western { s } else { s.chars().map(wide).collect() }
    };
    let n = floor.abs();
    let (roof, below) = (floor > ROOF, floor < 0);
    match language {
        1 if roof => "Ｒ".into(),
        2 | 3 if roof => "Ｔ".into(),
        4 if roof => "Ｄ".into(),
        5 if roof => "Ａ".into(),
        _ if roof => "Ｒ".into(),
        2 if below => format!("ＳＳ{}", digits(n)),
        2 => format!("Ｎ{}", digits(n)),
        3 if below => format!("{}Ｓ", digits(n)),
        3 => format!("{}Ｐ", digits(n)),
        5 if below => format!("Ｓ{}", digits(n)),
        5 => format!("Ｐ{}", digits(n)),
        1 | 4 if below => format!("Ｂ{}", digits(n)),
        _ if below => format!("Ｂ{}Ｆ", digits(n)),
        _ => format!("{}Ｆ", digits(n)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOSPITAL: Lift =
        Lift { area: 16, sound: 0, count: 4, floors: [-1, 1, 2, 1003, 0, 0], blocks: [13, 8, 12, 0, 0, 0] };

    #[test]
    fn floors_count_from_the_top() {
        assert_eq!([0, 1, 2, 3].map(|s| HOSPITAL.floor(s, 1)), [1003, 2, 1, -1]);
        assert_eq!(HOSPITAL.entry(14, 1), 2);
        assert_eq!(HOSPITAL.entry(2, 1), -1);
        assert_eq!([0, 1, 2].map(|l| floor_name(-1, l)), ["Ｂ１Ｆ", "Ｂ1", "ＳＳ1"]);
        assert_eq!([0, 1, 4].map(|l| floor_name(1003, l)), ["Ｒ", "Ｒ", "Ｄ"]);
    }

    #[test]
    fn rides_skip_floor_0() {
        let mut r = Ride::new(1, -1);
        let mut told = vec![r.tick(false)];
        for _ in 0..200 {
            let f = r.tick(false);
            if told.last() != Some(&f) {
                told.push(f);
            }
        }
        assert_eq!(told, [1, -1]);
        assert_eq!(r.end(), RideEnd::Arrived);
    }
}
