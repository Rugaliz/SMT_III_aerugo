//! Full-screen effects driven by scripts: the feedback blurs, the heat distortion and the color filter, with
//! the original's tuning per event.

/// Alpha ramp of an effect: from 0 (or the current alpha) to a target over some ticks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Ramp {
    base: i32,
    target: i32,
    now: i32,
    max: i32,
    running: bool,
}

impl Ramp {
    fn start(base: i32, target: i32, ticks: i32) -> Self {
        Self { base, target, now: 0, max: ticks, running: ticks > 0 }
    }

    /// One tick; the new alpha while the ramp runs.
    fn step(&mut self) -> Option<i32> {
        if !self.running {
            return None;
        }
        self.now = (self.now + 1).min(self.max);
        if self.now >= self.max {
            self.running = false;
        }
        Some(self.base + (self.target - self.base) * self.now / self.max)
    }
}

/// An effect that can be on, with its color and alpha ramp.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Switch {
    rgba: [u8; 4],
    /// Alpha now (0..255).
    alpha: i32,
    on: bool,
    ramp: Ramp,
}

impl Switch {
    fn on(&mut self, ticks: i32) {
        let target = i32::from(self.rgba[3]);
        self.ramp = Ramp::start(0, target, ticks);
        if ticks == 0 {
            (self.alpha, self.on) = (target, true);
        }
    }

    fn off(&mut self, ticks: i32) {
        self.ramp = Ramp::start(i32::from(self.rgba[3]), 0, ticks);
        if ticks == 0 {
            self.on = false;
        }
    }

    fn step(&mut self) {
        if let Some(a) = self.ramp.step() {
            (self.alpha, self.on) = (a, a != 0);
        }
    }

    /// Color with bytes over 128, scaled down so that no channel exceeds 1.
    fn color(&self) -> [f32; 3] {
        let c = [0, 1, 2].map(|i| f32::from(self.rgba[i]) / 128.0);
        let max = c[0].max(c[1]).max(c[2]);
        if max > 1.0 { c.map(|v| v / max) } else { c }
    }
}

/// How an effect combines with the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(i32)]
pub enum Blend {
    #[default]
    Off = 0,
    Alpha = 1,
    Add = 2,
    Subtract = 3,
    Invert = 4,
}

impl Blend {
    /// A cut's filter blend (two ways of numbering); unknown ones add.
    pub fn from_filter_code(n: i32) -> Self {
        match n {
            1 | 0x44 => Self::Alpha,
            3 | 0x42 => Self::Subtract,
            4 | 6 => Self::Invert,
            _ => Self::Add,
        }
    }

    /// A cut's distortion blend; unknown ones keep the blend there was.
    pub fn from_distortion_code(n: i32) -> Option<Self> {
        match n {
            1 | 0x44 => Some(Self::Alpha),
            2 | 0x48 => Some(Self::Add),
            0x42 => Some(Self::Subtract),
            _ => None,
        }
    }

    /// From a script's number.
    fn from_script(n: i32) -> Self {
        match n {
            1 => Self::Add,
            2 => Self::Subtract,
            _ => Self::Alpha,
        }
    }
}

/// One feedback layer, ready to draw.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Layer {
    pub blend: Blend,
    pub rotation: f32,
    pub scale: f32,
    pub color: [f32; 4],
    pub center: [f32; 2],
    /// Diameter (discs only).
    pub area: f32,
}

/// The heat distortion, ready to draw.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Distortion {
    pub blend: Blend,
    pub time: f32,
    pub strength: [f32; 2],
    pub color: [f32; 4],
    pub area: [f32; 2],
    pub center: [f32; 2],
    pub haze_rotation: f32,
    pub haze_alpha: f32,
    pub haze_color: [f32; 3],
    pub haze_size: f32,
}

/// A color over the whole screen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Filter {
    pub blend: Blend,
    pub color: [f32; 4],
}

/// What the effects draw this tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drawn {
    pub blur: Layer,
    pub multi: Layer,
    pub distortion: Distortion,
    pub filter: Filter,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct MultiParams {
    rotation: f32,
    scale: f32,
    blend: Blend,
    area: i32,
    pos: [i32; 2],
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct DistortionParams {
    width: i32,
    speed: f32,
    distortion: f32,
    blend: Blend,
    area: i32,
    pos: [i32; 2],
}

/// The opening event, which tunes every effect.
const OPENING: i32 = 601;
/// Its first camera.
const OPENING_CAMERA: &str = "cam01";
/// A turn, as rotations are given in radians and drawn in half turns of 3.14.
#[expect(clippy::approx_constant, reason = "the original uses this rounded value")]
const TURN: f32 = 6.28;
/// Screen size positions are given in.
const POSITION_SCREEN: [f32; 2] = [320.0, 224.0];
/// Aspect-independent unit of the discs' diameters.
const AREA_UNIT: f32 = 224.0;
/// Haze turn per frame.
const HAZE_SPEED: f32 = 0.003;

/// The screen effects' state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScreenEffects {
    multi: Switch,
    multi_params: MultiParams,
    distortion: Switch,
    distortion_params: DistortionParams,
    filter: Switch,
    filter_blend: Blend,
    /// Counters of the opening event's pulses.
    pulse_alpha: f32,
    pulse_area: f32,
    /// Its extra blur: on and phase.
    extra_phase: f32,
    distortion_time: f32,
    haze_rotation: f32,
    drawn: Drawn,
}

impl ScreenEffects {
    pub fn set_multi_blur(&mut self, rotation: f32, scale: f32, blend: i32) {
        let p = &mut self.multi_params;
        (p.rotation, p.scale, p.blend) = (rotation, scale, Blend::from_script(blend));
    }
    pub fn set_multi_blur_color(&mut self, rgba: [u8; 4]) {
        self.multi.rgba = rgba;
    }
    pub fn set_multi_blur_area(&mut self, area: i32, pos: [i32; 2]) {
        (self.multi_params.area, self.multi_params.pos) = (area, pos);
    }
    pub fn multi_blur_on(&mut self, ticks: i32) {
        self.multi.on(ticks);
    }
    pub fn set_distortion(&mut self, width: i32, speed: f32, distortion: f32, blend: i32) {
        let p = &mut self.distortion_params;
        (p.width, p.speed, p.distortion, p.blend) = (width, speed, distortion, Blend::from_script(blend));
    }
    /// The distortion with its blend given as a cut does.
    pub fn set_cut_distortion(&mut self, width: i32, speed: f32, distortion: f32, blend: Option<Blend>) {
        let p = &mut self.distortion_params;
        (p.width, p.speed, p.distortion) = (width, speed, distortion);
        p.blend = blend.unwrap_or(p.blend);
    }
    /// The filter's blend, given as a cut does.
    pub fn set_cut_filter(&mut self, blend: Blend) {
        self.filter_blend = blend;
    }
    pub fn set_distortion_color(&mut self, rgba: [u8; 4]) {
        self.distortion.rgba = rgba;
    }
    pub fn set_distortion_area(&mut self, area: i32, pos: [i32; 2]) {
        (self.distortion_params.area, self.distortion_params.pos) = (area, pos);
    }
    pub fn distortion_on(&mut self, ticks: i32) {
        self.distortion.on(ticks);
    }
    pub fn distortion_off(&mut self, ticks: i32) {
        self.distortion.off(ticks);
    }
    /// `blend` 0 to 3: alpha, add, subtract, invert.
    pub fn set_filter(&mut self, blend: i32) {
        self.filter_blend = match blend {
            0 => Blend::Alpha,
            1 => Blend::Add,
            2 => Blend::Subtract,
            3 => Blend::Invert,
            _ => return,
        };
    }
    pub fn set_filter_color(&mut self, rgba: [u8; 4]) {
        self.filter.rgba = rgba;
    }
    pub fn filter_on(&mut self, ticks: i32) {
        self.filter.on(ticks);
    }
    pub fn filter_off(&mut self, ticks: i32) {
        self.filter.off(ticks);
    }
    /// Every blur off at once (not the filter).
    pub fn blurs_off(&mut self) {
        self.multi.off(0);
        self.distortion.off(0);
        (self.multi.ramp, self.distortion.ramp) = (Ramp::default(), Ramp::default());
    }

    /// The effects as drawn since the last tick.
    pub fn drawn(&self) -> &Drawn {
        &self.drawn
    }

    /// One tick in `event`, seen from `camera`.
    pub fn tick(&mut self, event: i32, camera: Option<&str>) {
        self.multi.step();
        self.distortion.step();
        self.filter.step();
        let opening = event == OPENING;
        let first = camera == Some(OPENING_CAMERA);
        let filter = self.draw_filter();
        // The filter drawn last tick is what the disc looks at.
        let multi = if self.multi.on { self.draw_multi(opening, first) } else { Layer::default() };
        let distortion =
            if self.distortion.on { self.draw_distortion(opening, first) } else { Distortion::default() };
        let blur = if opening && camera.is_some() && !first { self.draw_extra() } else { Layer::default() };
        self.drawn = Drawn { blur, multi, distortion, filter };
    }

    fn draw_multi(&mut self, opening: bool, first: bool) -> Layer {
        let p = self.multi_params;
        let c = self.multi.color();
        let mut l = Layer {
            blend: p.blend,
            rotation: p.rotation / TURN,
            scale: shrink(p.scale),
            color: [c[0], c[1], c[2], ((self.multi.alpha as f32 / 128.0).min(1.0) * 1.1).min(1.0)],
            center: centre(p.pos),
            area: p.area as f32 / AREA_UNIT,
        };
        if !opening {
            return l;
        }
        if first {
            l.center[1] = 0.75;
            l.area *= 0.6;
            (self.pulse_alpha, self.pulse_area) = (0.1, 0.2);
        } else {
            self.pulse_alpha += 0.05;
            self.pulse_area += 0.06;
            let (a, b) = (self.pulse_alpha.sin(), self.pulse_area.sin());
            l.rotation = 0.002;
            l.scale = 0.99 - b * 0.05 * 0.005;
            l.blend = Blend::Alpha;
            l.center[1] = 0.778;
            l.color[3] = a * 0.02 + 0.9;
            l.area = b * 0.05 + 1.0;
        }
        // It gives way to a nearly full filter.
        let f = self.drawn.filter.color[3];
        if f > 0.9 {
            l.color[3] *= (1.0 - f) * 10.0;
        }
        l
    }

    fn draw_distortion(&mut self, opening: bool, first: bool) -> Distortion {
        let p = self.distortion_params;
        let c = self.distortion.color();
        let alpha = (self.distortion.alpha as f32 / 128.0 * 2.4).min(0.8);
        let area = p.area as f32 / AREA_UNIT;
        let mut d = Distortion {
            blend: p.blend,
            time: 0.0,
            strength: [p.width as f32 / 400.0, p.distortion * 0.5],
            color: [c[0], c[1], c[2], alpha],
            area: [area; 2],
            center: centre(p.pos),
            haze_rotation: 0.0,
            haze_alpha: 0.0,
            haze_color: [1.0; 3],
            haze_size: 1.0,
        };
        let mut haze_speed = HAZE_SPEED;
        if opening {
            d.strength[0] *= 1.5;
            d.strength[1] *= 2.0;
            if first {
                (d.area, d.center) = ([1.0, 0.7], [0.5, 0.67]);
                d.strength[0] *= 0.2;
                d.haze_alpha = 0.3;
                haze_speed *= 0.5;
            } else {
                d.blend = Blend::Alpha;
                (d.area, d.center) = ([1.0, 0.5], [0.5, 0.63]);
                d.strength[0] *= 0.3;
                d.strength[1] *= 1.5;
                d.haze_alpha = 0.9;
                haze_speed *= 1.1;
            }
        }
        // Weak distortion also moves less.
        if alpha < 0.2 {
            d.strength = d.strength.map(|s| s * alpha * 5.0);
        }
        self.distortion_time += 0.005;
        d.time = self.distortion_time * p.speed * 4.0;
        self.haze_rotation -= haze_speed;
        d.haze_rotation = self.haze_rotation - haze_speed;
        d
    }

    /// The opening event's faint trails after its first camera.
    fn draw_extra(&mut self) -> Layer {
        self.extra_phase += 0.05;
        let alpha = 4 + (self.extra_phase.sin() * 2.0) as i32;
        Layer {
            blend: Blend::Add,
            rotation: 0.0,
            scale: 0.98,
            color: [1.0, 1.0, 120.0 / 128.0, (alpha as f32 / 128.0 * 1.1).clamp(0.0, 1.0)],
            center: [0.5, 0.53],
            area: 0.0,
        }
    }

    fn draw_filter(&self) -> Filter {
        if !self.filter.on {
            return Filter::default();
        }
        let c = self.filter.color();
        let a = self.filter.alpha as f32;
        let mut alpha = if self.filter_blend == Blend::Add { a / 255.0 } else { a / 128.0 };
        if self.filter_blend == Blend::Subtract {
            alpha *= 0.5;
        }
        Filter { blend: self.filter_blend, color: [c[0], c[1], c[2], alpha.min(1.0)] }
    }
}

/// Feedback shrinks a third as much as the scripts ask.
fn shrink(scale: f32) -> f32 {
    if scale < 1.0 { 1.0 - (1.0 - scale) / 3.0 } else { scale }
}

/// A position around the screen's middle, as screen coordinates (y up).
fn centre(pos: [i32; 2]) -> [f32; 2] {
    let at = |i: usize| pos[i] as f32 / POSITION_SCREEN[i] * 0.5;
    [0.5 + at(0), 0.5 - at(1)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ramps_reach_their_target_and_stop() {
        let mut e = ScreenEffects::default();
        e.set_filter(0);
        e.set_filter_color([255, 255, 255, 255]);
        e.filter_on(60);
        e.tick(0, None);
        assert_eq!(e.drawn().filter.color, [1.0, 1.0, 1.0, 4.0 / 128.0]);
        for _ in 0..59 {
            e.tick(0, None);
        }
        assert_eq!(e.drawn().filter.color[3], 1.0);
        e.filter_off(0);
        e.tick(0, None);
        assert_eq!(e.drawn().filter.blend, Blend::Off);
    }

    #[test]
    fn the_opening_shapes_its_disc_by_camera() {
        let mut e = ScreenEffects::default();
        e.set_multi_blur(0.0, 0.98, 0);
        e.set_multi_blur_color([128, 128, 128, 95]);
        e.set_multi_blur_area(360, [3, -30]);
        e.multi_blur_on(0);
        e.tick(601, Some("cam01"));
        let m = e.drawn().multi;
        assert_eq!((m.blend, m.center[1]), (Blend::Alpha, 0.75));
        assert!((m.area - 360.0 / 224.0 * 0.6).abs() < 1e-6);
        assert!((m.color[3] - 95.0 / 128.0 * 1.1).abs() < 1e-6);
        assert_eq!(e.drawn().blur.blend, Blend::Off);
        e.tick(601, Some("cam02"));
        assert_eq!(e.drawn().multi.center[1], 0.778);
        assert_eq!(e.drawn().blur.blend, Blend::Add);
        e.blurs_off();
        e.tick(601, Some("cam02"));
        assert_eq!(e.drawn().multi.blend, Blend::Off);
    }
}
