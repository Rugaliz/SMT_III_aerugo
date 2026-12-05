//! The sky filter: a grid of colours laid over the screen, 8 by 7 quads whose corners take a filter's 9 by 8
//! colours. Fields and events pick filters and their alpha offset; a new filter blends in over the old one,
//! some filters breathe, and a few places tone them down.

use crate::effects::sin;
use crate::sky_tables::{ALPHA_OVERRIDES, LIGHT_CHANGES, SKIPPED_KEYS};

/// Colours of a filter: columns and rows of its grid, and all of them.
pub const COLUMNS: usize = 9;
pub const ROWS: usize = 8;
pub const NODES: usize = COLUMNS * ROWS;
/// Quads of the grid, and those whose lower left corner is a node of a lower row.
const QUAD_COLUMNS: usize = COLUMNS - 1;
pub const LOWER_LEFT: usize = QUAD_COLUMNS * (ROWS - 1);

/// How a filter is drawn: blended over by its alpha, its colours as they are, or subtracted.
pub const MODE_BLEND: i32 = 0;
pub const MODE_LINES: i32 = 1;
pub const MODE_SUBTRACT: i32 = 2;

/// Colours are shown at full strength at this alpha.
const FULL: i32 = 0x80;
/// Percentages are of this.
const PERCENT: i32 = 100;
/// The filter events start with (hidden: their alpha is 0).
const EVENT_FILTER: usize = 0x12;
const EVENT_MODE: i32 = MODE_LINES;
/// Fields up to this number change filters at once while sky changes are not gradual.
const AT_ONCE_FIELDS: i32 = 0x31;
/// A place where a filter fully shown is not set again.
const KEPT_PLACE: (i32, i32) = (0x28B, 0);
const KEPT_BLEND: f32 = 0.99;
/// Breathing filters: per kind (from 1), the step of the wave each tick and how far it moves the alpha.
const BREATHING: [(f32, f32); 6] =
    [(0.1, 32.0), (0.2, 32.0), (0.05, 32.0), (0.1, 48.0), (0.2, 48.0), (0.05, 48.0)];
/// Places whose filter colours are taken at a percentage: (field, areas (empty: all), percentage), in order.
const SHARES: [(i32, &[i32], i32); 12] = [
    (0xE0, &[2, 5], 75),
    (0xEE, &[0], 75),
    (0x25A, &[0], 80),
    (0x27A, &[], 80),
    (0x0C, &[1], 50),
    (0x12, &[3], 80),
    (0x14, &[0, 0x0D, 0x18], 80),
    (0x14, &[0x1D], 60),
    (0x14, &[0x10, 0x11, 0x12, 0x13], 200),
    (0x18, &[0x11], 60),
    (0x25, &[0x1A], 70),
    (0x1E, &[1], 70),
];
/// With this filter, these areas of this field take the colours at this percentage.
const FILTER_SHARE: (usize, i32, [i32; 5], i32) = (0x65, 0x1F, [2, 4, 6, 10, 13], 200);
/// Fields where a picture on the screen darkens the filter.
const PICTURE_FIELDS: [i32; 12] = [1, 3, 4, 6, 7, 0x0E, 0x0F, 0x10, 0x11, 0x14, 0x19, 0x1F];
/// Places whose filter is shown with a fixed offset: (field, areas (empty: all), offset).
const FIXED_OFFSETS: [(i32, &[i32], f32); 6] = [
    (0x0E, &[5, 0x10], -90.0),
    (0x11, &[1, 2, 4], -90.0),
    (0x23, &[0, 2, 3, 4, 5, 6], -80.0),
    (0x3C, &[], -100.0),
    (0x3D, &[], -100.0),
    (3, &[], -75.0),
];

/// The sky filter's state.
#[derive(Clone, Debug, PartialEq)]
pub struct SkyFilter {
    /// The filter shown (0: none), the one it blends from, how far (1: done) and over how many ticks.
    pub now: usize,
    pub previous: usize,
    pub blend: f32,
    speed: f32,
    /// How the filter shown is drawn.
    pub mode: i32,
    /// Breathing: kind, wave and the alpha it gives.
    breathing: i32,
    wave: f32,
    pub breath: i32,
    /// Strength of the colours (FULL: as they are).
    pub alpha: i32,
    /// The alpha offset, and the one before the last change.
    pub offset: i32,
    pub old_offset: i32,
    /// Percentage of the colours shown (0: all), the one the blend started from, the last one drawn, and the
    /// filter they belong to.
    pub share: i32,
    pub old_share: i32,
    share_drawn: i32,
    share_filter: usize,
    /// The filter of the field's sky table row in use.
    pub table_filter: usize,
    /// The grid's objects exist (made when a filter is set, removed by `remove`).
    objects: bool,
}

impl Default for SkyFilter {
    fn default() -> Self {
        Self {
            now: 0,
            previous: 0,
            blend: 0.0,
            speed: 0.0,
            mode: 0,
            breathing: 0,
            wave: 0.0,
            breath: 0,
            alpha: FULL,
            offset: 0,
            old_offset: 0,
            share: 0,
            old_share: 0,
            share_drawn: 0,
            share_filter: 0,
            table_filter: 0,
            objects: false,
        }
    }
}

/// What a filter is drawn with this tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyDraw {
    pub now: usize,
    pub previous: usize,
    pub blend: f32,
    pub mode: i32,
    pub share: i32,
    pub old_share: i32,
    /// Offset of how strongly the grid is laid over the scene (twice the alpha offset, in bytes).
    pub strength: f32,
}

/// The colours of the grid's corners, as the screen gets them: colour and alpha of each node, and the alpha of
/// each quad's lower left corner (which may differ from its node's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyGrid {
    pub rgb: [[u8; 3]; NODES],
    pub alpha: [u8; NODES],
    pub lower_left: [u8; LOWER_LEFT],
}

/// A filter's colours: a, b, g, r bytes from high to low, rows top to bottom.
pub type FilterColors = [u32; NODES];

fn byte(v: u32, i: u32) -> i32 {
    (v >> (8 * i) & 0xFF) as i32
}

/// `v` as a colour byte: clamped to 0..1, then rounded to the nearest, halves to even.
fn color_byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round_ties_even() as u8
}

fn in_place(place: (i32, i32), field: i32, areas: &[i32]) -> bool {
    place.0 == field && (areas.is_empty() || areas.contains(&place.1))
}

impl SkyFilter {
    /// Show filter `index` in `mode`, blending over `ticks` (at once with 0, or in the first fields while changes
    /// are not gradual). `place` is (field, area from 0).
    pub fn set(&mut self, index: usize, mode: i32, ticks: i32, gradual: bool, place: (i32, i32)) {
        if (!gradual && place.0 <= AT_ONCE_FIELDS) || ticks == 0 {
            (self.blend, self.previous, self.speed) = (1.0, index, 1.0);
        } else {
            if place == KEPT_PLACE && self.blend > KEPT_BLEND && self.now == index {
                return;
            }
            (self.blend, self.previous, self.speed) = (0.0, self.now, ticks as f32);
        }
        (self.now, self.mode, self.objects) = (index, mode, true);
    }

    /// Remove the grid's objects: nothing is drawn until a filter is set again.
    pub fn remove(&mut self) {
        self.objects = false;
    }

    /// A field's sky table row is used: the colours are whole again.
    pub fn reset_shares(&mut self) {
        (self.share, self.old_share, self.share_drawn, self.share_filter) = (0, 0, 0, 0);
    }

    pub fn set_breathing(&mut self, kind: i32) {
        (self.breathing, self.wave, self.breath) = (kind, 0.0, 0);
    }

    pub fn set_offset(&mut self, offset: i32) {
        (self.old_offset, self.offset) = (self.offset, offset);
    }

    /// One tick of breathing.
    pub fn breathe(&mut self) {
        self.breath = 0;
        let Some(&(step, reach)) = usize::try_from(self.breathing - 1).ok().and_then(|i| BREATHING.get(i))
        else {
            return;
        };
        self.wave += step;
        self.breath = (sin(self.wave) * reach) as i32;
    }

    /// What an event starts with: no breathing, no colours, filter 0x12 drawn as lines.
    pub fn start_event(&mut self, place: (i32, i32)) {
        self.set_breathing(0);
        self.alpha = 0;
        self.set_offset(0);
        self.set(EVENT_FILTER, EVENT_MODE, 0, false, place);
        self.share = 0;
    }

    /// One tick of drawing in `place`, with or without a picture on the screen: the blend moves on and the
    /// place's percentage of the colours applies. Nothing when no filter is shown.
    pub fn draw(&mut self, place: (i32, i32), picture: bool) -> Option<SkyDraw> {
        if !self.objects || self.now == 0 {
            return None;
        }
        if self.blend < 1.0 {
            self.blend += 1.0 / self.speed;
            if self.blend > 1.0 {
                (self.blend, self.previous, self.old_offset) = (1.0, self.now, self.offset);
            }
        }
        for (field, areas, share) in SHARES {
            if in_place(place, field, areas) {
                self.share = share;
            }
        }
        let (filter, field, areas, share) = FILTER_SHARE;
        if self.table_filter == filter && in_place(place, field, &areas) {
            self.share = share;
        }
        let mut share = self.share;
        if picture && PICTURE_FIELDS.contains(&place.0) {
            share = if share == 0 { 1 } else { share / PERCENT };
        }
        if self.share_filter != self.previous {
            (self.share_filter, self.old_share) = (self.previous, self.share_drawn);
        }
        self.share_drawn = self.share;
        let mut strength = self.breath as f32
            + (self.offset as f32 * self.blend + self.old_offset as f32 * (1.0 - self.blend));
        for (field, areas, offset) in FIXED_OFFSETS {
            if in_place(place, field, areas) {
                strength = offset;
            }
        }
        Some(SkyDraw {
            now: self.now,
            previous: self.previous,
            blend: self.blend,
            mode: self.mode,
            share,
            old_share: self.old_share,
            strength: strength + strength,
        })
    }

    /// The grid's colours from the filter shown (`new`) and the one it blends from (`old`).
    pub fn grid(&self, d: &SkyDraw, new: &FilterColors, old: &FilterColors) -> SkyGrid {
        let b = d.blend;
        let scale = |v: i32, share: i32| if share != 0 { (share * v / PERCENT).min(255) } else { v };
        // The colour of a node, and its alpha (clamped to a byte, or not).
        let node = |colors: &FilterColors, n: usize, share: i32, offset: i32, clamp: bool| {
            let c = colors[n];
            let rgb = [0, 1, 2].map(|i| scale(byte(c, i), share));
            let a = byte(c, 3) + self.breath + offset;
            (rgb, if clamp { a.clamp(0, 255) } else { a })
        };
        let shown = |n: usize, clamp: bool| {
            let (mut rgb, mut a) = node(new, n, d.share, self.offset, clamp);
            if b < 1.0 {
                let (orgb, oa) = node(old, n, d.old_share, self.old_offset, clamp);
                let mix = |o: i32, v: i32| (o as f32 * (1.0 - b) + v as f32 * b) as i32;
                rgb = [0, 1, 2].map(|i| mix(orgb[i], rgb[i]));
                a = mix(oa, a);
            }
            if self.alpha != FULL {
                rgb = rgb.map(|v| self.alpha * v / FULL);
                a = self.alpha * a / FULL;
            }
            (rgb.map(|v| color_byte(v as f32 / 255.0)), color_byte(a as f32 * (1.0 / FULL as f32)))
        };
        let mut g = SkyGrid { rgb: [[0; 3]; NODES], alpha: [0; NODES], lower_left: [0; LOWER_LEFT] };
        for n in 0..NODES {
            (g.rgb[n], g.alpha[n]) = shown(n, true);
        }
        for (i, l) in g.lower_left.iter_mut().enumerate() {
            let n = (i / QUAD_COLUMNS + 1) * COLUMNS + i % QUAD_COLUMNS;
            *l = shown(n, false).1;
        }
        g
    }
}

/// The alpha offset and colour percentage event `event` shows for filter `filter` asked for with `alpha`
/// (`downloaded`: the downloadable story is on).
pub fn event_alpha(event: i32, filter: usize, alpha: i32, downloaded: bool) -> (i32, i32) {
    let found = ALPHA_OVERRIDES
        .iter()
        .take_while(|o| o.0 <= event)
        .filter(|o| o.0 == event && (!o.1 || downloaded))
        .find(|o| usize::try_from(o.2).ok() == Some(filter) && o.3 == alpha);
    found.map_or((alpha, 0), |o| (o.4, o.5))
}

/// Sky table rows (the first ones) a field's light changes may apply to.
pub const LIGHT_ROWS: usize = 0x40;

/// Change the light and ambient colours of row `row` of field `field`'s sky table (the first change listed for it).
pub fn change_lights(field: i32, row: usize, light: &mut [f32; 3], ambient: &mut [f32; 3]) {
    let row = i32::try_from(row).unwrap_or(-1);
    let found = LIGHT_CHANGES
        .iter()
        .take_while(|c| c.0 <= field)
        .find(|c| c.0 == field && (c.1 == row || c.2 == row));
    let Some(&(_, _, _, no_light, no_ambient, [lm, la], [am, aa])) = found else { return };
    for i in 0..3 {
        light[i] = if no_light { 0.0 } else { lm[i] } * light[i] + la[i];
        ambient[i] = if no_ambient { 0.0 } else { am[i] } * ambient[i] + aa[i];
    }
}

/// Whether event `event` skips the sky key of a cut with this filter, alpha and frame.
pub fn skipped_key(event: i32, filter: i32, alpha: i32, frame: i32, downloaded: bool) -> bool {
    SKIPPED_KEYS
        .iter()
        .take_while(|k| k.0 <= event)
        .any(|k| k.0 == event && (!k.1 || downloaded) && k.2 == filter && k.3 == alpha && k.4 == frame)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_blend_in_and_breathe() {
        let mut s = SkyFilter::default();
        s.set(20, MODE_LINES, 0, false, (15, 0));
        s.set(30, MODE_BLEND, 4, true, (15, 0));
        assert_eq!((s.now, s.previous, s.blend), (30, 20, 0.0));
        let d = s.draw((15, 0), false).unwrap();
        assert_eq!((d.blend, d.previous), (0.25, 20));
        for _ in 0..3 {
            s.draw((15, 0), false);
        }
        // Landing on 1 exactly ends the blend without passing the filter on (only going past 1 does).
        assert_eq!((s.blend, s.previous), (1.0, 20));
        // Over 10 ticks the steps add up to just over 1.
        s.set(31, MODE_BLEND, 10, true, (15, 0));
        for _ in 0..10 {
            s.draw((15, 0), false);
        }
        assert_eq!((s.blend, s.previous, s.old_offset), (1.0, 31, s.offset));
        s.set_breathing(4);
        s.breathe();
        assert_eq!(s.breath, (sin(0.1) * 48.0) as i32);
    }

    #[test]
    fn places_and_pictures_change_the_colour_share() {
        let mut s = SkyFilter::default();
        s.set(20, MODE_LINES, 0, false, (0x14, 0x10));
        assert_eq!(s.draw((0x14, 0x10), false).unwrap().share, 200);
        assert_eq!(s.draw((0x14, 0x10), true).unwrap().share, 2);
        let d = s.draw((3, 0), false).unwrap();
        assert_eq!(d.strength, -150.0);
    }

    #[test]
    fn grids_take_colours_alphas_and_the_lower_left_corner() {
        let mut s = SkyFilter::default();
        s.set(1, MODE_BLEND, 0, false, (15, 0));
        s.set_offset(-60);
        let mut colors = [0x4040_8020u32; NODES];
        colors[COLUMNS] = 0x2000_0000;
        let d = s.draw((15, 0), false).unwrap();
        let g = s.grid(&d, &colors, &colors);
        assert_eq!((g.rgb[0], g.alpha[0]), ([0x20, 0x80, 0x40], 8));
        // 0x20 - 60 is negative: clamped to 0 either way once it is a byte.
        assert_eq!((g.alpha[COLUMNS], g.lower_left[0]), (0, 0));
    }

    #[test]
    fn fields_change_their_sky_lights() {
        let (mut l, mut a) = ([0.5; 3], [0.5; 3]);
        change_lights(2, 1, &mut l, &mut a);
        assert_eq!((l, a), ([0.5; 3], [0.7, 0.32, 0.38]));
        let (mut l, mut a) = ([0.5; 3], [0.5; 3]);
        change_lights(2, 0, &mut l, &mut a);
        assert_eq!((l, a), ([0.5; 3], [0.5; 3]));
    }

    #[test]
    fn events_override_alphas_and_skip_keys() {
        assert_eq!(event_alpha(601, 20, 0, false), (-40, 0));
        assert_eq!(event_alpha(601, 20, 5, false), (5, 0));
        assert!(skipped_key(634, 23, 88, 440, false));
        assert!(!skipped_key(634, 23, 88, 441, false));
    }
}
