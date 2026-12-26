//! The name entry screen of western languages: last and given name, then a nickname, typed on a panel of
//! letters, then a question whether they are right.
//!
//! Two halves run as separate processes, as in the original: the screen process reads the buttons on its own
//! to keep what is shown, the input process keeps the stored names. The screen runs first each tick.
//! Not ported: the mouse, on-screen keyboards, button guides, and the screens of the other languages.

use crate::fade::FadeHost;
use crate::global::GlobalHost;
use crate::guide::GuideOp;
use crate::input::Check;
use crate::name_entry_tables::{COLUMNS, PANELS, ROWS, TITLES};
use crate::names::{EMPTY, units};
use crate::process::{ProcessFn, ProcessId, Scheduler};

const WAIT_PRIORITY: u32 = 0x406;
const SCREEN_PRIORITY: u32 = 0x2B16;
const INPUT_PRIORITY: u32 = 0x5209;

/// Letters per name, and letter slots of the full name (last name first).
pub const NAME_LETTERS: usize = 10;
pub const FULL_LETTERS: usize = 2 * NAME_LETTERS;
/// Function buttons beside the panel: right, left, delete, end.
pub const BUTTONS: usize = 4;
const BUTTON_RIGHT: i32 = 0;
const BUTTON_LEFT: i32 = 1;
const BUTTON_DELETE: i32 = 2;

/// Message ids of the default names, three per person (the player has none).
const DEFAULT_NAMES: [[&str; 3]; 4] = [
    ["", "", ""],
    ["NMEDRAW_L0009", "NMEDRAW_L0010", ""],
    ["NMEDRAW_L0011", "NMEDRAW_L0012", ""],
    ["NMEDRAW_L0013", "NMEDRAW_L0014", ""],
];
const MSG_QUESTION: &str = "NMEDRAW_L0000";
const MSG_YES: &str = "NMEDRAW_L0001";
const MSG_NO: &str = "NMEDRAW_L0002";
const MSG_ENTER_NAME: &str = "NMEDRAW_L0003";
const MSG_ENTER_NICKNAME: &str = "NMEDRAW_L0004";
const MSG_FULL_NAME: &str = "NMEDRAW_L0005";
const MSG_NICKNAME: &str = "NMEDRAW_L0006";
const MSG_LAST_NAME: &str = "NMEDRAW_L0007";
const MSG_GIVEN_NAME: &str = "NMEDRAW_L0008";

/// Text materials of the screen.
const MATERIAL_QUESTION: u32 = 0;
const MATERIAL_CHOSEN: u32 = 8;
const MATERIAL_TAB: u32 = 9;
const MATERIAL_TAB_CHOSEN: u32 = 10;
const MATERIAL_LABEL: u32 = 11;
const MATERIAL_LETTER: u32 = 12;
const MATERIAL_TEXT: u32 = 22;

/// Event flag that makes the fades black instead of white.
const FLAG_BLACK_FADE: i32 = 0x12;
/// Event flag that changes the player's portrait.
const FLAG_PORTRAIT: i32 = 0x8B0;
const PORTRAIT_CHANGED: i32 = 4;
const FADE_TICKS: u16 = 30;
/// Ticks the screen is drawn before input counts.
const OPENING_TICKS: i32 = 0x1D;
/// Ticks the question is shown before it can be answered (and where its counter stops).
const QUESTION_TICKS: i32 = 10;
const QUESTION_TICKS_MAX: i32 = 0x10;

/// Pad buttons.
const PAD_OK: u32 = 1;
const PAD_CANCEL: u32 = 3;
const PAD_LEFT: u32 = 4;
const PAD_RIGHT: u32 = 5;
const PAD_UP: u32 = 6;
const PAD_DOWN: u32 = 7;
const PAD_L1: u32 = 8;
const PAD_R1: u32 = 10;
const PAD_START: u32 = 12;

/// Input bits.
mod bit {
    pub const OK: u32 = 1;
    pub const CANCEL: u32 = 2;
    pub const UP: u32 = 0x10;
    pub const DOWN: u32 = 0x20;
    pub const LEFT: u32 = 0x40;
    pub const RIGHT: u32 = 0x80;
    pub const L1: u32 = 0x100;
    pub const R1: u32 = 0x200;
    pub const START: u32 = 0x1000;
}
const INPUT_PANEL: u32 = 0xF3;
const INPUT_QUESTION: u32 = 0x33;
const INPUT_TABS: u32 = 0x300;
const UP_DOWN: u32 = 0x30;
const LEFT_RIGHT: u32 = 0xC0;

/// Sound effects.
const SE_OK: u32 = 8;
const SE_CANCEL: u32 = 10;
const SE_MOVE: u32 = 0;
const SE_MOVE_LETTER: u32 = 6;
const SE_MOVE_ANSWER: u32 = 1;

/// Objects shown and hidden.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Object {
    /// The letter panel and its cursor.
    Panel,
    PanelCursor,
    /// The function buttons.
    Buttons,
    /// The name area and the nickname inside it.
    Names,
    Nickname,
    /// Underline of a letter slot (full name, nickname).
    Underline(usize),
    NickUnderline(usize),
    /// The question window and its answers.
    Question,
    Answers,
    YesCursor,
    NoCursor,
    /// The nickname label of the question's name list.
    ConfirmNickLabel,
}

/// Animators with a state number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anim {
    Portrait,
    Tab(usize),
    /// Which names are shown: 0 full name, 1 nickname, 2 and 3 the question (with and without nickname).
    Names,
    Button(usize),
    Answers,
}

/// Text fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Label {
    /// Panel letter at column, row.
    Letter(usize, usize),
    /// A tab's title while chosen and while not.
    TabOn(usize),
    TabOff(usize),
    /// Letter slots of the names being entered, and of the question's name list.
    Full(usize),
    Nick(usize),
    ConfirmFull(usize),
    ConfirmNick(usize),
    Announce,
    LastName,
    GivenName,
    ConfirmFullLabel,
    ConfirmNickLabel,
    ConfirmLastName,
    ConfirmGivenName,
    Question,
    Yes,
    No,
}

/// What the screen shows. Implemented by the presentation layer.
pub trait NameEntryView {
    /// Build the screen.
    fn load(&mut self);
    /// Remove it.
    fn unload(&mut self);
    fn shown(&self, o: Object) -> bool;
    fn set_shown(&mut self, o: Object, shown: bool);
    /// An animator's state number, if it exists.
    fn param(&self, a: Anim) -> Option<i32>;
    fn set_param(&mut self, a: Anim, v: i32);
    /// Text with markup.
    fn text(&self, l: Label) -> String;
    fn set_text(&mut self, l: Label, text: &str);
    /// A tab title's color: white when chosen, else grey.
    fn set_tab_color(&mut self, l: Label, chosen: bool);
    /// Move the panel cursor over a letter.
    fn place_panel_cursor(&mut self, column: usize, row: usize);
    /// Let the answers' animator run.
    fn enable_answers_anim(&mut self);
}

/// What name entry needs from the game.
pub trait NameEntryHost: FadeHost + GlobalHost + Sized + 'static {
    fn name_entry(&mut self) -> &mut NameEntry;
    fn name_entry_view(&mut self) -> &mut dyn NameEntryView;
    /// A pad check: `button` in binding context `context`.
    fn name_pad(&self, button: u32, context: i32, check: Check) -> bool;
    fn name_text(&self, id: &str) -> String;
    fn play_name_sound(&mut self, id: u32);
    /// Current language number.
    fn name_language(&self) -> usize;
}

/// A menu cursor: positions 0..count, wrapping; holding a direction stops at the end until it is released.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Cursor {
    count: i32,
    at: i32,
    stop: Stop,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Stop {
    #[default]
    Free,
    /// Arrived at the end.
    AtEnd,
    /// Pressed on at the end.
    Held,
}

impl Cursor {
    fn new(count: usize) -> Self {
        Self { count: count as i32, at: 0, stop: Stop::Free }
    }

    fn set(&mut self, at: i32) {
        self.at = at;
        self.stop = Stop::Free;
    }

    fn release(&mut self) {
        self.stop = Stop::Free;
    }

    fn step(&mut self, dir: i32) {
        if self.stop != Stop::Free {
            self.stop = Stop::Held;
            return;
        }
        self.at = (self.at + dir).rem_euclid(self.count.max(1));
        let end = if dir < 0 { 0 } else { self.count - 1 };
        if self.at == end {
            self.stop = Stop::AtEnd;
        }
    }

    /// Input bits left for the sound: a held cursor drops its directions.
    fn filter(&self, pad: u32, bits: u32) -> u32 {
        if self.stop == Stop::Held { pad & !bits } else { pad }
    }
}

/// Which name is being entered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Last,
    Given,
    Nick,
}

impl Part {
    fn index(self) -> usize {
        self as usize
    }
}

/// Where the confirmation stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Confirm {
    No,
    Asking,
    Accepted,
}

/// How far the screen's closing has come: each process ends when the one before it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Closing {
    Open,
    Requested,
    WaitEnded,
    ScreenEnded,
}

/// The input half.
#[derive(Clone, Debug)]
struct Entry {
    who: usize,
    /// 0: the player's entry, with a nickname.
    mode: i32,
    closing: Closing,
    /// Entering the nickname.
    nick: bool,
    /// The cursor is on the function buttons.
    on_buttons: bool,
    confirm: Confirm,
    /// Letter position over both names, or in the nickname.
    pos: i32,
    letters: [[u16; NAME_LETTERS]; 3],
    lengths: [usize; 3],
    tabs: Cursor,
    rows: Cursor,
    columns: Cursor,
    buttons: Cursor,
    answers: Cursor,
}

impl Entry {
    fn new(who: usize, mode: i32, localize: &dyn Fn(&str) -> String) -> Self {
        let mut e = Self {
            who,
            mode,
            closing: Closing::Open,
            nick: false,
            on_buttons: false,
            confirm: Confirm::No,
            pos: 0,
            letters: [[EMPTY; NAME_LETTERS]; 3],
            lengths: [0; 3],
            tabs: Cursor::new(PANELS.len()),
            rows: Cursor::new(ROWS),
            columns: Cursor::new(COLUMNS),
            buttons: Cursor::new(BUTTONS),
            answers: Cursor::default(),
        };
        e.begin(false);
        e.reset_buttons();
        e.default_names(localize);
        e
    }

    /// Start entering the full name or the nickname.
    fn begin(&mut self, nick: bool) {
        self.nick = nick;
        self.pos = 0;
        self.on_buttons = false;
        self.confirm = Confirm::No;
        self.reset_panel();
        self.tabs = Cursor::new(PANELS.len());
    }

    fn reset_panel(&mut self) {
        self.rows = Cursor::new(ROWS);
        self.columns = Cursor::new(COLUMNS);
    }

    /// Put the button cursor beside the panel row it was reached from.
    fn reset_buttons(&mut self) {
        self.buttons = Cursor::new(BUTTONS);
        let at = self.rows.at - 2;
        self.buttons.set(if (0..BUTTONS as i32).contains(&at) { at } else { 0 });
    }

    fn default_names(&mut self, localize: &dyn Fn(&str) -> String) {
        for (part, id) in DEFAULT_NAMES[self.who].iter().enumerate() {
            let name = units(&if id.is_empty() { String::new() } else { localize(id) });
            self.letters[part] = [EMPTY; NAME_LETTERS];
            if name.len() > NAME_LETTERS {
                log::warn!("default name {id} has more than {NAME_LETTERS} letters");
            }
            for (slot, u) in self.letters[part].iter_mut().zip(&name) {
                *slot = *u;
            }
            self.lengths[part] = name.len().min(NAME_LETTERS);
        }
    }

    fn part(&self) -> Part {
        if self.nick {
            Part::Nick
        } else if self.pos < NAME_LETTERS as i32 {
            Part::Last
        } else {
            Part::Given
        }
    }

    /// Position inside the name being entered.
    fn letter(&self) -> i32 {
        if self.part() == Part::Given { self.pos - NAME_LETTERS as i32 } else { self.pos }
    }

    fn move_right(&mut self) {
        if self.part() == Part::Last || self.letter() < NAME_LETTERS as i32 - 1 {
            self.pos += 1;
        }
    }

    fn move_left(&mut self) {
        if self.part() == Part::Given || self.letter() >= 1 {
            self.pos -= 1;
        }
    }

    /// Trailing spaces and empty slots do not count as letters.
    fn trim(&mut self, part: Part) {
        let blank = |u: u16| matches!(u as u8, 0xFF | 0x20) && matches!(u >> 8, 0 | 0xFF);
        let i = part.index();
        self.lengths[i] = self.letters[i].iter().rposition(|&u| !blank(u)).map_or(0, |p| p + 1);
    }

    /// Remove the letter at the position; those after it move left.
    fn delete(&mut self) {
        let (part, at) = (self.part(), self.letter() as usize);
        let i = part.index();
        if self.lengths[i] < 1 {
            return;
        }
        self.letters[i][at] = EMPTY;
        for p in at..self.lengths[i].saturating_sub(1) {
            self.letters[i][p] = self.letters[i][p + 1];
            self.letters[i][p + 1] = EMPTY;
        }
        if at < self.lengths[i] {
            self.lengths[i] -= 1;
        }
        self.trim(part);
    }

    fn backspace(&mut self) {
        if self.letter() >= 1 {
            self.pos -= 1;
        }
        self.delete();
    }

    /// Enter the letter under the panel cursor.
    fn type_letter(&mut self) {
        let (part, at) = (self.part(), self.letter() as usize);
        let i = part.index();
        let Some(u) = panel_letter(self.tabs.at, self.rows.at, self.columns.at) else {
            return;
        };
        self.letters[i][at] = units(&u.to_string())[0];
        if self.lengths[i] == at {
            self.lengths[i] += 1;
        }
        self.move_right();
        self.trim(part);
    }

    /// The full name is complete, or the nickname.
    fn valid(&self, nick: bool) -> bool {
        if nick { self.lengths[2] != 0 } else { self.lengths[0] != 0 && self.lengths[1] != 0 }
    }

    /// Move the panel cursor onto the buttons from a panel side, unless it was being held there.
    fn step_out(&mut self, dir: i32) -> bool {
        let end = if dir > 0 { self.columns.count - 1 } else { 0 };
        if self.columns.stop != Stop::Free || self.columns.at != end {
            return false;
        }
        self.on_buttons = true;
        self.reset_buttons();
        true
    }
}

fn panel_letter(tab: i32, row: i32, column: i32) -> Option<char> {
    let rows = PANELS.get(usize::try_from(tab).ok()?)?;
    rows.get(usize::try_from(row).ok()?)?.chars().nth(usize::try_from(column).ok()?)
}

/// The screen half: what is shown and when.
#[derive(Clone, Debug)]
struct Screen {
    /// Counter of the opening, and input counts.
    opening: i32,
    open: bool,
    prepared: bool,
    letters_prepared: bool,
    /// Shown letters: the text fields' contents as last remembered.
    full: [String; FULL_LETTERS],
    nick: [String; NAME_LETTERS],
    /// The shown letters' texts (with color markup once the nickname is entered).
    shown_full: [String; FULL_LETTERS],
    shown_nick: [String; NAME_LETTERS],
    entering_nick: bool,
    /// Next letter slot, and the underlined slots (1-based) of the full name and the nickname.
    slot: i32,
    underline: i32,
    nick_underline: i32,
    underline_dirty: bool,
    /// Underlines shown last.
    underline_object: Object,
    nick_underline_object: Object,
    /// The panel shown and the letter under the cursor.
    tab: i32,
    letter: char,
    /// A name was finished (handled by the screen's next turn).
    finished: bool,
    /// Requested states of the name area.
    anim: [bool; 4],
    /// The names are complete: ask.
    ask: bool,
    asking: bool,
    question_ticks: i32,
    answerable: bool,
    no_chosen: bool,
    /// The question is to be set up / was answered with no before.
    question: QuestionSetup,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum QuestionSetup {
    Done,
    Wanted,
}

impl Default for Screen {
    fn default() -> Self {
        Self {
            opening: 0,
            open: false,
            prepared: false,
            letters_prepared: false,
            full: Default::default(),
            nick: Default::default(),
            shown_full: Default::default(),
            shown_nick: Default::default(),
            entering_nick: false,
            slot: 0,
            underline: 1,
            nick_underline: 1,
            underline_dirty: false,
            underline_object: Object::Underline(0),
            nick_underline_object: Object::NickUnderline(0),
            tab: 0,
            letter: ' ',
            finished: false,
            anim: [false; 4],
            ask: false,
            asking: false,
            question_ticks: 0,
            answerable: false,
            no_chosen: false,
            question: QuestionSetup::Wanted,
        }
    }
}

/// Where the script command stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Status {
    #[default]
    Idle,
    Running,
    Finished,
}

/// Name entry's state (what the screen keeps lasts over entries, as in the original).
#[derive(Clone, Debug, Default)]
pub struct NameEntry {
    status: Status,
    entry: Option<Entry>,
    screen: Screen,
    fade_level: u8,
}

impl NameEntry {
    /// The screen is open (the scene behind it is hidden).
    pub fn running(&self) -> bool {
        matches!(self.status, Status::Running)
    }
}

fn material(n: u32, text: &str) -> String {
    format!("<material=\"TMC{n:02}\">{text}")
}

/// The script command: start the screen for person `who`; true once it has closed.
pub fn command<C: NameEntryHost>(ctx: &mut C, s: &mut Scheduler<C>, who: i32, mode: i32) -> bool {
    match ctx.name_entry().status {
        Status::Idle => {
            start(ctx, s, who, mode);
            false
        }
        Status::Running => false,
        Status::Finished => {
            ctx.name_entry().status = Status::Idle;
            true
        }
    }
}

fn start<C: NameEntryHost>(ctx: &mut C, s: &mut Scheduler<C>, who: i32, mode: i32) {
    let Some(who) = usize::try_from(who).ok().filter(|&w| w < DEFAULT_NAMES.len()) else {
        log::error!("name entry for person {who}");
        ctx.name_entry().status = Status::Finished;
        return;
    };
    let language = ctx.name_language();
    if !(1..=5).contains(&language) {
        // The other languages' screens are not ported: the names stay as they are.
        log::warn!("name entry: the screen of language {language} is not ported");
        ctx.name_entry().status = Status::Finished;
        return;
    }
    ctx.global().names.language = language;
    ctx.name_entry_view().load();
    ctx.name_entry_view().set_shown(Object::Panel, true);
    ctx.name_entry().screen.question = QuestionSetup::Wanted;
    show_default_name(ctx, who);
    let entry = Entry::new(who, mode, &|id| ctx.name_text(id));
    let black = ctx.global().flag(FLAG_BLACK_FADE);
    let n = ctx.name_entry();
    n.entry = Some(entry);
    n.status = Status::Running;
    ctx.guide(GuideOp::Show { name: "NAME01", context: 0 });
    let n = ctx.name_entry();
    n.fade_level = if black { 0 } else { 0xFF };
    let c = n.fade_level;
    s.start("name", WAIT_PRIORITY, 1, 1, Some(ProcessFn(wait_process::<C>)), None, None);
    s.start("name_draw", SCREEN_PRIORITY, 1, 1, Some(ProcessFn(screen_process::<C>)), None, None);
    s.start(
        "name_update",
        INPUT_PRIORITY,
        1,
        1,
        Some(ProcessFn(input_process::<C>)),
        Some(ProcessFn(input_shutdown::<C>)),
        None,
    );
    ctx.fade().fade_in(c, c, c, FADE_TICKS);
}

/// Portrait and letters of person `who` before anything is entered.
fn show_default_name<C: NameEntryHost>(ctx: &mut C, who: usize) {
    let portrait = match who {
        0 if ctx.global().flag(FLAG_PORTRAIT) => PORTRAIT_CHANGED,
        _ => who as i32,
    };
    let default = DEFAULT_NAMES[who];
    let names = [0, 1].map(|i| if who == 0 { String::new() } else { ctx.name_text(default[i]) });
    let v = ctx.name_entry_view();
    set_param(v, Anim::Portrait, portrait);
    let mut screen = std::mem::take(&mut ctx.name_entry().screen);
    if who != 0 {
        let mut letters: [String; FULL_LETTERS] = Default::default();
        for (n, first) in names.iter().zip([0, NAME_LETTERS]) {
            for (i, c) in n.chars().enumerate() {
                // The first name to reach a slot keeps it.
                if let Some(l) = letters.get_mut(first + i).filter(|l| l.is_empty()) {
                    *l = c.to_string();
                }
            }
        }
        if !screen.entering_nick {
            for (i, l) in letters.iter().enumerate() {
                screen.shown_full[i] = l.clone();
                ctx.name_entry_view().set_text(Label::Full(i), l);
            }
        }
        screen.full = letters;
    } else {
        screen.full = Default::default();
        for i in 0..FULL_LETTERS {
            ctx.name_entry_view().set_text(Label::Full(i), "");
        }
    }
    screen.nick = Default::default();
    screen.confirm_letters(ctx.name_entry_view());
    ctx.name_entry().screen = screen;
}

fn set_param(v: &mut dyn NameEntryView, a: Anim, n: i32) {
    if v.param(a) != Some(n) {
        v.set_param(a, n);
    }
}

/// Process that starts the closing once the last fade is over.
fn wait_process<C: NameEntryHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    if !ctx.fade().is_fading()
        && let Some(e) = &mut ctx.name_entry().entry
        && e.closing == Closing::Requested
    {
        e.closing = Closing::WaitEnded;
        s.request_end(id);
    }
    None
}

fn input_shutdown<C: NameEntryHost>(ctx: &mut C, _: &mut Scheduler<C>, _: ProcessId) -> Option<ProcessFn<C>> {
    if let Some(e) = ctx.name_entry().entry.take() {
        let name = |p: Part| &e.letters[p.index()][..e.lengths[p.index()]];
        let names = &mut ctx.global().names;
        names.set_names(e.who, name(Part::Last), name(Part::Given));
        if e.lengths[Part::Nick.index()] >= 1 {
            names.set_nickname(name(Part::Nick));
        }
    }
    ctx.name_entry().status = Status::Finished;
    ctx.fade().clear();
    None
}

// The input half.

/// The first pressed input of `mask`, as its bit.
fn input<C: NameEntryHost>(ctx: &C, mask: u32) -> u32 {
    use Check::{Repeat, Trigger};
    [
        (bit::OK, PAD_OK, 0, Trigger),
        (bit::CANCEL, PAD_CANCEL, 0, Trigger),
        (bit::UP, PAD_UP, 0, Repeat),
        (bit::DOWN, PAD_DOWN, 0, Repeat),
        (bit::LEFT, PAD_LEFT, 0, Repeat),
        (bit::RIGHT, PAD_RIGHT, 0, Repeat),
        (bit::R1, PAD_R1, 1, Repeat),
        (bit::L1, PAD_L1, 1, Repeat),
        (bit::START, PAD_START, 0, Trigger),
    ]
    .into_iter()
    .find(|&(b, button, context, check)| mask & b != 0 && ctx.name_pad(button, context, check))
    .map_or(0, |(b, ..)| b)
}

fn held<C: NameEntryHost>(ctx: &C, buttons: [u32; 2]) -> bool {
    buttons.into_iter().any(|b| ctx.name_pad(b, 0, Check::Press))
}

fn sound<C: NameEntryHost>(ctx: &mut C, pad: u32, move_sound: u32) {
    let id = match pad {
        0 => return,
        bit::OK | bit::START => SE_OK,
        bit::CANCEL => SE_CANCEL,
        _ => move_sound,
    };
    ctx.play_name_sound(id);
}

fn input_process<C: NameEntryHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    if ctx.fade().is_fading() {
        return None;
    }
    let mut e = ctx.name_entry().entry.take()?;
    if e.closing == Closing::ScreenEnded {
        ctx.name_entry_view().unload();
        s.request_end(id);
    } else {
        update(ctx, &mut e);
    }
    ctx.name_entry().entry = Some(e);
    None
}

fn update<C: NameEntryHost>(ctx: &mut C, e: &mut Entry) {
    let start = input(ctx, bit::START);
    let asked = e.confirm == Confirm::Asking;
    if asked {
        update_question(ctx, e);
    }
    if e.confirm != Confirm::No {
        return;
    }
    let mut end = false;
    // After the question was refused nothing else is read this tick.
    if !asked {
        let on_buttons = e.on_buttons;
        if on_buttons {
            end = update_buttons(ctx, e);
        }
        update_tabs(ctx, e);
        if !on_buttons {
            update_panel(ctx, e);
        }
    }
    let screen = &mut ctx.name_entry().screen;
    screen.anim[usize::from(e.nick)] = true;
    let open = screen.open;
    sound(ctx, start, SE_MOVE);
    if !(end || start != 0 && open) {
        return;
    }
    if e.nick {
        if e.valid(true) {
            e.confirm = Confirm::Asking;
            let screen = &mut ctx.name_entry().screen;
            screen.finished = true;
            screen.anim[2] = true;
        }
    } else if !e.valid(false) {
        // The player's name must be entered; the others fall back to their own.
        if e.who != 0 {
            show_default_name(ctx, e.who);
            e.default_names(&|id| ctx.name_text(id));
            e.confirm = Confirm::Asking;
            let screen = &mut ctx.name_entry().screen;
            screen.anim[3] = true;
            screen.finished = true;
        }
    } else if e.mode != 0 {
        e.confirm = Confirm::Asking;
        let screen = &mut ctx.name_entry().screen;
        screen.finished = true;
        screen.anim[3] = true;
    } else {
        e.begin(true);
        let screen = &mut ctx.name_entry().screen;
        screen.anim[1] = true;
        screen.finished = true;
    }
    if e.confirm != Confirm::No {
        e.answers = Cursor::new(2);
        ctx.guide(GuideOp::Show { name: "NAME04", context: 0 });
    }
}

fn update_tabs<C: NameEntryHost>(ctx: &mut C, e: &mut Entry) {
    let pad = input(ctx, INPUT_TABS);
    let dir = match pad {
        bit::L1 => -1,
        bit::R1 => 1,
        _ => 0,
    };
    if dir != 0 {
        e.tabs.step(dir);
        e.reset_panel();
    }
    if !held(ctx, [PAD_L1, PAD_R1]) {
        e.tabs.release();
    }
    sound(ctx, e.tabs.filter(pad, INPUT_TABS), SE_MOVE);
}

fn update_panel<C: NameEntryHost>(ctx: &mut C, e: &mut Entry) {
    let mut pad = input(ctx, INPUT_PANEL);
    let open = ctx.name_entry().screen.open;
    match pad {
        bit::OK if open => e.type_letter(),
        bit::CANCEL if open => e.backspace(),
        bit::OK | bit::CANCEL => pad = 0,
        bit::UP => e.rows.step(-1),
        bit::DOWN => e.rows.step(1),
        bit::LEFT if !e.step_out(-1) => e.columns.step(-1),
        bit::RIGHT if !e.step_out(1) => e.columns.step(1),
        _ => {}
    }
    if !held(ctx, [PAD_UP, PAD_DOWN]) {
        e.rows.release();
    }
    let mut heard = e.rows.filter(pad, UP_DOWN);
    if !held(ctx, [PAD_LEFT, PAD_RIGHT]) {
        e.columns.release();
    }
    heard = e.columns.filter(heard, LEFT_RIGHT);
    sound(ctx, heard, SE_MOVE_LETTER);
}

/// The function buttons; true when the end button is pressed.
fn update_buttons<C: NameEntryHost>(ctx: &mut C, e: &mut Entry) -> bool {
    let mut pad = input(ctx, INPUT_PANEL);
    let mut end = false;
    match pad {
        bit::OK if ctx.name_entry().screen.open => match e.buttons.at {
            BUTTON_RIGHT => e.move_right(),
            BUTTON_LEFT => e.move_left(),
            BUTTON_DELETE => e.delete(),
            _ => {
                ctx.name_entry().screen.open = false;
                end = true;
            }
        },
        bit::OK => pad = 0,
        bit::CANCEL => e.backspace(),
        bit::UP => e.buttons.step(-1),
        bit::DOWN => e.buttons.step(1),
        bit::LEFT => {
            e.on_buttons = false;
            e.columns.set(COLUMNS as i32 - 1);
        }
        bit::RIGHT => {
            e.on_buttons = false;
            e.columns.set(0);
        }
        _ => {}
    }
    // The panel row follows the button.
    e.rows.at = e.buttons.at + 2;
    if !held(ctx, [PAD_UP, PAD_DOWN]) {
        e.buttons.release();
    }
    sound(ctx, e.buttons.filter(pad, UP_DOWN), SE_MOVE);
    end
}

fn update_question<C: NameEntryHost>(ctx: &mut C, e: &mut Entry) {
    let pad = input(ctx, INPUT_QUESTION);
    let n = ctx.name_entry();
    if n.screen.asking && n.screen.answerable {
        match pad {
            bit::OK if e.answers.at == 0 => {
                let sc = &mut n.screen;
                sc.open = false;
                sc.prepared = false;
                sc.opening = 0;
                sc.letters_prepared = false;
                e.confirm = Confirm::Accepted;
                e.closing = Closing::Requested;
                let c = n.fade_level;
                ctx.guide(GuideOp::Off);
                ctx.fade().fade_out(c, c, c, FADE_TICKS);
            }
            bit::OK | bit::CANCEL => {
                let sc = &mut n.screen;
                sc.prepared = false;
                sc.ask = false;
                sc.no_chosen = false;
                sc.asking = false;
                sc.answerable = false;
                sc.question_ticks = 0;
                sc.question = QuestionSetup::Wanted;
                e.begin(false);
                ctx.guide(GuideOp::Off);
            }
            bit::UP => e.answers.step(-1),
            bit::DOWN => e.answers.step(1),
            _ => {}
        }
    }
    if !held(ctx, [PAD_UP, PAD_DOWN]) {
        e.answers.release();
    }
    sound(ctx, e.answers.filter(pad, UP_DOWN), SE_MOVE_ANSWER);
}

// The screen half.

impl Screen {
    /// The letters remembered for the question's name list.
    fn confirm_letters(&self, v: &mut dyn NameEntryView) {
        for (i, l) in self.full.iter().enumerate() {
            v.set_text(Label::ConfirmFull(i), &material(MATERIAL_LETTER, l));
        }
        for (i, l) in self.nick.iter().enumerate() {
            v.set_text(Label::ConfirmNick(i), &material(MATERIAL_LETTER, l));
        }
    }

    fn remember_full(&mut self) {
        self.full = self.shown_full.clone();
    }

    fn remember_nick(&mut self) {
        self.nick = self.shown_nick.clone();
    }

    fn set_full(&mut self, v: &mut dyn NameEntryView, i: i32, text: String) {
        if let Some(t) = usize::try_from(i).ok().and_then(|i| self.shown_full.get_mut(i)) {
            v.set_text(Label::Full(i as usize), &text);
            *t = text;
        }
    }

    fn set_nick(&mut self, v: &mut dyn NameEntryView, i: i32, text: String) {
        if let Some(t) = usize::try_from(i).ok().and_then(|i| self.shown_nick.get_mut(i)) {
            v.set_text(Label::Nick(i as usize), &text);
            *t = text;
        }
    }

    fn set_slot(&mut self, v: &mut dyn NameEntryView, nick: bool, i: i32, text: String) {
        if nick { self.set_nick(v, i, text) } else { self.set_full(v, i, text) }
    }

    fn slot_text(&self, nick: bool, i: i32) -> String {
        let t = if nick { self.shown_nick.get(i as usize) } else { self.shown_full.get(i as usize) };
        t.cloned().unwrap_or_default()
    }

    /// Copy slot `i + 1` into slot `i`.
    fn pull(&mut self, v: &mut dyn NameEntryView, nick: bool, i: i32) {
        let t = self.slot_text(nick, i + 1);
        self.set_slot(v, nick, i, t);
    }

    /// Move slot `i + 1` to slot `i`, leaving it empty.
    fn take(&mut self, v: &mut dyn NameEntryView, nick: bool, i: i32) {
        self.pull(v, nick, i);
        self.set_slot(v, nick, i + 1, String::new());
    }

    /// First-time preparation and return from the question.
    fn prepare(&mut self, v: &mut dyn NameEntryView, who: usize) {
        if who == 0 {
            if !self.letters_prepared {
                for i in 0..FULL_LETTERS {
                    self.set_full(v, i as i32, String::new());
                }
                for i in 0..NAME_LETTERS {
                    self.set_nick(v, i as i32, String::new());
                }
                self.letters_prepared = true;
            } else {
                for i in 0..FULL_LETTERS {
                    self.set_full(v, i as i32, self.full[i].clone());
                }
                for i in 0..NAME_LETTERS {
                    self.set_nick(v, i as i32, self.nick[i].clone());
                }
            }
        }
        self.underline_object = Object::Underline(self.underline as usize - 1);
        self.nick_underline_object = Object::NickUnderline(self.nick_underline as usize - 1);
        self.ask = false;
        self.slot = 0;
        self.underline = 1;
        self.nick_underline = 1;
        if !v.shown(Object::Panel) {
            v.set_shown(Object::Panel, true);
        }
        v.set_shown(Object::Names, true);
        v.set_shown(Object::Nickname, false);
        v.set_shown(Object::Buttons, true);
        v.set_shown(Object::Question, false);
        v.set_shown(Object::Answers, false);
        v.set_shown(Object::PanelCursor, true);
    }

    fn show_letters(&self, v: &mut dyn NameEntryView) {
        for row in 0..ROWS {
            for column in 0..COLUMNS {
                let c = panel_letter(self.tab, row as i32, column as i32).unwrap_or(' ');
                v.set_text(Label::Letter(column, row), c.encode_utf8(&mut [0; 4]));
            }
        }
    }

    /// A name was finished: on to the nickname, or to the question.
    fn finish_name(&mut self, v: &mut dyn NameEntryView, mode: i32) {
        if !self.finished {
            return;
        }
        self.finished = false;
        self.underline_dirty = true;
        self.open = false;
        if !self.entering_nick && mode == 0 {
            self.entering_nick = true;
            self.slot = 0;
            v.set_shown(self.underline_object, false);
            for i in 0..FULL_LETTERS {
                let t = material(MATERIAL_LABEL, &self.shown_full[i]);
                self.set_full(v, i as i32, t);
            }
            self.tab = 0;
            return;
        }
        let underline = if self.entering_nick { self.nick_underline_object } else { self.underline_object };
        self.entering_nick = false;
        self.underline = 1;
        self.nick_underline = 1;
        v.set_shown(Object::PanelCursor, false);
        v.set_shown(Object::Buttons, false);
        v.set_shown(underline, false);
        v.set_shown(Object::Panel, false);
        self.ask = true;
        self.confirm_letters(v);
    }

    /// Show the name area state requested first.
    fn animate_names(&mut self, v: &mut dyn NameEntryView) {
        if let Some(i) = self.anim.iter().position(|&a| a) {
            set_param(v, Anim::Names, i as i32);
            self.anim[i] = false;
        }
    }

    fn show_panel_cursor(&mut self, v: &mut dyn NameEntryView, e: &Entry) {
        let column = (e.columns.at + 1).min(COLUMNS as i32) as usize - 1;
        let row = e.rows.at.clamp(0, ROWS as i32 - 1) as usize;
        if !self.finished {
            v.place_panel_cursor(column, row);
            if !v.shown(Object::PanelCursor) {
                v.set_shown(Object::PanelCursor, true);
            }
        }
        if let Some(c) = panel_letter(self.tab, e.rows.at, e.columns.at) {
            self.letter = c;
        }
        if !self.finished {
            let t = material(MATERIAL_LETTER, &self.letter.to_string());
            v.set_text(Label::Letter(column, row), &t);
        }
    }

    /// Limits of the next slot and the underlines.
    fn clamp_right(&mut self) {
        self.slot = self.slot.min(FULL_LETTERS as i32 - 1);
        self.underline = self.underline.min(FULL_LETTERS as i32);
        self.nick_underline = self.nick_underline.min(NAME_LETTERS as i32);
    }

    /// The letter under the cursor was entered.
    fn type_letter(&mut self, v: &mut dyn NameEntryView) {
        let t = self.letter.to_string();
        let nick = self.entering_nick;
        self.set_slot(v, nick, self.slot, t);
        self.slot += 1;
        if nick {
            self.nick_underline = (self.nick_underline + 1).min(NAME_LETTERS as i32);
            self.slot = self.slot.min(NAME_LETTERS as i32 - 1);
        } else {
            self.underline = (self.underline + 1).min(FULL_LETTERS as i32);
            self.slot = self.slot.min(FULL_LETTERS as i32 - 1);
        }
        self.underline_dirty = true;
        self.remember(nick);
    }

    fn remember(&mut self, nick: bool) {
        if nick { self.remember_nick() } else { self.remember_full() }
    }

    /// The letter before the underline was removed.
    fn backspace(&mut self, v: &mut dyn NameEntryView, part: Part, length: i32) {
        const LAST: i32 = NAME_LETTERS as i32;
        const END: i32 = FULL_LETTERS as i32;
        let nick = self.entering_nick;
        let mut moved = false;
        if nick || part == Part::Last {
            let u = if nick { self.nick_underline } else { self.underline };
            for k in 0..(length - u + 2).max(0) {
                if u != LAST && u + k < LAST {
                    // At the first slot the letters close up on it, else on the slot before.
                    self.pull(v, nick, if u < 2 { u + k - 1 } else { u + k - 2 });
                } else if !moved {
                    self.take(v, nick, LAST - 2);
                    moved = true;
                }
            }
            if nick {
                self.nick_underline = (u - 1).max(1);
            } else {
                self.underline = (u - 1).max(1);
            }
            self.slot -= 1;
        } else {
            let u = self.underline;
            for k in 0..(length - u + 12).max(0) {
                if u >= END {
                    if !moved {
                        self.take(v, nick, u - 2);
                        moved = true;
                    }
                } else if u == LAST + 1 {
                    if u + k < END {
                        self.pull(v, nick, u + k - 1);
                    } else if u + k == END {
                        self.set_full(v, u + k - 1, String::new());
                    }
                } else if u + k == END + 1 {
                    self.set_full(v, u + k - 2, String::new());
                } else {
                    self.pull(v, nick, u + k - 2);
                }
            }
            if u != LAST + 1 {
                self.underline -= 1;
                self.slot -= 1;
            }
            if self.underline < LAST + 1 && !self.underline_dirty {
                self.underline = LAST + 1;
            }
        }
        self.slot = self.slot.max(0);
        self.underline_dirty = true;
        self.remember(nick);
    }

    /// The letter at the underline was removed.
    fn delete(&mut self, v: &mut dyn NameEntryView, part: Part, length: i32) {
        const LAST: i32 = NAME_LETTERS as i32;
        const END: i32 = FULL_LETTERS as i32;
        let nick = self.entering_nick;
        let mut moved = false;
        if nick || part == Part::Last {
            let u = if nick { self.nick_underline } else { self.underline };
            for k in 0..(length - u + 2).max(0) {
                if u != LAST && u + k < LAST {
                    self.pull(v, nick, u + k - 1);
                } else if u < 2 && !nick {
                    if u + k == LAST {
                        self.set_full(v, LAST - 1, String::new());
                    }
                } else if !moved {
                    if nick && u != LAST {
                        self.take(v, nick, LAST - 2);
                    } else {
                        self.set_slot(v, nick, LAST - 1, String::new());
                    }
                    moved = true;
                }
            }
            if nick {
                self.nick_underline = self.nick_underline.max(1);
            } else {
                self.underline = self.underline.max(1);
            }
        } else {
            let u = self.underline;
            for k in 0..(length - u + 12).max(0) {
                if u == END {
                    if !moved {
                        self.set_full(v, u - 1, String::new());
                        moved = true;
                    }
                } else if u + k < END {
                    self.pull(v, nick, u + k - 1);
                } else if u != LAST + 1 || u + k == END {
                    self.set_full(v, END - 1, String::new());
                }
            }
            if u < LAST + 1 && !self.underline_dirty {
                self.underline = LAST + 1;
            }
        }
        self.slot = self.slot.max(0);
        self.underline_dirty = true;
        self.remember(nick);
    }

    /// A function button was pressed.
    fn press_button(&mut self, v: &mut dyn NameEntryView, e: &Entry) {
        let step = match e.buttons.at {
            BUTTON_RIGHT => 1,
            BUTTON_LEFT => -1,
            BUTTON_DELETE => {
                let part = e.part();
                self.delete(v, part, e.lengths[part.index()] as i32);
                return;
            }
            _ => return,
        };
        if self.entering_nick {
            self.nick_underline += step;
        } else {
            self.underline += step;
        }
        self.slot += step;
        self.underline_dirty = true;
        if step > 0 {
            self.clamp_right();
        } else {
            self.slot = self.slot.max(0);
            self.underline = self.underline.max(1);
            self.nick_underline = self.nick_underline.max(1);
        }
    }

    /// Show the underline of the slot that moved.
    fn show_underline(&mut self, v: &mut dyn NameEntryView) {
        if !self.underline_dirty {
            return;
        }
        self.underline_dirty = false;
        v.set_shown(self.underline_object, false);
        v.set_shown(self.nick_underline_object, false);
        if self.entering_nick {
            self.nick_underline_object = Object::NickUnderline(self.nick_underline as usize - 1);
            v.set_shown(self.nick_underline_object, true);
        } else {
            self.underline_object = Object::Underline(self.underline as usize - 1);
            v.set_shown(self.underline_object, true);
        }
    }
}

fn screen_process<C: NameEntryHost>(
    ctx: &mut C,
    s: &mut Scheduler<C>,
    id: ProcessId,
) -> Option<ProcessFn<C>> {
    let e = ctx.name_entry().entry.clone()?;
    if e.closing == Closing::WaitEnded {
        if let Some(e) = &mut ctx.name_entry().entry {
            e.closing = Closing::ScreenEnded;
        }
        s.request_end(id);
        return None;
    }
    let mut sc = std::mem::take(&mut ctx.name_entry().screen);
    draw(ctx, &mut sc, &e);
    ctx.name_entry().screen = sc;
    None
}

fn draw<C: NameEntryHost>(ctx: &mut C, sc: &mut Screen, e: &Entry) {
    if sc.opening < OPENING_TICKS && e.confirm != Confirm::Accepted {
        sc.opening += 1;
    } else if sc.opening >= OPENING_TICKS {
        sc.open = true;
    }
    if !sc.prepared && e.confirm != Confirm::Accepted {
        sc.prepare(ctx.name_entry_view(), e.who);
        sc.prepared = true;
    }
    show_tabs(ctx, sc, e);
    let v = ctx.name_entry_view();
    sc.show_letters(v);
    sc.finish_name(v, e.mode);
    sc.animate_names(v);
    let ok = ctx.name_pad(PAD_OK, 0, Check::Trigger);
    let cancel = ctx.name_pad(PAD_CANCEL, 0, Check::Trigger);
    let v = ctx.name_entry_view();
    if !e.on_buttons || e.confirm != Confirm::No {
        sc.show_panel_cursor(v, e);
        for i in 0..BUTTONS {
            set_param(v, Anim::Button(i), 0);
        }
    } else {
        if v.shown(Object::PanelCursor) {
            v.set_shown(Object::PanelCursor, false);
        }
        for i in 0..BUTTONS {
            set_param(v, Anim::Button(i), i32::from(i as i32 == e.buttons.at));
        }
        if ok {
            sc.press_button(v, e);
        }
    }
    if e.confirm == Confirm::No {
        if sc.open {
            if ok {
                if !e.on_buttons {
                    sc.type_letter(v);
                }
            } else if cancel {
                let part = e.part();
                sc.backspace(v, part, e.lengths[part.index()] as i32);
            }
        }
        sc.show_underline(v);
    } else {
        draw_question(ctx, sc, e, ok || cancel);
    }
    if sc.ask {
        return;
    }
    let mut set = |l: Label, m: u32, id: &str| {
        let t = material(m, &ctx.name_text(id));
        ctx.name_entry_view().set_text(l, &t);
    };
    if sc.entering_nick {
        set(Label::Announce, MATERIAL_TEXT, MSG_ENTER_NICKNAME);
    } else {
        set(Label::Announce, MATERIAL_TEXT, MSG_ENTER_NAME);
        set(Label::LastName, MATERIAL_LABEL, MSG_LAST_NAME);
        set(Label::GivenName, MATERIAL_LABEL, MSG_GIVEN_NAME);
    }
}

/// The panel titles; pressing a shoulder button shows the next panel at once.
fn show_tabs<C: NameEntryHost>(ctx: &mut C, sc: &mut Screen, e: &Entry) {
    sc.tab = e.tabs.at;
    let v = ctx.name_entry_view();
    for (i, title) in TITLES.iter().enumerate() {
        let chosen = sc.tab == i as i32;
        let (label, m) =
            if chosen { (Label::TabOn(i), MATERIAL_TAB_CHOSEN) } else { (Label::TabOff(i), MATERIAL_TAB) };
        v.set_text(label, &material(m, title));
        v.set_tab_color(label, chosen);
        set_param(v, Anim::Tab(i), i32::from(chosen));
    }
    let tabs = TITLES.len() as i32;
    if ctx.name_pad(PAD_L1, 0, Check::Trigger) {
        sc.tab = if sc.tab == 0 { tabs - 1 } else { sc.tab - 1 };
    } else if ctx.name_pad(PAD_R1, 0, Check::Trigger) {
        sc.tab = if sc.tab == tabs - 1 { 0 } else { sc.tab + 1 };
    }
}

fn draw_question<C: NameEntryHost>(ctx: &mut C, sc: &mut Screen, e: &Entry, answered: bool) {
    let text = |ctx: &C, m: u32, id: &str| material(m, &ctx.name_text(id));
    if sc.question == QuestionSetup::Wanted && sc.ask {
        for (l, m, id) in [
            (Label::ConfirmFullLabel, MATERIAL_TEXT, MSG_FULL_NAME),
            (Label::ConfirmNickLabel, MATERIAL_TEXT, MSG_NICKNAME),
            (Label::ConfirmLastName, MATERIAL_TEXT, MSG_LAST_NAME),
            (Label::ConfirmGivenName, MATERIAL_TEXT, MSG_GIVEN_NAME),
            (Label::Question, MATERIAL_QUESTION, MSG_QUESTION),
        ] {
            let t = text(ctx, m, id);
            ctx.name_entry_view().set_text(l, &t);
        }
        let v = ctx.name_entry_view();
        v.set_shown(Object::ConfirmNickLabel, e.who == 0);
        v.enable_answers_anim();
        v.set_shown(Object::Answers, true);
        v.set_shown(Object::Question, true);
        set_param(v, Anim::Answers, 1);
        sc.asking = true;
        sc.question = QuestionSetup::Done;
        sc.answerable = false;
        sc.question_ticks = 0;
    }
    if !sc.asking {
        return;
    }
    if sc.question_ticks < QUESTION_TICKS_MAX {
        sc.question_ticks += 1;
    }
    if sc.question_ticks > QUESTION_TICKS {
        sc.answerable = true;
    }
    sc.no_chosen = e.answers.at == 1;
    let (yes, no) =
        if sc.no_chosen { (MATERIAL_TEXT, MATERIAL_CHOSEN) } else { (MATERIAL_CHOSEN, MATERIAL_TEXT) };
    let (yes, no) = (text(ctx, yes, MSG_YES), text(ctx, no, MSG_NO));
    let v = ctx.name_entry_view();
    for (o, shown) in [(Object::NoCursor, sc.no_chosen), (Object::YesCursor, !sc.no_chosen)] {
        if v.shown(o) != shown {
            v.set_shown(o, shown);
        }
    }
    v.set_text(Label::Yes, &yes);
    v.set_text(Label::No, &no);
    if sc.answerable && answered && v.param(Anim::Answers) != Some(0) {
        v.set_param(Anim::Answers, 0);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use super::*;
    use crate::fade::{Fade, start_draw_process};
    use crate::global::GlobalWork;
    use crate::names::NameKind;
    use crate::process::ProcessHost;

    #[derive(Default)]
    struct View {
        loaded: bool,
        shown: HashMap<String, bool>,
        params: HashMap<String, i32>,
        texts: HashMap<String, String>,
        cursor: (usize, usize),
    }

    impl NameEntryView for View {
        fn load(&mut self) {
            self.loaded = true;
        }
        fn unload(&mut self) {
            self.loaded = false;
        }
        fn shown(&self, o: Object) -> bool {
            self.shown.get(&format!("{o:?}")).copied().unwrap_or(false)
        }
        fn set_shown(&mut self, o: Object, shown: bool) {
            self.shown.insert(format!("{o:?}"), shown);
        }
        fn param(&self, a: Anim) -> Option<i32> {
            Some(self.params.get(&format!("{a:?}")).copied().unwrap_or(0))
        }
        fn set_param(&mut self, a: Anim, v: i32) {
            self.params.insert(format!("{a:?}"), v);
        }
        fn text(&self, l: Label) -> String {
            self.texts.get(&format!("{l:?}")).cloned().unwrap_or_default()
        }
        fn set_text(&mut self, l: Label, text: &str) {
            self.texts.insert(format!("{l:?}"), text.to_string());
        }
        fn set_tab_color(&mut self, _: Label, _: bool) {}
        fn place_panel_cursor(&mut self, column: usize, row: usize) {
            self.cursor = (column, row);
        }
        fn enable_answers_anim(&mut self) {}
    }

    #[derive(Default)]
    struct Ctx {
        fade: Fade,
        global: GlobalWork,
        entry: NameEntry,
        view: View,
        /// Buttons pressed this tick.
        pressed: HashSet<u32>,
        sounds: Vec<u32>,
    }

    impl ProcessHost for Ctx {
        fn process_input(&mut self, _: bool) {}
    }
    impl FadeHost for Ctx {
        fn fade(&mut self) -> &mut Fade {
            &mut self.fade
        }
    }
    impl GlobalHost for Ctx {
        fn global(&mut self) -> &mut GlobalWork {
            &mut self.global
        }
    }
    impl NameEntryHost for Ctx {
        fn name_entry(&mut self) -> &mut NameEntry {
            &mut self.entry
        }
        fn name_entry_view(&mut self) -> &mut dyn NameEntryView {
            &mut self.view
        }
        fn name_pad(&self, button: u32, _: i32, _: Check) -> bool {
            self.pressed.contains(&button)
        }
        fn name_text(&self, id: &str) -> String {
            id.to_string()
        }
        fn play_name_sound(&mut self, id: u32) {
            self.sounds.push(id);
        }
        fn name_language(&self) -> usize {
            1
        }
    }

    struct Game {
        ctx: Ctx,
        s: Scheduler<Ctx>,
    }

    impl Game {
        /// The screen for the player, opened.
        fn open() -> Self {
            let mut g = Self { ctx: Ctx::default(), s: Scheduler::new() };
            start_draw_process(&mut g.s);
            assert!(!command(&mut g.ctx, &mut g.s, 0, 0));
            for _ in 0..40 {
                g.tick();
            }
            g
        }

        fn tick(&mut self) {
            self.s.tick(&mut self.ctx);
        }

        /// Press `button` for one tick, then release it.
        fn press(&mut self, button: u32) {
            self.ctx.pressed.insert(button);
            self.tick();
            self.ctx.pressed.clear();
            self.tick();
        }

        fn presses(&mut self, buttons: &[u32]) {
            for &b in buttons {
                self.press(b);
            }
        }

        fn letters(&self, part: usize) -> String {
            let e = self.ctx.entry.entry.as_ref().unwrap();
            String::from_utf16_lossy(&e.letters[part][..e.lengths[part]])
        }

        fn shown(&self, slots: std::ops::Range<usize>) -> String {
            slots.map(|i| self.ctx.view.text(Label::Full(i))).collect()
        }

        /// From the panel's first column: to the buttons and down to the end button.
        fn end(&mut self) {
            self.press(PAD_LEFT);
            while self.ctx.entry.entry.as_ref().unwrap().buttons.at != 3 {
                self.press(PAD_DOWN);
            }
            self.press(PAD_OK);
            // The name area's state changes a tick later: the one before is requested first.
            self.tick();
        }
    }

    #[test]
    fn letters_are_typed_deleted_and_shown() {
        let mut g = Game::open();
        g.presses(&[PAD_OK, PAD_RIGHT, PAD_OK, PAD_RIGHT, PAD_OK]);
        assert_eq!((g.letters(0).as_str(), g.shown(0..10).as_str()), ("ABC", "ABC"));
        assert_eq!(g.ctx.view.cursor, (2, 0));
        g.press(PAD_CANCEL);
        assert_eq!((g.letters(0).as_str(), g.shown(0..10).as_str()), ("AB", "AB"));
        // Left button twice, then delete: the first letter goes.
        g.presses(&[PAD_LEFT, PAD_LEFT, PAD_LEFT]);
        assert_eq!(g.ctx.view.params["Button(0)"], 1);
        g.presses(&[PAD_DOWN, PAD_OK, PAD_OK, PAD_DOWN, PAD_OK]);
        assert_eq!((g.letters(0).as_str(), g.shown(0..10).as_str()), ("B", "B"));
        assert_eq!(g.ctx.sounds.last(), Some(&SE_OK));
    }

    #[test]
    fn the_given_name_follows_after_ten_letters() {
        let mut g = Game::open();
        for _ in 0..12 {
            g.press(PAD_OK);
        }
        assert_eq!((g.letters(0).len(), g.letters(1).len()), (10, 2));
        assert_eq!(g.shown(10..20), "AA");
        // Backspace stops at the given name's first slot.
        g.presses(&[PAD_CANCEL, PAD_CANCEL, PAD_CANCEL]);
        assert_eq!((g.letters(0).len(), g.letters(1).len()), (10, 0));
        assert_eq!(g.shown(0..20), "A".repeat(10));
    }

    #[test]
    fn held_directions_stop_at_the_end() {
        let mut c = Cursor::new(3);
        c.step(1);
        c.step(1);
        assert_eq!((c.at, c.stop), (2, Stop::AtEnd));
        c.step(1);
        assert_eq!((c.at, c.stop), (2, Stop::Held));
        assert_eq!(c.filter(bit::DOWN | bit::OK, UP_DOWN), bit::OK);
        c.release();
        c.step(1);
        assert_eq!((c.at, c.stop), (0, Stop::Free));
    }

    #[test]
    fn panels_change_with_the_shoulder_buttons() {
        let mut g = Game::open();
        g.presses(&[PAD_R1, PAD_R1]);
        assert_eq!(g.ctx.view.text(Label::Letter(4, 0)), "!");
        g.press(PAD_OK);
        assert_eq!(g.letters(0), ",");
        g.press(PAD_R1);
        assert_eq!(g.ctx.view.text(Label::Letter(1, 0)), "B");
    }

    #[test]
    fn names_are_asked_about_and_stored() {
        let mut g = Game::open();
        // Not complete: the end button does nothing.
        g.press(PAD_OK);
        g.end();
        assert!(!g.ctx.entry.entry.as_ref().unwrap().nick);
        // To the given name with the right button; back on the panel at the button's row.
        while g.ctx.entry.entry.as_ref().unwrap().buttons.at != 0 {
            g.press(PAD_DOWN);
        }
        for _ in 0..9 {
            g.press(PAD_OK);
        }
        g.presses(&[PAD_RIGHT, PAD_OK, PAD_OK]);
        assert_eq!(g.letters(1), "aa");
        g.end();
        assert!(g.ctx.entry.entry.as_ref().unwrap().nick);
        assert_eq!(g.ctx.view.text(Label::Full(0)), "<material=\"TMC11\">A");
        assert_eq!(g.ctx.view.params["Names"], 1);
        g.presses(&[PAD_OK, PAD_OK]);
        assert_eq!((g.letters(2).as_str(), g.ctx.view.text(Label::Nick(1)).as_str()), ("AA", "A"));
        g.end();
        assert_eq!(g.ctx.view.params["Names"], 2);
        assert_eq!(g.ctx.view.text(Label::ConfirmFull(10)), "<material=\"TMC12\">a");
        // No: back to the full name, the letters kept.
        for _ in 0..QUESTION_TICKS_MAX {
            g.tick();
        }
        g.presses(&[PAD_DOWN, PAD_OK]);
        g.tick();
        assert_eq!(g.ctx.view.params["Names"], 0);
        assert_eq!((g.shown(0..20).as_str(), g.letters(2).as_str()), ("Aaa", "AA"));
        g.end();
        g.end();
        for _ in 0..QUESTION_TICKS_MAX {
            g.tick();
        }
        g.press(PAD_OK);
        for _ in 0..40 {
            assert!(!command(&mut g.ctx, &mut g.s, 0, 0) || !g.ctx.view.loaded);
            if g.ctx.entry.status == Status::Idle {
                break;
            }
            g.tick();
        }
        assert_eq!(g.ctx.entry.status, Status::Idle);
        let names = &g.ctx.global.names;
        let text = |k| names.text(k, 0, 1, &|id| id.to_string());
        assert_eq!(text(NameKind::Full), "aa A");
        assert_eq!(text(NameKind::Nick), "AA");
        assert!(!g.ctx.fade.is_fading());
    }
}
