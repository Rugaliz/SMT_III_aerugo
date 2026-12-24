//! The stage's tint while a battle starts and while a skill plays: the scene light turned and dimmed toward a colour of the stage's own, and
//! the sky filter faded down; both brought back once the enemies are in.

use crate::effects::turn_about;
use crate::scene::SceneState;
use crate::skill_tints::SKILL_TINTS;

/// The light's direction while tinted, the share of the stage's colour it takes, and the sky filter's alpha while
/// tinted and after.
const TINT_DIR: [f32; 3] = [-0.73, 1.55, 0.24];
const TINT_SHARE: [f32; 3] = [0.468_75, 0.468_75, 0.546_875];
const TINT_SKY: i32 = 0x40;
const UNTINT_SKY: i32 = 0x80;
/// The light's swing: the direction it starts from, the axis, and how far it turns in how many ticks.
const SWING_FROM: [f32; 3] = [1.41, -0.89, 0.48];
const SWING_AXIS: [f32; 3] = [1.0, 0.0, 0.0];
const SWING: f32 = 3.926_991;
const SWING_TICKS: i32 = 14;
/// Ticks the light colour and the sky alpha take to change.
const CHANGE: i32 = 12;

/// Stage areas whose colour is not white: (stage, area, colour).
const STAGE_COLORS: [(i32, i32, [f32; 3]); 18] = [
    (202, 1, [0.390_625; 3]),
    (215, 3, [1.0, 0.921_875, 0.843_75]),
    (216, 1, [0.664_062_5; 3]),
    (216, 2, [0.843_75; 3]),
    (216, 3, [1.210_937_5; 3]),
    (218, 1, [0.6875; 3]),
    (219, 1, [1.078_125; 3]),
    (220, 3, [1.0, 0.703_125, 1.0]),
    (220, 4, [0.781_25, 1.0, 1.0]),
    (220, 5, [0.843_75; 3]),
    (221, 1, [0.843_75; 3]),
    (224, 4, [1.0, 1.0, 0.843_75]),
    (225, 6, [1.0, 0.859_375, 0.781_25]),
    (227, 1, [0.843_75; 3]),
    (232, 2, [0.843_75; 3]),
    (234, 3, [0.843_75, 1.0, 1.0]),
    (234, 4, [0.843_75; 3]),
    (235, 3, [1.171_875; 3]),
];

/// The stage's colour (white where none is listed).
fn stage_color(stage: (i32, i32)) -> [f32; 3] {
    STAGE_COLORS.iter().find(|c| (c.0, c.1) == stage).map_or([1.0; 3], |c| c.2)
}

/// A light colour blending toward another a twelfth more each tick, kept in bytes as it goes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Blend {
    from: [i32; 3],
    from_ambient: [i32; 3],
    to: [f32; 3],
    to_ambient: [f32; 3],
    left: i32,
}

fn bytes(c: [f32; 3]) -> [i32; 3] {
    c.map(|v| ((v * 128.0) as i32).clamp(0, 255))
}

/// A ramp of the sky filter's alpha.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Ramp {
    from: i32,
    to: i32,
    frame: i32,
}

/// The tint: its step (0 off, 1 starting, 2 tinting, 3 tinted, 4 untinting, 5 waiting to let go), the colour it
/// tints to, the light as it was, and the blends running.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tint {
    step: u8,
    color: [f32; 3],
    saved: ([f32; 3], [f32; 3], [f32; 3]),
    blend: Option<Blend>,
    sky: Option<Ramp>,
    /// Ticks the light has swung for.
    swing: Option<i32>,
}

impl Tint {
    /// The encounter starts (again): tint toward the stage's colour.
    pub fn start(&mut self, stage: (i32, i32)) {
        let c = stage_color(stage);
        self.color = std::array::from_fn(|i| c[i] * TINT_SHARE[i]);
        self.step = if self.step == 0 { 1 } else { 2 };
    }

    /// Skill `skill` starts: tint toward its share of the stage's colour, if it has one.
    pub fn start_skill(&mut self, stage: (i32, i32), skill: usize) {
        if let Some((_, share)) = SKILL_TINTS.iter().find(|t| usize::from(t.0) == skill) {
            let c = stage_color(stage);
            self.color = std::array::from_fn(|i| c[i] * share[i]);
            self.step = if self.step == 0 { 1 } else { 2 };
        }
        self.swing = None;
    }

    /// The enemies are in, or the skill is over: bring the light back.
    pub fn end(&mut self) {
        if self.step != 0 {
            self.step = 4;
        }
    }

    /// One tick, once the stage is built.
    pub fn tick(&mut self, scene: &mut SceneState) {
        if self.step == 1 {
            self.saved = (scene.light_dir.now, scene.light_color.now, scene.ambient.now);
            self.step = 2;
        }
        if std::mem::take(&mut scene.light_swings) {
            scene.set_light_dir(0, SWING_FROM);
            self.swing = Some(0);
        }
        match self.step {
            3 => {
                if let Some(t) = self.swing.filter(|&t| t <= SWING_TICKS) {
                    let turn = SWING / SWING_TICKS as f32;
                    scene.set_light_dir(0, turn_about(-turn, SWING_AXIS, scene.light_dir.now));
                    self.swing = Some(t + 1);
                }
            }
            2 => {
                self.link(scene, self.color, self.color);
                scene.set_light_dir(0, TINT_DIR);
                self.sky = Some(Ramp { from: scene.sky.alpha, to: TINT_SKY, frame: CHANGE });
                self.step = 3;
            }
            4 => {
                let (dir, color, ambient) = self.saved;
                self.link(scene, color, ambient);
                scene.set_light_dir(0, dir);
                self.sky = Some(Ramp { from: scene.sky.alpha, to: UNTINT_SKY, frame: CHANGE });
                self.step = 5;
            }
            5 if self.blend.is_some_and(|b| b.left == 0) => {
                self.blend = None;
                self.step = 0;
            }
            _ => {}
        }
        if let Some(r) = &mut self.sky {
            // Never quite the target: the last step is a twelfth short.
            scene.sky.alpha = r.to + ((r.from - r.to) as f32 * r.frame as f32 / CHANGE as f32) as i32;
            r.frame -= 1;
            if r.frame == 0 {
                self.sky = None;
            }
        }
        if let Some(b) = &mut self.blend {
            let v = if b.left > 0 {
                let v = 1.0 / b.left as f32;
                b.left -= 1;
                v
            } else {
                1.0
            };
            let mix = |from: [i32; 3], to: [f32; 3]| -> [f32; 3] {
                std::array::from_fn(|i| from[i] as f32 / 128.0 * (1.0 - v) + to[i] * v)
            };
            let (color, ambient) = (mix(b.from, b.to), mix(b.from_ambient, b.to_ambient));
            (b.from, b.from_ambient) = (bytes(color), bytes(ambient));
            scene.set_light_color(0, color);
            scene.set_ambient(0, ambient);
        }
    }

    /// The light starts blending from what the scene shows to `color` and `ambient`.
    fn link(&mut self, scene: &SceneState, color: [f32; 3], ambient: [f32; 3]) {
        self.blend = Some(Blend {
            from: bytes(scene.light_color.now),
            from_ambient: bytes(scene.ambient.now),
            to: color,
            to_ambient: ambient,
            left: CHANGE,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sky_alpha_stops_a_twelfth_short() {
        let mut scene = SceneState::default();
        scene.sky.alpha = UNTINT_SKY;
        let mut t = Tint::default();
        t.start((202, 1));
        for _ in 0..13 {
            t.tick(&mut scene);
        }
        assert_eq!(scene.sky.alpha, 0x45);
        let c = scene.light_color.now;
        assert!((c[0] - 0.390_625 * 0.468_75).abs() < 0.01, "{c:?}");
        t.end();
        for _ in 0..14 {
            t.tick(&mut scene);
        }
        assert_eq!(scene.sky.alpha, 0x7C);
        assert_eq!(t.step, 0);
    }
}
