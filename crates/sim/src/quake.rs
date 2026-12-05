//! The screen shake: a random offset of the camera, within a range that may die down over a number of ticks.

use crate::process::{ProcessFn, ProcessId, Scheduler};
use crate::rng::Rng;
use crate::scene::SceneHost;

/// The system process that runs first among those that draw (the port gives it only the shake so far).
const PROCESS: &str = "draw1st";
const PRIORITY: u32 = 10000;

/// The share of the range an offset must reach before it is pulled back towards the middle.
const PULL_BACK: f32 = 0.6;
/// How much of the offset moves the camera, and the game's units per scene unit.
const CAMERA_SHARE: f32 = 0.7;
const UNITS: f32 = 100.0;

/// The shake's state.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quake {
    on: bool,
    /// Ticks left (-1: until stopped).
    frame: i16,
    /// Ranges across and up, in hundredths of the game's units.
    range: [u16; 2],
    /// The offset across and up (game units).
    offset: [f32; 2],
}

impl Quake {
    /// Shake for `frame` ticks (0: until stopped) within `range` (0 stops the shake).
    pub fn set(&mut self, frame: i32, range: i32) {
        if range == 0 {
            self.on = false;
            return;
        }
        log::debug!("screen shake: {frame} ticks, range {range}");
        self.on = true;
        self.frame = if frame == 0 { -1 } else { frame as i16 };
        let up = (range as i16).wrapping_mul(10) as u16;
        self.range = [(i32::from(up) * 4 / 10) as u16, up];
    }

    pub fn stop(&mut self) {
        self.on = false;
    }

    /// One tick: the offset moves at random (from `rng`) and the range dies down.
    pub fn run(&mut self, rng: &mut Rng) {
        if !self.on {
            self.offset = [0.0; 2];
            return;
        }
        if self.frame == 0 {
            self.on = false;
            return;
        }
        for i in 0..2 {
            let range = f32::from(self.range[i]) * 0.01;
            if range == 0.0 {
                continue;
            }
            let step = range * rng.next_f32() * 0.5 + range * 0.5;
            let cur = &mut self.offset[i];
            if PULL_BACK * range <= cur.abs() {
                *cur = if *cur <= 0.0 { *cur + step } else { *cur - step };
            } else {
                let r = (rng.next_f32() - 0.5) * step;
                *cur += r + r;
            }
            if *cur < -range {
                *cur = -range;
            }
            if range < *cur {
                *cur = range;
            }
        }
        if self.frame > 0 {
            let left = i32::from(self.frame) + 5;
            for r in &mut self.range {
                *r = r.wrapping_sub((i32::from(*r) / left) as u16);
            }
            self.frame -= 1;
        }
    }

    /// How far the shake moves the camera (and what it looks at) in the scene.
    pub fn camera_shift(&self) -> [f32; 3] {
        let [x, y] = self.offset.map(|v| v * CAMERA_SHARE / UNITS);
        [x, -y, 0.0]
    }
}

/// Start the process that moves the shake each tick.
pub fn start_process<C: SceneHost + 'static>(s: &mut Scheduler<C>) {
    s.start(PROCESS, PRIORITY, 0, 0, Some(ProcessFn(run_process::<C>)), None, None);
}

fn run_process<C: SceneHost>(ctx: &mut C, _: &mut Scheduler<C>, _: ProcessId) -> Option<ProcessFn<C>> {
    let scene = ctx.scene();
    scene.quake.run(&mut scene.random);
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shakes_within_a_dying_range() {
        let mut q = Quake::default();
        q.set(3, 5);
        assert_eq!((q.on, q.frame, q.range), (true, 3, [20, 50]));
        let mut rng = Rng::seeded(1);
        q.run(&mut rng);
        assert!(q.offset[0].abs() <= 0.2 && q.offset[1].abs() <= 0.5);
        // Each range loses a share of itself: 1/(ticks left + 5).
        assert_eq!((q.frame, q.range), (2, [18, 44]));
        q.run(&mut rng);
        q.run(&mut rng);
        assert_eq!(q.frame, 0);
        // The tick that finds no ticks left only ends the shake; the next one centres the camera.
        let at = q.offset;
        q.run(&mut rng);
        assert_eq!((q.on, q.offset), (false, at));
        q.run(&mut rng);
        assert_eq!(q.camera_shift(), [0.0; 3]);
    }

    #[test]
    fn zero_ticks_shake_until_stopped() {
        let mut q = Quake::default();
        q.set(0, 2);
        assert_eq!((q.frame, q.range), (-1, [8, 20]));
        let mut rng = Rng::seeded(7);
        for _ in 0..100 {
            q.run(&mut rng);
        }
        assert_eq!((q.on, q.range), (true, [8, 20]));
        q.set(4, 0);
        assert!(!q.on);
    }

    #[test]
    fn offsets_far_out_are_pulled_back() {
        let mut q = Quake::default();
        q.set(0, 10);
        q.offset = [0.0, 0.9];
        q.run(&mut Rng::seeded(3));
        assert!(q.offset[1] < 0.9 && q.offset[1] >= 0.9 - 1.0);
    }
}
