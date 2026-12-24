//! Parts of effects that change the whole picture: a colour over it, a feedback blur of all of it or of a disc, a
//! coloured disc, heat haze and ripples. Each lasts a while, fades in and out, and may follow a point of the stage.

use crate::battle_panel::on_canvas;
use crate::effects::{V3, color_blend, color_multiply};
use crate::flash::{Fades, fade_rate};
use crate::screen_effects::{Blend, Distortion, Filter, Layer, RIPPLE_DROPS, Ripple, RoundFilter};

/// The procedures they are.
pub const TINT: u32 = 30;
const BLUR: u32 = 31;
const HAZE: u32 = 32;
const ROUND_BLUR: u32 = 33;
const ROUND_COLOR: u32 = 28;
const RIPPLE: u32 = 56;
/// A turn as the original rounds it, and turns too small to show.
#[expect(clippy::approx_constant, reason = "the original uses this rounded value")]
const TURN: f32 = 6.28;
const STILL: f32 = 0.001;
/// What areas are measured by: blurs and haze, coloured discs, ripples.
const AREA: f32 = 224.0;
const ROUND_AREA: f32 = 244.0;
const RIPPLE_AREA: f32 = 448.0;
/// The canvas points are projected on: half its height.
const HALF_HEIGHT: f32 = 540.0;
/// Haze: its speed, how strongly it bends, its share of alpha, its time a tick and its own light.
const HAZE_SPEED: f32 = 10.0;
const HAZE_WIDTH: f32 = 150.0;
const HAZE_ALPHA: f32 = 0.6;
const HAZE_TICK: f32 = 0.01;
/// The brightness the alpha of over-bright alpha and added blurs is measured from.
const ALPHA_OVER: f32 = 1.5;
const ADD_OVER: f32 = 1.1;
/// Ripples: the strongest, how strong for their setting, and the kind that starts over at its end.
const RIPPLE_MOST: f32 = 0.8;
const RIPPLE_POWER: f32 = 4.0;
const STARTS_OVER: u8 = 2;

/// What effects ask of the picture this tick; the last to ask for a thing has it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Overlay {
    pub blur: Option<Layer>,
    pub round_blur: Option<Layer>,
    pub haze: Option<Distortion>,
    pub tint: Option<Filter>,
    pub round_color: Option<RoundFilter>,
    pub ripple: Option<Ripple>,
    /// The stage's light swings round.
    pub swing: bool,
}

/// The camera as these parts see it: where it stands, the way it looks and its field of view.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Eye {
    pub pos: V3,
    pub look: V3,
    pub fovy: f32,
}

/// One such part.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenPart {
    kind: u32,
    /// 0: about its point on the screen; else about the middle.
    place: u8,
    life: i32,
    fades: Fades,
    areas: [i32; 2],
    color: u32,
    blend: i32,
    /// Turn and size, or how the haze or ripple moves and bends.
    shape: [f32; 3],
    width: i32,
    frame: i32,
    time: f32,
    interval: f32,
    drops: Vec<f32>,
    /// Two colours it blinks between at first.
    blink: Option<[u32; 2]>,
}

/// Blinking blurs, by entry: their colours; for how many ticks they blink, their area, turn and size.
const BLINKS: [[u32; 2]; 2] = [[0x4676_6C6C; 2], [0x3C76_6C6C, 0x5476_6C6C]];
const BLINK_TICKS: i32 = 6;
const BLINK_AREA: i32 = 260;
const BLINK_SHAPE: [f32; 3] = [0.01, 0.98, 0.0];

/// Whether procedure `kind` is one of these.
pub fn is_screen(kind: u32) -> bool {
    matches!(kind, TINT | BLUR | HAZE | ROUND_BLUR | ROUND_COLOR | RIPPLE)
}

/// Colours over full brightness come down to it: the colour, and by how much it was over (1: not).
fn normal(color: u32) -> ([f32; 4], f32) {
    let mut c = color.to_le_bytes().map(|b| f32::from(b) / 128.0);
    let most = c[0].max(c[1]).max(c[2]);
    if most > 1.0 {
        c.iter_mut().take(3).for_each(|v| *v /= most);
    }
    (c, most)
}

impl ScreenPart {
    /// The part of procedure `kind` whose settings start at `at`.
    pub fn parse(kind: u32, d: &[u8], at: usize) -> Option<Self> {
        let u = |k: usize| Some(u32::from_le_bytes(d.get(at + 4 * k..at + 4 * k + 4)?.try_into().ok()?));
        let i = |k: usize| u(k).map(|v| v as i32);
        let f = |k: usize| u(k).map(f32::from_bits);
        // The two that cover the picture have no place and no area.
        let whole = matches!(kind, TINT | BLUR);
        let o = usize::from(!whole);
        let mut p = Self {
            kind,
            place: if whole { 1 } else { u(0)? as u8 },
            life: i(o)?,
            fades: Fades { fade_in: i(o + 1)?, fade_out: i(o + 2)? },
            areas: if whole { [0; 2] } else { [i(4)?, i(5)?] },
            color: 0,
            blend: 0,
            shape: [0.0; 3],
            width: 0,
            frame: 0,
            time: 0.0,
            interval: 0.0,
            drops: Vec::new(),
            blink: None,
        };
        match kind {
            TINT => (p.color, p.blend) = (u(3)?, i(4)?),
            BLUR => (p.color, p.blend, p.shape) = (u(3)?, i(4)?, [f(5)?, f(6)?, 0.0]),
            ROUND_BLUR => (p.color, p.blend, p.shape) = (u(7)?, i(8)?, [f(9)?, f(10)?, 0.0]),
            ROUND_COLOR => (p.color, p.blend) = (u(9)?, i(10)?),
            HAZE => {
                (p.color, p.blend) = (u(9)?, i(10)?);
                (p.shape, p.width) = ([f(8)?, f(12)?, 0.0], i(16)?);
            }
            RIPPLE => {
                (p.color, p.blend) = (u(9)?, i(10)?);
                (p.shape, p.interval) = ([f(7)?, f(12)?, 0.0], f(8)?);
                p.drops = Self::fresh_drops(u(6)?, p.interval);
            }
            _ => return None,
        }
        Some(p)
    }

    /// The blinking blur of entry `n`; it stays as long as its effect.
    pub fn blinking(n: u32) -> Option<Self> {
        Some(Self {
            kind: ROUND_BLUR,
            place: 0,
            life: i32::MAX,
            fades: Fades::default(),
            areas: [BLINK_AREA; 2],
            color: 0,
            blend: 2,
            shape: BLINK_SHAPE,
            width: 0,
            frame: 0,
            time: 0.0,
            interval: 0.0,
            drops: Vec::new(),
            blink: Some(*BLINKS.get(n as usize)?),
        })
    }

    /// Drops that start one after another.
    fn fresh_drops(number: u32, interval: f32) -> Vec<f32> {
        const MOST: u32 = 100;
        (0..number.min(MOST)).map(|n| -(n as f32 * interval)).collect()
    }

    /// One tick, about point `at`, in `color`: what it asks of the picture.
    pub fn draw(&mut self, color: u32, at: V3, eye: &Eye, out: &mut Overlay) {
        if self.life < self.frame {
            if self.kind != RIPPLE || self.place != STARTS_OVER {
                return;
            }
            self.frame = 0;
            self.drops = Self::fresh_drops(self.drops.len() as u32, self.interval);
        }
        if let Some(c) = self.blink {
            self.color = if self.frame < BLINK_TICKS { c[(self.frame & 1) as usize] } else { c[0] };
        }
        let rate = fade_rate(self.frame, self.life, self.fades);
        let shown = color_multiply(color_blend(self.color & 0xFF_FFFF, self.color, rate), color);
        let grown = self.areas[1] - self.areas[0];
        let area = (grown as f32 * self.frame as f32 / self.life.max(1) as f32 + self.areas[0] as f32) as i32;
        self.frame += 1;
        let about = self.place == 0 || (self.kind == RIPPLE && self.place == STARTS_OVER);
        let (center, aside) = if about {
            // Behind the camera it is off the picture.
            let Some([x, y]) = on_canvas(at, eye.pos, eye.look, eye.fovy) else { return };
            ([0.5, 0.5 + y / HALF_HEIGHT * 0.5], x / HALF_HEIGHT * 0.5)
        } else {
            ([0.5; 2], 0.0)
        };
        let blend = Blend::from_filter_code(self.blend);
        let (mut c, most) = normal(shown);
        let rotation = self.shape[0] / TURN;
        match self.kind {
            TINT => {
                c[3] = match blend {
                    Blend::Add => (shown >> 24) as f32 / 255.0,
                    Blend::Subtract => c[3] * 0.5,
                    _ => c[3],
                }
                .min(1.0);
                out.tint = Some(Filter { blend, color: c });
            }
            BLUR => {
                // Over-bright ones add, with more alpha.
                let mut added = Blend::Alpha;
                match self.blend {
                    1 | 0x44 if most > 1.0 => {
                        added = Blend::Add;
                        c[3] += (most - ALPHA_OVER) * 0.5;
                    }
                    2 | 0x48 => {
                        added = Blend::Add;
                        if most > 1.0 {
                            c[3] += (most - ADD_OVER) * 0.5;
                        }
                    }
                    _ => {}
                }
                c[3] = c[3].max(0.0);
                out.blur = Some(Layer {
                    blend: added,
                    rotation: if rotation.abs() < STILL { 0.0 } else { rotation },
                    scale: self.shape[1],
                    color: c,
                    center,
                    ..Layer::default()
                });
            }
            ROUND_BLUR => {
                c[3] = c[3].min(1.0);
                out.round_blur = Some(Layer {
                    blend,
                    rotation,
                    scale: self.shape[1],
                    color: c,
                    center,
                    aside,
                    area: area as f32 / AREA,
                    ..Layer::default()
                });
            }
            ROUND_COLOR => {
                // (Its colour is not brought down.)
                let color = shown.to_le_bytes().map(|b| f32::from(b) / 128.0);
                let code = if self.blend == 5 { 5 } else { blend as i32 };
                out.round_color =
                    Some(RoundFilter { blend: code, color, center, aside, area: area as f32 / ROUND_AREA });
            }
            HAZE => {
                self.time += HAZE_TICK;
                c[3] = (c[3] * HAZE_ALPHA).min(1.0);
                let mut strength = [self.width as f32 / HAZE_WIDTH, self.shape[1] * 0.5];
                // Weak haze also moves less.
                if c[3] < 0.2 {
                    strength = strength.map(|s| s * c[3] * 5.0);
                }
                out.haze = Some(Distortion {
                    blend: Blend::from_distortion_code(self.blend).unwrap_or(Blend::Alpha),
                    time: self.time * self.shape[0] * HAZE_SPEED,
                    strength,
                    color: c,
                    area: [area as f32 / AREA; 2],
                    center,
                    aside,
                    haze_color: [1.0; 3],
                    haze_size: 1.0,
                    ..Distortion::default()
                });
            }
            _ => {
                let mut ripple = Ripple { aside, ..Ripple::default() };
                let mut drawn = 0;
                for (n, t) in self.drops.iter_mut().enumerate() {
                    let started = *t >= 0.0;
                    *t += self.shape[0];
                    if !started {
                        continue;
                    }
                    if drawn < RIPPLE_DROPS {
                        ripple.drops[drawn] = [center[0], center[1], area as f32 / RIPPLE_AREA, *t];
                        ripple.power = (self.shape[1] * RIPPLE_POWER).min(RIPPLE_MOST);
                    }
                    drawn += 1;
                    if *t > 1.0 {
                        *t = 0.0;
                    }
                    debug_assert!(n < 100);
                }
                out.ripple = Some(ripple);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GREY: u32 = 0x8080_8080;
    const EYE: Eye = Eye { pos: [0.0, 0.0, -1000.0], look: [0.0, 0.0, 1.0], fovy: 0.7 };

    fn part(kind: u32, words: &[u32]) -> ScreenPart {
        let d: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        ScreenPart::parse(kind, &d, 0).unwrap()
    }

    #[test]
    fn a_colour_fades_in_and_out() {
        let mut p = part(TINT, &[10, 4, 4, 0x8011_2233, 0x44]);
        let mut alphas = Vec::new();
        loop {
            let mut out = Overlay::default();
            p.draw(GREY, [0.0; 3], &EYE, &mut out);
            let Some(f) = out.tint else { break };
            assert_eq!(f.blend, Blend::Alpha);
            alphas.push((f.color[3] * 128.0) as i32);
        }
        assert_eq!(alphas, [0, 32, 64, 96, 128, 128, 128, 96, 64, 32, 0]);
    }

    #[test]
    fn a_round_blur_follows_its_point() {
        let f = f32::to_bits;
        // 14 ticks, grown from 180 to 350, in Agi's colours.
        let mut p = part(ROUND_BLUR, &[0, 14, 0, 0, 180, 350, 270, 0x8010_5274, 0x48, 0, f(0.925)]);
        let mut out = Overlay::default();
        p.draw(GREY, [100.0, -50.0, 0.0], &EYE, &mut out);
        let l = out.round_blur.unwrap();
        assert_eq!((l.blend, l.scale, l.area), (Blend::Add, 0.925, 180.0 / 224.0));
        assert!(l.aside > 0.0 && l.center[1] > 0.5, "{l:?}");
        // Behind the camera it does not show.
        let mut out = Overlay::default();
        p.draw(GREY, [0.0, 0.0, -2000.0], &EYE, &mut out);
        assert!(out.round_blur.is_none());
    }

    #[test]
    fn ripples_start_one_after_another() {
        let f = f32::to_bits;
        let words =
            [0, 30, 0, 0, 100, 200, 3, f(0.1), f(0.25), 0x8080_8080, 0x44, 0, f(0.14), f(0.2), 0, 0, 256];
        let mut p = part(RIPPLE, &words);
        let started = |p: &mut ScreenPart| {
            let mut out = Overlay::default();
            p.draw(GREY, [0.0; 3], &EYE, &mut out);
            out.ripple.unwrap().drops.iter().filter(|d| d[3] > 0.0).count()
        };
        assert_eq!((started(&mut p), started(&mut p)), (1, 1));
        for _ in 0..3 {
            started(&mut p);
        }
        assert_eq!(started(&mut p), 2);
    }
}
