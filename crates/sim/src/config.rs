//! The settings screen, from the main menu.
//!
//! Not ported: the pointer, the button guides, and the music set's reload when it changes.

use std::rc::Rc;

use crate::config_tables::{CAPTIONS, MOUSE_CHOICES, MOUSE_ROWS, PAD_PRESETS, PAD_ROWS};
use crate::guide::GuideOp;
use crate::input::{
    BUTTON_BITS, BUTTON_KEYS, BUTTONS, Check, KEY_PAD_MAP, KEYBOARD_PRESETS, common, key_rows,
};
use crate::process::{ProcessFn, ProcessId, Scheduler};
use crate::sequence::{self, CallData, SequenceHooks};
use crate::settings::*;
use crate::title::{self, TitleHost, color_tag};

pub const SEQUENCE: i32 = 0x12;
/// The title comes back with its menu.
const TITLE_MENU: i32 = 1;

const PROCESS: (&str, u32) = ("config", 0x3F2);
const DRAW_PROCESS: (&str, u32) = ("config_draw", 0x2B07);
const UPDATE_PROCESS: (&str, u32) = ("config_update", 0x388);
const FLAG_LEAVE: u32 = 0x10;
const FLAG_DONE: u32 = 0x40;

/// Message tables, and the platform's own.
const TABLES: [(&str, &str); 4] = [
    ("common", "CONFIG"),
    ("common_STEAM", "CONFIG_STEAM"),
    ("common", "DDS3CONFIGHELP"),
    ("common_STEAM", "DDS3CONFIGHELP_STEAM"),
];

/// Buttons, as the screen asks for them: bit, button, context, and whether holding it repeats.
const KEYS: [(u32, u32, i32, bool); 11] = [
    (OK, 1, 0, false),
    (CANCEL, 3, 0, false),
    (UP, 6, 0, true),
    (DOWN, 7, 0, true),
    (LEFT, 4, 0, true),
    (RIGHT, 5, 0, true),
    (0x4, 2, 1, false),
    (CHANGE, 0, 1, false),
    (NEXT_TAB, 10, 1, true),
    (PREVIOUS_TAB, 8, 1, true),
    (DEFAULTS, 12, 0, false),
];
const OK: u32 = 1;
const CANCEL: u32 = 2;
const CHANGE: u32 = 8;
const UP: u32 = 0x10;
const DOWN: u32 = 0x20;
const LEFT: u32 = 0x40;
const RIGHT: u32 = 0x80;
const PREVIOUS_TAB: u32 = 0x100;
const NEXT_TAB: u32 = 0x200;
const DEFAULTS: u32 = 0x1000;
const COMMON: u32 = OK | CANCEL | UP | DOWN;
const KEYS_SCREEN: u32 = COMMON | CHANGE | LEFT | RIGHT | PREVIOUS_TAB | NEXT_TAB | DEFAULTS;
const KEYS_MESSAGE: u32 = COMMON | CHANGE | LEFT | RIGHT | PREVIOUS_TAB | NEXT_TAB;
const KEYS_SCROLL: u32 = KEYS_MESSAGE | 0x4;
const KEYS_TAB: u32 = COMMON | LEFT | RIGHT;
const KEYS_BINDINGS: u32 = KEYS_TAB | CHANGE;

/// Sounds.
const SE_CURSOR: u32 = 0;
const SE_OK: u32 = 8;
const SE_CANCEL: u32 = 10;
const SE_NO: u32 = 13;

const TAB_TEXTS: [&str; GROUPS] =
    ["CONFIG_L0054", "CONFIG_L0055", "CONFIG_L0056", "CONFIG_L0057", "CONFIG_L0058", "CONFIG_L0059"];
const CATEGORY_TEXTS: [&str; CATEGORIES] =
    ["CONFIG_L0068", "CONFIG_L0069", "CONFIG_L0070", "CONFIG_L0071", "CONFIG_L0072", "CONFIG_L0073"];
pub const CATEGORIES: usize = 6;
const CATEGORY_MARK: &str = "▼ ";
const KEYBOARD_TEXT: &str = "CONFIG_L0074";
const MOUSE_TEXT: &str = "CONFIG_L0075";
const OK_TEXT: &str = "DDS3CONFIGHELP_L0041";
const MUSIC_SETS: [&str; 5] = [
    "DDS3CONFIGHELP_L0020",
    "DDS3CONFIGHELP_L0021",
    "DDS3CONFIGHELP_L0022",
    "DDS3CONFIGHELP_L0023",
    "DDS3CONFIGHELP_L0084",
];
const MUSIC_SET_NOTES: [&str; 5] = [
    "DDS3CONFIGHELP_L0015",
    "DDS3CONFIGHELP_L0026",
    "DDS3CONFIGHELP_L0027",
    "DDS3CONFIGHELP_L0028",
    "DDS3CONFIGHELP_L0029",
];
const VOICES: [&str; 2] = ["DDS3CONFIGHELP_L0080", "DDS3CONFIGHELP_L0081"];
const DIFFICULTIES: [&str; 3] = ["DDS3CONFIGHELP_L0016", "DDS3CONFIGHELP_L0017", "DDS3CONFIGHELP_L0018"];
const DIFFICULTY_NOTES: [&str; 4] =
    ["DDS3CONFIGHELP_L0011", "DDS3CONFIGHELP_L0012", "DDS3CONFIGHELP_L0013", "DDS3CONFIGHELP_L0014"];
const OFF_ON: [&str; 2] = ["DDS3CONFIGHELP_L0025", "DDS3CONFIGHELP_L0024"];
const QUALITIES: [&str; 3] = ["DDS3CONFIGHELP_L0046", "DDS3CONFIGHELP_L0047", "DDS3CONFIGHELP_L0045"];
const ON_OFF: [&str; 2] = ["DDS3CONFIGHELP_L0048", "DDS3CONFIGHELP_L0049"];
const SCREEN_MODES: [&str; 3] = ["DDS3CONFIGHELP_L0055", "DDS3CONFIGHELP_L0056", "DDS3CONFIGHELP_L0057"];
const MOUSE_TYPES: [&str; 2] = ["DDS3CONFIGHELP_L0058", "DDS3CONFIGHELP_L0059"];
const TYPES: [&str; 5] = [
    "DDS3CONFIGHELP_L0058",
    "DDS3CONFIGHELP_L0059",
    "DDS3CONFIGHELP_L0060",
    "DDS3CONFIGHELP_L0061",
    "DDS3CONFIGHELP_L0062",
];
/// The window's messages, by number.
const MESSAGES: [&str; 8] = [
    "DDS3CONFIGHELP_L0063",
    "DDS3CONFIGHELP_L0064",
    "DDS3CONFIGHELP_L0065",
    "DDS3CONFIGHELP_L0066",
    "DDS3CONFIGHELP_L0067",
    "DDS3CONFIGHELP_L0068",
    "DDS3CONFIGHELP_L0071",
    "DDS3CONFIGHELP_L0082",
];
const MSG_KEPT: usize = 0;
const MSG_LEAVE: usize = 1;
const MSG_INCOMPLETE: usize = 2;
const MSG_MOVE: usize = 3;
const MSG_TWICE: usize = 4;
const MSG_PAD: usize = 5;
const MSG_KEY: usize = 6;
const MSG_TRY: usize = 7;
const DEFAULTS_TEXTS: [&str; GROUPS] = [
    "DDS3CONFIGHELP_L0072",
    "DDS3CONFIGHELP_L0073",
    "DDS3CONFIGHELP_L0074",
    "DDS3CONFIGHELP_L0075",
    "DDS3CONFIGHELP_L0076",
    "DDS3CONFIGHELP_L0077",
];
const ANSWERS: [&str; 2] = ["NMEDRAW_L0001", "NMEDRAW_L0002"];
const SECONDS_MARK: &str = "<v0>";

/// Text colors.
const COLOR_PLAIN: usize = 0;
const COLOR_CHOSEN: usize = 1;
const COLOR_LOCKED: usize = 2;
const COLOR_ANSWER: usize = 8;
const COLOR_DIM: usize = 13;
const COLOR_OTHER_ANSWER: usize = 22;

/// Rows of the last two tabs show a note and a choice only up to here.
const NOTED: usize = 13;
/// How long changed graphics are tried for, in ticks, and the ticks of a second.
const TRY_TIME: i32 = 300;
const SECOND: i32 = 30;
/// Event flag of the easier difficulties, and the first difficulty that is not.
const FLAG_EASIER: i32 = 0xAF2;
const HARD: i32 = 2;
/// Contents of the easiest difficulty and of the other music.
const CONTENT_EASIEST: i32 = 1;
const CONTENT_MUSIC: i32 = 11;
/// Content the first music needs: none.
const FIRST_MUSIC: i32 = 0;
const MUSIC: i32 = 5;

/// Gamepad rows that can not be changed.
fn pad_fixed(row: usize) -> bool {
    matches!(row, 3..=6 | 11..=14)
}

/// Keyboard keys that can not be bound.
const UNBOUND_KEYS: [i32; 22] = [
    0x2D, 1, 0x59, 0x5B, 0x5C, 0x5A, 0x49, 0x50, 0x5D, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0xF, 0x10, 0xE,
    0x2E, 0x51, 0, -1,
];

/// A value drawn in a row besides its texts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum RowValue {
    #[default]
    None,
    /// A bar of steps.
    Bar(i32),
    /// Along a slider.
    Slider(f32),
    PadKey(i32),
    /// The first and second key.
    Keys([i32; 2]),
    Mouse(i32),
}

/// What a row shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub title: String,
    pub note: Option<String>,
    pub choice: Option<String>,
    /// "Keyboard" or "mouse".
    pub device: Option<String>,
    pub cursor: bool,
    /// The marks of the chosen row, and of the others.
    pub marked: bool,
    pub unmarked: bool,
    /// Which of two marks, while a key is asked for.
    pub mark: Option<usize>,
    pub value: RowValue,
}

/// The screen.
pub trait ConfigView {
    fn load(&mut self);
    fn unload(&mut self);
    fn show(&mut self, tab: usize);
    fn set_tab(&mut self, tab: usize);
    fn set_tab_text(&mut self, tab: usize, text: &str);
    fn set_category(&mut self, n: usize, text: &str);
    fn set_row(&mut self, tab: usize, row: usize, data: &Row);
    fn row_shown(&self, tab: usize, row: usize) -> bool;
    /// Height of a tab's entry at a place in its list.
    fn row_height(&self, tab: usize, place: usize) -> f32;
    /// How much of a tab's list is hidden.
    fn hidden_height(&self, tab: usize) -> f32;
    /// Scroll a tab's list (1: the top).
    fn scroll(&mut self, tab: usize, place: f32);
    /// The window's text; `None` hides it.
    fn set_message(&mut self, text: Option<&str>);
    /// The answers with the cursor on one; `None` takes them away.
    fn set_answers(&mut self, answers: Option<(&str, &str, usize)>);
}

pub trait ConfigHost: TitleHost {
    fn config(&mut self) -> &mut Config;
    fn config_view(&mut self) -> &mut dyn ConfigView;
    fn settings(&mut self) -> &mut Settings;
    /// Keep the confirmed settings for the next time.
    fn store_settings(&mut self);
    fn config_pad(&self, button: u32, context: i32, check: Check) -> bool;
    /// A keyboard key pressed this tick that a layout has a number for.
    fn pressed_keys(&self) -> Vec<i32>;
    /// Common key `index` was pressed.
    fn common_key(&self, index: usize) -> bool;
    /// Gamepad key bits pressed this tick.
    fn pressed_pad(&self) -> u64;
    fn downloaded_content(&self, n: i32) -> bool;
    /// The language starts with the English voices.
    fn western(&self) -> bool;
    /// The screens and the sizes each can have, smallest first.
    fn displays(&self) -> Vec<Vec<(i32, i32)>>;
    fn set_event_flag(&mut self, flag: i32, on: bool);
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Message {
    #[default]
    None,
    /// Until a button is pressed.
    Ok,
    /// While a key is asked for.
    Key,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Question {
    Leave,
    Move,
    Defaults,
    Incomplete,
    /// A key is bound twice: on the gamepad or the keyboard.
    Twice(usize),
    Try,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Change {
    #[default]
    No,
    Asking,
    Done,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Cursor {
    pub at: usize,
    /// At an end of the list (1), and still being moved that way (2).
    pub stop: i32,
}

impl Cursor {
    /// `by` 0: the buttons are let go.
    pub fn step(&mut self, by: i32, rows: usize) {
        if by == 0 {
            self.stop = 0;
        } else if self.stop == 0 {
            let last = rows as i32 - 1;
            let to = self.at as i32 + by;
            self.at = if to < 0 {
                last
            } else if to > last {
                0
            } else {
                to
            } as usize;
            let end = if by < 0 { 0 } else { last as usize };
            if self.at == end {
                self.stop = 1;
            }
        } else {
            self.stop = 2;
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Config {
    /// Opened from the camp menu, which goes on after it.
    over: bool,
    flag: u32,
    start_wait: i32,
    tab: usize,
    /// Each tab's cursor, and where the cursor and the list of a tab left were.
    cursors: [Cursor; GROUPS],
    left_at: [usize; GROUPS],
    left_top: [i32; GROUPS],
    top: i32,
    shown_top: i32,
    gap: f32,
    /// Which way to change tabs, and that it may be done.
    turn: i32,
    turning: bool,
    entered: bool,
    to_first: bool,
    shown: bool,
    drawn: bool,
    message: Message,
    question: Option<Question>,
    question_text: String,
    time: i32,
    answer: usize,
    change: Change,
    second_key: bool,
    /// A key bound twice: the key, where it was wanted and where it was already.
    twice: (i32, usize, usize),
}

/// The sequence's hooks.
pub fn hooks<C: ConfigHost>() -> SequenceHooks<C> {
    SequenceHooks { start: Some(start::<C>), end: Some(end::<C>), check: None }
}

fn start<C: ConfigHost>(ctx: &mut C, s: &mut Scheduler<C>, _back: bool, _data: Option<CallData>) -> i32 {
    begin(ctx, s, false);
    1
}

/// Open the options over what is running.
pub fn open<C: ConfigHost>(ctx: &mut C, s: &mut Scheduler<C>) {
    begin(ctx, s, true);
}

/// Whether the options are still open.
pub fn is_open<C>(s: &Scheduler<C>) -> bool {
    [PROCESS, DRAW_PROCESS, UPDATE_PROCESS].iter().any(|p| s.find_by_name(p.0).is_some())
}

fn begin<C: ConfigHost>(ctx: &mut C, s: &mut Scheduler<C>, over: bool) {
    *ctx.config() = Config { over, start_wait: 1, ..Config::default() };
    ctx.settings().open = true;
    ctx.settings().sample = false;
    ctx.config_view().load();
    for (key, name) in TABLES {
        ctx.load_messages(key, name);
    }
    let (name, priority) = PROCESS;
    s.start(name, priority, 1, 1, Some(ProcessFn(run::<C>)), None, None);
    let (name, priority) = DRAW_PROCESS;
    s.start(name, priority, 1, 1, Some(ProcessFn(draw::<C>)), None, None);
    let (name, priority) = UPDATE_PROCESS;
    s.start(name, priority, 1, 1, Some(ProcessFn(update::<C>)), Some(ProcessFn(leave::<C>)), None);
}

fn end<C: ConfigHost>(ctx: &mut C, s: &mut Scheduler<C>) -> i32 {
    for (name, _) in [PROCESS, DRAW_PROCESS, UPDATE_PROCESS] {
        s.kill_by_name(ctx, name, 1);
    }
    0
}

/// The screen goes away.
fn leave<C: ConfigHost>(ctx: &mut C, s: &mut Scheduler<C>, _: ProcessId) -> Option<ProcessFn<C>> {
    ctx.settings().open = false;
    if !ctx.config().over {
        sequence::call(s, title::SEQUENCE, Some(Rc::new(TITLE_MENU) as CallData), 4, false);
    }
    ctx.config_view().unload();
    for (_, name) in TABLES {
        ctx.remove_messages(name);
    }
    None
}

/// One of the buttons in `mask`.
fn input<C: ConfigHost>(ctx: &C, mask: u32) -> u32 {
    let pressed = |&(bit, button, context, repeats): &(u32, u32, i32, bool)| {
        let check = if repeats { Check::Repeat } else { Check::Trigger };
        mask & bit != 0 && ctx.config_pad(button, context, check)
    };
    KEYS.iter().find(|k| pressed(k)).map_or(0, |k| k.0)
}

fn play_key<C: ConfigHost>(ctx: &mut C, key: u32) {
    match key {
        OK | DEFAULTS => ctx.play_se(SE_OK),
        CANCEL => ctx.play_se(SE_CANCEL),
        UP | DOWN | LEFT | RIGHT | PREVIOUS_TAB | NEXT_TAB => ctx.play_se(SE_CURSOR),
        _ => {}
    }
}

/// Both of the other processes end with the screen, one step each.
fn end_step<C: ConfigHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) {
    let c = ctx.config();
    if c.flag & FLAG_LEAVE != 0 {
        c.flag |= (c.flag & 0xF0) * 2;
        s.request_end(id);
    }
}

fn run<C: ConfigHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    end_step(ctx, s, id);
    None
}

fn update<C: ConfigHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    if ctx.config().start_wait > 0 {
        ctx.config().start_wait -= 1;
        return None;
    }
    let (tab, cursors) = (ctx.config().tab, ctx.config().cursors);
    let on_key = tab == PAD && cursors[PAD].at >= PAD_FIRST && !pad_fixed(cursors[PAD].at)
        || tab == KEYBOARD && key_rows::is_key(cursors[KEYBOARD].at);
    ctx.guide(GuideOp::Show { name: if on_key { "CFG03" } else { "CFG02" }, context: 0 });
    let key = input(ctx, KEYS_SCREEN);
    if ctx.config().flag & FLAG_DONE != 0 {
        s.request_end(id);
        return None;
    }
    match ctx.config().message {
        Message::None => {}
        Message::Ok => {
            if matches!(input(ctx, KEYS_MESSAGE), OK | CANCEL) {
                end_message(ctx);
            }
            return None;
        }
        Message::Key => {
            update_tab(ctx);
            return None;
        }
    }
    if let Some(q) = ctx.config().question {
        answer(ctx, q);
        return None;
    }
    let c = ctx.config();
    if c.turn != 0 && c.turning {
        play_key(ctx, RIGHT);
        turn_tab(ctx);
    }
    update_tab(ctx);
    let mut sound = act(ctx, key);
    if !ctx.config_pad(6, 0, Check::Press) && !ctx.config_pad(7, 0, Check::Press) {
        let c = ctx.config();
        let tab = c.tab;
        c.cursors[tab].step(0, CAPTIONS[tab].len());
    }
    let c = ctx.config();
    let stopped = c.cursors[c.tab].stop == 2;
    sound &= !(stopped && key & (UP | DOWN) != 0);
    if sound {
        play_key(ctx, key);
    }
    let c = ctx.config();
    if c.entered {
        c.entered = false;
        c.gap = 0.0;
        c.cursors[c.tab] = Cursor { at: c.left_at[c.tab], stop: 0 };
        set_tab_texts(ctx);
    }
    None
}

/// The screen's own buttons. Whether the button makes its sound.
fn act<C: ConfigHost>(ctx: &mut C, key: u32) -> bool {
    let tab = ctx.config().tab;
    let changing = ctx.config().change != Change::No;
    match key {
        OK => press_ok(ctx),
        _ if changing && key != CHANGE => return false,
        CANCEL => {
            if ctx.settings().changed() {
                ask(ctx, Question::Leave, MSG_LEAVE, 0);
            } else {
                ctx.config().flag |= FLAG_LEAVE;
            }
        }
        UP | DOWN => {
            let by = if key == UP { -1 } else { 1 };
            move_cursor(ctx, by);
            follow(ctx);
        }
        PREVIOUS_TAB | NEXT_TAB => {
            ctx.config().turn = if key == NEXT_TAB { 1 } else { -1 };
            if ctx.settings().changed() {
                ask(ctx, Question::Move, MSG_MOVE, 0);
            } else {
                ctx.config().turning = true;
            }
            return false;
        }
        DEFAULTS => {
            let text = color_tag(&ctx.localize(DEFAULTS_TEXTS[tab]), COLOR_PLAIN);
            let c = ctx.config();
            (c.question, c.time) = (Some(Question::Defaults), 0);
            ctx.config_view().set_message(Some(&text));
            ctx.play_se(SE_OK);
            return false;
        }
        CHANGE if tab == PAD => {
            let at = ctx.config().cursors[PAD].at;
            if changing || at >= PAD_FIRST {
                if !pad_fixed(at) {
                    tell(ctx, Message::Key, MSG_PAD);
                }
                return false;
            }
        }
        CHANGE if tab == KEYBOARD && (changing || key_rows::is_key(ctx.config().cursors[KEYBOARD].at)) => {
            tell(ctx, Message::Key, MSG_KEY);
            return false;
        }
        _ => {}
    }
    true
}

fn press_ok<C: ConfigHost>(ctx: &mut C) {
    let c = ctx.config();
    let tab = c.tab;
    if c.cursors[tab].at != 0 {
        c.cursors[tab].at = 0;
        (c.top, c.shown_top, c.to_first) = (0, 0, true);
        return;
    }
    let set = ctx.settings();
    let complete = match tab {
        PAD => set.now[PAD][PAD_FIRST..=33].iter().all(|&v| v != 0),
        KEYBOARD => set.now[KEYBOARD][KEY_FIRST..=65].iter().all(|&v| v != 0),
        _ => true,
    };
    if !complete {
        return ask(ctx, Question::Incomplete, MSG_INCOMPLETE, 0);
    }
    if matches!(tab, GRAPHICS | DISPLAY) {
        if !ctx.settings().changed() {
            return tell(ctx, Message::Ok, MSG_KEPT);
        }
        ask(ctx, Question::Try, MSG_TRY, TRY_TIME);
        ctx.settings().apply(tab);
        ctx.settings().sample = true;
        return;
    }
    keep(ctx);
    tell(ctx, Message::Ok, MSG_KEPT);
}

/// The changes are confirmed.
fn keep<C: ConfigHost>(ctx: &mut C) {
    ctx.settings().keep();
    if ctx.config().tab == DISPLAY {
        ctx.settings().apply(DISPLAY);
    }
    ctx.store_settings();
}

fn tell<C: ConfigHost>(ctx: &mut C, message: Message, n: usize) {
    ctx.config().message = message;
    let text = color_tag(&ctx.localize(MESSAGES[n]), COLOR_PLAIN);
    ctx.config_view().set_message(Some(&text));
}

fn end_message<C: ConfigHost>(ctx: &mut C) {
    ctx.config().message = Message::None;
    ctx.config_view().set_message(None);
}

fn ask<C: ConfigHost>(ctx: &mut C, question: Question, n: usize, time: i32) {
    let text = ctx.localize(MESSAGES[n]);
    let c = ctx.config();
    (c.question, c.answer, c.time, c.question_text) = (Some(question), 0, time, text);
    show_question(ctx);
}

fn show_question<C: ConfigHost>(ctx: &mut C) {
    let c = ctx.config();
    let text = c.question_text.replace(SECONDS_MARK, &(c.time / SECOND + 1).to_string());
    ctx.config_view().set_message(Some(&color_tag(&text, COLOR_PLAIN)));
}

/// Waiting for a question's answer.
fn answer<C: ConfigHost>(ctx: &mut C, q: Question) {
    let mut key = input(ctx, KEYS_MESSAGE);
    let c = ctx.config();
    if c.time != 0 {
        c.time -= 1;
        if c.time == 0 {
            key = OK;
            c.answer = 1;
        }
        show_question(ctx);
    }
    let c = ctx.config();
    let tab = c.tab;
    match key {
        OK | CANCEL => {
            let yes = key == OK && c.answer == 0;
            if key == CANCEL {
                c.answer = 1;
            }
            c.question = None;
            if yes {
                answered_yes(ctx, q);
            } else if q == Question::Move {
                (c.turn, c.turning) = (0, false);
            } else if q == Question::Try {
                ctx.settings().sample = false;
                take_back(ctx, tab);
            }
            ctx.config_view().set_answers(None);
            ctx.config_view().set_message(None);
            play_key(ctx, key);
            return;
        }
        UP | DOWN => c.answer = 1 - c.answer,
        _ => {}
    }
    let at = ctx.config().answer;
    let texts: [String; 2] = std::array::from_fn(|i| {
        let color = if i == at { COLOR_ANSWER } else { COLOR_OTHER_ANSWER };
        color_tag(&ctx.localize(ANSWERS[i]), color)
    });
    ctx.config_view().set_answers(Some((&texts[0], &texts[1], at)));
    play_key(ctx, key);
}

fn answered_yes<C: ConfigHost>(ctx: &mut C, q: Question) {
    let tab = ctx.config().tab;
    match q {
        Question::Leave => {
            take_back(ctx, tab);
            ctx.config().flag |= FLAG_LEAVE;
        }
        Question::Move => {
            ctx.config().turning = true;
            take_back(ctx, tab);
        }
        Question::Defaults => {
            let western = ctx.western();
            ctx.settings().set_first(tab, western);
            let c = ctx.config();
            (c.left_top[tab], c.left_at[tab]) = (0, 0);
            if tab == GAME {
                changed_difficulty(ctx);
            }
        }
        Question::Incomplete => take_back(ctx, tab),
        Question::Twice(group) => {
            let (key, wanted, had) = ctx.config().twice;
            let values = &mut ctx.settings().now[group];
            (values[wanted], values[had]) = (key, 0);
        }
        Question::Try => {
            ctx.settings().sample = false;
            keep(ctx);
        }
    }
}

fn take_back<C: ConfigHost>(ctx: &mut C, tab: usize) {
    ctx.settings().take_back(tab);
    if tab == GAME {
        changed_difficulty(ctx);
    }
}

fn changed_difficulty<C: ConfigHost>(ctx: &mut C) {
    let easier = ctx.settings().get(GAME, DIFFICULTY) < HARD;
    ctx.set_event_flag(FLAG_EASIER, easier);
}

/// To the tab beside.
fn turn_tab<C: ConfigHost>(ctx: &mut C) {
    let c = ctx.config();
    c.left_top[c.tab] = c.top;
    c.left_at[c.tab] = c.cursors[c.tab].at;
    c.tab = (c.tab as i32 + c.turn).rem_euclid(GROUPS as i32) as usize;
    (c.turn, c.turning, c.entered) = (0, false, true);
    c.top = c.left_top[c.tab];
    let tab = c.tab;
    ctx.config_view().set_tab(tab);
}

fn move_cursor<C: ConfigHost>(ctx: &mut C, by: i32) {
    let tab = ctx.config().tab;
    let rows = CAPTIONS[tab].len();
    // Past rows that are not shown.
    for _ in 0..rows {
        let c = ctx.config();
        c.cursors[tab].step(by, rows);
        let at = c.cursors[tab].at;
        if ctx.config_view().row_shown(tab, at) {
            return;
        }
    }
}

/// Keep the cursor in sight.
fn follow<C: ConfigHost>(ctx: &mut C) {
    let key = input(ctx, KEYS_SCROLL);
    let tab = ctx.config().tab;
    let at = ctx.config().cursors[tab].at;
    let shown = (0..at).filter(|&r| ctx.config_view().row_shown(tab, r)).count() as i32;
    let c = ctx.config();
    c.top = scrolled_top(tab, c.top, shown, key);
}

/// The first row in sight, for a cursor on the `at`th shown row.
fn scrolled_top(tab: usize, top: i32, at: i32, key: u32) -> i32 {
    let (mut rows, mut from) = (3, 0);
    match tab {
        PAD if at >= 3 => rows = 0,
        KEYBOARD if at >= 4 => rows = 0,
        GRAPHICS if at == 3 || (at == 2 && key != DOWN) => (rows, from) = (4, 2),
        GRAPHICS
            if (top == 3 && at == 5)
                || (top == 4 && at == 6 && key != UP)
                || (top == 3 && at == 4 && key != DOWN)
                || (top == 3 && at == 6 && key != UP) =>
        {
            rows = 0
        }
        _ => {}
    }
    if top + from <= at && at < top + rows {
        return top;
    }
    if at < rows || top > at {
        return at;
    }
    if at <= top + rows { top } else { at - rows }
}

/// What is added to the place of the list, with row `top` first in sight.
fn scroll_gap(tab: usize, top: i32, at: i32, key: u32, gap: f32) -> f32 {
    match tab {
        GRAPHICS => {
            if (1..=3).contains(&top) && at - top >= 1 {
                414.0
            } else {
                0.0
            }
        }
        PAD => 0.0,
        KEYBOARD => match top {
            0x03 | 0x11 if key != DOWN => -132.0,
            0x05 if key != UP => -132.0,
            0x12 if key != UP => 132.0,
            0x25 if key != DOWN => 132.0,
            0x26 if key != UP => 338.0,
            0x2B if key != DOWN => 338.0,
            0x2C if key != UP => 544.0,
            0x2D if key != DOWN => 544.0,
            0x2E if key != UP => 676.0,
            0x37 if key != DOWN => 676.0,
            0x38 if key != UP => 940.0,
            0x41 => 940.0,
            _ => gap,
        },
        _ => gap,
    }
}

/// Scroll the list to its first row in sight.
fn scroll<C: ConfigHost>(ctx: &mut C) {
    let key = input(ctx, KEYS_SCROLL);
    let c = ctx.config();
    let (tab, top) = (c.tab, c.top);
    if top == 0 {
        c.gap = 0.0;
        return ctx.config_view().scroll(tab, 1.0);
    }
    c.gap = scroll_gap(tab, top, c.cursors[tab].at as i32, key, c.gap);
    let gap = c.gap;
    let view = ctx.config_view();
    let (mut sum, mut n) = (0.0, 0);
    for place in 0..CAPTIONS[tab].len() {
        if n >= top {
            break;
        }
        if view.row_shown(tab, place) {
            // The keyboard's rows are two beside each other, after the first.
            let beside = if tab == KEYBOARD && n >= 5 { 2.0 } else { 1.0 };
            sum += gap / top as f32 + view.row_height(tab, place) / beside;
            n += 1;
        }
    }
    let hidden = view.hidden_height(tab);
    view.scroll(tab, (1.0 - sum / hidden).clamp(0.0, 1.0));
}

/// A tab's own buttons.
fn update_tab<C: ConfigHost>(ctx: &mut C) {
    let tab = ctx.config().tab;
    if ctx.config().change != Change::No {
        return change_key(ctx, tab);
    }
    let key = input(ctx, if tab >= PAD { KEYS_BINDINGS } else { KEYS_TAB });
    let at = ctx.config().cursors[tab].at;
    if key == CHANGE {
        let (wanted, refused) = match tab {
            PAD => (at >= PAD_FIRST && !pad_fixed(at), pad_fixed(at)),
            _ => (key_rows::is_key(at), false),
        };
        if refused {
            ctx.play_se(SE_NO);
        } else if wanted {
            ctx.play_se(SE_OK);
            let c = ctx.config();
            (c.change, c.second_key) = (Change::Asking, false);
        }
        return;
    }
    if !matches!(key, LEFT | RIGHT) || at == 0 {
        return;
    }
    let by = if key == LEFT { -1 } else { 1 };
    match tab {
        DISPLAY => change_display(ctx, at, by),
        PAD if at > PAD_ANALOG => {}
        KEYBOARD if at >= KEY_FIRST => {
            if !key_rows::is_key(at) {
                let values = &mut ctx.settings().now[KEYBOARD];
                values[at] = next_mouse(values, at, by);
            }
        }
        _ => change_value(ctx, tab, at, by),
    }
}

/// Wrap `v` around `count` values.
fn wrap(v: i32, count: i32) -> i32 {
    if v < 0 {
        count - 1
    } else if v >= count {
        0
    } else {
        v
    }
}

fn change_value<C: ConfigHost>(ctx: &mut C, tab: usize, at: usize, by: i32) {
    let v = ctx.settings().get(tab, at) + by;
    let easiest = ctx.downloaded_content(CONTENT_EASIEST);
    let music = ctx.downloaded_content(CONTENT_MUSIC);
    let values = &mut ctx.settings().now[tab];
    match (tab, at) {
        (AUDIO, MUSIC_VOLUME | EFFECT_VOLUME..=VOICE_VOLUME) => values[at] = wrap(v, LOUDEST + 1),
        (AUDIO, MUSIC_SET) => values[at] = if music { wrap(v, MUSIC) } else { FIRST_MUSIC },
        (AUDIO, VOICE_LANGUAGE) => values[at] = wrap(v, 2),
        (GAME, DIFFICULTY) => {
            values[at] = match v {
                0.. if v > HARD => i32::from(!easiest),
                1.. => v,
                0 if easiest => 0,
                _ => HARD,
            };
            changed_difficulty(ctx);
        }
        (GAME, _) => values[at] ^= 1,
        (GRAPHICS, GRAPHICS_PRESET) => {
            values[at] = wrap(v, GRAPHICS_PRESETS.len() as i32);
            let preset = &GRAPHICS_PRESETS[values[at] as usize];
            values[RENDER_SIZE..=ANTIALIASING].copy_from_slice(&preset[RENDER_SIZE..=ANTIALIASING]);
        }
        (GRAPHICS, RENDER_SIZE..=ANTIALIASING) => {
            values[at] = wrap(v, if at == RENDER_SIZE { 3 } else { 2 });
            let v = values[at];
            ctx.settings().graphics[at] = v;
        }
        (GRAPHICS, _) => values[at] = wrap(v, LEVELS),
        (PAD, PAD_PRESET) => {
            values[at] = wrap(v, PAD_PRESETS.len() as i32);
            let preset = &PAD_PRESETS[values[at] as usize];
            values[PAD_FIRST..34].copy_from_slice(&preset[PAD_FIRST..]);
        }
        (PAD, _) => values[at] = wrap(v, 5),
        (KEYBOARD, KEY_PRESET) => {
            values[at] = wrap(v, KEYBOARD_PRESETS.len() as i32);
            copy_preset(values, &KEYBOARD_PRESETS[values[at] as usize]);
        }
        (KEYBOARD, MOUSE_PRESET) => {
            values[at] = wrap(v, 2);
            copy_preset(values, &crate::config_tables::MOUSE_PRESETS[values[at] as usize]);
        }
        _ => values[at] = wrap(v, 5),
    }
}

fn copy_preset(values: &mut [i32; VALUES], preset: &[i32; 97]) {
    for (v, &p) in values.iter_mut().zip(preset).skip(KEY_FIRST) {
        if p != -1 {
            *v = p;
        }
    }
}

fn change_display<C: ConfigHost>(ctx: &mut C, at: usize, by: i32) {
    let displays = ctx.displays();
    let count = displays.len().max(1) as i32;
    let values = &mut ctx.settings().now[DISPLAY];
    let monitor = if values[MONITOR] >= count { 0 } else { values[MONITOR] };
    let sizes = |m: i32| displays.get(m as usize).map_or(&[][..], Vec::as_slice);
    match at {
        RESOLUTION if values[SCREEN_MODE] == MODE_BORDERLESS => ctx.play_se(SE_CANCEL),
        RESOLUTION => values[at] = wrap(values[at] + by, sizes(monitor).len().max(1) as i32),
        MONITOR => {
            let size = sizes(monitor).get(values[RESOLUTION] as usize).copied();
            values[MONITOR] = wrap(monitor + by, count);
            values[RESOLUTION] = nearest_size(sizes(values[MONITOR]), size.unwrap_or((0, 0)));
        }
        SCREEN_MODE => values[at] = wrap(values[at] + by, 3),
        _ => values[at] = wrap(values[at] + by, 2),
    }
}

/// The size like `want`, or the nearest that is not larger.
pub fn nearest_size(sizes: &[(i32, i32)], want: (i32, i32)) -> i32 {
    if let Some(i) = sizes.iter().position(|&s| s == want) {
        return i as i32;
    }
    let smaller = sizes.iter().enumerate().filter(|(_, s)| s.0 <= want.0 && s.1 <= want.1);
    smaller.min_by_key(|(_, s)| (want.0 - s.0) * (want.1 - s.1)).map_or(0, |(i, _)| i as i32)
}

/// Wait for the key to bind.
fn change_key<C: ConfigHost>(ctx: &mut C, tab: usize) {
    if ctx.config().change == Change::Done {
        ctx.config().change = Change::No;
        return end_message(ctx);
    }
    if ctx.common_key(common::ESCAPE) {
        ctx.play_se(SE_CANCEL);
        ctx.config().change = Change::Done;
        return;
    }
    let turn = ctx.common_key(common::LEFT) || ctx.common_key(common::RIGHT);
    if tab == KEYBOARD && turn {
        ctx.config().second_key ^= true;
        return ctx.play_se(SE_CURSOR);
    }
    let at = ctx.config().cursors[tab].at;
    let pressed = if tab == PAD { pressed_pad_key(ctx) } else { pressed_key(ctx) };
    let Some(key) = pressed else { return };
    let twice = if tab == PAD {
        bind_pad(ctx, at, key)
    } else {
        let second = ctx.config().second_key;
        bind_key(ctx, if second { key_rows::second(at) } else { at }, key)
    };
    ctx.play_se(SE_OK);
    ctx.config().change = Change::Done;
    if let Some(had) = twice {
        end_message(ctx);
        let c = ctx.config();
        c.change = Change::No;
        c.twice = (key, if tab == KEYBOARD && c.second_key { key_rows::second(at) } else { at }, had);
        ask(ctx, Question::Twice(tab), MSG_TWICE, 0);
    }
}

fn pressed_pad_key<C: ConfigHost>(ctx: &C) -> Option<i32> {
    let bits = ctx.pressed_pad();
    (0..BUTTONS).find(|&b| BUTTON_BITS[b] & bits != 0).map(|b| BUTTON_KEYS[b])
}

fn pressed_key<C: ConfigHost>(ctx: &C) -> Option<i32> {
    ctx.pressed_keys().into_iter().find(|k| !UNBOUND_KEYS.contains(k))
}

/// Contexts share keys when they are the same, or when one is the first, which is always in use.
fn share(context: i32, other: i32) -> bool {
    context == 0 || other == 0 || context == other
}

/// Cancelling is on the same key everywhere, so those rows are not compared.
fn pad_common(a: usize, b: usize) -> bool {
    let cancel = |r| matches!(r, 0x11 | 0x1C);
    (a == 8 && cancel(b)) || (cancel(a) && b == 8)
}

/// Bind a gamepad key, unless another row it is in use with has it: that row.
fn bind_pad<C: ConfigHost>(ctx: &mut C, row: usize, key: i32) -> Option<usize> {
    if row == 0x17 {
        ctx.settings().now[PAD][row] = key;
        return None;
    }
    let movie = |r: usize| r >= 0x1D;
    let values = &mut ctx.settings().now[PAD];
    let had = (0..PAD_ROWS.len()).find(|&r| {
        PAD_ROWS[r][1] != -1
            && r != row
            && !pad_common(row, r)
            && movie(r) == movie(row)
            && share(PAD_ROWS[row][0], PAD_ROWS[r][0])
            && values[r] == key
    });
    if had.is_none() {
        values[row] = key;
    }
    had
}

fn key_common(a: usize, b: usize) -> bool {
    let first = |r| matches!(r, 0x0E | 0x47);
    let other = |r| matches!(r, 0x20 | 0x36 | 0x50 | 0x5B);
    (first(a) && other(b)) || (other(a) && first(b))
}

/// Positions of the movie's keys.
fn key_movie(r: usize) -> bool {
    matches!(r, 0x38 | 0x3A | 0x3C | 0x3E | 0x40 | 0x5C..=0x60)
}

fn bind_key<C: ConfigHost>(ctx: &mut C, row: usize, key: i32) -> Option<usize> {
    let values = &mut ctx.settings().now[KEYBOARD];
    // The first key of this row is bound as it is.
    if row == 0x2C {
        values[row] = key;
        return None;
    }
    let context = KEY_PAD_MAP[row][0];
    let had = (0..KEY_PAD_MAP.len()).find(|&r| {
        KEY_PAD_MAP[r][1] != -1
            && r != row
            && !key_common(row, r)
            && key_movie(r) == key_movie(row)
            && (context == 0 || (share(context, KEY_PAD_MAP[r][0]) && key_rows::is_key(r)))
            && values[r] == key
    });
    if had.is_none() {
        values[row] = key;
    }
    had
}

fn mouse_common(a: usize, b: usize) -> bool {
    let other = |r| matches!(r, 0x21 | 0x37);
    (a == 0x0F && other(b)) || (other(a) && b == 0x0F)
}

/// Positions of the movie's mouse buttons, and the choice of no button.
fn mouse_movie(r: usize) -> bool {
    matches!(r, 0x39 | 0x3B | 0x3D | 0x3F | 0x41)
}
const NO_MOUSE: i32 = 26;

fn mouse_free(values: &[i32; VALUES], row: usize, key: i32) -> bool {
    let context = MOUSE_ROWS[row][0];
    key == NO_MOUSE
        || !(0..MOUSE_ROWS.len()).any(|r| {
            MOUSE_ROWS[r][1] != -1
                && r != row
                && !mouse_common(row, r)
                && mouse_movie(r) == mouse_movie(row)
                && share(context, KEY_PAD_MAP[r][0])
                && values[r] == key
        })
}

/// The next choice of a mouse position that no other has.
fn next_mouse(values: &[i32; VALUES], row: usize, by: i32) -> i32 {
    let choices = MOUSE_CHOICES[row];
    let Some(mut at) = choices.iter().position(|&c| c == values[row]) else { return 0 };
    for _ in choices {
        at = wrap(at as i32 + by, choices.len() as i32) as usize;
        if mouse_free(values, row, choices[at]) {
            break;
        }
    }
    choices[at]
}

fn set_tab_texts<C: ConfigHost>(ctx: &mut C) {
    let tab = ctx.config().tab;
    for (t, id) in TAB_TEXTS.iter().enumerate() {
        let text = color_tag(&ctx.localize(id), if t == tab { COLOR_CHOSEN } else { COLOR_DIM });
        ctx.config_view().set_tab_text(t, &text);
    }
}

fn draw<C: ConfigHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    if !ctx.config().shown {
        ctx.config().shown = true;
        let tab = ctx.config().tab;
        ctx.config_view().show(tab);
    }
    end_step(ctx, s, id);
    if !ctx.config().drawn {
        ctx.config().drawn = true;
        set_tab_texts(ctx);
        for tab in 0..GROUPS {
            draw_tab(ctx, tab);
        }
    }
    let tab = ctx.config().tab;
    draw_tab(ctx, tab);
    let c = ctx.config();
    if c.shown_top != c.top || c.to_first {
        (c.shown_top, c.to_first) = (c.top, false);
        scroll(ctx);
    }
    None
}

fn draw_tab<C: ConfigHost>(ctx: &mut C, tab: usize) {
    let displays = ctx.displays();
    for row in 0..CAPTIONS[tab].len() {
        let data = row_data(ctx, tab, row, &displays);
        ctx.config_view().set_row(tab, row, &data);
    }
    if tab == KEYBOARD {
        for (n, id) in CATEGORY_TEXTS.iter().enumerate() {
            let text = color_tag(&format!("{CATEGORY_MARK}{}", ctx.localize(id)), COLOR_PLAIN);
            ctx.config_view().set_category(n, &text);
        }
    }
}

fn row_data<C: ConfigHost>(ctx: &mut C, tab: usize, row: usize, displays: &[Vec<(i32, i32)>]) -> Row {
    let chosen = ctx.config().cursors[tab].at == row;
    let changing = ctx.config().change != Change::No;
    let second = ctx.config().second_key;
    let (caption, note) = CAPTIONS[tab][row];
    let v = ctx.settings().get(tab, row);
    let color = if chosen { COLOR_CHOSEN } else { COLOR_DIM };
    let pick = |list: &[&'static str]| usize::try_from(v).ok().and_then(|i| list.get(i)).copied();
    let mut title_color = if chosen { COLOR_CHOSEN } else { COLOR_PLAIN };
    let mut out = Row { cursor: chosen, marked: chosen, unmarked: !chosen, ..Row::default() };
    let (mut choice, mut note) = (None, Some(note));
    match (tab, row) {
        (_, 0) => choice = Some(OK_TEXT),
        (AUDIO, MUSIC_SET) => (choice, note) = (pick(&MUSIC_SETS), pick(&MUSIC_SET_NOTES)),
        (AUDIO, VOICE_LANGUAGE) => choice = pick(&VOICES),
        (AUDIO, _) => out.value = RowValue::Bar(v),
        (GAME, DIFFICULTY) => (choice, note) = (pick(&DIFFICULTIES), pick(&DIFFICULTY_NOTES)),
        (GAME, _) => choice = pick(&OFF_ON),
        (GRAPHICS, GRAPHICS_PRESET | RENDER_SIZE) => choice = pick(&QUALITIES),
        (GRAPHICS, SHADOWS | ANTIALIASING) | (DISPLAY, VSYNC) => choice = pick(&ON_OFF),
        (GRAPHICS, _) => out.value = RowValue::Slider((v as f32 / (LEVELS - 1) as f32).clamp(0.0, 1.0)),
        (DISPLAY, SCREEN_MODE) => choice = pick(&SCREEN_MODES),
        (PAD, PAD_PRESET) => choice = pick(&TYPES),
        (PAD, PAD_ANALOG) => out.value = RowValue::Bar(v),
        (PAD, _) => {
            out.value = RowValue::PadKey(v);
            if chosen && !changing {
                (out.marked, out.unmarked) = (false, true);
            }
            if pad_fixed(row) {
                title_color = COLOR_DIM;
            }
        }
        (KEYBOARD, KEY_PRESET) => choice = pick(&TYPES),
        (KEYBOARD, MOUSE_PRESET) => choice = pick(&MOUSE_TYPES),
        (KEYBOARD, MOUSE_SPEED) => out.value = RowValue::Bar(v),
        (KEYBOARD, _) if key_rows::is_key(row) => {
            let other = ctx.settings().get(KEYBOARD, key_rows::second(row));
            out.value = RowValue::Keys([v, other]);
            if chosen && changing {
                out.mark = Some(usize::from(second));
            } else if chosen {
                (out.marked, out.unmarked) = (false, true);
            }
        }
        (KEYBOARD, _) => out.value = RowValue::Mouse(v),
        _ => {}
    }
    if tab == KEYBOARD {
        let id = if key_rows::is_key(row) || row == KEY_PRESET { KEYBOARD_TEXT } else { MOUSE_TEXT };
        out.device = Some(ctx.localize(id));
    }
    out.title = color_tag(&ctx.localize(caption), title_color);
    if tab < PAD || row < NOTED {
        let note = note.map_or_else(String::new, |n| ctx.localize(n));
        out.note = Some(color_tag(&note, color));
        let (text, color) = match (tab, row) {
            (DISPLAY, RESOLUTION) => display_size(ctx, displays, color),
            (DISPLAY, MONITOR) => {
                let m = if v as usize >= displays.len() { 0 } else { v };
                ((m + 1).to_string(), color)
            }
            _ => (choice.map_or_else(String::new, |c| ctx.localize(c)), color),
        };
        out.choice = Some(color_tag(&text, color));
    }
    out
}

/// The resolution's text, and its color.
fn display_size<C: ConfigHost>(ctx: &mut C, displays: &[Vec<(i32, i32)>], color: usize) -> (String, usize) {
    let values = &ctx.settings().now[DISPLAY];
    let sizes = displays.get(values[MONITOR] as usize).or(displays.first());
    let at = values[RESOLUTION] as usize;
    let size = sizes.and_then(|s| s.get(at).or(s.first()));
    let locked = values[SCREEN_MODE] == MODE_BORDERLESS;
    let text = size.map_or_else(String::new, |(w, h)| format!("{w}x{h}"));
    (text, if locked { COLOR_LOCKED } else { color })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings;

    #[test]
    fn cursor_waits_at_the_ends() {
        let mut c = Cursor::default();
        c.step(1, 3);
        c.step(1, 3);
        assert_eq!((c.at, c.stop), (2, 1));
        c.step(1, 3);
        assert_eq!((c.at, c.stop), (2, 2));
        c.step(0, 3);
        c.step(1, 3);
        assert_eq!(c.at, 0);
        c.step(0, 3);
        c.step(-1, 3);
        assert_eq!(c.at, 2);
    }

    #[test]
    fn lists_follow_the_cursor() {
        assert_eq!(scrolled_top(AUDIO, 0, 3, DOWN), 0);
        assert_eq!(scrolled_top(AUDIO, 0, 4, DOWN), 1);
        assert_eq!(scrolled_top(AUDIO, 3, 2, UP), 2);
        assert_eq!(scrolled_top(PAD, 0, 2, DOWN), 0);
        assert_eq!(scrolled_top(PAD, 2, 5, DOWN), 5);
        assert_eq!(scroll_gap(KEYBOARD, 0x41, 0, 0, 0.0), 940.0);
        assert_eq!(scroll_gap(KEYBOARD, 0x40, 0, 0, 676.0), 676.0);
    }

    #[test]
    fn mouse_choices_skip_those_in_use() {
        let v = settings::first(KEYBOARD, false);
        for row in (5..66).step_by(2) {
            assert!(MOUSE_CHOICES[row].contains(&v[row]), "row {row}: {}", v[row]);
            let next = next_mouse(&v, row, 1);
            assert!(next == NO_MOUSE || next == v[row] || mouse_free(&v, row, next), "row {row}");
        }
    }

    #[test]
    fn sizes() {
        let s = [(1280, 720), (1920, 1080), (2560, 1440)];
        assert_eq!(nearest_size(&s, (1920, 1080)), 1);
        assert_eq!(nearest_size(&s, (2000, 1200)), 1);
        assert_eq!(nearest_size(&s, (10, 10)), 0);
    }
}
