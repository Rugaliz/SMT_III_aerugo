//! The localization credits, from the main menu: lines rising over a black screen.

use std::rc::Rc;

use crate::process::{ProcessFn, ProcessId, Scheduler};
use crate::sequence::{self, CallData, SequenceHooks};
use crate::title::{self, TitleHost};

pub const SEQUENCE: i32 = 0x11;
/// The title comes back with its menu.
const TITLE_MENU: i32 = 2;

const PROCESS: &str = "Credits";
const PRIORITY: u32 = 0x2B19;

const FADE_IN: u16 = 60;
const FADE_OUT: u16 = 40;

const PAD_FASTER: u32 = 1;
const PAD_CANCEL: u32 = 3;

const MUSIC: &str = "MENU_IPS";
/// Groups of sounds loaded with the credits.
const SOUNDS: &str = "staff";
const SOUND_GROUPS: [i32; 2] = [2, 4];

/// The lines: the numbers of their left and right text (-1: none) and when they come.
const LINES: &str = include_str!("credits.tsv");

/// Objects texts are shown with.
pub const TEXTS: [usize; KINDS] = [19, 19, 20];
pub const KINDS: usize = 3;
/// What a text is: on the left, on the right, or on its own in the middle.
const LEFT: usize = 0;
const RIGHT: usize = 1;
const MIDDLE: usize = 2;
/// Where texts start.
const STARTS: [[f32; 2]; KINDS] = [[-448.0, -606.0], [608.0, -606.0], [176.0, -606.0]];
/// Texts that got this high are done.
const DONE: f32 = 600.0;
/// The last line stays here.
const LAST_PLACE: f32 = -100.0;
/// How fast texts rise, usually and while the button is held.
const SPEED: f32 = 7.5;
const SPEED_FASTER: f32 = 15.0;
/// Before the first tick that looks at the button.
const SPEED_FIRST: f32 = 4.5;

/// The logo: where it starts, and when it rises.
const LOGO_START: [f32; 2] = [180.0, -1350.0];
const LOGO_TIME: i32 = 6101;
const LOGO_LASTS: i32 = 700;

/// Ticks of a second, and what the end's time is reckoned from.
const FRAME: i32 = 30;
const END_LINES: i32 = 224;
const END_WAIT: i32 = 6;

/// The screen.
pub trait CreditsView {
    fn load(&mut self);
    fn unload(&mut self);
    /// Give text `index` of a kind a line, placed.
    fn set_text(&mut self, kind: usize, index: usize, text: &str, pos: [f32; 2]);
    fn place_text(&mut self, kind: usize, index: usize, pos: [f32; 2]);
    fn place_logo(&mut self, pos: [f32; 2]);
}

pub trait CreditsHost: TitleHost {
    fn credits(&mut self) -> &mut Credits;
    fn credits_view(&mut self) -> &mut dyn CreditsView;
    fn load_credits_sounds(&mut self, group: i32, key: &str);
    fn play_music(&mut self, name: &str);
    fn stop_music(&mut self, name: &str);
}

#[derive(Clone, Debug, Default)]
struct Line {
    texts: [Option<String>; 2],
    time: i32,
    /// The objects showing it.
    shown: [Option<usize>; KINDS],
    done: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Step {
    #[default]
    Start,
    Run,
    End,
}

#[derive(Clone, Debug, Default)]
pub struct Credits {
    lines: Vec<Line>,
    heights: [Vec<f32>; KINDS],
    next: [usize; KINDS],
    step: Step,
    time: i32,
    speed: f32,
    logo: Option<f32>,
    /// The last line has come to its place: lines in the middle stay.
    still: bool,
    /// The closing fade began.
    closing: bool,
}

/// The sequence's hooks.
pub fn hooks<C: CreditsHost>() -> SequenceHooks<C> {
    SequenceHooks { start: Some(start::<C>), end: Some(end::<C>), check: None }
}

fn start<C: CreditsHost>(ctx: &mut C, s: &mut Scheduler<C>, _back: bool, _data: Option<CallData>) -> i32 {
    let mut lines = Vec::new();
    for l in LINES.lines() {
        let mut fields = l.split('\t').map(|f| f.parse::<i64>().unwrap_or(-1));
        let mut text = || {
            let n = usize::try_from(fields.next().unwrap_or(-1)).ok()?;
            Some(ctx.fixed_text(n))
        };
        let texts = [text(), text()];
        let time = fields.next().unwrap_or(0) as i32;
        lines.push(Line { texts, time, ..Line::default() });
    }
    *ctx.credits() =
        Credits { lines, heights: TEXTS.map(|n| vec![0.0; n]), speed: SPEED_FIRST, ..Credits::default() };
    s.start(PROCESS, PRIORITY, 0, 0, Some(ProcessFn(run::<C>)), Some(ProcessFn(shutdown::<C>)), None);
    -1
}

fn end<C: CreditsHost>(ctx: &mut C, s: &mut Scheduler<C>) -> i32 {
    s.kill_by_name(ctx, PROCESS, 1);
    0
}

fn shutdown<C: CreditsHost>(ctx: &mut C, _: &mut Scheduler<C>, _: ProcessId) -> Option<ProcessFn<C>> {
    ctx.stop_music(MUSIC);
    ctx.credits_view().unload();
    None
}

fn run<C: CreditsHost>(ctx: &mut C, s: &mut Scheduler<C>, _: ProcessId) -> Option<ProcessFn<C>> {
    if ctx.credits().step == Step::Start {
        ctx.credits_view().load();
    }
    for i in 0..ctx.credits().lines.len() {
        move_line(ctx, i);
    }
    match ctx.credits().step {
        Step::Start => {
            ctx.fade().fade_in(0, 0, 0, FADE_IN);
            for group in SOUND_GROUPS {
                ctx.load_credits_sounds(group, SOUNDS);
            }
            ctx.play_music(MUSIC);
            let c = ctx.credits();
            (c.step, c.time) = (Step::Run, 0);
        }
        Step::Run => go_on(ctx, s),
        Step::End => {}
    }
    None
}

/// Show and raise a line.
fn move_line<C: CreditsHost>(ctx: &mut C, i: usize) {
    let c = ctx.credits();
    let last = c.lines.len() - 1;
    if i == last
        && let Some(k) = c.lines[i].shown[MIDDLE]
        && c.heights[MIDDLE][k] >= LAST_PLACE
    {
        c.still = true;
    }
    if c.lines[i].time > c.time / 2 {
        return;
    }
    let high = |c: &Credits, kind: usize| c.lines[i].shown[kind].is_some_and(|k| c.heights[kind][k] >= DONE);
    if (0..KINDS).any(|kind| high(c, kind)) {
        c.lines[i].done = true;
    }
    let l = &mut c.lines[i];
    if l.done {
        l.shown = [None; KINDS];
        return;
    }
    if l.texts[0].is_some() && l.texts[1].is_none() {
        raise(ctx, i, MIDDLE);
    } else {
        if l.texts[0].is_some() {
            raise(ctx, i, LEFT);
        }
        raise(ctx, i, RIGHT);
    }
}

fn raise<C: CreditsHost>(ctx: &mut C, i: usize, kind: usize) {
    let c = ctx.credits();
    match c.lines[i].shown[kind] {
        None => {
            let k = c.next[kind];
            c.next[kind] = (k + 1) % TEXTS[kind];
            c.lines[i].shown[kind] = Some(k);
            c.heights[kind][k] = STARTS[kind][1];
            let text = c.lines[i].texts[usize::from(kind == RIGHT)].clone().unwrap_or_default();
            ctx.credits_view().set_text(kind, k, &text, STARTS[kind]);
        }
        Some(_) if kind == MIDDLE && c.still => {}
        Some(k) => {
            c.heights[kind][k] += c.speed;
            let pos = [STARTS[kind][0], c.heights[kind][k]];
            ctx.credits_view().place_text(kind, k, pos);
        }
    }
}

fn go_on<C: CreditsHost>(ctx: &mut C, s: &mut Scheduler<C>) {
    ctx.credits().time += 2;
    move_logo(ctx);
    if ctx.pad_trigger(PAD_CANCEL) {
        return back(s);
    }
    let c = ctx.credits();
    c.speed = SPEED;
    if ctx.pad_press(PAD_FASTER) {
        let c = ctx.credits();
        c.time += 2;
        c.speed = SPEED_FASTER;
    }
    let c = ctx.credits();
    let last = c.lines.last().map_or(0, |l| l.time);
    let lines = (last + END_LINES) / (FRAME / 2);
    let time = c.time;
    if time <= (lines + END_WAIT) * FRAME {
        // Begun again every tick until then: only its last time goes through.
        c.closing = true;
        ctx.fade().fade_out(0, 0, 0, FADE_OUT);
    }
    if !ctx.credits().closing || ctx.fade().is_fading() || time / FRAME <= lines {
        return;
    }
    ctx.credits().step = Step::End;
    back(s);
}

fn back<C: CreditsHost>(s: &mut Scheduler<C>) {
    sequence::call(s, title::SEQUENCE, Some(Rc::new(TITLE_MENU) as CallData), 0, false);
}

fn move_logo<C: CreditsHost>(ctx: &mut C) {
    let c = ctx.credits();
    let y = match c.logo {
        None => LOGO_START[1],
        Some(y) => y,
    };
    let over = c.time - LOGO_TIME * 2;
    let rises = over > 0 && over / 2 < LOGO_LASTS;
    let y = if rises { y + c.speed } else { y };
    if c.logo != Some(y) {
        c.logo = Some(y);
        ctx.credits_view().place_logo([LOGO_START[0], y]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_come_in_order() {
        let times: Vec<i32> =
            LINES.lines().map(|l| l.rsplit('\t').next().unwrap().parse().unwrap()).collect();
        assert_eq!(times.len(), 262);
        assert!(times.is_sorted());
        assert_eq!(times.last(), Some(&9288));
    }
}
