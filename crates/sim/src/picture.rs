//! Pictures scripts show: each one a process of its own (ending with the script that loaded it), placed on a
//! 512 by 384 screen and moved, faded and zoomed over time.

use crate::field::{self, FieldView};
use crate::process::{ProcessFn, ProcessId, Scheduler};
use crate::script_process::ScriptProcessHost;

/// The pictures' process and its priority.
const PROCESS: &str = "Picture";
const PRIORITY: u32 = 0x2AFE;
/// Alpha of a picture fully shown, and the zoom (percent) of one at its size.
const FULL_ALPHA: i32 = 0x80;
const FULL_ZOOM: i32 = 100;
/// The screen pictures are placed on, and the interface's.
const PLACE_SCREEN: [f32; 2] = [512.0, 384.0];
const SCREEN: [f32; 2] = [1920.0, 1080.0];
/// Events whose pictures stand in a frame; there they are not placed by the small screen but from here (top left
/// corner on the interface), and shown so much larger.
const FRAMED_EVENTS: std::ops::Range<i32> = 0x2C6..0x2D2;
const FRAME_CORNER: [f32; 2] = [427.6, 43.7];
const FRAME_SCALE: f32 = 1.1;
/// Pictures of these names hide the field's map while they exist.
const MAP_HIDING: [&str; 3] = ["f020_bg01", "f031_bg01", "f035_bg01"];
/// A picture that does not darken the sky filter (when it is the only image of its file).
const PLAIN_PICTURE: &str = "aibo";
/// A picture folder with a picture per language, and the endings of their names by language number.
const LANGUAGE_FOLDER: &str = "e756";
const LANGUAGE_ENDINGS: [&str; 8] = ["", "_en", "_fr", "_it", "_de", "_es", "_zh", "_ko"];
/// Draw priorities: pictures from this one down to 0 are drawn, the lower over the higher.
const LOWEST_PRIORITY: i32 = 4;

/// A change of values over ticks: from, to, ticks in all, ticks left.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Change<T> {
    from: T,
    to: T,
    time: i32,
    left: i32,
}

/// A picture's state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picture {
    /// The interface's number of the picture.
    number: i32,
    shown: bool,
    pos: [i32; 2],
    alpha: i32,
    zoom: f32,
    priority: i32,
    moving: Change<[i32; 2]>,
    fading: Change<i32>,
    zooming: Change<i32>,
    hides_map: bool,
    framed: bool,
}

impl Picture {
    fn new(number: i32, hides_map: bool) -> Self {
        Self {
            number,
            alpha: FULL_ALPHA,
            zoom: FULL_ZOOM as f32,
            fading: Change { from: FULL_ALPHA, to: FULL_ALPHA, ..Change::default() },
            zooming: Change { from: FULL_ZOOM, to: FULL_ZOOM, ..Change::default() },
            hides_map,
            ..Self::default()
        }
    }

    /// One tick while shown: the changes move on.
    fn step(&mut self) {
        let m = &mut self.moving;
        if m.left > 0 {
            m.left -= 1;
            let k = m.time - m.left;
            self.pos = std::array::from_fn(|i| (m.to[i] - m.from[i]) * k / m.time + m.from[i]);
        }
        let f = &mut self.fading;
        if f.left > 0 {
            f.left -= 1;
            self.alpha = ((f.to - f.from) * (f.time - f.left) / f.time + f.from).clamp(0, FULL_ALPHA);
        }
        let z = &mut self.zooming;
        if z.left > 0 {
            z.left -= 1;
            self.zoom = (z.to - z.from) as f32 * (z.time - z.left) as f32 / z.time as f32 + z.from as f32;
        }
    }

    /// Where the picture of `size` (pixels) stands on the interface: its top left corner, its scale and alpha.
    fn place(&self, size: [f32; 2]) -> PicturePlace {
        let z = self.zoom;
        let at = |i: usize| {
            let grown = size[i] * z / 100.0 - size[i];
            (self.pos[i] as f32 - grown * 0.5) * (SCREEN[i] / PLACE_SCREEN[i])
        };
        let framed = |i: usize| FRAME_CORNER[i] + self.pos[i] as f32 - (size[i] * z / 100.0 - size[i]) * 0.5;
        PicturePlace {
            top_left: if self.framed { [framed(0), framed(1)] } else { [at(0), at(1)] },
            scale: z / 100.0 * if self.framed { FRAME_SCALE } else { 1.0 },
            alpha: self.alpha as f32 / FULL_ALPHA as f32,
            depth: LOWEST_PRIORITY - self.priority,
        }
    }
}

/// How a picture is drawn: top left corner on the 1920 by 1080 interface, scale, alpha, and its depth among the
/// pictures (higher over lower).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PicturePlace {
    pub top_left: [f32; 2],
    pub scale: f32,
    pub alpha: f32,
    pub depth: i32,
}

/// Load the picture at `path` for script process `script`. Its number for the script (0: none).
pub fn load<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>, script: ProcessId, path: &str) -> i32 {
    let event = ctx.scene().event;
    let mut path = path.to_string();
    if path.to_lowercase().contains(LANGUAGE_FOLDER) {
        let ending = LANGUAGE_ENDINGS.get(ctx.text_language()).copied().unwrap_or("");
        path = match path.rsplit_once('.') {
            Some((stem, ext)) => format!("{stem}{ending}.{ext}"),
            None => format!("{path}{ending}"),
        };
    }
    let name = path.rsplit('/').next().unwrap_or(&path).split('.').next().unwrap_or("").to_string();
    let number = field::load_picture(ctx, &path);
    let (count, _) = ctx.field_view().picture_size(number).unwrap_or((0, [0.0; 2]));
    ctx.field().set_plain_picture(count == 1 && name == PLAIN_PICTURE);
    let picture = Picture {
        framed: FRAMED_EVENTS.contains(&event),
        ..Picture::new(number, MAP_HIDING.contains(&name.as_str()))
    };
    let Some(id) = s.start(
        PROCESS,
        PRIORITY,
        1,
        1,
        Some(ProcessFn(run::<C>)),
        Some(ProcessFn(end::<C>)),
        Some(Box::new(picture)),
    ) else {
        return 0;
    };
    ctx.field().pictures += 1;
    s.link(Some(script), id);
    s.unique_id(id)
}

fn picture<C>(s: &mut Scheduler<C>, unique: i32) -> Option<&mut Picture> {
    let id = s.find_by_unique_id(unique)?;
    s.data_mut(id)?.downcast_mut::<Picture>()
}

/// Show or hide picture `unique`.
pub fn show<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>, unique: i32, shown: bool) {
    let Some(p) = picture(s, unique) else { return };
    p.shown = shown;
    let number = p.number;
    ctx.field_view().show_picture(number, shown);
}

/// Remove picture `unique` (its process ends).
pub fn remove<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>, unique: i32) {
    if let Some(id) = s.find_by_unique_id(unique) {
        s.kill(ctx, id, 1);
    }
}

/// Move picture `unique` from (x0, y0) to (x1, y1) over `time` ticks.
pub fn set_pos<C>(s: &mut Scheduler<C>, unique: i32, from: [i32; 2], to: [i32; 2], time: i32) {
    let Some(p) = picture(s, unique) else { return };
    p.pos = from;
    p.moving = Change { from, to, time, left: time };
}

/// Fade picture `unique` from `from` to `to` over `time` ticks.
pub fn set_alpha<C>(s: &mut Scheduler<C>, unique: i32, from: i32, to: i32, time: i32) {
    let Some(p) = picture(s, unique) else { return };
    p.alpha = from;
    p.fading = Change { from, to, time, left: time };
}

/// Zoom picture `unique` from `from` to `to` percent over `time` ticks.
pub fn set_zoom<C>(s: &mut Scheduler<C>, unique: i32, from: i32, to: i32, time: i32) {
    let Some(p) = picture(s, unique) else { return };
    p.zoom = from as f32;
    p.zooming = Change { from, to, time, left: time };
}

/// Set picture `unique`'s draw priority.
pub fn set_priority<C>(s: &mut Scheduler<C>, unique: i32, priority: i32) {
    if let Some(p) = picture(s, unique) {
        p.priority = priority;
    }
}

/// Whether picture `unique` is still changing: 0 in any way, 1 moving, 2 fading, 3 zooming.
pub fn changing<C>(s: &mut Scheduler<C>, unique: i32, what: i32) -> bool {
    let Some(p) = picture(s, unique) else { return false };
    let bits = i32::from(p.moving.left != 0)
        | i32::from(p.fading.left != 0) << 1
        | i32::from(p.zooming.left != 0) << 2;
    match what {
        0 => bits != 0,
        1..=3 => bits >> (what - 1) & 1 != 0,
        _ => false,
    }
}

fn run<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    let p = s.data_mut(id)?.downcast_mut::<Picture>()?;
    if p.hides_map {
        ctx.scene().map_hidden = true;
    }
    if !p.shown {
        return None;
    }
    p.step();
    let p = p.clone();
    ctx.field().picture_shown();
    let view: &mut dyn FieldView = ctx.field_view();
    if p.framed {
        view.show_picture_frame(true);
    }
    if let Some((_, size)) = view.picture_size(p.number) {
        view.place_picture(p.number, p.place(size));
    }
    None
}

fn end<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    if let Some(p) = s.data_mut(id).and_then(|d| d.downcast_mut::<Picture>()) {
        let number = p.number;
        ctx.field_view().remove_picture(number);
    }
    if ctx.field().picture_removed() {
        ctx.field_view().show_picture_frame(false);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_move_fade_and_zoom() {
        let mut p = Picture::new(1, false);
        (p.pos, p.moving) = ([0, 0], Change { from: [0, 0], to: [100, 50], time: 4, left: 4 });
        p.fading = Change { from: 0x80, to: 0, time: 2, left: 2 };
        p.step();
        assert_eq!((p.pos, p.alpha), ([25, 12], 0x40));
        p.step();
        assert_eq!(p.alpha, 0);
        let at = p.place([200.0, 100.0]);
        assert_eq!((at.top_left, at.scale, at.depth), ([50.0 * 3.75, 25.0 * 1080.0 / 384.0], 1.0, 4));
        p.zoom = 150.0;
        // In a frame: larger, the middle of the picture on the frame's.
        let framed = Picture { framed: true, pos: [0; 2], zoom: 100.0, ..p.clone() }.place([968.0, 726.0]);
        assert!((framed.top_left[0] + 968.0 * framed.scale * 0.5 - 960.0).abs() < 0.01);
        assert!((framed.scale - 1.1).abs() < 1e-6 && framed.top_left[1] == 43.7);
        // Zooming in keeps the picture's middle where it was.
        let at = p.place([200.0, 100.0]);
        assert_eq!(at.top_left[0], (50.0 - 50.0) * 3.75);
    }
}
