//! Mode select: the difficulty choice after NEW GAME, its confirmation, and the hand-over to the opening.
//!
//! Ported: the normal new game (mode 0): difficulty cursor, help text, the yes/no confirmation, cancelling back
//! to the title, and the transition into the opening event (the event itself is not ported; the game holds
//! there). The carry-over paths (mode 1) are not ported yet.

use std::rc::Rc;

use crate::process::{ProcessFn, ProcessId, Scheduler};
use crate::sequence::{self, CallData, SequenceHooks};
use crate::title::{TitleHost, color_tag};

/// Name of the mode select process.
pub const PROCESS_NAME: &str = "mselProc";
/// Priority of the mode select process (as the title's).
pub const PRIORITY: u32 = 0x2B19;
/// Sequence number of mode select.
pub const SEQUENCE: i32 = 0x2A;
/// Sequence of events, and the opening event a new game starts with.
pub const SEQUENCE_EVENT: i32 = 8;
pub const OPENING_EVENT: i32 = 0x259;
/// Field step requested with the opening event.
const OPENING_FIELD_STEP: i32 = 0xB;
/// Size passed with the event number.
const EVENT_DATA_SIZE: i32 = 4;
/// Sequence of the title, and the title modes mode select returns with (normal, and after the carry-over).
const SEQUENCE_TITLE: i32 = 2;
const TITLE_MODE_BACK: i32 = 2;
/// Bundle the opening needs, loaded while the player chooses, and the sound key loaded with it.
pub const OPENING_BUNDLE: &str = "e043";
pub const OPENING_BUNDLE_KEY: &str = "fcmn";
/// Music of the screen.
pub const BGM: &str = "F061_01";
/// Fade-out of the music when leaving.
const BGM_FADE_OUT: u32 = 0x71_0001;
/// Message ids: entry labels (by difficulty), help text (by difficulty), the question, yes and no.
pub const MODE_LABELS: [&str; 3] = ["TSELHELP_L0019", "TSELHELP_L0020", "TSELHELP_L0021"];
const HELP: [&str; 3] = ["TSELHELP_L0009", "TSELHELP_L0000", "TSELHELP_L0001"];
const QUESTION: &str = "TSELHELP_L0002";
const ANSWER_YES: &str = "NMEDRAW_L0001";
const ANSWER_NO: &str = "NMEDRAW_L0002";
/// Colour materials: the selected and other entries, the help text and question, the chosen and other answers.
const COLOR_SELECTED: usize = 3;
const COLOR_ENTRY: usize = 2;
const COLOR_TEXT: usize = 0;
const COLOR_ANSWER_CHOSEN: usize = 8;
const COLOR_ANSWER: usize = 0x16;
/// Line spacing of the question in the language group 1.
const QUESTION_LINE_SPACING_WESTERN: f32 = -30.0;
/// Help lines.
pub const NOTE_LINES: i32 = 3;
/// Animator parameters of the entries and of the answer window.
pub const ITEM_PARAM: &str = "titlemode_item";
pub const CHOICE_PARAM: &str = "talk_choice";
/// Pad buttons: confirm (two), cancel, up, down.
const PAD_CONFIRM: [u32; 2] = [1, 0xC];
const PAD_CANCEL: u32 = 3;
const PAD_UP: u32 = 6;
const PAD_DOWN: u32 = 7;
/// Sound effects (sound table numbers).
const SE_CURSOR: u32 = 0;
const SE_DECIDE: u32 = 8;
const SE_CANCEL: u32 = 10;
/// Fades.
const FADE_IN: u16 = 0x14;
const FADE_OUT: u16 = 0x14;
const FINALE_FADE: u16 = 0x3C;
/// Transition after confirming: the title card shows from this tick to the white fade, which starts at its last
/// tick; the opening starts after the second.
const FINALE_START: i32 = 0xF0;
const FINALE_WHITE: i32 = 0x14A;
const FINALE_END: i32 = 0x186;
/// Ticks before going back to the title after cancelling.
const CANCEL_TICKS: i32 = 0x14;
/// Game event flags set when a new game starts, and by the new game variant the title chose (second and ninth
/// content sets).
const EVENT_NEW_GAME: u32 = 0xC0F;
const EVENT_DLC2_GAME: u32 = 0xE80;
const EVENT_DLC9_GAME: u32 = 0xE86;
/// Music fade of the carry-over path (a value that is never set: 0).
const CARRY_OVER_BGM_FADE: u32 = 0;
/// Configuration bit holding the difficulty.
const CONFIG_DIFFICULTY: u32 = 9;
/// Volume group updated when a new game starts.
const VOLUME_GROUP: i32 = 3;
/// Sound key group of the screen.
const SOUND_KEY_GROUP: i32 = 1;

/// Game state the original sets up around a new game; the port has none of it yet, so the host records these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameStateOp {
    /// Build the new game's data.
    CreateGameData,
    /// Initialise the player's work area (as for a new file when the game file is marked new).
    InitUserWork,
    /// Configuration flags from their backup into use, and back.
    ConfigFromBackup,
    ConfigToBackup,
    SetConfigBit {
        bit: u32,
        value: i32,
    },
    UpdateVolume(i32),
    EventFlag {
        id: u32,
        on: bool,
    },
    /// Mark the game file as new.
    MarkNewFile,
    /// Field: no clipping, encounters on, then the next field step.
    FieldDebugDefaults,
    FieldNext {
        step: i32,
        event: i32,
    },
}

/// What mode select shows. Implemented by the presentation layer.
pub trait ModeSelectView {
    /// Build the screen (a fresh copy of the title screens).
    fn load(&mut self);
    /// Remove the screen.
    fn unload(&mut self);
    fn loaded(&self) -> bool;
    /// The mode select group.
    fn modes_shown(&self) -> bool;
    fn set_modes_shown(&mut self, shown: bool);
    /// Entry `n` (1..=3).
    fn item_shown(&self, n: i32) -> bool;
    fn set_item_shown(&mut self, n: i32, shown: bool);
    /// Entry `n`'s animator parameter.
    fn item_param(&self, n: i32) -> Option<i32>;
    fn set_item_param(&mut self, n: i32, v: i32);
    fn set_item_text(&mut self, n: i32, text: &str);
    /// Help line `n` (1..=3); false if missing.
    fn set_note_text(&mut self, n: i32, text: &str) -> bool;
    /// Background `n` (1 or 2).
    fn background_shown(&self, n: i32) -> Option<bool>;
    fn set_background_shown(&mut self, n: i32, shown: bool);
    /// The question window and its text.
    fn set_question_shown(&mut self, shown: bool);
    fn set_question_text(&mut self, text: &str);
    fn set_question_line_spacing(&mut self, spacing: f32);
    /// The answer window, its animator parameter, cursors and texts.
    fn set_answers_shown(&mut self, shown: bool);
    fn answers_param(&self) -> Option<i32>;
    fn set_answers_param(&mut self, v: i32);
    fn yes_cursor_shown(&self) -> bool;
    fn set_yes_cursor_shown(&mut self, shown: bool);
    fn no_cursor_shown(&self) -> bool;
    fn set_no_cursor_shown(&mut self, shown: bool);
    fn set_yes_text(&mut self, text: &str);
    fn set_no_text(&mut self, text: &str);
    /// The title card shown before the opening.
    fn finale_shown(&self) -> bool;
    fn set_finale_shown(&mut self, shown: bool);
}

/// What mode select needs from the game, beyond the title's.
pub trait ModeSelectHost: TitleHost {
    fn mode_select(&mut self) -> &mut ModeSelect;
    fn mode_select_view(&mut self) -> &mut dyn ModeSelectView;
    /// The first downloadable content set (the easiest difficulty) is installed.
    fn dlc1_installed(&self) -> bool;
    fn load_bundle(&mut self, name: &str);
    fn bundle_loaded(&self, name: &str) -> bool;
    fn unload_bundle(&mut self, name: &str);
    /// Load or remove a group's sound keys.
    fn load_sound_keys(&mut self, group: i32, key: &str);
    fn remove_sound_keys(&mut self, group: i32, key: &str);
    fn play_bgm(&mut self, name: &str);
    /// Game state set-up (see [`GameStateOp`]).
    fn game_state(&mut self, op: GameStateOp);
}

/// Mode select state.
#[derive(Clone, Debug, PartialEq)]
pub struct ModeSelect {
    pub step: i32,
    pub cnt: i32,
    /// Difficulty under the cursor: 0 the easiest, 1 normal, 2 hard.
    pub mode_pos: i32,
    /// 0 normal new game, 1 after the carry-over choice.
    pub mode: i32,
    /// Entry number (1-based) of the cursor.
    pub cursor_cnt: i32,
    /// Help line counter (1-based).
    pub note_idx: i32,
    /// The confirmation is open.
    pub choice_open: bool,
    /// Confirmed.
    pub end: bool,
    /// Answer under the cursor: 0 yes, 1 no.
    pub choice: i32,
    /// The easiest entry has been hidden (without its content set).
    pub dlc_hidden: bool,
    /// Difficulty written to the configuration on confirming.
    pub selected: i32,
    /// The entries need redrawing.
    pub cursor_moved: bool,
    pub menu_count: i32,
    pub sound_keys_loaded: bool,
    /// Pointer set-up counter: pointer input is not ported, but the set-up also clears the pointed entries.
    pub pointer_init_cnt: i32,
    pub pointer_init: bool,
    pub mode_index: i32,
    pub choice_index: i32,
    /// Steps not ported yet were reached (reported once).
    unported_reported: bool,
}

impl Default for ModeSelect {
    /// The state at boot.
    fn default() -> Self {
        Self {
            step: 0,
            cnt: 0,
            mode_pos: 0,
            mode: 0,
            cursor_cnt: 2,
            note_idx: 1,
            choice_open: false,
            end: false,
            choice: 0,
            dlc_hidden: false,
            selected: 0,
            cursor_moved: true,
            menu_count: 0,
            sound_keys_loaded: false,
            pointer_init_cnt: 0,
            pointer_init: false,
            mode_index: 0,
            choice_index: 0,
            unported_reported: false,
        }
    }
}

/// Start hook: `data` may carry an `i32` mode.
pub fn start<C: ModeSelectHost>(
    ctx: &mut C,
    s: &mut Scheduler<C>,
    _back: bool,
    data: Option<CallData>,
) -> i32 {
    let mode = match data {
        None => 0,
        Some(d) => *d.downcast_ref::<i32>().expect("mode select called with data that is not a mode"),
    };
    init(ctx, s, mode);
    1
}

/// End hook: stop the process.
pub fn end<C: ModeSelectHost>(ctx: &mut C, s: &mut Scheduler<C>) -> i32 {
    s.kill_by_name(ctx, PROCESS_NAME, 1);
    0
}

/// Check hook: never asks to leave by itself.
pub fn check<C: ModeSelectHost>(_: &mut C, _: &mut Scheduler<C>) -> i32 {
    0
}

pub fn hooks<C: ModeSelectHost>() -> SequenceHooks<C> {
    SequenceHooks { start: Some(start::<C>), end: Some(end::<C>), check: Some(check::<C>) }
}

fn init<C: ModeSelectHost>(ctx: &mut C, s: &mut Scheduler<C>, mode: i32) {
    let m = ctx.mode_select();
    m.step = 0;
    m.cnt = 0;
    m.mode_pos = 1;
    m.cursor_cnt = 2;
    m.mode = mode;
    // (The original also clears the carry-over selection, removes the sky filter and loads the message script
    // of the carry-over path.)
    if !ctx.bundle_loaded(OPENING_BUNDLE) {
        ctx.load_bundle(OPENING_BUNDLE);
    }
    ctx.mode_select_view().load();
    s.start(PROCESS_NAME, PRIORITY, 0, 0, Some(ProcessFn(run::<C>)), None, None);
    let v = ctx.mode_select_view();
    if !v.modes_shown() {
        v.set_modes_shown(true);
    }
    if !v.modes_shown() {
        return;
    }
    let pos = ctx.mode_select().mode_pos;
    let v = ctx.mode_select_view();
    for i in 0..3 {
        v.set_item_param(i + 1, i32::from(pos == i));
    }
    let (dlc2, dlc9) = (ctx.title().dlc2_game, ctx.title().dlc9_game);
    let korean = ctx.title().use_lang_cnt == crate::title::LANGUAGE_ID_KOREAN;
    // The second background for the plain new game (or the second set's game in Korean), the first otherwise.
    let first = !(!dlc9 && (!dlc2 || korean));
    let v = ctx.mode_select_view();
    for (n, shown) in [(1, first), (2, !first)] {
        if v.background_shown(n).is_some_and(|s| s != shown) {
            v.set_background_shown(n, shown);
        }
    }
}

/// Mode select's process.
fn run<C: ModeSelectHost>(ctx: &mut C, s: &mut Scheduler<C>, _: ProcessId) -> Option<ProcessFn<C>> {
    if !ctx.bundle_loaded(OPENING_BUNDLE) {
        return None;
    }
    if !ctx.mode_select().sound_keys_loaded {
        ctx.load_sound_keys(SOUND_KEY_GROUP, OPENING_BUNDLE_KEY);
        ctx.mode_select().sound_keys_loaded = true;
    }
    if ctx.mode_select().step == 3 && !ctx.fade().is_fading() && !ctx.ui_shown(0) {
        return None;
    }
    match ctx.mode_select().step {
        0 => {
            let m = ctx.mode_select();
            m.cnt = 0;
            m.step = 2;
        }
        1 => {
            let m = ctx.mode_select();
            m.cnt = 0;
            m.step += 1;
        }
        2 => {
            // (The button guide is not ported.)
            ctx.play_bgm(BGM);
            ctx.fade().fade_in(0, 0, 0, FADE_IN);
            let m = ctx.mode_select();
            m.cnt = 0;
            m.step += 1;
            if m.mode == 0 {
                ctx.game_state(GameStateOp::CreateGameData);
            }
            ctx.game_state(GameStateOp::InitUserWork);
            ctx.game_state(GameStateOp::ConfigFromBackup);
            ctx.game_state(GameStateOp::UpdateVolume(VOLUME_GROUP));
            ctx.game_state(GameStateOp::EventFlag { id: EVENT_NEW_GAME, on: true });
        }
        3 => select(ctx),
        0xD => finale(ctx, s),
        0xE => {
            ctx.mode_select().dlc_hidden = false;
            leave_screens(ctx);
            ctx.remove_sound_keys(SOUND_KEY_GROUP, OPENING_BUNDLE);
            ctx.unload_bundle(OPENING_BUNDLE);
        }
        0x16 => {
            draw(ctx);
            if ctx.mode_select().cnt <= CANCEL_TICKS {
                ctx.mode_select().cnt += 1;
                return None;
            }
            let m = ctx.mode_select();
            let back = i32::from(m.mode != 0) + TITLE_MODE_BACK;
            m.dlc_hidden = false;
            m.cnt = 0;
            m.cursor_moved = true;
            m.pointer_init_cnt = 0;
            m.pointer_init = false;
            m.step = 0xE;
            sequence::call(s, SEQUENCE_TITLE, Some(Rc::new(back) as CallData), 0, false);
        }
        step => {
            let m = ctx.mode_select();
            if !m.unported_reported {
                m.unported_reported = true;
                log::warn!("mode select step {step:#x} is not ported yet; holding");
            }
        }
    }
    None
}

/// Remove mode select's screen and the title's menu screen.
fn leave_screens<C: ModeSelectHost>(ctx: &mut C) {
    ctx.mode_select_view().unload();
    ctx.title_view().destroy_menu();
}

/// Step 3: choose a difficulty, then confirm or cancel.
fn select<C: ModeSelectHost>(ctx: &mut C) {
    draw(ctx);
    if ctx.fade().is_fading() {
        return;
    }
    if ctx.mode_select().choice_open {
        if ctx.pad_trigger(PAD_CONFIRM[0]) {
            // (A pointer click must also be on the answer; pointer input is not ported.)
            if ctx.mode_select().choice == 0 {
                let m = ctx.mode_select();
                m.end = true;
                m.choice_open = false;
            } else {
                let m = ctx.mode_select();
                m.choice_index = -1;
                m.choice = 0;
                m.choice_open = false;
                ctx.play_se(SE_CANCEL);
            }
            let (dlc2, dlc9) = (ctx.title().dlc2_game, ctx.title().dlc9_game);
            ctx.game_state(GameStateOp::EventFlag { id: EVENT_DLC2_GAME, on: dlc2 });
            ctx.game_state(GameStateOp::EventFlag { id: EVENT_DLC9_GAME, on: dlc9 });
        } else if ctx.pad_trigger(PAD_CANCEL) {
            ctx.mode_select().choice_open = false;
            ctx.play_se(SE_CANCEL);
        }
    } else {
        pad_input(ctx);
        let mode = ctx.mode_select().mode;
        let dlc2 = ctx.dlc2_installed();
        if (mode == 0 || dlc2) && ctx.pad_trigger(PAD_CANCEL) {
            let m = ctx.mode_select();
            m.cnt = 0;
            m.sound_keys_loaded = false;
            if mode != 0 {
                ctx.game_state(GameStateOp::MarkNewFile);
            }
            ctx.mode_select().step = 0x16;
            ctx.fade().fade_out(0, 0, 0, FADE_OUT);
            ctx.sound_fade_out(BGM_FADE_OUT);
            ctx.play_se(SE_CANCEL);
            return;
        }
        if PAD_CONFIRM.iter().any(|&b| ctx.pad_trigger(b)) {
            ctx.play_se(SE_DECIDE);
            ctx.mode_select().choice_open = true;
        }
    }
    if !ctx.mode_select().end {
        return;
    }
    if ctx.mode_select().mode != 0 {
        report_unported(ctx.mode_select(), "clearing the carried-over data");
        ctx.sound_fade_out(CARRY_OVER_BGM_FADE);
    }
    // (The original first picks a step by mode and fades out, then overwrites both on the same tick.)
    ctx.fade().fade_out(0, 0, 0, FADE_OUT);
    let selected = ctx.mode_select().selected;
    ctx.game_state(GameStateOp::SetConfigBit { bit: CONFIG_DIFFICULTY, value: selected });
    ctx.game_state(GameStateOp::ConfigToBackup);
    ctx.title().title2_pos_flag = false;
    let m = ctx.mode_select();
    m.choice = 0;
    m.end = false;
    m.step = 0xD;
    ctx.play_se(SE_DECIDE);
    ctx.mode_select().cnt = 0;
    ctx.sound_fade_out(BGM_FADE_OUT);
    ctx.fade().fade_out(0, 0, 0, FADE_OUT);
}

fn report_unported(m: &mut ModeSelect, what: &str) {
    if !m.unported_reported {
        m.unported_reported = true;
        log::warn!("{what} is not ported yet");
    }
}

/// Step 0xD: the title card, a white fade, then the opening event.
fn finale<C: ModeSelectHost>(ctx: &mut C, s: &mut Scheduler<C>) {
    let cnt = ctx.mode_select().cnt;
    if (FINALE_START..=FINALE_WHITE).contains(&cnt) {
        let v = ctx.mode_select_view();
        if v.modes_shown() {
            v.set_modes_shown(false);
        }
        if !v.finale_shown() {
            v.set_finale_shown(true);
        }
        // Restarted every tick, so it holds at its first step until the white fade replaces it.
        ctx.fade().fade_out(0, 0, 0, FINALE_FADE);
    }
    if cnt == FINALE_WHITE {
        ctx.fade().fade_out(0xFF, 0xFF, 0xFF, FINALE_FADE);
        leave_screens(ctx);
    }
    if cnt < FINALE_END {
        ctx.mode_select().cnt += 1;
        return;
    }
    let m = ctx.mode_select();
    m.cnt = 0;
    m.cursor_moved = true;
    m.step = 0xE;
    ctx.game_state(GameStateOp::FieldDebugDefaults);
    ctx.game_state(GameStateOp::FieldNext { step: OPENING_FIELD_STEP, event: OPENING_EVENT });
    sequence::call(s, SEQUENCE_EVENT, Some(Rc::new(OPENING_EVENT) as CallData), EVENT_DATA_SIZE, false);
}

/// Difficulty cursor: up and down; without the first content set only normal and hard alternate.
fn pad_input<C: ModeSelectHost>(ctx: &mut C) {
    let n = ctx.mode_select().cursor_cnt;
    let v = ctx.mode_select_view();
    if v.item_param(n).is_some_and(|p| p != 1) {
        v.set_item_param(n, 1);
    }
    if v.item_param(n).is_none() {
        return;
    }
    let dlc1 = ctx.dlc1_installed();
    for (button, step) in [(PAD_UP, -1), (PAD_DOWN, 1)] {
        if !ctx.pad_repeat(button) {
            continue;
        }
        ctx.play_se(SE_CURSOR);
        // The entry looked up on entry, even after the first press moved the cursor.
        let v = ctx.mode_select_view();
        if v.item_param(n).is_some_and(|p| p != 0) {
            v.set_item_param(n, 0);
        }
        let m = ctx.mode_select();
        if dlc1 {
            m.mode_pos += step;
            m.cursor_cnt += step;
        } else if m.mode_pos == 2 {
            m.mode_pos = 1;
            m.cursor_cnt = 2;
        } else if m.mode_pos == 1 {
            m.mode_pos = 2;
            m.cursor_cnt = 3;
        }
        m.cursor_moved = true;
    }
    if !dlc1 {
        return;
    }
    let m = ctx.mode_select();
    if m.mode_pos < 0 {
        m.mode_pos = 2;
    }
    if m.mode_pos > 2 {
        m.mode_pos = 0;
    }
    if m.cursor_cnt < 1 {
        m.cursor_cnt = 3;
    }
    if m.cursor_cnt >= 4 {
        m.cursor_cnt = 1;
    }
}

/// Draw the screen: entries, the confirmation, and (after a cursor move) labels and help text.
fn draw<C: ModeSelectHost>(ctx: &mut C) {
    let v = ctx.mode_select_view();
    if !v.modes_shown() {
        v.set_modes_shown(true);
    }
    if !ctx.dlc1_installed() && !ctx.mode_select().dlc_hidden {
        // Without the first content set its entry is hidden and the cursor starts on normal.
        let v = ctx.mode_select_view();
        if v.item_shown(1) {
            v.set_item_shown(1, false);
        }
        let m = ctx.mode_select();
        m.cursor_cnt = 2;
        m.dlc_hidden = true;
    }
    let m = ctx.mode_select();
    if !m.pointer_init {
        m.pointer_init_cnt += 1;
        if m.pointer_init_cnt > 1 {
            // (Pointer colliders are set up here; pointer input is not ported.)
            m.mode_index = -1;
            m.choice_index = -1;
            m.pointer_init = true;
        }
    }
    ctx.mode_select().mode_index = -1;
    if ctx.mode_select().choice_open {
        draw_choice(ctx);
    } else {
        let v = ctx.mode_select_view();
        if v.answers_param().is_some_and(|p| p != 0) {
            v.set_answers_param(0);
        }
        ctx.mode_select().choice = 0;
    }
    if !ctx.mode_select().cursor_moved {
        return;
    }
    let count = if !ctx.dlc1_installed() && !ctx.mode_select().dlc_hidden { 2 } else { 3 };
    ctx.mode_select().menu_count = count;
    let pos = ctx.mode_select().mode_pos;
    for i in 0..ctx.mode_select().menu_count {
        let color = if pos == i { COLOR_SELECTED } else { COLOR_ENTRY };
        let text = color_tag(&ctx.localize(MODE_LABELS[i as usize]), color);
        ctx.mode_select_view().set_item_text(i + 1, &text);
    }
    if let Some(id) = usize::try_from(pos).ok().and_then(|p| HELP.get(p)) {
        let help = ctx.localize(id);
        let lines: Vec<&str> = help.split('\n').collect();
        for i in 0..NOTE_LINES as usize {
            let n = ctx.mode_select().note_idx;
            let text = color_tag(lines.get(i).copied().unwrap_or(""), COLOR_TEXT);
            ctx.mode_select_view().set_note_text(n, &text);
            ctx.mode_select().note_idx += 1;
        }
        let m = ctx.mode_select();
        m.selected = pos;
        m.note_idx = 1;
    }
    ctx.mode_select().cursor_moved = false;
}

/// The yes/no confirmation while it is open.
fn draw_choice<C: ModeSelectHost>(ctx: &mut C) {
    let question = color_tag(&ctx.localize(QUESTION), COLOR_TEXT);
    let western = ctx.language_group() == 1;
    let v = ctx.mode_select_view();
    v.set_question_shown(true);
    v.set_answers_shown(true);
    v.set_question_text(&question);
    if western {
        v.set_question_line_spacing(QUESTION_LINE_SPACING_WESTERN);
    }
    if v.answers_param().is_some_and(|p| p != 1) {
        v.set_answers_param(1);
    }
    let m = ctx.mode_select();
    if m.choice_index != -1 && m.choice_index != m.choice {
        m.choice = i32::from(m.choice_index != 0);
        ctx.play_se(SE_CURSOR);
    }
    if ctx.pad_repeat(PAD_UP) || ctx.pad_repeat(PAD_DOWN) {
        let m = ctx.mode_select();
        m.choice = match m.choice {
            0 => 1,
            1 => 0,
            c => c,
        };
        ctx.play_se(SE_CURSOR);
    }
    let yes = ctx.localize(ANSWER_YES);
    let no = ctx.localize(ANSWER_NO);
    match ctx.mode_select().choice {
        1 => show_answers(ctx, false, &yes, &no),
        0 => show_answers(ctx, true, &yes, &no),
        _ => {}
    }
    if ctx.pad_trigger(PAD_CONFIRM[0]) {
        if ctx.mode_select().choice != 0 {
            ctx.mode_select_view().set_question_shown(false);
        }
    } else if ctx.pad_trigger(PAD_CANCEL) {
        show_answers(ctx, false, &yes, &no);
        let m = ctx.mode_select();
        m.choice_index = -1;
        m.choice = 0;
        ctx.mode_select_view().set_question_shown(false);
    }
}

/// Cursor on yes (or no) and the answers coloured to match.
fn show_answers<C: ModeSelectHost>(ctx: &mut C, on_yes: bool, yes: &str, no: &str) {
    let v = ctx.mode_select_view();
    if v.no_cursor_shown() == on_yes {
        v.set_no_cursor_shown(!on_yes);
    }
    if v.yes_cursor_shown() != on_yes {
        v.set_yes_cursor_shown(on_yes);
    }
    let (y, n) =
        if on_yes { (COLOR_ANSWER_CHOSEN, COLOR_ANSWER) } else { (COLOR_ANSWER, COLOR_ANSWER_CHOSEN) };
    v.set_yes_text(&color_tag(yes, y));
    v.set_no_text(&color_tag(no, n));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Ctx;

    fn tick(ctx: &mut Ctx, s: &mut Scheduler<Ctx>) {
        s.tick(ctx);
    }

    fn press(ctx: &mut Ctx, s: &mut Scheduler<Ctx>, button: u32) {
        ctx.triggered = vec![button];
        tick(ctx, s);
        ctx.triggered.clear();
    }

    fn until(ctx: &mut Ctx, s: &mut Scheduler<Ctx>, what: &str, done: impl Fn(&Ctx) -> bool) {
        for _ in 0..5000 {
            if done(ctx) {
                return;
            }
            tick(ctx, s);
        }
        panic!("never reached: {what}");
    }

    /// Boot through the sequence director, get to the title menu and choose NEW GAME.
    fn new_game() -> (Ctx, Scheduler<Ctx>) {
        let mut ctx = Ctx { language: 1, movie: crate::movie::MovieManager::new(), ..Default::default() };
        let mut s = Scheduler::new();
        crate::fade::start_draw_process(&mut s);
        sequence::init(&mut s);
        sequence::call(&mut s, 2, None, 0, false);
        until(&mut ctx, &mut s, "the opening movie", |c| c.title.step == 9);
        for _ in 0..3 {
            tick(&mut ctx, &mut s);
        }
        ctx.movies.playing = false;
        until(&mut ctx, &mut s, "press start", |c| c.title.step == 0x10);
        ctx.pressed = true;
        tick(&mut ctx, &mut s);
        ctx.pressed = false;
        until(&mut ctx, &mut s, "the menu", |c| c.title.step == 0x13);
        press(&mut ctx, &mut s, 7);
        assert_eq!(ctx.title.pos, 1);
        press(&mut ctx, &mut s, 1);
        until(&mut ctx, &mut s, "mode select", |c| c.mode_select.step == 3);
        (ctx, s)
    }

    #[test]
    fn new_game_opens_mode_select() {
        let (mut ctx, mut s) = new_game();
        assert!(ctx.view.menu_destroyed, "the title's menu screen is removed");
        assert_eq!(ctx.mode_select.mode, 0);
        assert!(ctx.bundle_loaded(OPENING_BUNDLE));
        assert_eq!(ctx.bgm, vec![BGM.to_string()]);
        assert!(ctx.game_state.contains(&GameStateOp::CreateGameData));
        // Plain new game: the second background.
        assert_eq!(ctx.modes.backgrounds, [false, true]);
        until(&mut ctx, &mut s, "the fade-in", |c| !c.fade.is_fading());
        tick(&mut ctx, &mut s);
        // Without the first content set its entry is hidden; normal is selected, with its help text.
        assert!(!ctx.modes.items[0]);
        assert_eq!(ctx.modes.item_text[1], "<material=\"TMC03\">TSELHELP_L0020");
        assert_eq!(ctx.modes.item_text[2], "<material=\"TMC02\">TSELHELP_L0021");
        assert_eq!(ctx.modes.notes[0], "<material=\"TMC00\">TSELHELP_L0000");
        assert_eq!(ctx.modes.item_params[1], 1);
    }

    #[test]
    fn choosing_hard_and_confirming_starts_the_opening() {
        let (mut ctx, mut s) = new_game();
        until(&mut ctx, &mut s, "the fade-in", |c| !c.fade.is_fading());
        press(&mut ctx, &mut s, PAD_DOWN);
        assert_eq!(ctx.mode_select.mode_pos, 2);
        assert_eq!(ctx.mode_select.cursor_cnt, 3);
        assert_eq!(ctx.modes.item_params[1], 0);
        tick(&mut ctx, &mut s);
        assert_eq!(ctx.modes.item_params[2], 1);
        assert_eq!(ctx.modes.item_text[2], "<material=\"TMC03\">TSELHELP_L0021");
        // Confirm: the question opens with the cursor on yes.
        press(&mut ctx, &mut s, PAD_CONFIRM[0]);
        assert!(ctx.mode_select.choice_open);
        tick(&mut ctx, &mut s);
        assert!(ctx.modes.question && ctx.modes.answers);
        assert_eq!(ctx.modes.answers_param, 1);
        assert!(ctx.modes.yes_cursor && !ctx.modes.no_cursor);
        assert_eq!(ctx.modes.yes_text, "<material=\"TMC08\">NMEDRAW_L0001");
        // Down moves to no, back up to yes; confirming yes starts the transition.
        press(&mut ctx, &mut s, PAD_DOWN);
        assert_eq!(ctx.mode_select.choice, 1);
        assert!(ctx.modes.no_cursor && !ctx.modes.yes_cursor);
        press(&mut ctx, &mut s, PAD_UP);
        press(&mut ctx, &mut s, PAD_CONFIRM[0]);
        assert_eq!(ctx.mode_select.step, 0xD);
        assert!(ctx.game_state.contains(&GameStateOp::SetConfigBit { bit: CONFIG_DIFFICULTY, value: 2 }));
        // The title card shows, the screens go at the white fade, and the opening event is requested.
        until(&mut ctx, &mut s, "the title card", |c| c.modes.finale);
        assert_eq!(ctx.mode_select.cnt, FINALE_START + 1);
        until(&mut ctx, &mut s, "the opening", |c| c.mode_select.step == 0xE);
        assert!(!ctx.modes.loaded);
        assert!(
            ctx.game_state
                .contains(&GameStateOp::FieldNext { step: OPENING_FIELD_STEP, event: OPENING_EVENT })
        );
        assert_eq!(sequence::state(&mut s).unwrap().next, SEQUENCE_EVENT);
    }

    #[test]
    fn cancel_goes_back_to_the_title_menu() {
        let (mut ctx, mut s) = new_game();
        until(&mut ctx, &mut s, "the fade-in", |c| !c.fade.is_fading());
        press(&mut ctx, &mut s, PAD_CANCEL);
        assert_eq!(ctx.mode_select.step, 0x16);
        until(&mut ctx, &mut s, "the title", |c| c.title.step == 0x16);
        until(&mut ctx, &mut s, "the menu", |c| c.title.step == 0x13);
        // The menu comes back with the cursor on NEW GAME.
        assert_eq!(ctx.title.pos, 1);
    }
}
