//! Terminals: the menu over the terminal's own event, travelling to another one, and saving.
//!
//! Not ported: the terminals of downloadable contents in the list, and achievements.

use std::rc::Rc;

use crate::camp::{CHOSEN, PLAIN, REFUSED, Row};
use crate::config::Cursor;
use crate::cut;
use crate::encounter;
use crate::event;
use crate::facility::Visit;
use crate::field;
use crate::global::GlobalWork;
use crate::guide::{GuideOp, StepHint};
use crate::input::Check;
use crate::load_game::{self, LoadHost};
use crate::movie;
use crate::process::{ProcessFn, ProcessId, Scheduler};
use crate::scene;
use crate::script::Script;
use crate::script_process::{self, ScriptProcessHost};
use crate::sequence::{CallData, SequenceHooks};

pub const SEQUENCE: i32 = 0x20;
const PROCESS: &str = "terminal";
const PRIORITY: u32 = 0x404;

const BUNDLE: &str = "e804";
const TEXTS: [(&str, &str); 2] = [("e804", "TERMINAL_MES_DATA"), ("common", "FACILITY")];
/// What the terminal says: its script and its procedures.
const SCRIPT: &str = "dds3data/facility/scr/terminal/message.bf.bytes";
const SCRIPT_PRIORITY: u32 = 2000;
const GREETING: usize = 0;
const SMALL_GREETING: usize = 1;
const SAY_LIST: usize = 2;
const SAY_CONFIRM: usize = 3;
/// The signal of the confirmation refused.
const NO: usize = 2;
const MUSIC: &str = "TERM_BGM01";

/// The events terminals stand in: the usual one, the small ones', and that of a few.
const USUAL: i32 = 0x324;
const SMALL: i32 = 0x325;
const OTHER: i32 = 0x326;
const OTHERS: [i32; 4] = [0x12, 0x13, 0x17, 0x18];
/// The event whose third entry goes after someone.
const PURSUIT: i32 = 0x296;

/// The entries' places, and their texts: the usual ones, those of the pursuit, and a small terminal's.
const TRAVEL: usize = 0;
const SAVE: usize = 1;
const TALK: usize = 2;
const ENTRIES: usize = 4;
const TEXT_USUAL: usize = 0;
const TEXT_PURSUIT: usize = 4;
const TEXT_SMALL: usize = 8;
const TEXT_TITLE: usize = 12;

/// The order terminals are listed in, and the rows shown.
const ORDER: [i32; 19] = [1, 2, 3, 4, 5, 7, 20, 8, 9, 21, 22, 11, 14, 12, 13, 15, 16, 17, 25];
const ROWS: usize = 7;
/// The downloadable labyrinth's terminals, and their flags.
const LABYRINTH: [i32; 2] = [0x20, 0x21];
const LABYRINTH_VISITED: i32 = 0x3C4;
const LABYRINTH_LISTED: i32 = 0x4C1;
/// While this is set, the original does not go back to the field from here by itself.
const HELD_BACK: i32 = 0x3A;

const FADE: u16 = 20;
const FADE_SAVE: u16 = 10;
/// Ticks the menu does not answer after it came.
const ANSWERS_AFTER: i32 = 5;
/// The movie of travelling, and the cuts: arriving, and leaving a small terminal.
const TRAVEL_MOVIE: i32 = 3;
const ARRIVING: (i32, i32) = (USUAL, 0x1E);
const LEAVING_SMALL: (i32, i32) = (SMALL, 0x32);

const SE_CURSOR: &str = "COMSE_SE00";
const SE_OK: &str = "COMSE_SE08";
const SE_CANCEL: &str = "COMSE_SE0A";
const SE_REFUSED: &str = "COMSE_SE0D";

/// How far the terminal's event has come.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum EventStage {
    #[default]
    Off,
    /// Started; the menu waits for its script to ask for it.
    Starting,
    Running,
    /// The script is to have someone talk, and is doing so.
    Talk,
    Talking,
}

/// What a facility and the scripts running in it tell each other.
#[derive(Clone, Debug, Default)]
pub struct Facility {
    pub signals: [bool; 8],
    pub values: [i32; 16],
    /// Where the guest of a fountain or shop came from.
    pub(crate) visit: Visit,
    open: bool,
    /// The event's script may go on: the menu is over.
    over: bool,
    event: EventStage,
    /// Entries scripts refuse; whether the talk entry is shown.
    refused: [bool; ENTRIES],
    talk: bool,
    /// The menu is to be shown again after a talk.
    again: bool,
}

impl Facility {
    /// A fountain or shop entered from the field.
    pub(crate) fn visited(visit: Visit) -> Self {
        Self { visit, ..Self::default() }
    }

    /// The event's script asks after the menu: 0 it is over, 2 someone is to talk; none while it goes on (the script
    /// waits).
    pub fn ask(&mut self) -> Option<i32> {
        if self.over || !self.open {
            return Some(0);
        }
        match self.event {
            EventStage::Starting => self.event = EventStage::Running,
            EventStage::Talk => {
                self.event = EventStage::Talking;
                return Some(2);
            }
            EventStage::Talking => (self.event, self.again) = (EventStage::Running, true),
            _ => {}
        }
        None
    }

    /// Scripts refuse entry `n`, or none (None) any longer.
    pub fn refuse(&mut self, n: Option<usize>) {
        match n {
            Some(n) => {
                if let Some(r) = self.refused.get_mut(n) {
                    *r = true;
                }
            }
            None => self.refused = [false; ENTRIES],
        }
    }

    pub fn show_talk(&mut self, shown: bool) {
        self.talk = shown;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Step {
    #[default]
    Root,
    List,
    Confirm,
    Travel(Travel),
    /// The picture goes dark before the save screen, it is open, and the terminal comes back.
    ToSave,
    Saving,
    Back,
    Talking,
    Leaving,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Travel {
    Dark,
    /// From a large terminal: the movie is to start, comes, plays; then the cut.
    Movie,
    MovieComes,
    MoviePlays,
    /// From a small one: its cut first.
    Cut,
    CutRuns,
    Arrives,
}

#[derive(Clone, Debug, Default)]
struct Terminal {
    small: bool,
    number: i32,
    step: Step,
    /// The step was just entered.
    entered: bool,
    waited: i32,
    script: Option<Rc<Script>>,
    saying: Option<ProcessId>,
    list: Vec<i32>,
    /// The entries shown, by place.
    entries: Vec<usize>,
    root: Cursor,
    at: List,
    /// The cuts travelling loaded: the first, and the arrival.
    cuts: [i32; 2],
    hint: StepHint,
}

/// The list's window: the first row shown, the row chosen in it, and as a [`Cursor`]'s stop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct List {
    top: usize,
    row: usize,
    stop: i32,
}

impl List {
    fn at(&self) -> usize {
        self.top + self.row
    }

    /// The cursor goes to the window's end before the window moves.
    fn step(&mut self, by: i32, len: usize) {
        if len < 2 {
            self.stop = 2;
        } else if by == 0 {
            self.stop = 0;
        } else if self.stop != 0 {
            self.stop = 2;
        } else {
            let window = len.min(ROWS);
            if by < 0 {
                match (self.top, self.row) {
                    (0, 0) => (self.top, self.row) = (len - window, window - 1),
                    (_, 0) => self.top -= 1,
                    _ => self.row -= 1,
                }
            } else if self.at() == len - 1 {
                (self.top, self.row) = (0, 0);
            } else if self.row + 1 == window {
                self.top += 1;
            } else {
                self.row += 1;
            }
            let end = if by < 0 { 0 } else { len - 1 };
            self.stop = i32::from(self.at() == end);
        }
    }
}

/// The terminal's interface as it is one tick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalScreen {
    /// Where it is.
    pub name: String,
    /// The entries, and the one under the cursor.
    pub entries: Option<(Vec<Row>, Option<usize>)>,
    pub list: Option<ListScreen>,
}

/// The terminals to travel to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListScreen {
    pub title: String,
    pub rows: Vec<Row>,
    pub cursor: usize,
    /// The first row shown, and how many there are.
    pub top: usize,
    pub len: usize,
}

/// The hooks of the terminals' sequence.
pub fn hooks<C: LoadHost>() -> SequenceHooks<C> {
    SequenceHooks { start: Some(start::<C>), end: Some(end::<C>), check: Some(check::<C>) }
}

/// Entering: the call data is the terminal, whether it is a small one and its number.
fn start<C: LoadHost>(ctx: &mut C, s: &mut Scheduler<C>, _back: bool, data: Option<CallData>) -> i32 {
    let Some(&(small, number)) = data.as_ref().and_then(|d| d.downcast_ref::<(bool, i32)>()) else {
        log::error!("terminal sequence entered without a terminal");
        return 1;
    };
    log::info!("terminal {number} (small: {small})");
    ctx.scene().remove_sky_filter();
    ctx.load_event_bundle(BUNDLE);
    for (key, name) in TEXTS {
        ctx.load_more_text(key, name);
    }
    encounter::reset(ctx.global());
    let script = ctx.event_file(BUNDLE, SCRIPT).map(|d| Script::parse(&d));
    let script = match script {
        Some(Ok(s)) => Some(Rc::new(s)),
        Some(Err(e)) => {
            log::error!("the terminal's script: {e}");
            None
        }
        None => None,
    };
    ctx.field().facility = Facility { open: true, ..Facility::default() };
    let mut w = Terminal { small, number, script, entered: true, ..Terminal::default() };
    w.arrive(ctx);
    s.start(PROCESS, PRIORITY, 1, 1, Some(ProcessFn(run::<C>)), None, Some(Box::new(w)));
    1
}

fn check<C: LoadHost>(_: &mut C, s: &mut Scheduler<C>) -> i32 {
    i32::from(s.find_by_name(PROCESS).is_none())
}

/// Leaving: back to the field, at the terminal.
fn end<C: LoadHost>(ctx: &mut C, s: &mut Scheduler<C>) -> i32 {
    s.kill_by_name(ctx, PROCESS, 1);
    if load_game::is_open(s) {
        load_game::close(ctx, s);
    }
    end_event(ctx, s, true);
    ctx.field_view().show_terminal(None);
    ctx.field().facility = Facility::default();
    ctx.with_messages(|m, env| m.put_away(env.view));
    // An event left from here has called what follows.
    if ctx.global().flag(HELD_BACK) {
        return 0;
    }
    // (Leaving by itself, the next sequence is none in particular: 0.)
    if crate::sequence::next_sequence(s) > 0 || field::goes_on(ctx, s) {
        return 0;
    }
    let (small, number) = ctx.global().terminal;
    field::call_terminal(ctx, s, small, number);
    0
}

/// The event a terminal stands in, and whether travelling is hidden there.
fn event_of(g: &GlobalWork, small: bool, number: i32) -> (i32, bool) {
    let set = |n| g.flag(n);
    if small {
        return (SMALL, !set(0xD));
    }
    match number {
        1 | 2 if set(0xD) => (USUAL, false),
        1 if set(9) => (USUAL, true),
        1 => (0x26B, true),
        2 if set(9) && set(10) => (0x26F, true),
        2 => (USUAL, true),
        3 if !set(0x34) && set(0xE) => (0x280, false),
        9 if !set(0x53) => {
            let stages = [(0x4F, PURSUIT), (0x4B, 0x294), (0x44, 0x290), (0x3E, 0x28C)];
            (stages.into_iter().find(|s| set(s.0)).map_or(0x286, |s| s.1), false)
        }
        n if OTHERS.contains(&n) => (OTHER, true),
        _ => (USUAL, false),
    }
}

/// End the terminal's event: its script and scene (and the music).
fn end_event<C: LoadHost>(ctx: &mut C, s: &mut Scheduler<C>, music: bool) {
    if music {
        let (sounds, backend) = ctx.sounds();
        let n = sounds.music_number(MUSIC);
        sounds.fade_out_music_number(backend, n);
    }
    let was = std::mem::take(&mut ctx.field().facility.event);
    if was != EventStage::Off {
        event::stop(ctx, s);
    }
}

fn play_music<C: LoadHost>(ctx: &mut C) {
    let (sounds, backend) = ctx.sounds();
    sounds.play_music_named(backend, MUSIC);
}

fn se<C: ScriptProcessHost>(ctx: &mut C, name: &str) {
    let (sounds, backend) = ctx.sounds();
    sounds.play_effect_named(backend, name);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Ok,
    Cancel,
    Row(i32),
}

fn key<C: LoadHost>(ctx: &C) -> Option<Key> {
    let pad = |b, check| ctx.name_pad(b, 0, check);
    if pad(1, Check::Trigger) {
        Some(Key::Ok)
    } else if pad(3, Check::Trigger) {
        Some(Key::Cancel)
    } else if pad(6, Check::Repeat) {
        Some(Key::Row(-1))
    } else if pad(7, Check::Repeat) {
        Some(Key::Row(1))
    } else {
        None
    }
}

fn run<C: LoadHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    let mut w = s.data_mut(id)?.downcast_mut::<Terminal>()?.clone();
    let over = w.tick(ctx, s, id);
    if over {
        w.say(ctx, s, None);
        ctx.guide(GuideOp::Off);
        ctx.field_view().show_terminal(None);
        s.request_end(id);
        return None;
    }
    let hint = match w.step {
        // (Not before the menu answers: a scene may come first.)
        Step::Root if w.waited >= ANSWERS_AFTER => Some("TML01"),
        Step::List => Some("TML02"),
        Step::Confirm => Some("TML03"),
        _ => None,
    };
    // (The save screen has hints of its own.)
    if !matches!(w.step, Step::Saving)
        && let Some(op) = w.hint.step(hint)
    {
        ctx.guide(op);
    }
    let screen = w.screen(ctx);
    ctx.field_view().show_terminal(screen.as_ref());
    if let Some(d) = s.data_mut(id).and_then(|d| d.downcast_mut::<Terminal>()) {
        *d = w;
    }
    None
}

/// Let a loaded cut of `event` run, in a scene of that event.
fn play_cut<C: LoadHost>(ctx: &mut C, s: &mut Scheduler<C>, event: i32, cut: i32) {
    ctx.scene().begin(event);
    cut::start(s, cut);
}

/// Whether a cut or script is over.
fn over<C>(s: &Scheduler<C>, unique: i32) -> bool {
    s.find_by_unique_id(unique).is_none()
}

impl Terminal {
    fn event(&self, g: &GlobalWork) -> i32 {
        event_of(g, self.small, self.number).0
    }

    /// Stand at a terminal: its list and its entries.
    fn arrive<C: LoadHost>(&mut self, ctx: &mut C) {
        ctx.global().terminal = (self.small, self.number);
        self.list.clear();
        for n in ORDER {
            let flag = ctx.terminal(false, n).map_or(0, |t| t.1);
            if (self.small || n != self.number) && flag != 0 && ctx.global().flag(flag) {
                self.list.push(n);
            }
        }
        if ctx.global().flag(LABYRINTH_LISTED) {
            log::warn!("the downloadable terminals are not ported: they are not listed");
        }
        (self.root, self.at) = Default::default();
    }

    /// The entries as they stand now.
    fn renew_entries<C: LoadHost>(&mut self, ctx: &mut C) {
        let hides = event_of(ctx.global(), self.small, self.number).1;
        let talk = ctx.field().facility.talk;
        self.entries = (0..ENTRIES).filter(|&e| !(e == TRAVEL && hides || e == TALK && !talk)).collect();
        self.root.at = self.root.at.min(self.entries.len() - 1);
    }

    /// Where travelling leads from the row chosen, or from a small terminal.
    fn destination<C: LoadHost>(&self, ctx: &mut C) -> Option<i32> {
        if self.small {
            let to = ctx.terminal(true, self.number)?.1;
            self.list.contains(&to).then_some(to)
        } else {
            self.list.get(self.at.at()).copied()
        }
    }

    /// Whether entry `e` is refused.
    fn refused<C: LoadHost>(&self, ctx: &mut C, e: usize) -> bool {
        ctx.field().facility.refused[e] || e == TRAVEL && self.small && self.destination(ctx).is_none()
    }

    /// Have the terminal say something (nothing: end what it says).
    fn say<C: LoadHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>, procedure: Option<usize>) {
        if let Some(id) = self.saying.take().filter(|&id| s.exists(id)) {
            s.kill(ctx, id, 0);
        }
        if let Some((n, script)) = procedure.zip(self.script.clone()) {
            ctx.field().facility.signals[0] = false;
            self.saying = script_process::start(ctx, s, SCRIPT_PRIORITY, script, n, 0);
        }
    }

    fn go(&mut self, step: Step) {
        (self.step, self.entered) = (step, true);
    }

    fn greeting(&self) -> usize {
        if self.small { SMALL_GREETING } else { GREETING }
    }

    /// One tick; whether the terminal is left.
    fn tick<C: LoadHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>, me: ProcessId) -> bool {
        if ctx.field().facility.event == EventStage::Starting {
            return false;
        }
        if std::mem::take(&mut ctx.field().facility.again) {
            self.waited = 0;
            self.go(Step::Root);
        }
        if std::mem::take(&mut self.entered) && self.step == Step::Root {
            if ctx.field().facility.event == EventStage::Off {
                let n = self.event(ctx.global());
                event::start_event(ctx, s, n);
                ctx.field().facility.event = EventStage::Starting;
                self.entered = true;
                return false;
            }
            self.say(ctx, s, Some(self.greeting()));
            play_music(ctx);
            ctx.fade().fade_in(0, 0, 0, FADE);
        }
        if self.waited < ANSWERS_AFTER {
            self.waited += 1;
            return false;
        }
        self.renew_entries(ctx);
        match self.step {
            Step::Root => self.root(ctx, s),
            Step::List => self.list(ctx, s),
            Step::Confirm => {
                if self.saying.is_some_and(|id| s.exists(id)) {
                    return false;
                }
                if !ctx.field().facility.signals[NO] {
                    let (sounds, backend) = ctx.sounds();
                    sounds.stop_effects(backend, -1);
                    ctx.fade().fade_out(0, 0, 0, FADE);
                    self.say(ctx, s, None);
                    self.go(Step::Travel(Travel::Dark));
                } else if self.small {
                    self.say(ctx, s, Some(SMALL_GREETING));
                    self.step = Step::Root;
                } else {
                    self.say(ctx, s, Some(SAY_LIST));
                    self.step = Step::List;
                }
            }
            Step::Travel(t) => self.travel(ctx, s, me, t),
            Step::ToSave => {
                if ctx.fade().is_fading() {
                    return false;
                }
                self.say(ctx, s, None);
                end_event(ctx, s, false);
                ctx.global().terminal = (self.small, self.number);
                load_game::open_to_save(ctx, s);
                self.step = Step::Saving;
            }
            Step::Saving => {
                if load_game::is_open(s) {
                    return false;
                }
                self.cuts = [0; 2];
                if ctx.load_game().saved {
                    let event = self.event(ctx.global());
                    // The special events show the usual terminal's cut.
                    let (event, n) = match event {
                        SMALL | OTHER => (event, 0x14),
                        _ => (USUAL, 0x3C),
                    };
                    self.cuts[0] = cut::load(ctx, s, me, event, n);
                    play_cut(ctx, s, event, self.cuts[0]);
                }
                self.step = Step::Back;
            }
            Step::Back => {
                if self.cuts[0] == 0 || over(s, self.cuts[0]) {
                    self.come_back(ctx);
                }
            }
            Step::Talking => {}
            Step::Leaving => {
                if !ctx.fade().is_fading() {
                    self.say(ctx, s, None);
                    ctx.field().facility.over = true;
                    return true;
                }
            }
        }
        false
    }

    /// The menu again, with the terminal's event from its start.
    fn come_back<C: LoadHost>(&mut self, ctx: &mut C) {
        scene::clear(ctx);
        ctx.scene().begin(0);
        self.waited = 0;
        self.go(Step::Root);
    }

    fn root<C: LoadHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        let k = key(ctx);
        let held = ctx.name_pad(6, 0, Check::Press) || ctx.name_pad(7, 0, Check::Press);
        match k {
            Some(Key::Ok) => {
                let Some(&e) = self.entries.get(self.root.at) else { return };
                if self.refused(ctx, e) {
                    return se(ctx, SE_REFUSED);
                }
                se(ctx, SE_OK);
                match e {
                    TRAVEL if self.small => self.confirm(ctx, s),
                    TRAVEL => {
                        self.say(ctx, s, Some(SAY_LIST));
                        self.step = Step::List;
                    }
                    SAVE => {
                        ctx.fade().fade_out(0, 0, 0, FADE_SAVE);
                        self.step = Step::ToSave;
                    }
                    TALK if !LABYRINTH.contains(&self.number) => {
                        ctx.field().facility.event = EventStage::Talk;
                        self.say(ctx, s, None);
                        self.step = Step::Talking;
                    }
                    _ => self.leave(ctx),
                }
            }
            Some(Key::Cancel) => {
                se(ctx, SE_CANCEL);
                self.leave(ctx);
            }
            Some(Key::Row(by)) => {
                if self.entries.len() > 1 {
                    self.root.step(by, self.entries.len());
                    if self.root.stop != 2 {
                        se(ctx, SE_CURSOR);
                    }
                }
            }
            None if !held => self.root.step(0, self.entries.len()),
            None => {}
        }
    }

    fn leave<C: LoadHost>(&mut self, ctx: &mut C) {
        ctx.fade().fade_out(0, 0, 0, FADE);
        self.step = Step::Leaving;
    }

    /// Ask whether to travel.
    fn confirm<C: LoadHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        let Some(to) = self.destination(ctx) else { return };
        let f = &mut ctx.field().facility;
        (f.values[0], f.signals[NO]) = (to, false);
        self.say(ctx, s, Some(SAY_CONFIRM));
        self.step = Step::Confirm;
    }

    fn list<C: LoadHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        let k = key(ctx);
        let held = ctx.name_pad(6, 0, Check::Press) || ctx.name_pad(7, 0, Check::Press);
        match k {
            Some(Key::Ok) => {
                if self.destination(ctx).is_some() {
                    se(ctx, SE_OK);
                    self.confirm(ctx, s);
                }
            }
            Some(Key::Cancel) => {
                se(ctx, SE_CANCEL);
                self.at = List::default();
                self.say(ctx, s, Some(self.greeting()));
                self.step = Step::Root;
            }
            Some(Key::Row(by)) => {
                self.at.step(by, self.list.len());
                if self.at.stop != 2 {
                    se(ctx, SE_CURSOR);
                }
            }
            None if !held => self.at.step(0, self.list.len()),
            None => {}
        }
    }

    fn travel<C: LoadHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>, me: ProcessId, t: Travel) {
        let skipped = ctx.name_pad(1, 0, Check::Trigger) || ctx.name_pad(3, 0, Check::Trigger);
        let next = match t {
            Travel::Dark => {
                if ctx.fade().is_fading() {
                    return;
                }
                end_event(ctx, s, true);
                let Some(to) = self.destination(ctx) else { return self.come_back(ctx) };
                let from_small = self.small;
                log::info!("travelling to terminal {to}");
                (self.small, self.number) = (false, to);
                self.arrive(ctx);
                self.cuts[1] = cut::load(ctx, s, me, ARRIVING.0, ARRIVING.1);
                if from_small {
                    self.cuts[0] = cut::load(ctx, s, me, LEAVING_SMALL.0, LEAVING_SMALL.1);
                    Travel::Cut
                } else {
                    Travel::Movie
                }
            }
            Travel::Movie => {
                if movie::play(ctx, s, TRAVEL_MOVIE) != 1 {
                    return;
                }
                if LABYRINTH.contains(&self.number) {
                    ctx.global().set_flag(LABYRINTH_VISITED);
                }
                Travel::MovieComes
            }
            Travel::MovieComes => {
                ctx.fade().fade_in(0, 0, 0, 0);
                Travel::MoviePlays
            }
            Travel::MoviePlays => {
                if movie::check_end(ctx) == 0 && !skipped {
                    return;
                }
                movie::stop(ctx, s);
                play_cut(ctx, s, ARRIVING.0, self.cuts[1]);
                Travel::Arrives
            }
            Travel::Cut => {
                play_cut(ctx, s, LEAVING_SMALL.0, self.cuts[0]);
                ctx.fade().fade_in(0, 0, 0, 0);
                Travel::CutRuns
            }
            Travel::CutRuns => {
                if !over(s, self.cuts[0]) && !skipped {
                    return;
                }
                if let Some(id) = s.find_by_unique_id(self.cuts[0]) {
                    s.kill(ctx, id, 0);
                }
                scene::clear(ctx);
                let (sounds, backend) = ctx.sounds();
                sounds.stop_effects(backend, -1);
                play_cut(ctx, s, ARRIVING.0, self.cuts[1]);
                Travel::Arrives
            }
            Travel::Arrives => {
                if over(s, self.cuts[1]) {
                    self.come_back(ctx);
                }
                return;
            }
        };
        self.step = Step::Travel(next);
    }

    fn screen<C: LoadHost>(&self, ctx: &mut C) -> Option<TerminalScreen> {
        let shown = match self.step {
            Step::Root => ctx.field().facility.event == EventStage::Running && !self.entered,
            Step::List | Step::Confirm => true,
            _ => false,
        };
        if !shown {
            return None;
        }
        let name = |ctx: &C, small: bool, n: i32| {
            ctx.localized(&format!("<{}_L{n:04}>", if small { "SMLNM" } else { "NMLNM" }))
        };
        let row = |text: String, color: u8| Row { text, color, number: None };
        let text = |ctx: &C, n: usize| ctx.localized(&format!("<TERMINAL_L{n:04}>"));
        let entries = (self.step == Step::Root || self.step == Step::Confirm && self.small).then(|| {
            let from = match self.event(ctx.global()) {
                _ if self.small => TEXT_SMALL,
                PURSUIT => TEXT_PURSUIT,
                _ => TEXT_USUAL,
            };
            let mut rows = Vec::new();
            for (i, &e) in self.entries.iter().enumerate() {
                let color = match () {
                    () if self.refused(ctx, e) => REFUSED,
                    () if i == self.root.at => CHOSEN,
                    () => PLAIN,
                };
                rows.push(row(text(ctx, from + e), color));
            }
            (rows, (self.step == Step::Root).then_some(self.root.at))
        });
        let list = (self.step == Step::List).then(|| {
            let shown = self.list.iter().enumerate().skip(self.at.top).take(ROWS);
            let color = |i| if i == self.at.at() { CHOSEN } else { PLAIN };
            ListScreen {
                title: text(ctx, TEXT_TITLE),
                rows: shown.map(|(i, &n)| row(name(ctx, false, n), color(i))).collect(),
                cursor: self.at.row,
                top: self.at.top,
                len: self.list.len(),
            }
        });
        Some(TerminalScreen { name: name(ctx, self.small, self.number), entries, list })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminals_event_goes_with_the_story() {
        let mut g = GlobalWork::default();
        assert_eq!(event_of(&g, true, 5), (SMALL, true));
        assert_eq!(event_of(&g, false, 1), (0x26B, true));
        g.set_flag(9);
        assert_eq!((event_of(&g, false, 1), event_of(&g, false, 2)), ((USUAL, true), (USUAL, true)));
        g.set_flag(10);
        assert_eq!(event_of(&g, false, 2), (0x26F, true));
        g.set_flag(0xD);
        assert_eq!((event_of(&g, false, 1), event_of(&g, false, 2)), ((USUAL, false), (USUAL, false)));
        assert_eq!(event_of(&g, false, 9), (0x286, false));
        g.set_flag(0x4B);
        assert_eq!(event_of(&g, false, 9), (0x294, false));
        assert_eq!(event_of(&g, false, 0x13), (OTHER, true));
        g.set_flag(0xE);
        assert_eq!(event_of(&g, false, 3), (0x280, false));
    }

    #[test]
    fn the_scripts_question_lets_the_menu_begin() {
        let mut f = Facility { open: true, event: EventStage::Starting, ..Facility::default() };
        assert_eq!((f.ask(), f.event), (None, EventStage::Running));
        f.event = EventStage::Talk;
        assert_eq!((f.ask(), f.ask(), f.again), (Some(2), None, true));
        f.over = true;
        assert_eq!(f.ask(), Some(0));
    }

    #[test]
    fn the_list_moves_at_its_windows_ends() {
        let mut l = List::default();
        for _ in 0..7 {
            l.step(1, 9);
        }
        assert_eq!((l.top, l.row), (1, 6));
        l.step(1, 9);
        assert_eq!((l.at(), l.stop), (8, 1));
        l.step(0, 9);
        l.step(1, 9);
        assert_eq!(l.at(), 0);
    }
}
