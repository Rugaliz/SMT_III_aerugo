//! Message windows: the message scripts events carry, the windows that show them and the player paging
//! through them.
//!
//! Every script with messages gets a message instance. A script command requests a message; its pages are
//! laid out one at a time ([`crate::message_text`]), revealed glyph by glyph, and turned with the OK or
//! cancel button. The window opens before the first page and closes on request, timed by a hidden panel's
//! alpha; what is visible is the talk window objects, which fade in and out by themselves.

use crate::guide::GuideOp;
use crate::lips::{LipEvent, Speech};
use crate::message_text::{self, MessageText, TextContext, TextStart};
use crate::names::NameKind;
use crate::process::{ProcessFn, ProcessHost, ProcessId, Scheduler};

/// Message instances that can exist at once.
pub const SLOT_COUNT: usize = 0x80;
/// Process priorities of the message logic and drawing.
pub const CALC_PRIORITY: u32 = 0x409;
pub const DRAW_PRIORITY: u32 = 0x2B1A;

/// Pad buttons: OK and cancel turn pages; the skip button, held, turns them quickly.
pub const PAD_OK: u32 = 1;
pub const PAD_CANCEL: u32 = 3;
pub const PAD_SKIP: u32 = 2;
/// Input context of the skip button.
pub const SKIP_CONTEXT: i32 = 3;
/// Sound effect of a page turn.
pub const SE_PAGE: u32 = 9;

/// The windows: per message window a talk window, a speaker window and a choice window.
pub const WINDOW_COUNT: usize = 6;
/// Text lines per talk window.
pub const LINES_PER_WINDOW: usize = 3;
/// Speaker names use this colour's material.
const SPEAKER_COLOR: u32 = 9;
/// Text shown in a cleared line (hidden).
pub const CLEARED_LINE: &str = "<alpha=#00>あああああ</alpha>";
/// Local x of the OK marker: western languages, others.
const OK_X_WESTERN: f32 = 1740.0;
const OK_X_OTHER: f32 = 1610.0;

// Instance state bits.
const STATE_MASK: u32 = 0x7;
const STATE_WAIT_WINDOW: u32 = 2;
const STATE_REVEAL: u32 = 3;
const STATE_COMPLETE: u32 = 4;
const WINDOW_MASK: u32 = 0x300;
const WINDOW_OPENING: u32 = 0x100;
const WINDOW_OPEN: u32 = 0x200;
const WINDOW_CLOSING: u32 = 0x300;
const SPEAKER_MASK: u32 = 0x3000;
const SPEAKER_OPENING: u32 = 0x1000;
const SPEAKER_OPEN: u32 = 0x2000;
const SPEAKER_CLOSING: u32 = 0x3000;
/// The page has no speaker.
const NO_SPEAKER: u32 = 0x10000;
const HIDE_SPEAKER_TEXT: u32 = 0x10000;
const HIDE_MESSAGE_TEXT: u32 = 0x20000;
const KEEP_CURSOR: u32 = 0x100000;
/// A window was asked to open.
const OPEN_REQUESTED: u32 = 0x200000;
const NO_SKIP: u32 = 0x400000;
const END_MESSAGE: u32 = 0x800000;

// Choice state bits (3-5): 0x10 requested, 0x18 shown, 0x20 choosing, 0x28 chosen.
const SELECT_MASK: u32 = 0x38;
const SELECT_REQUESTED: u32 = 0x10;
const SELECT_SHOWN: u32 = 0x18;
const SELECT_CHOOSING: u32 = 0x20;
const SELECT_CHOSEN: u32 = 0x28;
const HIDE_SELECT: u32 = 0x40000;
const SELECT_BUSY_MASK: u32 = 0xC00;
const SELECT_BUSY_WAIT: u32 = 0x400;
const SELECT_BUSY_DONE: u32 = 0x800;
/// The question's colour while choosing, and the answers' colours (selected, other).
const QUESTION_COLOR: u8 = 3;
const ANSWER_COLOR_ON: u32 = 8;
const ANSWER_COLOR_OFF: u32 = 0x16;
/// Answer slots of a choice window.
pub const ANSWER_SLOTS: usize = 8;
/// Pad buttons up and down.
pub const PAD_UP: u32 = 6;
pub const PAD_DOWN: u32 = 7;
/// Sound effects: cursor move, decide.
pub const SE_CURSOR: u32 = 1;
pub const SE_DECIDE: u32 = 8;
/// Option glyph alpha step while a choice closes.
const SELECT_ALPHA_STEP: i32 = 0x10;
/// A choice window counts as shown from this group alpha on.
const CHOICE_SHOWN_ALPHA: f32 = 0.75;
/// Choice window slide: alpha steps, position step, ticks, positions (western, others) and y.
const CHOICE_ALPHA_STEP: f32 = 0.1;
const CHOICE_DIM_STEP: f32 = 0.020_799_994;
const CHOICE_DIM_ALPHA: f32 = 0.896;
const CHOICE_POS_STEP: f32 = 59.4;
const CHOICE_SLIDE_TICKS: i32 = 11;
const CHOICE_SETTLE_TICKS: i32 = 15;
const CHOICE_START_X: [f32; 2] = [594.0, 1500.0];
const CHOICE_END_X: [f32; 2] = [0.0, 906.0];
const CHOICE_Y: f32 = 322.0;

/// Speaker number: none.
const SPEAKER_NONE: u16 = 0xFFFF;
/// Page turn after the skip button was held this many ticks.
const SKIP_DELAY: i32 = 4;
/// Window panel alpha step while opening.
const PANEL_OPEN_STEP: i32 = 0x18;
/// Window panel alpha step while closing (before frame-rate scaling).
const PANEL_CLOSE_STEP: i32 = 8;
/// Talk window fade step per tick.
const TALK_STEP: f32 = 0.133_333_34;
/// Starting position of the speaker name request (the original's coordinates; only line grouping matters).
const SPEAKER_START: TextStart = TextStart { style: 0, color: 3, tp: 0, speed: 8 };
/// Speaker names reveal at this speed (not visible in the windows, which show the whole name).
const SPEAKER_SPEED: u8 = 10;

/// A message script (`MSG1`).
#[derive(Clone, Debug)]
pub struct MessageFile {
    data: Vec<u8>,
}

/// One message of a message script.
#[derive(Clone, Debug, PartialEq)]
pub struct MessageEntry {
    pub label: String,
    pub speaker: u16,
    pub pages: Vec<Vec<u8>>,
}

impl MessageFile {
    pub fn new(data: Vec<u8>) -> Self {
        Self { data }
    }

    fn i32_at(&self, at: usize) -> Option<i32> {
        self.data.get(at..at + 4).map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u16_at(&self, at: usize) -> Option<u16> {
        self.data.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }

    /// Number of messages and selections.
    pub fn count(&self) -> usize {
        self.i32_at(0x18).map_or(0, |n| n.max(0) as usize)
    }

    /// Kind (0 message, 1 selection) and offset of entry `i`.
    fn entry(&self, i: usize) -> Option<(i32, usize)> {
        if i >= self.count() {
            return None;
        }
        let at = 0x20 + i * 8;
        Some((self.i32_at(at)?, usize::try_from(self.i32_at(at + 4)?).ok()?))
    }

    /// Message `i`: its label, speaker number and page bytes.
    pub fn message(&self, i: usize) -> Option<MessageEntry> {
        let (_, ptr) = self.entry(i)?;
        let h = ptr + 0x20;
        let label_bytes = self.data.get(h..h + 0x18)?;
        let label: String = label_bytes.iter().take_while(|&&b| b != 0).map(|&b| char::from(b)).collect();
        let pages = usize::try_from(i32::from(self.u16_at(h + 0x18)? as i16)).ok()?;
        let speaker = self.u16_at(h + 0x1A)?;
        let mut addr = Vec::with_capacity(pages);
        for p in 0..pages {
            addr.push(self.i32_at(h + 0x1C + p * 4)? as u32 as usize + 0x20);
        }
        let mut out = Vec::with_capacity(pages);
        if let Some(&first) = addr.first() {
            // Page lengths: differences of the addresses; the last page takes the rest of the text, whose
            // size is stored before the first page.
            let total = self.i32_at(first.checked_sub(4)?)?;
            let mut sum = 0i32;
            for p in 0..pages {
                let len = if p + 1 < pages {
                    let l = addr[p + 1] as i32 - addr[p] as i32;
                    sum += l;
                    l
                } else {
                    total - 1 - sum
                };
                let len = usize::try_from(len).ok()?;
                out.push(self.data.get(addr[p]..addr[p] + len)?.to_vec());
            }
        }
        Some(MessageEntry { label, speaker, pages: out })
    }

    /// Selection `i`: its label and option bytes.
    pub fn selection(&self, i: usize) -> Option<(String, Vec<Vec<u8>>)> {
        let (_, ptr) = self.entry(i)?;
        let h = ptr + 0x20;
        let label: String =
            self.data.get(h..h + 0x18)?.iter().take_while(|&&b| b != 0).map(|&b| char::from(b)).collect();
        let count = usize::try_from(i32::from(self.u16_at(h + 0x1A)? as i16)).ok()?;
        let mut addr = Vec::with_capacity(count);
        for k in 0..count {
            addr.push(self.i32_at(h + 0x20 + k * 4)? as u32 as usize + 0x20);
        }
        let mut out = Vec::with_capacity(count);
        if let Some(&first) = addr.first() {
            let total = self.i32_at(first.checked_sub(4)?)?;
            let mut sum = 0i32;
            for k in 0..count {
                let len = if k + 1 < count {
                    let l = addr[k + 1] as i32 - addr[k] as i32;
                    sum += l;
                    l
                } else {
                    total - 1 - sum
                };
                let len = usize::try_from(len).ok()?;
                out.push(self.data.get(addr[k]..addr[k] + len)?.to_vec());
            }
        }
        Some((label, out))
    }

    /// The speaker name bytes of speaker `num` (up to the first zero).
    pub fn speaker_name(&self, num: u16) -> Vec<u8> {
        let head = 0x20 + self.count() * 8;
        let Some(table) = self.i32_at(head).and_then(|t| usize::try_from(t).ok()) else {
            return Vec::new();
        };
        let Some(at) = self.i32_at(table + usize::from(num) * 4 + 0x20).and_then(|a| usize::try_from(a).ok())
        else {
            return Vec::new();
        };
        let at = at + 0x20;
        self.data.get(at..).map_or(Vec::new(), |d| d.iter().take_while(|&&b| b != 0).copied().collect())
    }
}

/// Fade state of a talk or speaker window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TalkMode {
    /// Hidden.
    #[default]
    Out = 0,
    FadingIn = 1,
    In = 2,
    FadingOut = 3,
}

/// A talk or speaker window object: its own fade (of its group alpha, which the view holds).
#[derive(Clone, Copy, Debug, Default)]
pub struct TalkWindow {
    pub mode: TalkMode,
    /// The window object has been active once (its set-up ran).
    pub awake: bool,
}

/// A choice window object: it slides in from the side while fading in.
#[derive(Clone, Copy, Debug, Default)]
pub struct ChoiceWindow {
    pub mode: TalkMode,
    pub step: i32,
    pub alpha: f32,
    pub pos: [f32; 2],
    pub awake: bool,
}

/// The window objects, implemented by the presentation layer.
pub trait MessageView {
    /// The windows' parent object.
    fn owner_active(&self) -> bool;
    fn set_owner_active(&mut self, active: bool);
    fn window_active(&self, i: usize) -> bool;
    fn set_window_active(&mut self, i: usize, active: bool);
    /// The window's group alpha (talk and speaker windows).
    fn window_alpha(&self, i: usize) -> f32;
    fn set_window_alpha(&mut self, i: usize, alpha: f32);
    /// The OK marker of talk window `i`: shown or hidden, and its local x when shown.
    fn set_ok(&mut self, i: usize, shown: bool, x: f32);
    /// Text line `line` of talk window `i`.
    fn set_line(&mut self, i: usize, line: usize, text: &str);
    /// The speaker window's name text.
    fn set_speaker_text(&mut self, text: &str);
    /// The panel of talk window `i`: at this height with no picture behind it, or (None) as it always is.
    fn place_window(&mut self, i: usize, down: Option<f32>);
    /// Anchored position of choice window `i`.
    fn set_window_position(&mut self, i: usize, pos: [f32; 2]);
    /// Answer `slot` of choice window `i`: whether it exists, is active, its text.
    fn answer_exists(&self, i: usize, slot: usize) -> bool;
    fn answer_active(&self, i: usize, slot: usize) -> bool;
    fn set_answer_active(&mut self, i: usize, slot: usize, active: bool);
    fn answer_text(&self, i: usize, slot: usize) -> String;
    fn set_answer_text(&mut self, i: usize, slot: usize, text: &str);
    /// The answer's cursor objects (`western`: also the western layout's own cursor).
    fn set_answer_cursor(&mut self, i: usize, slot: usize, on: bool, western: bool);
}

/// What paging reads from the pad this tick.
#[derive(Clone, Copy, Debug, Default)]
pub struct MessageInput {
    pub ok: bool,
    pub cancel: bool,
    /// The skip button is held.
    pub skip: bool,
    /// Up and down: pressed this tick, or repeating while held.
    pub up: bool,
    pub up_repeat: bool,
    pub down: bool,
    pub down_repeat: bool,
}

/// What message requests need from the game.
pub struct MessageEnv<'a> {
    pub view: &'a mut dyn MessageView,
    pub text: &'a dyn TextContext,
    /// Language number (the OK marker sits further right for western languages).
    pub language: usize,
    /// Sound effects to play.
    pub sounds: &'a mut Vec<u32>,
    /// Button hints to show or take away.
    pub guide: &'a mut Option<GuideOp>,
    pub voices: &'a mut dyn MessageVoices,
}

/// The voices of spoken messages.
pub trait MessageVoices {
    /// Play the voice of the message `id`; true if it has one.
    fn play(&mut self, id: &str) -> bool;
    /// Interrupt the voice.
    fn stop(&mut self);
    /// Voices are on.
    fn on(&self) -> bool;
    /// A voice is playing.
    fn playing(&self) -> bool;
}

impl std::fmt::Debug for MessageEnv<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MessageEnv")
            .field("language", &self.language)
            .field("sounds", &self.sounds)
            .finish_non_exhaustive()
    }
}

/// One script's messages.
#[derive(Clone, Debug)]
struct Instance {
    file: MessageFile,
    stat: u32,
    /// Window type (0 default, 1, 2).
    window_type: i32,
    /// Alpha of the hidden window panel, while it exists.
    panel: Option<i32>,
    /// The panel's target alpha.
    panel_alpha: i32,
    speaker_panel: bool,
    speaker_num: u16,
    speaker: Option<MessageText>,
    /// 0 idle, 1 showing, -1 finished.
    phase: i32,
    page: i32,
    max_page: i32,
    pages: Vec<Vec<u8>>,
    callmode: i32,
    /// `RESULT_WAIT | RESULT_NO_WAIT` bits of the page.
    wait: u32,
    start: TextStart,
    text: Option<MessageText>,
    /// Ticks the page has been complete.
    ctr_key: i32,
    isdraw: i32,
    select: Select,
    /// What scripts put in the variables of its texts.
    variables: Vec<String>,
}

/// How many variables texts have.
const VARIABLES: usize = 32;

/// The text context with a script's variables.
struct WithVariables<'a> {
    text: &'a dyn TextContext,
    variables: &'a [String],
}

impl TextContext for WithVariables<'_> {
    /// (A speaker that is a variable is asked for as `<V` and its number.)
    fn localize(&self, id: &str) -> String {
        let number = id.trim_matches(['<', '>']).strip_prefix('V').and_then(|n| n.parse().ok());
        number.map_or_else(|| self.text.localize(id), |n| self.variable(n))
    }

    fn western(&self) -> bool {
        self.text.western()
    }

    fn chinese_or_korean(&self) -> bool {
        self.text.chinese_or_korean()
    }

    fn in_facility(&self) -> bool {
        self.text.in_facility()
    }

    fn field_id(&self) -> i32 {
        self.text.field_id()
    }

    fn western_speed_scale(&self) -> f32 {
        self.text.western_speed_scale()
    }

    fn name(&self, kind: NameKind, who: i32) -> String {
        self.text.name(kind, who)
    }

    fn word_wrap(&self, text: String, spaces: bool) -> String {
        self.text.word_wrap(text, spaces)
    }

    fn variable(&self, n: i32) -> String {
        usize::try_from(n).ok().and_then(|n| self.variables.get(n)).cloned().unwrap_or_default()
    }
}

/// A script's choice.
#[derive(Clone, Debug, Default)]
struct Select {
    /// 0 idle, 1 requested, 2 shown, 3 closing, 4 closed, -1 done.
    phase: i32,
    /// The highlighted answer (visible index while choosing, option index once chosen); -1 none.
    select: i32,
    /// Visible answers.
    lines: i32,
    /// Options left out (bit per option).
    mask: u32,
    /// The answer the cancel button picks (an option index).
    cancel: Option<i32>,
    alpha: i32,
    options: Option<MessageText>,
}

impl Instance {
    fn new(data: Vec<u8>) -> Self {
        let mut i = Self {
            file: MessageFile::new(data),
            stat: 0,
            window_type: 0,
            panel: None,
            panel_alpha: 0,
            speaker_panel: false,
            speaker_num: SPEAKER_NONE,
            speaker: None,
            phase: 0,
            page: 0,
            max_page: 0,
            pages: Vec::new(),
            callmode: 0,
            wait: 0,
            start: TextStart { style: 0, color: 0, tp: 0, speed: message_text::SPEED_INSTANT },
            text: None,
            ctr_key: 0,
            isdraw: 0,
            select: Select { select: -1, ..Default::default() },
            variables: vec![String::new(); VARIABLES],
        };
        i.reset_window(0, 0);
        i
    }

    /// Window parameters for a type: the panel's target alpha (twice the given alpha, or the type's
    /// default).
    fn reset_window(&mut self, window_type: i32, alpha: i32) {
        let default = match window_type {
            1 => 0x57,
            2 => 0x87,
            _ => 0x66,
        };
        self.panel_alpha = if alpha > 0 { alpha } else { default } * 2;
    }

    fn state(&self) -> u32 {
        self.stat & STATE_MASK
    }
}

/// The message system.
#[derive(Debug)]
pub struct MessageManager {
    /// Sound of choosing the first answer.
    yes_sound: Option<u32>,
    slots: Vec<Option<Instance>>,
    pub windows: [TalkWindow; WINDOW_COUNT],
    /// The choice windows (windows 2 and 5).
    pub choices: [ChoiceWindow; 2],
    /// The instance whose choice window is open (-1: none).
    choice_owner: i32,
    /// Western languages (the choice windows' layout).
    western: bool,
    /// The message window in use (0 or 1).
    window_index: usize,
    /// 1 a page is being set up, 2 a page was turned, 3 a page is complete.
    pub speaking: i32,
    voice_play: bool,
    /// What happened to the lips since the game last looked.
    pub lip_events: Vec<LipEvent>,
    /// Manager bit 0: pages of transparency mode 0 show at once.
    stat: u32,
    ctr: u32,
}

impl Default for MessageManager {
    fn default() -> Self {
        Self {
            yes_sound: None,
            slots: vec![None; SLOT_COUNT],
            windows: [TalkWindow::default(); WINDOW_COUNT],
            choices: [ChoiceWindow::default(); 2],
            choice_owner: -1,
            western: true,
            window_index: 0,
            speaking: 0,
            voice_play: false,
            lip_events: Vec::new(),
            stat: 0,
            ctr: 0,
        }
    }
}

/// Is window `i` a talk or speaker window (the others are choice windows).
/// The talk windows scripts place.
const PLACED_WINDOWS: [usize; 2] = [0, 3];

fn is_talk_window(i: usize) -> bool {
    i % 3 != 2
}

impl MessageManager {
    /// Set up the windows once the window objects exist: all hidden, the parent inactive.
    pub fn init_windows(&mut self, view: &mut dyn MessageView, language: usize) {
        self.western = (1..=5).contains(&language);
        for i in 0..WINDOW_COUNT {
            // The windows active in the prefab ran their set-up as the prefab was created.
            let active = view.window_active(i);
            if is_talk_window(i) {
                self.windows[i] = TalkWindow { awake: active, ..Default::default() };
            } else if active {
                self.choice_awake(view, i);
            }
            view.set_window_active(i, false);
        }
        view.set_owner_active(false);
        self.window_disp_off(view, false);
    }

    /// A new message instance for message script `data`; its handle, or -1 if all are in use.
    pub fn initialize(&mut self, data: Vec<u8>) -> i32 {
        // Port: the lowest free handle (the original takes the head of its free list).
        match self.slots.iter().position(Option::is_none) {
            Some(i) => {
                self.slots[i] = Some(Instance::new(data));
                i as i32
            }
            None => {
                log::warn!("message: all {SLOT_COUNT} instances in use");
                -1
            }
        }
    }

    /// Release instance `handle` (its script ended). A message still laid out hides the windows at once.
    pub fn release(&mut self, handle: i32, view: &mut dyn MessageView) {
        let had_text = self.inst(handle).is_some_and(|i| i.text.is_some());
        self.release_message(handle, true, view);
        self.release_select(handle, view);
        if let Some(s) = self.slot_mut(handle) {
            *s = None;
        }
        if had_text {
            self.window_disp_off(view, false);
        }
    }

    fn slot_mut(&mut self, handle: i32) -> Option<&mut Option<Instance>> {
        usize::try_from(handle).ok().and_then(|h| self.slots.get_mut(h))
    }

    fn inst(&mut self, handle: i32) -> Option<&mut Instance> {
        self.slot_mut(handle).and_then(Option::as_mut)
    }

    /// The message command: request message `n` and wait until it has been paged through. Returns true
    /// when finished.
    pub fn message_command(&mut self, handle: i32, n: i32, env: &mut MessageEnv) -> bool {
        let Some(phase) = self.inst(handle).map(|i| i.phase) else {
            return true;
        };
        match phase {
            0 => self.request(handle, n, 0, 1, env) == 0,
            -1 => {
                if let Some(i) = self.inst(handle) {
                    i.phase = 0;
                }
                true
            }
            _ => false,
        }
    }

    /// The open-window command: the next message opens the window.
    pub fn open_window_command(&mut self, handle: i32) {
        if let Some(i) = self.inst(handle) {
            i.stat |= OPEN_REQUESTED;
        }
    }

    /// The window-place command: the talk windows' text this far down the screen, without their picture; None: back.
    pub fn place_command(&mut self, down: Option<i32>, view: &mut dyn MessageView) {
        for i in PLACED_WINDOWS {
            view.place_window(i, down.map(|y| y as f32));
        }
    }

    /// The close-window command: start closing; true once closed.
    pub fn close_window_command(&mut self, handle: i32, view: &mut dyn MessageView) -> bool {
        let Some(stat) = self.inst(handle).map(|i| i.stat) else {
            return true;
        };
        let w = stat & WINDOW_MASK;
        if w == WINDOW_OPENING || w == WINDOW_OPEN {
            self.close(handle, view);
        }
        w == 0
    }

    /// The window-type command.
    /// Whether the window's messages keep their own speed: the instant-text setting and the buttons that hurry
    /// text on are ignored.
    pub fn ignore_config_command(&mut self, handle: i32, on: bool) {
        if let Some(i) = self.inst(handle) {
            if on {
                i.stat |= NO_SKIP;
            } else {
                i.stat &= !NO_SKIP;
            }
        }
    }

    pub fn window_type_command(&mut self, handle: i32, window_type: i32, alpha: i32) {
        let Some(i) = self.inst(handle) else {
            return;
        };
        if i.stat & SPEAKER_MASK != 0 {
            return;
        }
        // The original compares the alpha argument with the stored (doubled) alpha.
        if i.window_type == window_type && i.panel_alpha == alpha {
            return;
        }
        i.window_type = window_type;
        i.reset_window(window_type, alpha);
        i.panel = None;
    }

    /// Close the windows of `handle` and release its message and selection.
    fn close(&mut self, handle: i32, view: &mut dyn MessageView) {
        let index = self.window_index;
        let Some(stat) = self.inst(handle).map(|i| i.stat) else {
            return;
        };
        if stat & WINDOW_MASK != 0 {
            if let Some(i) = self.inst(handle) {
                i.stat |= WINDOW_CLOSING;
            }
            self.switch_speaker(view, false, false);
            self.switch_ok(view, false, 0);
            self.display(index, false);
        }
        if stat & SPEAKER_MASK != 0 {
            if let Some(i) = self.inst(handle) {
                i.stat |= SPEAKER_CLOSING;
            }
            self.switch_speaker(view, false, false);
        }
        self.release_message(handle, true, view);
        self.release_select(handle, view);
        if let Some(i) = self.inst(handle) {
            i.stat &= !OPEN_REQUESTED;
        }
    }

    /// Drop the message (and with `speaker` the speaker name) of `handle`.
    fn release_message(&mut self, handle: i32, speaker: bool, view: &mut dyn MessageView) {
        let Some(i) = self.inst(handle) else { return };
        i.text = None;
        i.phase = 0;
        i.wait = 0;
        i.page = 0;
        i.max_page = 0;
        i.start = TextStart { style: 0, color: 0, tp: 0, speed: message_text::SPEED_INSTANT };
        i.stat &= 0xFFFD_FFF8;
        if !speaker {
            return;
        }
        let had_name = i.speaker.take().is_some();
        i.speaker_num = SPEAKER_NONE;
        if had_name {
            self.switch_speaker(view, false, false);
        }
    }

    /// Request message `msg` from page `page`. Returns 1 when the message is showing, 0 if it has no pages.
    fn request(&mut self, handle: i32, msg: i32, page: i32, callmode: i32, env: &mut MessageEnv) -> i32 {
        let Some(entry) =
            self.inst(handle).and_then(|i| usize::try_from(msg).ok().and_then(|m| i.file.message(m)))
        else {
            log::warn!("message {msg} of handle {handle} not found");
            return 0;
        };
        log::info!("message {} ({} pages, speaker {:#x})", entry.label, entry.pages.len(), entry.speaker);
        {
            let Some(i) = self.inst(handle) else { return 0 };
            i.page = page;
            i.max_page = entry.pages.len() as i32;
            i.pages = entry.pages;
            i.callmode = callmode;
            if i.max_page == 0 {
                return 0;
            }
        }
        self.ready(handle, callmode, env);
        if callmode == 1 {
            self.call_voice(handle, env);
        } else if callmode == 2 {
            return 1;
        }
        // The speaker.
        let speaker = entry.speaker;
        let (num, has_text) = match self.inst(handle) {
            Some(i) => (i.speaker_num, i.speaker.is_some()),
            None => return 0,
        };
        if num == speaker {
            self.switch_speaker(env.view, has_text, has_text);
            self.switch_speaker(env.view, has_text, has_text);
        } else {
            let Some(i) = self.inst(handle) else { return 0 };
            i.speaker = None;
            i.speaker_num = speaker;
            if speaker == SPEAKER_NONE {
                i.stat &= !SPEAKER_MASK;
                self.switch_speaker(env.view, false, false);
            } else {
                i.speaker_panel = false;
                // A name of the file, or what a variable holds.
                let name = if speaker & 0x8000 != 0 {
                    format!("<V{}>", speaker & 0x7FFF).into_bytes()
                } else {
                    i.file.speaker_name(speaker)
                };
                let words = WithVariables { text: env.text, variables: &i.variables };
                let mut t = message_text::analyze(&name, SPEAKER_START, &words, false);
                for r in &mut t.runs {
                    r.speed = SPEAKER_SPEED;
                }
                let text = Some(t).filter(|t| !t.runs.is_empty());
                if text.is_none() {
                    i.stat &= !SPEAKER_MASK;
                    i.speaker_num = 0;
                }
                let none = text.is_none();
                i.speaker = text;
                if none {
                    self.switch_speaker(env.view, false, false);
                }
            }
        }
        self.open_check_speaker_window(handle, env.view);
        let Some(i) = self.inst(handle) else { return 0 };
        let w = i.stat & WINDOW_MASK;
        if i.stat & OPEN_REQUESTED == 0 || (w != 0 && w != WINDOW_CLOSING) {
            i.stat = (i.stat & !4) | STATE_REVEAL;
        } else {
            self.open_message_window(handle, env);
            if let Some(i) = self.inst(handle) {
                i.stat = (i.stat & !5) | STATE_WAIT_WINDOW;
            }
        }
        if let Some(i) = self.inst(handle) {
            i.phase = 1;
        }
        1
    }

    /// Lay out the current page.
    fn ready(&mut self, handle: i32, mode: i32, env: &mut MessageEnv) {
        self.clear_message(env.view);
        self.speaking = 1;
        let manager_instant = self.stat & 1 != 0;
        let Some(i) = self.inst(handle) else { return };
        let bytes = usize::try_from(i.page).ok().and_then(|p| i.pages.get(p)).cloned().unwrap_or_default();
        let words = WithVariables { text: env.text, variables: &i.variables };
        let mut text = message_text::analyze(&bytes, i.start, &words, true);
        if mode == 2 {
            i.text = Some(text);
            return;
        }
        if i.stat & NO_SKIP == 0 && manager_instant {
            for r in &mut text.runs {
                if r.glyphs.first().is_some_and(|g| g.tp == 0) {
                    r.speed = message_text::SPEED_INSTANT;
                }
            }
        }
        i.start = text.carry_over(i.start);
        i.wait = text.result & (message_text::RESULT_WAIT | message_text::RESULT_NO_WAIT);
        let no_wait = i.wait & message_text::RESULT_NO_WAIT != 0;
        let has_speaker = i.speaker.is_some();
        if no_wait {
            i.stat |= NO_SPEAKER;
        } else {
            i.stat &= !NO_SPEAKER;
        }
        let lips = text.result & message_text::RESULT_LIPS != 0;
        i.text = Some(text);
        if lips {
            self.lip_events.push(LipEvent::Page);
        }
        if no_wait {
            self.switch_speaker(env.view, false, false);
        } else {
            self.switch_speaker(env.view, has_speaker, has_speaker);
        }
        self.window_disp_on(handle, env.view);
    }

    /// Open the message window: the panel starts at alpha 0, the window objects fade in.
    fn open_message_window(&mut self, handle: i32, env: &mut MessageEnv) {
        if let Some(i) = self.inst(handle) {
            i.panel = Some(0);
        }
        self.window_disp_on(handle, env.view);
        if let Some(i) = self.inst(handle) {
            i.stat = (i.stat & !WINDOW_OPEN) | WINDOW_OPENING;
        }
    }

    fn open_check_speaker_window(&mut self, handle: i32, view: &mut dyn MessageView) {
        let Some(i) = self.inst(handle) else { return };
        if i.speaker.is_none() || i.stat & HIDE_SPEAKER_TEXT != 0 {
            if !i.speaker_panel {
                return;
            }
            i.stat |= SPEAKER_CLOSING;
            self.switch_speaker(view, false, false);
        } else {
            i.speaker_panel = true;
            i.stat = (i.stat & !SPEAKER_OPEN) | SPEAKER_OPENING;
            self.switch_speaker(view, true, true);
        }
    }

    /// Show the message window: the parent shown, window 0 used, its talk window fading in.
    fn window_disp_on(&mut self, handle: i32, view: &mut dyn MessageView) {
        view.set_owner_active(true);
        self.window_index = 0;
        let w = self.window_index;
        if !view.window_active(w) {
            self.set_window_active(view, w, true);
            self.set_window_active(view, w + 1, true);
            if self.inst(handle).is_some_and(|i| i.speaker.is_some()) {
                self.switch_speaker(view, true, true);
            }
            self.switch_ok(view, false, 0);
            self.set_window_active(view, 3 - w, false);
            self.set_window_active(view, 4 - w, false);
        }
        let mode = self.windows[w].mode;
        if mode == TalkMode::FadingOut || mode == TalkMode::Out {
            self.switch_ok(view, false, 0);
            self.display(w, true);
        }
    }

    /// A place that is left puts its windows away, one still fading in too.
    pub fn put_away(&mut self, view: &mut dyn MessageView) {
        self.switch_speaker(view, false, false);
        self.switch_ok(view, false, 0);
        self.display(self.window_index, false);
        self.window_disp_off(view, false);
    }

    /// Hide all windows; `fade`: fade them out instead of hiding at once.
    fn window_disp_off(&mut self, view: &mut dyn MessageView, fade: bool) {
        for i in 0..WINDOW_COUNT {
            if !is_talk_window(i) {
                if fade {
                    self.choice_display(view, i, false);
                }
                self.choice_display_off(view, i);
                continue;
            }
            if fade {
                self.display(i, false);
            } else {
                self.display_off(view, i, false);
            }
        }
    }

    fn set_window_active(&mut self, view: &mut dyn MessageView, i: usize, active: bool) {
        view.set_window_active(i, active);
        if !active {
            return;
        }
        // First activation: the window's set-up.
        if is_talk_window(i) {
            if !self.windows[i].awake {
                self.windows[i] = TalkWindow { mode: TalkMode::Out, awake: true };
            }
        } else if !self.choices[i / 3].awake {
            self.choice_awake(view, i);
        }
    }

    fn layout_index(&self) -> usize {
        usize::from(!self.western)
    }

    /// A choice window's set-up on first activation: hidden, at its start position.
    fn choice_awake(&mut self, view: &mut dyn MessageView, i: usize) {
        let pos = [CHOICE_START_X[self.layout_index()], CHOICE_Y];
        self.choices[i / 3] = ChoiceWindow { mode: TalkMode::Out, step: 0, alpha: 0.0, pos, awake: true };
        view.set_window_alpha(i, 0.0);
        view.set_window_position(i, pos);
    }

    /// Start a choice window sliding in or out.
    fn choice_display(&mut self, view: &mut dyn MessageView, i: usize, shown: bool) {
        let start = CHOICE_START_X[self.layout_index()];
        let c = &mut self.choices[i / 3];
        if shown && matches!(c.mode, TalkMode::In | TalkMode::FadingOut) {
            // Restart from the start position (applied by the next update).
            c.alpha = 0.0;
            if c.awake {
                view.set_window_alpha(i, 0.0);
            }
            c.pos = [start, CHOICE_Y];
            c.step = 0;
        }
        c.mode = if shown { TalkMode::FadingIn } else { TalkMode::FadingOut };
    }

    /// Hide a choice window at once.
    fn choice_display_off(&mut self, view: &mut dyn MessageView, i: usize) {
        let start = CHOICE_START_X[self.layout_index()];
        let c = &mut self.choices[i / 3];
        if !c.awake {
            return;
        }
        c.alpha = 0.0;
        view.set_window_alpha(i, 0.0);
        c.pos = [start, CHOICE_Y];
        c.step = CHOICE_SETTLE_TICKS;
    }

    /// Start a talk window fading in or out.
    fn display(&mut self, i: usize, shown: bool) {
        if let Some(w) = self.windows.get_mut(i) {
            w.mode = if shown { TalkMode::FadingIn } else { TalkMode::FadingOut };
        }
    }

    /// Hide a talk window at once (a window fading in keeps fading in unless `forced`).
    fn display_off(&mut self, view: &mut dyn MessageView, i: usize, forced: bool) {
        let Some(w) = self.windows.get_mut(i) else { return };
        if !w.awake {
            return;
        }
        view.set_window_alpha(i, 0.0);
        if w.mode != TalkMode::FadingIn || forced {
            w.mode = TalkMode::Out;
        }
    }

    /// Show or hide the speaker window of the window in use.
    fn switch_speaker(&mut self, view: &mut dyn MessageView, shown: bool, activate: bool) {
        let i = self.window_index + 1;
        if activate {
            if !view.window_active(i) {
                self.set_window_active(view, i, true);
            }
        } else if view.window_active(i) {
            self.set_window_active(view, i, false);
        }
        self.windows[i].mode = if shown { TalkMode::FadingIn } else { TalkMode::FadingOut };
    }

    fn switch_ok(&mut self, view: &mut dyn MessageView, shown: bool, language: usize) {
        let x = if (1..=5).contains(&language) { OK_X_WESTERN } else { OK_X_OTHER };
        view.set_ok(self.window_index, shown, x);
    }

    fn clear_message(&mut self, view: &mut dyn MessageView) {
        for line in 0..LINES_PER_WINDOW {
            view.set_line(self.window_index, line, CLEARED_LINE);
        }
    }

    /// One tick of the message logic (the original's message calculation process).
    pub fn calc(&mut self, input: MessageInput, env: &mut MessageEnv) {
        for h in 0..SLOT_COUNT {
            if self.slots[h].is_none() {
                continue;
            }
            let h = h as i32;
            self.calc_window(h, env.view);
            self.calc_message(h, input, env);
            self.calc_select(h, input, env);
            self.calc_cursor(h);
        }
    }

    fn calc_window(&mut self, handle: i32, view: &mut dyn MessageView) {
        let mut cleared = false;
        let Some(i) = self.inst(handle) else { return };
        match i.stat & WINDOW_MASK {
            WINDOW_OPENING => {
                if let Some(a) = i.panel.as_mut() {
                    *a += PANEL_OPEN_STEP;
                    if i.panel_alpha <= *a {
                        *a = i.panel_alpha;
                        i.stat = (i.stat & !0x104) | 0x203;
                    }
                }
            }
            WINDOW_CLOSING => {
                if let Some(a) = i.panel.as_mut() {
                    // The original doubles the step in some places (see [`speed_scale`]); not in the opening.
                    *a -= PANEL_CLOSE_STEP * speed_scale();
                    if *a < 1 {
                        *a = 0;
                        i.stat &= !WINDOW_MASK;
                        cleared = true;
                    }
                }
            }
            _ => {}
        }
        match i.stat & SPEAKER_MASK {
            SPEAKER_OPENING => i.stat = (i.stat & !SPEAKER_OPENING) | SPEAKER_OPEN,
            SPEAKER_CLOSING => {
                i.stat &= !SPEAKER_MASK;
                i.speaker_panel = false;
            }
            _ => {}
        }
        if cleared {
            self.clear_message(view);
        }
    }

    fn calc_message(&mut self, handle: i32, input: MessageInput, env: &mut MessageEnv) {
        let Some(i) = self.inst(handle) else { return };
        if i.phase != 1 {
            return;
        }
        if i.state() != STATE_COMPLETE {
            if !(input.ok || input.cancel || input.skip) || i.stat & NO_SKIP != 0 {
                return;
            }
            if let Some(t) = i.text.as_mut() {
                t.set_speed_instant();
            }
            if let Some(t) = i.speaker.as_mut() {
                t.set_speed_instant();
            }
            return;
        }
        i.ctr_key += 1;
        if i.stat & END_MESSAGE != 0 {
            i.phase = -1;
            return;
        }
        if i.stat & KEEP_CURSOR == 0 {
            i.isdraw = 1;
        }
        let turn = input.ok || input.cancel || (input.skip && i.ctr_key > SKIP_DELAY) || i.wait == 0;
        if !turn {
            return;
        }
        let waits = i.wait != 0;
        i.page += 1;
        let more = i.page < i.max_page;
        let callmode = i.callmode;
        if waits {
            // A spoken message is cut off instead of the page-turn sound.
            if env.voices.on() && self.voice_play {
                self.lip_events.push(LipEvent::Stop);
                env.voices.stop();
            } else {
                env.sounds.push(SE_PAGE);
            }
        }
        self.voice_play = false;
        self.speaking = 2;
        self.switch_ok(env.view, false, env.language);
        if more {
            self.ready(handle, 0, env);
            if callmode == 1 {
                self.call_voice(handle, env);
            }
            self.open_check_speaker_window(handle, env.view);
            if let Some(i) = self.inst(handle) {
                i.stat = (i.stat & !4) | STATE_REVEAL;
            }
        } else if let Some(i) = self.inst(handle) {
            i.phase = -1;
        }
    }

    /// Speak the page shown, if it has a voice.
    fn call_voice(&mut self, handle: i32, env: &mut MessageEnv) {
        let Some(tag) = self.inst(handle).and_then(|i| i.text.as_ref()).map(|t| t.talk_tag.clone()) else {
            return;
        };
        if tag.is_empty() {
            return;
        }
        self.voice_play = false;
        let id: String = tag.chars().filter(|c| !matches!(c, '<' | '>')).collect();
        // Only messages of events (letter, event number) are spoken here.
        if id.get(1..4).is_some_and(|n| n.parse::<u32>().is_ok()) && env.voices.play(&id) {
            self.lip_events.push(LipEvent::Voice(id));
            self.voice_play = true;
        }
    }

    /// The state of speech.
    pub fn speech(&self, voice_playing: bool) -> Speech {
        let voice = self.speaking != 2 && self.voice_play && voice_playing;
        Speech { speaking: self.is_speaking(voice_playing), voice }
    }

    /// The page shown is being spoken (or, without a voice, revealed).
    pub fn is_speaking(&self, voice_playing: bool) -> bool {
        if self.speaking == 2 {
            return false;
        }
        if self.voice_play { voice_playing } else { self.speaking != 3 }
    }

    /// The page-complete cursor counter (only its key counter is read in this port).
    fn calc_cursor(&mut self, _handle: i32) {}

    /// One tick of the message drawing (the original's message drawing process).
    pub fn draw(&mut self, env: &mut MessageEnv) {
        self.stat &= !2;
        for h in 0..SLOT_COUNT {
            if self.slots[h].is_some() {
                self.draw_flow(h as i32, env);
            }
        }
        self.ctr = self.ctr.wrapping_add(1);
    }

    fn draw_flow(&mut self, handle: i32, env: &mut MessageEnv) {
        let w = self.window_index;
        let Some(i) = self.inst(handle) else { return };
        let stat = i.stat;
        // The window panels draw nothing (bit DRAW_DISABLED only stops them).
        if stat & HIDE_SPEAKER_TEXT == 0
            && let Some(s) = i.speaker.as_ref()
        {
            let name = s.plain();
            if !name.is_empty() {
                env.view.set_speaker_text(&format!("<material=\"TMC{SPEAKER_COLOR:02}\">{name}"));
            }
        }
        if stat & HIDE_MESSAGE_TEXT == 0
            && (stat & STATE_MASK) > STATE_WAIT_WINDOW
            && let Some(t) = i.text.as_mut()
        {
            let complete = t.reveal();
            for (line, s) in t.window_lines().iter().enumerate() {
                env.view.set_line(w, line, s);
            }
            if complete && i.state() != STATE_COMPLETE {
                i.stat = (i.stat & !3) | STATE_COMPLETE;
                i.ctr_key = 0;
                let wait = i.wait != 0;
                // No voice plays (voices are not ported yet).
                if !env.voices.playing() {
                    self.speaking = 3;
                }
                self.switch_ok(env.view, wait, env.language);
            }
        }
        // The choice: once its window is shown and the question complete, the cursor appears.
        let Some(i) = self.inst(handle) else { return };
        let stat = i.stat;
        if stat & HIDE_SELECT != 0 || stat & SELECT_MASK < SELECT_SHOWN {
            return;
        }
        let shown = self.select_window_shown(env.view) && stat & STATE_MASK == STATE_COMPLETE;
        if shown && stat & SELECT_MASK == SELECT_SHOWN {
            let western = self.western;
            let Some(i) = self.inst(handle) else { return };
            if i.select.select == -1 {
                i.select.select = 0;
            }
            let sel = i.select.select;
            i.stat = (i.stat & !0x18) | SELECT_CHOOSING;
            i.isdraw = 2;
            self.change_selection(env.view, sel, true, western);
        }
    }

    /// One tick of the window objects' own fades (the original runs them once per frame).
    pub fn update_windows(&mut self, view: &mut dyn MessageView) {
        for i in 0..WINDOW_COUNT {
            if !is_talk_window(i) || !view.window_active(i) || !view.owner_active() {
                continue;
            }
            let w = &mut self.windows[i];
            match w.mode {
                TalkMode::FadingIn => {
                    let mut a = view.window_alpha(i) + TALK_STEP;
                    if a >= 1.0 {
                        a = 1.0;
                        w.mode = TalkMode::In;
                    }
                    view.set_window_alpha(i, a);
                }
                TalkMode::FadingOut => {
                    let mut a = view.window_alpha(i) - TALK_STEP;
                    if a <= 0.0 {
                        a = 0.0;
                        w.mode = TalkMode::Out;
                    }
                    view.set_window_alpha(i, a);
                }
                _ => {}
            }
        }
        self.update_choices(view);
    }

    /// Whether a message goes on when it is read; otherwise it stays, and so does what is chosen after it.
    pub fn validate_next(&mut self, handle: i32, on: bool) {
        let Some(i) = self.inst(handle) else { return };
        if on {
            i.stat &= !(END_MESSAGE | KEEP_CURSOR);
        } else {
            i.stat |= END_MESSAGE | KEEP_CURSOR;
        }
    }

    /// Put text in variable `n`.
    pub fn set_variable(&mut self, handle: i32, n: i32, text: String) {
        let Some(i) = self.inst(handle) else { return };
        match usize::try_from(n).ok().and_then(|n| i.variables.get_mut(n)) {
            Some(v) => *v = text,
            None => log::warn!("there is no message variable {n}"),
        }
    }

    /// Start the next choice at option `n`.
    pub fn start_choice_at(&mut self, handle: i32, n: i32) {
        let Some(i) = self.inst(handle) else { return };
        let mask = i.select.mask;
        let shown = |k: &i32| mask >> k & 1 == 0;
        let n = n.clamp(0, 31);
        i.select.select = if shown(&n) { (0..n).filter(shown).count() as i32 } else { 0 };
    }

    /// Have button `key` pick option `index` of the next choice.
    pub fn set_select_key(&mut self, handle: i32, key: i32, index: i32) {
        if key != PAD_CANCEL as i32 {
            return log::warn!("choices by button {key} are not ported");
        }
        if let Some(i) = self.inst(handle) {
            i.select.cancel = Some(index);
        }
    }

    /// The choice command: show selection `n` and wait for the player's choice. Returns the chosen option
    /// once done.
    pub fn select_command(&mut self, handle: i32, n: i32, env: &mut MessageEnv) -> Option<i32> {
        let Some(phase) = self.inst(handle).map(|i| i.select.phase) else {
            return Some(0);
        };
        if phase == 0 {
            self.request_select(handle, n, env);
            None
        } else if phase < 0 {
            let chosen = self.inst(handle).map_or(-1, |i| {
                i.select.phase = 0;
                i.select.select
            });
            self.release_select(handle, env.view);
            Some(chosen)
        } else {
            None
        }
    }

    fn request_select(&mut self, handle: i32, n: i32, env: &mut MessageEnv) {
        let western = self.western;
        let Some(i) = self.inst(handle) else { return };
        let had_options = i.select.options.take().is_some();
        let Some((label, options)) = usize::try_from(n).ok().and_then(|n| i.file.selection(n)) else {
            log::warn!("selection {n} of handle {handle} not found");
            return;
        };
        log::info!("selection {label} ({} options)", options.len());
        let count = options.len();
        let mask = i.select.mask;
        let lines = (0..count).filter(|k| mask >> k & 1 == 0).count() as i32;
        // The unmasked options, laid out one after another and shown at once.
        let start = TextStart { style: 0, color: 0, tp: 0, speed: message_text::SPEED_INSTANT };
        let mut all = MessageText::default();
        for (k, o) in options.iter().enumerate() {
            if mask >> k & 1 != 0 {
                continue;
            }
            let bytes = o.split(|&b| b == 0).next().unwrap_or(&[]);
            let words = WithVariables { text: env.text, variables: &i.variables };
            let t = message_text::analyze(bytes, start, &words, true);
            all.runs.extend(t.runs);
        }
        all.show_all();
        i.select.lines = lines;
        i.stat = (i.stat & !0x28) | SELECT_REQUESTED;
        let runs: Vec<String> = (0..all.runs.len()).filter_map(|r| all.run_text(r)).collect();
        i.select.options = Some(all);
        if had_options {
            self.clear_message(env.view);
        }
        self.initialize_select_window(env.view, &runs, count, western);
        self.window_disp_on(handle, env.view);
        self.select_window_disp_on(handle, env.view);
        if let Some(i) = self.inst(handle) {
            i.select.phase = 1;
        }
    }

    /// Put the answers in the choice window: run `k` of the options becomes answer `k`.
    fn initialize_select_window(
        &mut self,
        view: &mut dyn MessageView,
        runs: &[String],
        count: usize,
        western: bool,
    ) {
        let w = self.window_index + 2;
        for slot in 0..ANSWER_SLOTS {
            if !view.answer_exists(w, slot) {
                return;
            }
            if view.answer_active(w, slot) {
                view.set_answer_active(w, slot, false);
            }
        }
        for (slot, text) in runs.iter().enumerate().take(count) {
            view.set_answer_text(w, slot, text);
            self.change_selection(view, slot as i32, false, western);
            view.set_answer_active(w, slot, true);
        }
    }

    /// Highlight answer `index` or not: its colour and cursor.
    fn change_selection(&mut self, view: &mut dyn MessageView, index: i32, on: bool, western: bool) {
        let Ok(slot) = usize::try_from(index) else { return };
        let w = self.window_index + 2;
        if !view.window_active(w) {
            self.set_window_active(view, w, true);
        }
        if !view.answer_exists(w, slot) {
            return;
        }
        let text = view.answer_text(w, slot);
        let plain = match text.find('>') {
            Some(e) => &text[e + 1..],
            None => &text[..],
        };
        let color = if on { ANSWER_COLOR_ON } else { ANSWER_COLOR_OFF };
        view.set_answer_text(w, slot, &format!("<material=\"TMC{color:02}\">{plain}"));
        view.set_answer_cursor(w, slot, on, western);
    }

    /// Open the choice window for `handle` (unless it is already showing).
    fn select_window_disp_on(&mut self, handle: i32, view: &mut dyn MessageView) {
        let w = self.window_index + 2;
        if matches!(self.choices[w / 3].mode, TalkMode::In | TalkMode::FadingIn) {
            return;
        }
        if self.choice_owner != -1 && self.choice_owner != handle {
            log::debug!("choice window still open for {}", self.choice_owner);
            return;
        }
        self.choice_owner = handle;
        self.set_window_active(view, w, true);
        self.choice_display(view, w, true);
    }

    /// The choice window is shown (fading in far enough).
    fn select_window_shown(&self, view: &dyn MessageView) -> bool {
        let w = self.window_index + 2;
        self.choices[w / 3].mode != TalkMode::Out && view.window_alpha(w) >= CHOICE_SHOWN_ALPHA
    }

    /// Leave options out of the next choice (bits).
    pub fn leave_out(&mut self, handle: i32, mask: u32) {
        if let Some(i) = self.inst(handle) {
            i.select.mask = mask;
        }
    }

    fn release_select(&mut self, handle: i32, view: &mut dyn MessageView) {
        let owner = self.choice_owner;
        let w = self.window_index + 2;
        let Some(i) = self.inst(handle) else { return };
        i.select.options = None;
        i.select.lines = 0;
        i.select.mask = 0;
        i.select.phase = 0;
        i.select.select = -1;
        if i.stat & (HIDE_SELECT | SELECT_MASK) != 0 && handle == owner {
            self.choice_display(view, w, false);
            self.choice_owner = -1;
        }
    }

    fn calc_select(&mut self, handle: i32, input: MessageInput, env: &mut MessageEnv) {
        let western = self.western;
        let Some(i) = self.inst(handle) else { return };
        match i.select.phase {
            1 => {
                if i.stat & SELECT_BUSY_MASK == SELECT_BUSY_WAIT {
                    return;
                }
                if let Some(t) = i.text.as_mut() {
                    t.set_color(QUESTION_COLOR);
                }
                i.stat = (i.stat & !0x20) | SELECT_SHOWN;
                let name = if i.select.cancel.is_some() { "EVENT02" } else { "EVENT01" };
                *env.guide = Some(GuideOp::Show { name, context: 0 });
                i.select.phase = 2;
            }
            2 => {
                if i.stat & SELECT_MASK != SELECT_CHOOSING {
                    return;
                }
                if !self.select_item(handle, input, env, western) {
                    return;
                }
                let Some(i) = self.inst(handle) else { return };
                if i.stat & SELECT_BUSY_MASK == SELECT_BUSY_DONE {
                    i.stat |= SELECT_BUSY_MASK;
                }
                // The visible index becomes the option index.
                let (mut left, mut mask, mut k) = (i.select.select, i.select.mask, 0);
                while k < 32 {
                    if mask & 1 == 0 {
                        left -= 1;
                        if left < 0 {
                            break;
                        }
                    }
                    k += 1;
                    mask >>= 1;
                }
                i.select.select = k;
                i.select.cancel = None;
                i.stat = (i.stat & !0x10) | SELECT_CHOSEN;
                *env.guide = Some(GuideOp::Off);
                i.select.alpha = 0x80;
                i.select.phase = 3;
            }
            3 => {
                i.select.alpha -= SELECT_ALPHA_STEP;
                if i.select.alpha < 1 {
                    i.select.alpha = 0;
                    i.select.phase = 4;
                }
            }
            4 => {
                // The original slides the message up when it sits above its usual place; it never moves here.
                i.select.phase = -1;
            }
            _ => {}
        }
    }

    /// The player's input while choosing: true when an answer was picked.
    fn select_item(&mut self, handle: i32, input: MessageInput, env: &mut MessageEnv, western: bool) -> bool {
        let Some(i) = self.inst(handle) else { return false };
        let (select, lines) = (i.select.select, i.select.lines);
        let step = if input.up_repeat {
            (select != 0 || input.up).then_some(-1)
        } else if input.down_repeat {
            (select != lines - 1 || input.down).then_some(1)
        } else {
            None
        };
        if let Some(step) = step {
            self.change_selection(env.view, select, false, western);
            let mut next = select + step;
            if next < 0 {
                next = lines - 1;
            } else if next >= lines {
                next = 0;
            }
            self.change_selection(env.view, next, true, western);
            if let Some(i) = self.inst(handle) {
                i.select.select = next;
                i.ctr_key = 0;
            }
            env.sounds.push(SE_CURSOR);
        }
        if input.ok {
            // Mouse decisions are not ported: a pad or keyboard decision is always valid.
            let yes = self.yes_sound.filter(|_| self.inst(handle).is_some_and(|i| i.select.select == 0));
            env.sounds.push(yes.unwrap_or(SE_DECIDE));
            return true;
        }
        let cancel = self.inst(handle).and_then(|i| Some((i.select.cancel?, i.select.mask, i.select.select)));
        if input.cancel
            && let Some((option, mask, select)) = cancel
        {
            // The option's place among the visible ones.
            let hidden = (0..option.clamp(0, 31)).filter(|b| mask >> b & 1 != 0).count() as i32;
            let shown = (0..32).contains(&option) && mask >> option & 1 == 0;
            if shown {
                let index = option - hidden;
                env.sounds.push(SE_DECIDE);
                if index != select {
                    self.change_selection(env.view, select, false, western);
                    self.change_selection(env.view, index, true, western);
                    if let Some(i) = self.inst(handle) {
                        i.select.select = index;
                    }
                }
                return true;
            }
        }
        false
    }

    /// One tick of the choice windows' slides (after the talk windows' fades).
    fn update_choices(&mut self, view: &mut dyn MessageView) {
        let l = self.layout_index();
        let (start, end) = (CHOICE_START_X[l], CHOICE_END_X[l]);
        for i in [2, 5] {
            if !view.window_active(i) || !view.owner_active() {
                continue;
            }
            let c = &mut self.choices[i / 3];
            match c.mode {
                TalkMode::FadingIn => {
                    let a = view.window_alpha(i);
                    c.step += 1;
                    c.alpha = a;
                    if c.step < CHOICE_SLIDE_TICKS {
                        c.alpha = (a + CHOICE_ALPHA_STEP).min(1.0);
                        c.pos[0] = (c.pos[0] - CHOICE_POS_STEP).max(end);
                        view.set_window_position(i, c.pos);
                    } else {
                        c.alpha = (a - CHOICE_DIM_STEP).max(CHOICE_DIM_ALPHA);
                    }
                    view.set_window_alpha(i, c.alpha);
                    if c.step >= CHOICE_SETTLE_TICKS {
                        c.pos = [end, CHOICE_Y];
                        view.set_window_position(i, c.pos);
                        c.mode = TalkMode::In;
                        c.step = 0;
                    }
                }
                TalkMode::FadingOut => {
                    let a = view.window_alpha(i);
                    c.step += 1;
                    c.alpha = a;
                    if c.step < CHOICE_SLIDE_TICKS {
                        c.alpha = (a - CHOICE_ALPHA_STEP).max(0.0);
                        c.pos[0] = (c.pos[0] + CHOICE_POS_STEP).min(start);
                    }
                    view.set_window_position(i, c.pos);
                    view.set_window_alpha(i, c.alpha);
                    if c.step >= CHOICE_SETTLE_TICKS {
                        c.pos = [start, CHOICE_Y];
                        view.set_window_position(i, c.pos);
                        c.mode = TalkMode::Out;
                        c.step = 0;
                    }
                }
                _ => {}
            }
        }
    }

    /// Whether message `handle` is still being shown (for tests and diagnostics).
    pub fn phase(&self, handle: i32) -> Option<i32> {
        usize::try_from(handle).ok().and_then(|h| self.slots.get(h)).and_then(Option::as_ref).map(|i| i.phase)
    }
}

/// A message window of the menus' own: one message at a time, outside of scripts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Notice {
    handle: Option<i32>,
    step: NoticeStep,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum NoticeStep {
    #[default]
    Idle,
    Shown,
    Read,
    Closing,
    /// A selection is shown after the message, and an answer chosen.
    Asking(i32),
    Answering(i32),
}

/// The window's type.
const NOTICE_WINDOW: i32 = 2;
/// The answer cancelling picks.
const ANSWER_NO: i32 = 1;

impl Notice {
    /// Take a window for the messages of `data`, unless there is one.
    pub fn open(&mut self, data: Vec<u8>, m: &mut MessageManager) {
        if self.handle.is_none() {
            let h = m.initialize(data);
            m.window_type_command(h, NOTICE_WINDOW, 0);
            self.handle = Some(h);
        }
    }

    pub fn start(&mut self, n: i32, m: &mut MessageManager, env: &mut MessageEnv) {
        let Some(h) = self.handle else { return };
        m.open_window_command(h);
        m.request(h, n, 0, 0, env);
        m.window_disp_on(h, env.view);
        self.step = NoticeStep::Shown;
    }

    /// Show a message that stays, then have an answer of selection `selection` chosen; the first answer has its
    /// own sound.
    pub fn ask(
        &mut self,
        n: i32,
        selection: i32,
        yes_sound: Option<u32>,
        m: &mut MessageManager,
        env: &mut MessageEnv,
    ) {
        let Some(h) = self.handle else { return };
        if let Some(i) = m.inst(h) {
            i.stat |= END_MESSAGE | KEEP_CURSOR;
        }
        m.yes_sound = yes_sound;
        self.start(n, m, env);
        self.step = NoticeStep::Asking(selection);
    }

    /// One tick. The answer, or 0 once a message is gone.
    pub fn update(&mut self, m: &mut MessageManager, env: &mut MessageEnv) -> Option<i32> {
        let Some(h) = self.handle else { return Some(0) };
        match self.step {
            NoticeStep::Idle => {}
            NoticeStep::Shown => {
                if m.phase(h).is_none_or(|p| p < 0) {
                    self.step = NoticeStep::Read;
                }
            }
            NoticeStep::Read => self.step = NoticeStep::Closing,
            NoticeStep::Closing => self.close(m, env),
            NoticeStep::Asking(selection) => {
                if m.phase(h).is_none_or(|p| p < 0) {
                    m.set_select_key(h, PAD_CANCEL as i32, ANSWER_NO);
                    if let Some(i) = m.inst(h) {
                        (i.select.phase, i.select.select) = (0, 0);
                    }
                    self.step = NoticeStep::Answering(selection);
                }
            }
            NoticeStep::Answering(selection) => {
                if let Some(answer) = m.select_command(h, selection, env) {
                    m.yes_sound = None;
                    self.step = NoticeStep::Idle;
                    return Some(answer);
                }
            }
        }
        (self.step == NoticeStep::Idle).then_some(0)
    }

    /// Text `n` of the messages to come.
    pub fn set_variable(&self, n: i32, text: String, m: &mut MessageManager) {
        if let Some(h) = self.handle {
            m.set_variable(h, n, text);
        }
    }

    /// The message goes; the window is kept.
    pub fn close(&mut self, m: &mut MessageManager, env: &mut MessageEnv) {
        let Some(h) = self.handle else { return };
        m.close(h, env.view);
        m.release_message(h, false, env.view);
        if let Some(i) = m.inst(h) {
            i.stat &= !(END_MESSAGE | KEEP_CURSOR);
            i.phase = 1;
        }
        self.step = NoticeStep::Idle;
    }

    /// The window is given up.
    pub fn end(&mut self, m: &mut MessageManager, env: &mut MessageEnv) {
        self.close(m, env);
        if let Some(h) = self.handle.take() {
            m.release(h, env.view);
        }
    }
}

/// The original's frame-rate scaling of a few speeds: doubled in one late-game event and one field area,
/// neither reachable yet (port: always 1).
fn speed_scale() -> i32 {
    1
}

/// What the message processes need from the game.
pub trait MessageHost: ProcessHost + Sized {
    /// Run `f` with the message manager and what it needs.
    fn with_messages<R>(&mut self, f: impl FnOnce(&mut MessageManager, &mut MessageEnv) -> R) -> R;
    fn message_input(&self) -> MessageInput;
    fn play_message_sound(&mut self, id: u32);
}

/// Start the message processes (at boot).
pub fn start_processes<C: MessageHost>(s: &mut Scheduler<C>) {
    s.start("ItfMesCalc", CALC_PRIORITY, 0, 0, Some(ProcessFn(calc_process)), None, None);
    s.start("ItfMesDraw", DRAW_PRIORITY, 0, 0, Some(ProcessFn(draw_process)), None, None);
}

fn calc_process<C: MessageHost>(ctx: &mut C, _: &mut Scheduler<C>, _: ProcessId) -> Option<ProcessFn<C>> {
    let input = ctx.message_input();
    let sounds = ctx.with_messages(|m, env| {
        m.calc(input, env);
        std::mem::take(env.sounds)
    });
    for id in sounds {
        ctx.play_message_sound(id);
    }
    None
}

fn draw_process<C: MessageHost>(ctx: &mut C, _: &mut Scheduler<C>, _: ProcessId) -> Option<ProcessFn<C>> {
    ctx.with_messages(|m, env| m.draw(env));
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A message script with one message of two pages and one speaker.
    pub fn file() -> Vec<u8> {
        let mut d = vec![0u8; 0x20];
        d[0] = 7;
        d[8..12].copy_from_slice(b"MSG1");
        d[0x18..0x1C].copy_from_slice(&1i32.to_le_bytes());
        // Type header 0: message at 0x18 (+0x20).
        d.extend_from_slice(&0i32.to_le_bytes());
        d.extend_from_slice(&0x18i32.to_le_bytes());
        // Header 2: speaker table at 0x50 (+0x20), one speaker.
        d.extend_from_slice(&0x50i32.to_le_bytes());
        d.extend_from_slice(&1i32.to_le_bytes());
        d.extend_from_slice(&[0; 8]);
        assert_eq!(d.len(), 0x38);
        // Message header at 0x38: label, 2 pages, speaker 0, page addresses (text size before the pages).
        let mut label = [0u8; 0x18];
        label[..3].copy_from_slice(b"MSG");
        d.extend_from_slice(&label);
        d.extend_from_slice(&2i16.to_le_bytes());
        d.extend_from_slice(&0u16.to_le_bytes());
        let p0: &[u8] = &[b'a', 0xF1, 0x04];
        let p1: &[u8] = &[b'b', 0xF1, 0x04];
        let text_at = 0x38 + 0x18 + 4 + 8 + 4;
        d.extend_from_slice(&((text_at - 0x20) as u32).to_le_bytes());
        d.extend_from_slice(&((text_at + p0.len() - 0x20) as u32).to_le_bytes());
        d.extend_from_slice(&((p0.len() + p1.len() + 1) as i32).to_le_bytes());
        d.extend_from_slice(p0);
        d.extend_from_slice(p1);
        d.push(0);
        while d.len() < 0x70 {
            d.push(0);
        }
        // Speaker table at 0x70: one offset to the name at 0x78.
        d.extend_from_slice(&(0x58u32).to_le_bytes());
        d.extend_from_slice(&[0; 4]);
        d.extend_from_slice(b"<SPK>\0");
        d
    }

    #[test]
    fn message_file_pages_and_speaker() {
        let f = MessageFile::new(file());
        assert_eq!(f.count(), 1);
        let m = f.message(0).unwrap();
        assert_eq!(m.label, "MSG");
        assert_eq!(m.pages, vec![vec![b'a', 0xF1, 0x04], vec![b'b', 0xF1, 0x04]]);
        assert_eq!(f.speaker_name(0), b"<SPK>".to_vec());
    }
}
