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

/// An effect that can be on: the colour scripts set (its target), what is shown, an alpha ramp toward the target and a
/// change of everything from what is shown to the target.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Switch {
    rgba: [u8; 4],
    /// Alpha shown (0..255).
    alpha: i32,
    /// Colour shown when it is not the target's.
    shown: Option<[u8; 3]>,
    on: bool,
    ramp: Ramp,
    swap: Option<Swap>,
}

/// A change from what was shown to the target over some ticks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Swap {
    base: [u8; 4],
    now: i32,
    max: i32,
}

/// What a tick of a switch did: how far a change has gone, and whether an alpha ramp ran.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Stepped {
    swap: Option<f32>,
    ramp: bool,
}

impl Switch {
    fn on(&mut self, ticks: i32) {
        let target = i32::from(self.rgba[3]);
        self.ramp = Ramp::start(0, target, ticks);
        if ticks == 0 {
            (self.alpha, self.on, self.shown) = (target, true, None);
        }
    }

    fn off(&mut self, ticks: i32) {
        self.ramp = Ramp::start(i32::from(self.rgba[3]), 0, ticks);
        if ticks == 0 {
            (self.on, self.swap) = (false, None);
        }
    }

    /// Change from what is shown to the target over `ticks` (at once for 0: the target is shown, on or off as it was).
    fn swap(&mut self, ticks: i32) {
        let base = self.shown_rgba();
        if ticks == 0 {
            (self.alpha, self.shown, self.swap) = (i32::from(self.rgba[3]), None, None);
        } else {
            self.swap = Some(Swap { base, now: 0, max: ticks });
        }
    }

    /// What a cut shows directly.
    fn show(&mut self, rgba: [u8; 4]) {
        (self.shown, self.alpha) = (Some([rgba[0], rgba[1], rgba[2]]), i32::from(rgba[3]));
    }

    fn shown_rgba(&self) -> [u8; 4] {
        let [r, g, b] = self.shown.unwrap_or([self.rgba[0], self.rgba[1], self.rgba[2]]);
        [r, g, b, self.alpha.clamp(0, 255) as u8]
    }

    fn step(&mut self) -> Stepped {
        let mut out = Stepped::default();
        if let Some(w) = &mut self.swap {
            w.now = (w.now + 1).min(w.max);
            let r = w.now as f32 / w.max as f32;
            let c = mix_bytes(w.base, self.rgba, r);
            (self.shown, self.alpha, self.on) = (Some([c[0], c[1], c[2]]), i32::from(c[3]), c[3] != 0);
            out.swap = Some(r);
            if w.now >= w.max {
                self.swap = None;
            }
        }
        if let Some(a) = self.ramp.step() {
            (self.alpha, self.on, self.shown) = (a, a != 0, None);
            out.ramp = true;
        }
        out
    }

    /// Color with bytes over 128, scaled down so that no channel exceeds 1.
    fn color(&self) -> [f32; 3] {
        let c = self.shown_rgba();
        let c = [0, 1, 2].map(|i| f32::from(c[i]) / 128.0);
        let max = c[0].max(c[1]).max(c[2]);
        if max > 1.0 { c.map(|v| v / max) } else { c }
    }
}

/// Colours change byte by byte.
pub fn mix_bytes(a: [u8; 4], b: [u8; 4], r: f32) -> [u8; 4] {
    std::array::from_fn(|i| (f32::from(a[i]) * (1.0 - r) + f32::from(b[i]) * r) as i32 as u8)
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
    /// Moves the centre by so many screen pixels (y up).
    pub offset: [f32; 2],
    /// Moves the centre to the right by so many heights of the screen.
    pub aside: f32,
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
    /// Moves the centre by screen pixels (y up).
    pub offset: [f32; 2],
    pub aside: f32,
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

/// The ripple, ready to draw: up to five drops (centre x, y in screen fractions with y up, area, time) and its strength.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ripple {
    pub drops: [[f32; 4]; RIPPLE_DROPS],
    pub power: f32,
    pub aside: f32,
}

/// A coloured disc (blend as the shader numbers it).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RoundFilter {
    pub blend: i32,
    pub color: [f32; 4],
    pub center: [f32; 2],
    pub aside: f32,
    pub area: f32,
}

/// What the effects draw this tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drawn {
    pub blur: Layer,
    pub multi: Layer,
    pub distortion: Distortion,
    pub filter: Filter,
    pub round: RoundFilter,
    pub ripple: Ripple,
    /// The blur looks only at the held image (the screen is not shown under it).
    pub held: bool,
    /// The held image takes in the field's filter, once, before the filter goes off.
    pub hold_filter: bool,
}

/// The blur of an encounter: the field's last image is held, turned and drawn in ever closer while the battle
/// loads, then let go of when the battle shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EncounterBlur {
    pub on: bool,
    /// The battle shows: the blur fades out.
    pub fading: bool,
    /// Ticks it has run, and its alpha while fading (128 is one).
    count: i32,
    alpha: i32,
    /// A random encounter (rather than a scripted battle) started it.
    random: bool,
    /// The blur looks only at the held image.
    held: bool,
    /// The held image is to take in the field's filter.
    hold_filter: bool,
    /// The field's filter (and sky) is off.
    pub filter_off: bool,
}

/// The encounter blur: its alpha when it starts fading and its step down; the alpha under which the screen shows
/// again; the tick from which the disc and the darkening join in.
const ENCOUNTER_ALPHA: i32 = 0x80;
const ENCOUNTER_FADE_STEP: i32 = 4;
const ENCOUNTER_SHOWN_BELOW: i32 = 0x71;
const ENCOUNTER_DISC_AFTER: i32 = 20;
/// Its layers: the blur (turn, scale, alpha), the disc (turn, scale, alpha, area), the darkening's alpha.
const ENCOUNTER_TURN: f32 = 0.0002;
const ENCOUNTER_SCALE: f32 = 0.99;
const ENCOUNTER_BLUR_ALPHA: f32 = 0.05;
const ENCOUNTER_DISC_TURN: f32 = 0.01;
const ENCOUNTER_DISC_SCALE: f32 = 1.02;
const ENCOUNTER_DISC_ALPHA: f32 = 1.0 / 128.0;
const ENCOUNTER_DISC_AREA: f32 = 300.0;
const ENCOUNTER_DARK_ALPHA: f32 = 1.0 / 64.0;
/// Where the blur turns about until a script blur moves it.
const BLUR_START_CENTER: [f32; 2] = [0.5, 0.5];

impl EncounterBlur {
    /// Start it (unless it runs): `random` for random encounters. Whether it started.
    pub fn start(&mut self, random: bool) -> bool {
        if self.on {
            return false;
        }
        let (held, filter_off) = (self.held, self.filter_off);
        *self = Self { on: true, alpha: ENCOUNTER_ALPHA, random, held, filter_off, ..Self::default() };
        true
    }

    /// The battle shows: fade the blur out.
    pub fn fade(&mut self) {
        self.fading = true;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct MultiParams {
    rotation: f32,
    scale: f32,
    blend: Blend,
    area: i32,
    pos: [i32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct RippleParams {
    number: u32,
    speed: f32,
    interval: f32,
    blend: i32,
    rotate: f32,
    power: f32,
    frequency: f32,
    center: [i32; 2],
    area: i32,
}

/// The ripple the game starts with (four drops; their count is set at start-up).
const RIPPLE_START: RippleParams = RippleParams {
    number: 4,
    speed: 0.04,
    interval: 0.2,
    blend: 1,
    rotate: 0.025,
    power: 0.14,
    frequency: 0.22,
    center: [0, 0],
    area: 0x100,
};

impl Default for RippleParams {
    fn default() -> Self {
        RIPPLE_START
    }
}

/// The ripple's parts, the drops drawn at most, the most parts a script asks for, its strongest strength.
const RIPPLE_PARTS: usize = 40;
pub const RIPPLE_DROPS: usize = 5;
const RIPPLE_MOST: u32 = 40;
const RIPPLE_STRONGEST: f32 = 0.8;
/// Screen size and area unit the ripple's positions are given in.
const RIPPLE_SCREEN: [f32; 2] = [512.0, 448.0];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct BlurParams {
    blend: i32,
    rotate: f32,
    scale: f32,
    center: [i32; 2],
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
/// The flags of what has happened before in events 655 and 723.
pub const MET_FLAG: i32 = 68;
pub const CHOSEN_FLAG: i32 = 0xE80;
/// Its first camera.
const OPENING_CAMERA: &str = "cam01";
/// A turn, as rotations are given in radians and drawn in half turns of 3.14.
#[expect(clippy::approx_constant, reason = "the original uses this rounded value")]
const TURN: f32 = 6.28;
/// Turns smaller than this (in half turns) stand still.
const STILL: f32 = 0.001;
/// Brightness the alpha of over-bright alpha and added blurs is measured from.
const ALPHA_OVER: f32 = 1.5;
const ADD_OVER: f32 = 1.1;
/// Screen size positions are given in.
const POSITION_SCREEN: [f32; 2] = [320.0, 224.0];
/// Aspect-independent unit of the discs' diameters.
const AREA_UNIT: f32 = 224.0;
/// Haze turn per frame.
const HAZE_SPEED: f32 = 0.003;

/// The whole-screen blur scripts set (alpha and scale), with its timed change. The original keeps it but has
/// nothing that draws it, so it is state only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenBlur {
    pub on: bool,
    pub alpha: i16,
    pub scale: i16,
    /// A change: ticks done, ticks it lasts, start and end (alpha, scale).
    change: Option<(u16, u16, [i16; 2], [i16; 2])>,
}

impl Default for ScreenBlur {
    fn default() -> Self {
        Self { on: false, alpha: 0x60, scale: 0x10, change: None }
    }
}

impl ScreenBlur {
    /// Sets alpha and scale now (`ticks` 0) or over `ticks` ticks from what is shown.
    pub fn set(&mut self, ticks: i32, alpha: i32, scale: i32) {
        let (alpha, scale) = (alpha as i16, scale as i16);
        if ticks == 0 {
            (self.alpha, self.scale) = (alpha, scale);
            self.on = alpha != 0 || scale != 0;
            self.change = None;
        } else {
            self.change = Some((0, ticks as u16, [self.alpha, self.scale], [alpha, scale]));
        }
    }

    fn step(&mut self) {
        let Some((now, max, from, to)) = &mut self.change else { return };
        *now = now.wrapping_add(1);
        let at =
            |a: i16, b: i16| ((i32::from(b) - i32::from(a)) * i32::from(*now) / i32::from(*max)) as i16 + a;
        (self.alpha, self.scale) = (at(from[0], to[0]), at(from[1], to[1]));
        self.on = self.alpha != 0 || self.scale != 0;
        if *max <= *now {
            self.change = None;
        }
    }
}

/// A distortion the field draws itself for a tick, its own way: faster, wider and fainter than cuts'.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FieldDistortion {
    pub speed: f32,
    pub width: i32,
    pub distortion: f32,
    pub blend: Blend,
    /// Alpha, blue, green and red bytes (128 is one).
    pub color: u32,
    /// Screen pixels from the middle (y up).
    pub center: [i32; 2],
    pub area: [f32; 2],
    pub haze_alpha: f32,
}

/// How the field's distortion is drawn: speed, width and alpha scales, the alpha's cap, and its time step.
const FIELD_SPEED: f32 = 10.0;
const FIELD_WIDTH: f32 = 150.0;
const FIELD_ALPHA: f32 = 0.6;
const FIELD_TIME_STEP: f32 = 0.01;

/// The screen effects' state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScreenEffects {
    pub screen_blur: ScreenBlur,
    multi: Switch,
    /// The multiple blur shown, the one scripts set, and what a change started from.
    multi_params: MultiParams,
    multi_target: MultiParams,
    multi_base: MultiParams,
    distortion: Switch,
    /// The distortion shown, the one scripts set, and what a change started from.
    distortion_params: DistortionParams,
    distortion_target: DistortionParams,
    distortion_base: DistortionParams,
    filter: Switch,
    filter_blend: Blend,
    filter_target: Blend,
    /// The blur: its switch, what is shown, what scripts set, what a change started from.
    blur: Switch,
    blur_params: BlurParams,
    blur_target: BlurParams,
    blur_base: BlurParams,
    /// How long, and how strongly, single events' blurs have been on; and what has happened before in two of them.
    blur_ticks: i32,
    blur_rise: f32,
    pub met_before: bool,
    pub chosen_before: bool,
    /// How far the screen is faded and how bright the fade's colour is, and whether framed pictures show.
    pub fade: (f32, f32),
    pub framed: bool,
    /// The ripple: switch, shown, set by scripts, change start, and its parts' times (made at first use).
    ripple: Switch,
    ripple_params: RippleParams,
    ripple_target: RippleParams,
    ripple_base: RippleParams,
    ripple_parts: Vec<f32>,
    /// Counters of the opening event's pulses.
    pulse_alpha: f32,
    pulse_area: f32,
    /// Its extra blur: on and phase.
    extra_phase: f32,
    distortion_time: f32,
    haze_rotation: f32,
    /// The field's distortion for the coming tick.
    field_distortion: Option<FieldDistortion>,
    drawn: Drawn,
    /// The blur of an encounter, and where the last blur drawn turned about (None: where it starts).
    pub encounter: EncounterBlur,
    blur_center: Option<[f32; 2]>,
}

impl ScreenEffects {
    pub fn set_multi_blur(&mut self, rotation: f32, scale: f32, blend: i32) {
        let p = &mut self.multi_target;
        (p.rotation, p.scale, p.blend) = (rotation, scale, Blend::from_script(blend));
    }
    pub fn set_multi_blur_color(&mut self, rgba: [u8; 4]) {
        self.multi.rgba = rgba;
    }
    pub fn set_multi_blur_area(&mut self, area: i32, pos: [i32; 2]) {
        (self.multi_target.area, self.multi_target.pos) = (area, pos);
    }
    /// The multiple blur as a cut shows it: turn, scale, blend, area and centre; its colour and whether it shows.
    pub fn set_cut_multi_blur(&mut self, rotation: f32, scale: f32, blend: Blend, area: i32, pos: [i32; 2]) {
        self.multi_params = MultiParams { rotation, scale, blend, area, pos };
    }
    pub fn show_multi_blur(&mut self, rgba: [u8; 4], on: bool) {
        self.multi.show(rgba);
        self.multi.on = on;
    }
    pub fn multi_blur_on(&mut self, ticks: i32) {
        self.multi.on(ticks);
        if ticks == 0 {
            self.multi_params = self.multi_target;
        }
    }
    pub fn multi_blur_off(&mut self, ticks: i32) {
        self.multi.off(ticks);
    }
    /// Change the multiple blur from what is shown to what scripts set, over `ticks`.
    pub fn multi_blur_swap(&mut self, ticks: i32) {
        self.multi_base = self.multi_params;
        self.multi.swap(ticks);
        if ticks == 0 {
            self.multi_params = self.multi_target;
        }
    }
    pub fn set_distortion(&mut self, width: i32, speed: f32, distortion: f32, blend: i32) {
        let p = &mut self.distortion_target;
        (p.width, p.speed, p.distortion, p.blend) = (width, speed, distortion, Blend::from_script(blend));
    }
    /// The distortion with its blend given as a cut does.
    pub fn set_cut_distortion(&mut self, width: i32, speed: f32, distortion: f32, blend: Option<Blend>) {
        let p = &mut self.distortion_params;
        (p.width, p.speed, p.distortion) = (width, speed, distortion);
        p.blend = blend.unwrap_or(p.blend);
    }
    /// The distortion's area and colour, and whether it shows, as a cut shows them.
    pub fn set_cut_distortion_area(&mut self, area: i32, pos: [i32; 2]) {
        (self.distortion_params.area, self.distortion_params.pos) = (area, pos);
    }
    pub fn show_distortion(&mut self, rgba: [u8; 4], on: bool) {
        self.distortion.show(rgba);
        self.distortion.on = on;
    }
    /// The filter's blend and colour, and whether it shows, as a cut shows them.
    pub fn show_filter(&mut self, blend: Blend, rgba: [u8; 4], on: bool) {
        self.filter_blend = blend;
        self.filter.show(rgba);
        self.filter.on = on;
    }
    pub fn set_distortion_color(&mut self, rgba: [u8; 4]) {
        self.distortion.rgba = rgba;
    }
    pub fn set_distortion_area(&mut self, area: i32, pos: [i32; 2]) {
        (self.distortion_target.area, self.distortion_target.pos) = (area, pos);
    }
    pub fn distortion_on(&mut self, ticks: i32) {
        self.distortion.on(ticks);
        if ticks == 0 {
            self.distortion_params = self.distortion_target;
        }
    }
    pub fn distortion_off(&mut self, ticks: i32) {
        self.distortion.off(ticks);
    }
    /// Change the distortion from what is shown to what scripts set, over `ticks`.
    pub fn distortion_swap(&mut self, ticks: i32) {
        self.distortion_base = self.distortion_params;
        self.distortion.swap(ticks);
        if ticks == 0 {
            self.distortion_params = self.distortion_target;
        }
    }
    /// `blend` 0 to 3: alpha, add, subtract, invert.
    pub fn set_filter(&mut self, blend: i32) {
        self.filter_target = match blend {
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
        if ticks == 0 {
            self.filter_blend = self.filter_target;
        }
    }
    pub fn filter_off(&mut self, ticks: i32) {
        self.filter.off(ticks);
    }
    /// Change the filter's colour from what is shown to what scripts set (its blend stays), over `ticks`.
    pub fn filter_swap(&mut self, ticks: i32) {
        self.filter.swap(ticks);
        if ticks == 0 {
            self.filter_blend = self.filter_target;
        }
    }
    /// The blur, as a cut shows it: colour bytes, blend number, turn and scale per frame, centre offset in pixels.
    pub fn show_blur(
        &mut self,
        color: [u8; 4],
        blend: i32,
        rotate: f32,
        scale: f32,
        center: [i32; 2],
        on: bool,
    ) {
        self.blur_params = BlurParams { blend, rotate, scale, center };
        self.blur.show(color);
        self.blur.on = on;
    }
    /// The blur scripts set: turn, scale, blend number (0 to 2), colour and centre (screen pixels).
    pub fn set_blur(&mut self, rotate: f32, scale: f32, blend: i32) {
        let blend = match blend {
            1 => 2,
            2 => 3,
            _ => 1,
        };
        (self.blur_target.rotate, self.blur_target.scale, self.blur_target.blend) = (rotate, scale, blend);
    }
    pub fn set_blur_color(&mut self, rgba: [u8; 4]) {
        self.blur.rgba = rgba;
    }
    pub fn set_blur_area(&mut self, center: [i32; 2]) {
        self.blur_target.center = center;
    }
    pub fn blur_on(&mut self, ticks: i32) {
        self.blur.on(ticks);
        if ticks == 0 {
            self.blur_params = self.blur_target;
        }
    }
    pub fn blur_off(&mut self, ticks: i32) {
        self.blur.off(ticks);
    }
    /// Change the blur from what is shown to what scripts set, over `ticks`.
    pub fn blur_swap(&mut self, ticks: i32) {
        self.blur_base = self.blur_params;
        self.blur.swap(ticks);
        if ticks == 0 {
            self.blur_params = self.blur_target;
        }
    }
    /// The ripple scripts set: parts (at most 40), their growth per frame, the delay between them, turn, strength,
    /// frequency and blend number (0 to 2).
    pub fn set_ripple(&mut self, number: i32, f: [f32; 5], blend: i32) {
        let t = &mut self.ripple_target;
        t.number = (number.max(0) as u32).min(RIPPLE_MOST);
        [t.speed, t.interval, t.rotate, t.power, t.frequency] = f;
        t.blend = match blend {
            1 => 2,
            2 => 3,
            _ => 1,
        };
    }
    pub fn set_ripple_color(&mut self, rgba: [u8; 4]) {
        self.ripple.rgba = rgba;
    }
    pub fn set_ripple_area(&mut self, area: i32, center: [i32; 2]) {
        (self.ripple_target.area, self.ripple_target.center) = (area, center);
    }
    pub fn ripple_on(&mut self, ticks: i32) {
        self.ripple.on(ticks);
        if ticks == 0 {
            self.ripple_params = self.ripple_target;
        }
    }
    pub fn ripple_off(&mut self, ticks: i32) {
        self.ripple.off(ticks);
    }
    pub fn ripple_swap(&mut self, ticks: i32) {
        self.ripple_base = self.ripple_params;
        self.ripple.swap(ticks);
        if ticks == 0 {
            self.ripple_params = self.ripple_target;
        }
    }
    /// Every blur off at once (not the filter).
    pub fn blurs_off(&mut self) {
        self.screen_blur.set(0, 0, 0);
        self.multi.off(0);
        self.distortion.off(0);
        self.blur.off(0);
        self.ripple.off(0);
        (self.multi.ramp, self.distortion.ramp) = (Ramp::default(), Ramp::default());
    }

    /// Draw the field's distortion on the coming tick (in place of a cut's).
    pub fn field_distortion(&mut self, d: FieldDistortion) {
        self.field_distortion = Some(d);
    }

    /// The effects as drawn since the last tick.
    pub fn drawn(&self) -> &Drawn {
        &self.drawn
    }

    /// What effects on the stage ask of the picture, over what scripts have it do.
    pub fn overlay(&mut self, o: &crate::effect_screens::Overlay) {
        let d = &mut self.drawn;
        d.blur = o.blur.unwrap_or(d.blur);
        d.multi = o.round_blur.unwrap_or(d.multi);
        d.distortion = o.haze.unwrap_or(d.distortion);
        d.filter = o.tint.unwrap_or(d.filter);
        d.round = o.round_color.unwrap_or(d.round);
        d.ripple = o.ripple.unwrap_or(d.ripple);
    }

    /// One tick in `event`, seen from `camera`.
    pub fn tick(&mut self, event: i32, camera: Option<&str>, stage: &str) {
        self.screen_blur.step();
        let m = self.multi.step();
        if let Some(r) = m.swap {
            self.multi_params = mix_multi(&self.multi_base, &self.multi_target, r);
        }
        if m.ramp {
            self.multi_params = self.multi_target;
        }
        let d = self.distortion.step();
        if let Some(r) = d.swap {
            self.distortion_params = mix_distortion(&self.distortion_base, &self.distortion_target, r);
        }
        if d.ramp {
            self.distortion_params = self.distortion_target;
        }
        if self.filter.step().ramp {
            self.filter_blend = self.filter_target;
        }
        let b = self.blur.step();
        if let Some(r) = b.swap {
            self.blur_params = mix_blur(&self.blur_base, &self.blur_target, r);
        }
        if b.ramp {
            self.blur_params = self.blur_target;
        }
        let r = self.ripple.step();
        if let Some(k) = r.swap {
            self.ripple_params = mix_ripple(&self.ripple_base, &self.ripple_target, k);
        }
        if r.ramp {
            self.ripple_params = self.ripple_target;
        }
        let ripple = if self.ripple.on { self.draw_ripple() } else { Ripple::default() };
        let opening = event == OPENING;
        let first = camera == Some(OPENING_CAMERA);
        let filter = self.draw_filter();
        // The filter drawn last tick is what the disc looks at.
        let multi = if self.multi.on {
            self.draw_multi(event, first, camera.unwrap_or_default(), stage)
        } else {
            Layer::default()
        };
        let distortion = match self.field_distortion.take() {
            Some(d) => self.draw_field_distortion(&d),
            None if self.distortion.on => {
                self.draw_distortion(event, first, camera.unwrap_or_default(), stage)
            }
            None => Distortion::default(),
        };
        let blur = if self.blur.on {
            let mut l = self.draw_blur(event);
            if event != 0 {
                self.blur_of_event(&mut l, event, camera.unwrap_or_default(), stage);
            }
            l
        } else if opening && camera.is_some() && !first {
            self.draw_extra()
        } else {
            Layer::default()
        };
        if blur.blend != Blend::Off {
            self.blur_center = Some(blur.center);
        }
        let Drawn { held, .. } = self.drawn;
        self.drawn = Drawn { blur, multi, distortion, filter, ripple, held, ..Drawn::default() };
    }

    /// One tick of the encounter blur (every tick, with a scene or not), over what the other effects drew.
    pub fn tick_encounter(&mut self) {
        let center = self.blur_center.unwrap_or(BLUR_START_CENTER);
        let (d, e) = (&mut self.drawn, &mut self.encounter);
        let blur = |alpha: f32| Layer {
            blend: Blend::Alpha,
            rotation: ENCOUNTER_TURN,
            scale: ENCOUNTER_SCALE,
            color: [1.0, 1.0, 1.0, alpha],
            center,
            ..Layer::default()
        };
        if e.on && !e.fading {
            // From the second tick of a random encounter (the first of a scripted one) the field's filter is off.
            if e.count == i32::from(e.random) {
                e.filter_off = true;
            }
            d.blur = blur(ENCOUNTER_BLUR_ALPHA);
            // Holding the image starts by taking in the field's filter.
            e.hold_filter = !e.held;
            e.held = true;
            if e.count > ENCOUNTER_DISC_AFTER {
                d.multi = Layer {
                    blend: Blend::Add,
                    rotation: ENCOUNTER_DISC_TURN,
                    scale: ENCOUNTER_DISC_SCALE,
                    color: [1.0, 1.0, 1.0, ENCOUNTER_DISC_ALPHA],
                    center: [0.5, 0.5],
                    area: ENCOUNTER_DISC_AREA,
                    offset: [0.0; 2],
                    aside: 0.0,
                };
                d.filter = Filter { blend: Blend::Alpha, color: [0.0, 0.0, 0.0, ENCOUNTER_DARK_ALPHA] };
            }
            e.count += 1;
        } else if e.on && e.alpha < 1 {
            *e = EncounterBlur { held: e.held, ..EncounterBlur::default() };
        } else if e.on {
            d.blur = blur(e.alpha as f32 / 128.0);
            e.held = e.alpha >= ENCOUNTER_SHOWN_BELOW;
            e.alpha -= ENCOUNTER_FADE_STEP;
        }
        d.held = e.held;
        d.hold_filter = std::mem::take(&mut e.hold_filter);
    }

    fn draw_multi(&mut self, event: i32, first: bool, camera: &str, stage: &str) -> Layer {
        let p = self.multi_params;
        let c = self.multi.color();
        let mut l = Layer {
            blend: p.blend,
            rotation: p.rotation / TURN,
            scale: shrink(p.scale),
            color: [c[0], c[1], c[2], ((self.multi.alpha as f32 / 128.0).min(1.0) * 1.1).min(1.0)],
            center: centre(p.pos),
            area: p.area as f32 / AREA_UNIT,
            offset: [0.0; 2],
            aside: 0.0,
        };
        if event != OPENING {
            self.multi_of_event(&mut l, event, camera, stage);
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

    fn draw_distortion(&mut self, event: i32, first: bool, camera: &str, stage: &str) -> Distortion {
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
            offset: [0.0; 2],
            aside: 0.0,
            haze_rotation: 0.0,
            haze_alpha: 0.0,
            haze_color: [1.0; 3],
            haze_size: 1.0,
        };
        let mut haze_speed = HAZE_SPEED;
        let mut speed = p.speed * 4.0;
        if event != OPENING {
            self.distortion_of_event(&mut d, (&mut speed, &mut haze_speed), event, camera, stage);
        } else {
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
        let alpha = d.color[3];
        if alpha < 0.2 {
            d.strength = d.strength.map(|s| s * alpha * 5.0);
        }
        self.distortion_time += 0.005;
        d.time = self.distortion_time * speed;
        self.haze_rotation -= haze_speed;
        d.haze_rotation = self.haze_rotation - haze_speed;
        d
    }

    fn draw_field_distortion(&mut self, p: &FieldDistortion) -> Distortion {
        let [r, g, b, a] = p.color.to_le_bytes().map(|v| f32::from(v) / 128.0);
        let mut c = [r, g, b];
        let most = r.max(g).max(b);
        if most > 1.0 {
            c = c.map(|v| v / most);
        }
        let alpha = (a * FIELD_ALPHA).min(1.0);
        let mut d = Distortion {
            blend: p.blend,
            time: 0.0,
            strength: [p.width as f32 / FIELD_WIDTH, p.distortion * 0.5],
            color: [c[0], c[1], c[2], alpha],
            area: p.area,
            center: [0.5; 2],
            offset: p.center.map(|v| v as f32),
            aside: 0.0,
            haze_rotation: 0.0,
            haze_alpha: p.haze_alpha,
            haze_color: [1.0; 3],
            haze_size: 1.0,
        };
        // Weak distortion also moves less.
        if alpha < 0.2 {
            d.strength = d.strength.map(|s| s * alpha * 5.0);
        }
        self.distortion_time += FIELD_TIME_STEP;
        d.time = self.distortion_time * p.speed * FIELD_SPEED;
        self.haze_rotation -= HAZE_SPEED;
        d.haze_rotation = self.haze_rotation - HAZE_SPEED;
        d
    }

    /// The opening event's faint trails after its first camera.
    fn draw_blur(&self, event: i32) -> Layer {
        let in_event = event != 0;
        let p = self.blur_params;
        let mut rotation = p.rotate / TURN;
        if rotation.abs() < STILL {
            rotation = 0.0;
        }
        let mut c = self.blur.shown_rgba().map(|b| f32::from(b) / 128.0);
        let most = c[0].max(c[1]).max(c[2]);
        let mut blend = Blend::Alpha;
        // Colours over full brightness are scaled down and added instead.
        let over = match p.blend {
            // (But for two events.)
            1 | 0x44 if [661, 693].contains(&event) => {
                (0..3).for_each(|i| c[i] /= most.max(1.0));
                None
            }
            1 | 0x44 => (most > 1.0).then(|| {
                blend = Blend::Add;
                ALPHA_OVER
            }),
            2 | 0x48 => {
                blend = Blend::Add;
                (most > 1.0).then_some(ADD_OVER)
            }
            _ => None,
        };
        if let Some(base) = over {
            (0..3).for_each(|i| c[i] /= most);
            c[3] += (most - base) * 0.5;
        }
        c[3] = c[3].max(0.0);
        // In events it turns in or out less, and is stronger.
        let scale = match p.scale {
            s if !in_event => s,
            s if s < 1.0 => 1.0 - (1.0 - s) / 3.0,
            s => (s - 1.0) * 0.4 + 1.0,
        };
        if in_event {
            c[3] = (c[3] * 1.1).min(1.0);
        }
        Layer {
            blend,
            rotation,
            scale,
            color: c,
            center: [0.5, 0.5],
            area: 0.0,
            offset: p.center.map(|v| v as f32),
            aside: 0.0,
        }
    }

    /// What single events change about the multiple blur.
    fn multi_of_event(&mut self, l: &mut Layer, event: i32, camera: &str, stage: &str) {
        let (alpha, area) = (&mut l.color[3], &mut l.area);
        let mut by = |a: f32, r: f32| (*alpha, *area) = (*alpha * a, *area * r);
        match event {
            634 if stage == "f634_050" => match camera {
                "cam01" | "cam02" => {
                    l.center = [l.center[0] - 0.01, l.center[1] - 0.025];
                }
                "cam03" => {
                    by(1.2, 1.2);
                    l.center[1] *= 1.2;
                }
                _ => {}
            },
            651 if stage == "f651_001" && ["cam10", "cam11"].contains(&camera) => by(0.6, 1.0),
            661 if stage == "f661_010" => match camera {
                "cam06" | "cam07" => by(0.8, 1.2),
                "cam08" | "cam09" => {
                    by(0.8, 1.4);
                    l.center[1] *= 1.2;
                }
                "cam10" => {
                    by(0.6, 1.2);
                    l.center = [0.5, 0.556];
                }
                _ => {}
            },
            674 if l.blend == Blend::Add && ["cam09c", "cam12"].contains(&camera) => by(0.8, 1.0),
            674 if l.blend == Blend::Add && camera != "cam09" => {
                by(1.0, 1.3);
                (l.color[0], l.color[1]) = (l.color[0] * 0.5, l.color[1] * 0.8);
            }
            681 if ["cam02", "cam08"].contains(&camera) => {
                by(1.3, 3.5);
                l.blend = Blend::Add;
                l.center[1] = if camera == "cam02" { 0.7 } else { 0.83 };
            }
            681 if camera == "cam07" => l.blend = Blend::Add,
            699 | 705 => match stage.rsplit('_').next() {
                Some("005") => by(0.8, 1.0),
                Some("010" | "020" | "030" | "040") => by(0.7, 1.0),
                _ => {}
            },
            731 if !self.chosen_before => {
                by(1.0, 1.5);
                l.color[0] *= 0.6;
            }
            750 => by(1.0, 2.5),
            _ => {}
        }
    }

    /// What single events change about the distortion and its haze: with it, how fast it moves and the haze turns.
    fn distortion_of_event(
        &mut self,
        d: &mut Distortion,
        (speed, haze_speed): (&mut f32, &mut f32),
        event: i32,
        camera: &str,
        stage: &str,
    ) {
        let (fade, bright) = self.fade;
        let mut by = |a: f32, one: f32, two: f32| {
            d.color[3] *= a;
            d.strength = [d.strength[0] * one, d.strength[1] * two];
        };
        match event {
            614 | 704 | 705 => {
                by(3.0, 1.2, 4.0);
                (d.blend, d.haze_alpha, *speed) = (Blend::Alpha, 1.0, 0.5);
            }
            615 => {
                let a = d.color[3];
                d.haze_alpha = a * -0.1;
                d.strength = d.strength.map(|s| s * a * 1.1);
            }
            617 => d.color[3] = (d.color[3] * 0.8).min(0.4),
            628 => by(0.6, 0.8, 0.8),
            629 => (*speed, d.strength) = (0.5, [0.25, 0.055]),
            634 => by(1.0, 0.6, 0.6),
            646 if stage == "f646_004" => {
                (*speed, d.strength, d.haze_alpha, d.color[3]) = (0.7, [0.3, 1.0], -0.2, 0.3);
            }
            651 => {
                d.color[3] = (d.color[3] * 0.8).min(0.66);
                let share = d.color[3] / 0.66;
                d.strength = d.strength.map(|s| s * share);
                *speed *= 1.4 * share;
                if camera == "cam11" {
                    d.haze_alpha = share * 0.2;
                }
            }
            671 => {
                by(0.6, 1.5, 2.0);
                *speed = 1.5;
                d.haze_alpha = d.color[3] * if stage == "f671_030" { -0.1 } else { -0.45 };
            }
            674 if d.blend != Blend::Add => by(1.0, 0.3, 0.8),
            674 if camera == "cam25" => {
                by(0.4, 0.5, 1.0);
                (d.color[1], d.color[2]) = (d.color[1] * 0.2, d.color[2] * 0.2);
                (d.center, d.offset, d.haze_alpha) = ([0.5; 2], [0.0; 2], 1.0);
            }
            682 => {
                by(1.0, 1.5, 2.0);
                *speed = 1.5;
                (d.color[0], d.color[2]) = (d.color[0] * 0.6, d.color[2] * 0.6);
            }
            693 => {
                by(0.8, 0.4, 0.6);
                *speed *= 0.8;
                d.haze_alpha = -0.1;
            }
            710..=722 => {
                d.haze_alpha = match fade {
                    f if f <= 0.1 => 0.0,
                    f if bright > 0.5 => f * 0.4,
                    f => f * -0.4,
                };
                if !self.framed {
                    by(0.8, 0.2, 0.8);
                }
                let first = ["01cam_01", "01cam_02", "01cam_03"].contains(&camera);
                if event == 718 && (first || ["01cam_04", "01cam_05"].contains(&camera)) {
                    d.color = [d.color[0] * 0.8, d.color[1] * 0.8, d.color[2] * 0.8, d.color[3] * 0.6];
                    d.strength = d.strength.map(|s| s * 1.2);
                    *speed *= 1.5;
                    *haze_speed *= 1.2;
                    (d.haze_alpha, d.haze_size) = (if first { -0.25 } else { -0.2 }, 0.7);
                }
                if event == 719 && ["01cam_04", "01cam_12", "01cam_13", "01cam_14"].contains(&camera) {
                    d.color[3] *= 0.6;
                }
            }
            _ => {}
        }
    }

    /// What single events change about the blur, by the camera and the stage they show.
    fn blur_of_event(&mut self, l: &mut Layer, event: i32, camera: &str, stage: &str) {
        let given = self.blur_params;
        let add = l.blend == Blend::Add;
        let c = &mut l.color;
        let by = |c: &mut [f32; 4], k: [f32; 4]| (0..4).for_each(|i| c[i] *= k[i]);
        match event {
            // (The opening's own centre is a little below the middle.)
            601 if add => {
                l.scale = 0.98;
                (l.center, l.offset) = ([0.5, 0.53], [0.0; 2]);
            }
            614 | 704 => l.scale = 0.995,
            617 => {
                l.scale = 0.99;
                c[3] *= 0.7;
            }
            628 if !add => {
                c[3] *= 0.7;
                // It ends after a while with this camera.
                if camera != "c02" {
                    self.blur_ticks = 0;
                } else if self.blur_ticks == 44 {
                    c[3] = 0.0;
                } else {
                    self.blur_ticks += 1;
                }
            }
            634 if add && stage == "f634_050" && camera == "cam11" => c[3] *= 0.7,
            646 if stage == "f646_004" => {
                l.scale = 1.01;
                c[3] *= 0.4;
            }
            651 if stage == "f651_001" && ["cam10", "cam11"].contains(&camera) => c[3] *= 0.7,
            655 if self.met_before => {
                if add {
                    c[3] *= 1.2;
                }
            }
            655 if !add => {
                (l.rotation, l.scale) = (0.0, 1.0);
                c[3] *= 0.3;
            }
            655 if camera == "cam03" => c[3] *= 0.7,
            661 if stage == "f661_010" => match camera {
                "cam06" => by(c, [1.0, 1.0, 0.7, 0.7]),
                "cam07" => {
                    (l.center, l.offset) = ([0.36, 0.8], [0.0; 2]);
                    c[3] *= 0.7;
                }
                "cam09" => c[3] *= 1.2,
                "cam10" => c[3] = (c[3] * 1.3).min(0.85),
                "cam11" => {
                    l.rotation = -0.02;
                    c[3] *= 1.2;
                }
                _ => {}
            },
            671 => l.blend = Blend::Alpha,
            674 if add && camera == "cam25" => by(c, [1.0, 0.6, 0.6, 0.4]),
            682 if [1, 0x44].contains(&given.blend) => l.blend = Blend::Off,
            693 if stage == "f693_020" => {
                l.scale = 0.998;
                *c = [0.8, 0.9, 1.0, 0.5];
            }
            697 => c[3] *= if camera == "cam01" { 0.5 } else { 0.7 },
            703 if stage == "f676_030" => {
                l.scale *= 0.99;
                l.blend = Blend::Alpha;
                c[3] *= 1.3;
            }
            705 if add => {
                l.scale -= 0.01;
                by(c, [0.7, 0.7, 1.0, 0.6 * 0.9]);
            }
            705 => c[3] *= 0.6 * 0.9,
            699 => match stage {
                "f699_010" => by(c, [1.0, 0.5, 0.5, 1.0]),
                "f699_020" | "f699_030" | "f699_040" => by(c, [1.0, 0.5, 0.5, 0.4]),
                _ => c[3] *= 0.9,
            },
            715 => by(c, [0.8, 0.8, 1.0, 0.35]),
            718 | 719 => by(c, [0.6, 0.6, 0.6, 0.4]),
            723 if self.chosen_before => {
                c[3] *= 0.7;
                (c[1], c[2]) = (c[1].max(0.89), c[2].max(0.4));
                match camera {
                    "Camera03" | "Camera04" | "Camera05" | "Camera06" => c[3] *= 1.1,
                    "Camera07" => {
                        c[1] = 0.95;
                        by(c, [1.0, 1.0, 0.6, 1.1]);
                    }
                    _ => {}
                }
            }
            723 if ["camera02", "camera03", "camera04"].contains(&camera) => by(c, [1.0, 0.8, 1.0, 1.3]),
            723 => c[3] *= 0.7,
            726 if stage == "f726_010" => {
                l.scale *= 0.99;
                by(c, [1.2, 1.2, 1.2, 1.0]);
            }
            726 => {
                if add && c[3] < 0.4 {
                    c[3] *= 2.0;
                }
                if l.scale == 1.0 {
                    l.scale = 0.99;
                }
            }
            750 => {
                c[3] *= 0.5;
                l.scale = given.scale;
            }
            740..=749 => {
                if event == 748 {
                    self.blur_rise =
                        if camera == "01cam_10" { (self.blur_rise + 0.02).min(1.0) } else { 0.6 };
                    c[3] *= self.blur_rise;
                }
                if c[3] > 0.7 {
                    if ![741, 742].contains(&event) {
                        c[3] = 0.7;
                    }
                    l.scale = given.scale;
                }
                if l.scale >= 1.0 {
                    c[3] *= 0.85;
                }
            }
            _ => {}
        }
    }

    /// The ripple's parts grow; the first five that have started are drawn, and parts past their end start again.
    fn draw_ripple(&mut self) -> Ripple {
        if self.ripple_parts.is_empty() {
            self.ripple_parts = (0..RIPPLE_PARTS).map(|i| -(i as f32 * RIPPLE_START.interval)).collect();
        }
        let p = self.ripple_params;
        let mut out = Ripple::default();
        let mut drawn = 0;
        for t in self.ripple_parts.iter_mut().take(p.number as usize) {
            let started = *t >= 0.0;
            *t += p.speed;
            if !started {
                continue;
            }
            if drawn < RIPPLE_DROPS {
                let [x, y] = p.center.map(|v| v as f32);
                out.drops[drawn] =
                    [x / RIPPLE_SCREEN[0] + 0.5, 0.5 - y / RIPPLE_SCREEN[1], p.area as f32 / AREA_UNIT, *t];
                out.power = (p.power * 2.0).min(RIPPLE_STRONGEST);
            }
            drawn += 1;
            if *t > 1.0 {
                *t = 0.0;
            }
        }
        out
    }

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
            offset: [0.0; 2],
            aside: 0.0,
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

/// A change of the multiple blur (its blend stays).
fn mix_multi(a: &MultiParams, b: &MultiParams, r: f32) -> MultiParams {
    let f = |x: f32, y: f32| x * (1.0 - r) + y * r;
    let i = |x: i32, y: i32| f(x as f32, y as f32) as i32;
    MultiParams {
        rotation: f(a.rotation, b.rotation),
        scale: f(a.scale, b.scale),
        blend: a.blend,
        area: i(a.area, b.area),
        pos: [i(a.pos[0], b.pos[0]), i(a.pos[1], b.pos[1])],
    }
}

/// A change of the distortion (its blend stays).
fn mix_distortion(a: &DistortionParams, b: &DistortionParams, r: f32) -> DistortionParams {
    let f = |x: f32, y: f32| x * (1.0 - r) + y * r;
    let i = |x: i32, y: i32| f(x as f32, y as f32) as i32;
    DistortionParams {
        width: i(a.width, b.width),
        speed: f(a.speed, b.speed),
        distortion: f(a.distortion, b.distortion),
        blend: a.blend,
        area: i(a.area, b.area),
        pos: [i(a.pos[0], b.pos[0]), i(a.pos[1], b.pos[1])],
    }
}

/// A change of the ripple (its blend stays).
fn mix_ripple(a: &RippleParams, b: &RippleParams, r: f32) -> RippleParams {
    let f = |x: f32, y: f32| x * (1.0 - r) + y * r;
    RippleParams {
        number: f(a.number as f32, b.number as f32) as u32,
        speed: f(a.speed, b.speed),
        interval: f(a.interval, b.interval),
        blend: a.blend,
        rotate: f(a.rotate, b.rotate),
        power: f(a.power, b.power),
        frequency: f(a.frequency, b.frequency),
        center: std::array::from_fn(|k| f(a.center[k] as f32, b.center[k] as f32) as i32),
        area: f(a.area as f32, b.area as f32) as i32,
    }
}

/// A change of the blur (its blend stays).
fn mix_blur(a: &BlurParams, b: &BlurParams, r: f32) -> BlurParams {
    let f = |x: f32, y: f32| x * (1.0 - r) + y * r;
    BlurParams {
        blend: a.blend,
        rotate: f(a.rotate, b.rotate),
        scale: f(a.scale, b.scale),
        center: std::array::from_fn(|k| f(a.center[k] as f32, b.center[k] as f32) as i32),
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
    fn encounter_blur_holds_the_image_then_lets_go() {
        let mut e = ScreenEffects::default();
        assert!(e.encounter.start(true));
        assert!(!e.encounter.start(true));
        // First tick: the image is held, taking in the filter, which stays on until the second tick.
        e.tick_encounter();
        let d = *e.drawn();
        assert!(d.held && d.hold_filter && !e.encounter.filter_off);
        assert_eq!((d.blur.blend, d.blur.color[3], d.blur.center), (Blend::Alpha, 0.05, [0.5, 0.5]));
        e.tick_encounter();
        assert!(e.encounter.filter_off && !e.drawn().hold_filter);
        // From tick 22 (count 21) the disc and the darkening join in.
        for _ in 2..21 {
            e.tick_encounter();
        }
        assert_eq!(e.drawn().multi.blend, Blend::Off);
        e.tick_encounter();
        assert_eq!((e.drawn().multi.blend, e.drawn().multi.area), (Blend::Add, 300.0));
        assert_eq!(e.drawn().filter.color, [0.0, 0.0, 0.0, 1.0 / 64.0]);
        // Fading: 32 ticks from alpha 128 down by 4; the screen shows again under 113.
        e.encounter.fade();
        e.tick_encounter();
        assert_eq!(e.drawn().blur.color[3], 1.0);
        assert!(e.drawn().held);
        for _ in 0..4 {
            e.tick_encounter();
        }
        assert_eq!(e.drawn().blur.color[3], 112.0 / 128.0);
        assert!(!e.drawn().held);
        for _ in 5..32 {
            e.tick_encounter();
        }
        assert!(e.encounter.on);
        e.tick_encounter();
        assert!(!e.encounter.on && !e.encounter.filter_off);
    }

    #[test]
    fn screen_blur_changes_over_ticks() {
        let mut e = ScreenEffects::default();
        assert_eq!((e.screen_blur.on, e.screen_blur.alpha, e.screen_blur.scale), (false, 0x60, 0x10));
        e.screen_blur.set(4, 0, 0x20);
        e.tick(0, None, "");
        assert_eq!((e.screen_blur.on, e.screen_blur.alpha, e.screen_blur.scale), (true, 0x48, 0x14));
        for _ in 0..3 {
            e.tick(0, None, "");
        }
        assert_eq!((e.screen_blur.alpha, e.screen_blur.scale), (0, 0x20));
        e.blurs_off();
        assert_eq!((e.screen_blur.on, e.screen_blur.alpha, e.screen_blur.scale), (false, 0, 0));
    }

    #[test]
    fn bright_alpha_blurs_turn_additive() {
        let mut e = ScreenEffects::default();
        e.show_blur([0x80, 0x80, 0x80, 0x60], 0x44, 0.0, 0.986, [-6, 26], true);
        e.tick(0, None, "");
        let b = e.drawn().blur;
        assert_eq!((b.blend, b.color, b.offset), (Blend::Alpha, [1.0, 1.0, 1.0, 0.75], [-6.0, 26.0]));
        e.show_blur([0xC0, 0x60, 0x60, 0x40], 0x44, 0.0, 1.0, [0, 0], true);
        e.tick(0, None, "");
        let b = e.drawn().blur;
        assert_eq!((b.blend, b.color), (Blend::Add, [1.0, 0.5, 0.5, 0.5]));
        e.blur_off(0);
        e.tick(0, None, "");
        assert_eq!(e.drawn().blur.blend, Blend::Off);
    }

    #[test]
    fn ripple_parts_grow_and_start_again() {
        let mut e = ScreenEffects::default();
        e.set_ripple(2, [0.5, 0.0, 0.075, 0.5, 0.25], 0);
        e.set_ripple_color([128, 128, 128, 148]);
        e.set_ripple_area(448, [0, -224]);
        e.ripple_on(0);
        e.tick(0, None, "");
        let r = e.drawn().ripple;
        assert_eq!((r.drops[0], r.drops[1][3], r.power), ([0.5, 1.0, 2.0, 0.5], 0.0, 0.8));
        e.tick(0, None, "");
        e.tick(0, None, "");
        // The first part is drawn past 1, then starts again; the second follows 0.2 behind.
        let d = e.drawn().ripple.drops;
        assert_eq!((d[0][3], d[1][3]), (1.5, 1.3));
        e.ripple_off(0);
        e.tick(0, None, "");
        assert_eq!(e.drawn().ripple, Ripple::default());
    }

    #[test]
    fn swaps_change_from_what_is_shown_to_the_target() {
        let mut e = ScreenEffects::default();
        e.set_blur(0.0, 0.9, 0);
        e.set_blur_color([128, 128, 128, 76]);
        e.blur_on(0);
        e.set_blur(0.0, 0.5, 1);
        e.set_blur_color([128, 128, 128, 0]);
        e.blur_swap(4);
        e.tick(0, None, "");
        let b = e.drawn().blur;
        assert_eq!((b.blend, b.color[3]), (Blend::Alpha, 57.0 / 128.0));
        assert!((b.scale - 0.8).abs() < 1e-6);
        (0..3).for_each(|_| e.tick(0, None, ""));
        assert_eq!(e.drawn().blur.blend, Blend::Off);
    }

    #[test]
    fn ramps_reach_their_target_and_stop() {
        let mut e = ScreenEffects::default();
        e.set_filter(0);
        e.set_filter_color([255, 255, 255, 255]);
        e.filter_on(60);
        e.tick(0, None, "");
        assert_eq!(e.drawn().filter.color, [1.0, 1.0, 1.0, 4.0 / 128.0]);
        for _ in 0..59 {
            e.tick(0, None, "");
        }
        assert_eq!(e.drawn().filter.color[3], 1.0);
        e.filter_off(0);
        e.tick(0, None, "");
        assert_eq!(e.drawn().filter.blend, Blend::Off);
    }

    #[test]
    fn blurs_are_tamed_in_events() {
        let mut e = ScreenEffects::default();
        e.set_blur(0.0, 0.9, 1);
        e.set_blur_color([128, 128, 128, 75]);
        e.blur_on(0);
        e.tick(0, None, "");
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        let b = e.drawn().blur;
        assert!(near(b.scale, 0.9) && near(b.color[3], 0.586) && b.blend == Blend::Add);
        e.tick(600, None, "");
        let b = e.drawn().blur;
        assert!(near(b.scale, 0.9667) && near(b.color[3], 0.6445));
        e.tick(718, None, "");
        let b = e.drawn().blur;
        assert!(near(b.color[0], 0.6) && near(b.color[3], 0.2578));
        // A stage and a camera of one event.
        e.tick(661, Some("cam06"), "f661_010");
        let b = e.drawn().blur;
        assert!(near(b.color[2], 0.7) && near(b.color[3], 0.4512));
    }

    #[test]
    fn the_opening_shapes_its_disc_by_camera() {
        let mut e = ScreenEffects::default();
        e.set_multi_blur(0.0, 0.98, 0);
        e.set_multi_blur_color([128, 128, 128, 95]);
        e.set_multi_blur_area(360, [3, -30]);
        e.multi_blur_on(0);
        e.tick(601, Some("cam01"), "");
        let m = e.drawn().multi;
        assert_eq!((m.blend, m.center[1]), (Blend::Alpha, 0.75));
        assert!((m.area - 360.0 / 224.0 * 0.6).abs() < 1e-6);
        assert!((m.color[3] - 95.0 / 128.0 * 1.1).abs() < 1e-6);
        assert_eq!(e.drawn().blur.blend, Blend::Off);
        e.tick(601, Some("cam02"), "");
        assert_eq!(e.drawn().multi.center[1], 0.778);
        assert_eq!(e.drawn().blur.blend, Blend::Add);
        e.blurs_off();
        e.tick(601, Some("cam02"), "");
        assert_eq!(e.drawn().multi.blend, Blend::Off);
    }
}
