//! Loading a saved game: the list of saves, and going on from one; and going on from a suspended game.

use std::rc::Rc;

use crate::event::EventHost;
use crate::field;
use crate::global::GlobalWork;
use crate::guide::GuideOp;
use crate::mode_select;
use crate::process::{ProcessFn, ProcessId, Scheduler};
use crate::save::{ENDINGS, Header, Place, SLOTS, SaveFile, Slot};
use crate::sequence::{self, CallData, SequenceHooks};
use crate::title::{self, NoticeFile, NoticeOp, TitleHost, color_tag};

/// The sequence, and the title's.
pub const SEQUENCE: i32 = 3;
pub const SEQUENCE_SUSPENDED: i32 = 5;
/// Saving after an ending; and what comes after sequences that lead nowhere.
pub const SEQUENCE_ENDING: i32 = 6;
pub const SEQUENCE_NOWHERE: i32 = 0;
/// Ticks until the title comes back from there.
const NOWHERE_WAIT: i32 = 120;
const NOWHERE_PROCESS: &str = "Nowhere";
const NOWHERE_PRIORITY: u32 = 0x2AF9;
/// The flags of the endings: that one was seen at all, the ones (flag set by the story, flag of the ending) in the order
/// they are looked at, and the one of the downloadable story's side (plus one with the other guest).
const ENDING_SEEN: i32 = 0x8A0;
const ENDINGS_BY_STORY: [(i32, i32); 5] =
    [(0x95, 0x8A4), (0x94, 0x8A5), (0x92, 0x8A1), (0x91, 0x8A3), (0x93, 0x8A2)];
const LAST_ENDING: (i32, i32) = (0x126, 0x8A6);
const OTHER_GUEST: i32 = 0xE80;
/// The title comes back with its menu.
const TITLE_MENU: i32 = 2;
/// The title's choice of story for a finished game, and choosing the difficulty for one.
const TITLE_STORIES: i32 = 3;
const OVER_AGAIN: i32 = 1;

const PROCESS: &str = "LoadGame";
const PRIORITY: u32 = 0x2B0A;
const FADE_IN: u16 = 8;

/// Rows shown at once.
pub const ROWS: i32 = 4;
const LAST_TOP: i32 = SLOTS as i32 - ROWS;
/// Ticks the list does not answer after its question was answered with no.
const SELECT_WAIT: i32 = 2;

/// Pad buttons.
const PAD_OK: u32 = 1;
const PAD_CANCEL: u32 = 3;
const PAD_PAGE_UP: u32 = 4;
const PAD_PAGE_DOWN: u32 = 5;
const PAD_UP: u32 = 6;
const PAD_DOWN: u32 = 7;

/// Sounds.
const SE_CURSOR: u32 = 0;
const SE_OK: u32 = 8;
const SE_CANCEL: u32 = 10;
const SE_NO: u32 = 13;
const SE_LOAD: u32 = 17;

/// Message tables, and the platform's own.
const TABLES: [(&str, &str); 4] = [
    ("common", "SAVE"),
    ("common", "DDS3CONFIGHELP"),
    ("common", "SUSPENDNAME"),
    ("common_STEAM", "SAVE_STEAM"),
];
/// A suspended game's field names, and what is between them and its place.
const MIDDLE_MARK: &str = "SAVE_MIDDLEMARK";
const SELECT_TO_LOAD: &str = "MC_MSGSELECTLOADFILE";
const SELECT_TO_SAVE: &str = "MC_MSGSELECTSAVEFILE";
/// The place named like the terminal.
const AT_TERMINAL: (i32, i32) = (0x2D, 0xB);
/// Fields of the added labyrinth.
const LABYRINTH_FIELDS: [i32; 2] = [0x3C, 0x3D];
/// The message and the selection of going on from the suspended game, and its fade.
const ASK_MESSAGE: i32 = 4;
const ASK_SELECTION: i32 = 5;
const ASK_FADE: u16 = 15;
/// The save screen's fade as it goes, and the ticks until it is gone.
const SAVE_FADE: u16 = 15;
const SAVE_WAIT: i32 = 20;
/// Messages about what a save needs that is not installed.
const NO_EASIEST: i32 = 0;
const NO_CHRONICLE: i32 = 1;
const NO_MANIAX: i32 = 6;
const NO_LABYRINTH: i32 = 7;
const NOT_KOREAN: i32 = 8;
const DIFFICULTIES: [&str; 4] =
    ["DDS3CONFIGHELP_L0016", "DDS3CONFIGHELP_L0017", "DDS3CONFIGHELP_L0018", "DDS3CONFIGHELP_L0019"];
/// Longest time shown, in ticks; ticks of an hour and a minute.
const LONGEST: i32 = 0x066F_EBF8;
const HOUR: i32 = 108_000;
const MINUTE: i32 = 1_800;
const HIGHEST_LEVEL: i32 = 99;
const MOST_LAPS: i32 = 99;

/// A row's animation.
pub const ROW_OFF: i32 = 4;
pub const ROW_ON: i32 = 5;
pub const ROW_EMPTY: i32 = 6;

/// What a row shows of a save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub place: String,
    /// Not shown for a finished game to start over.
    pub level: Option<i32>,
    pub hours: i32,
    pub minutes: i32,
    pub difficulty: String,
    /// The player's name.
    pub name: Option<String>,
    /// Which downloadable story it is of (0: none).
    pub story: i32,
    pub endings: [bool; ENDINGS],
    /// How many times the game is being played, from the second on.
    pub laps: Option<i32>,
}

/// The screen.
pub trait LoadView {
    /// `suspended`: the screen of the suspended game.
    fn load(&mut self, suspended: bool);
    fn unload(&mut self);
    fn set_title(&mut self, text: &str);
    /// Show the list with its rows' first animations.
    fn show_list(&mut self, animations: &[i32]);
    /// Hide the list, or show it as it was.
    fn set_list_shown(&mut self, shown: bool);
    /// Show row `top` first.
    fn scroll_to(&mut self, top: i32);
    /// The row's animation has come to its end.
    fn row_ready(&self, row: usize) -> bool;
    fn set_row_animation(&mut self, row: usize, animation: i32);
    fn set_row_cursor(&mut self, row: usize, shown: bool);
    /// A row without a save shows a text.
    fn set_empty_row(&mut self, row: usize, text: &str, selected: bool);
    fn set_row(&mut self, row: usize, data: &Row, selected: bool);
    /// The window's lines, and whether it is shown.
    fn set_lines(&mut self, lines: &[&str]);
    fn set_first_line(&mut self, text: &str);
    fn set_window_shown(&mut self, shown: bool);
    /// The window's answers with the cursor on one; `None` hides them.
    fn set_answers(&mut self, answers: Option<(&str, &str, usize)>);
}

pub trait LoadHost: EventHost + TitleHost {
    fn load_game(&mut self) -> &mut LoadGame;
    fn load_view(&mut self) -> &mut dyn LoadView;
    /// The save file, if there is one.
    fn saves(&self) -> Option<Rc<SaveFile>>;
    /// Downloadable content `n` is installed.
    fn downloaded(&self, n: i32) -> bool;
    /// The text with a field's name.
    fn field_name(&self, field: i32) -> Option<String>;
    fn language(&self) -> usize;
    /// The game goes on from `slot` (the suspended one's place is emptied then).
    fn loaded(&mut self, slot: Slot, suspended: bool);
    /// Save the game in slot `i`; whether it was written.
    fn save_game(&mut self, i: usize) -> bool;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Step {
    #[default]
    First,
    Check,
    Headers,
    Select,
    Question,
    /// Saving: write, wait for a key, and go away in so many ticks.
    Write,
    SavedKey,
    Away(i32),
    /// Asked about the suspended game.
    Ask,
    /// Going on from it.
    GoOn,
    Open,
    Read,
    Close,
    AnyKey,
}

/// What the window says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Info {
    #[default]
    Nothing,
    Checking,
    Loaded,
    Writing,
    Saved,
    /// The names are in another language.
    Language,
}

/// What the list is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Select {
    #[default]
    Choosing,
    Chosen,
    Cancelled,
    Language,
    LanguageShown,
    /// Content is missing; the message.
    Missing(i32),
    MissingShown,
}

/// What is asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Asked {
    /// Load this one, or save over it.
    #[default]
    Slot,
    /// After an ending: save; leave without; really save over this one.
    Save,
    Leave,
    Over,
}

#[derive(Clone, Debug, Default)]
pub struct LoadGame {
    /// The screen saves the game instead; whether it did.
    saving: bool,
    pub saved: bool,
    /// Saving after an ending, which asks more.
    ending: bool,
    asked: Asked,
    /// The suspended game's screen, and where that game goes on once it is loaded.
    suspended: bool,
    place: Option<Place>,
    step: Step,
    info: Info,
    select: Select,
    headers: Vec<Option<Header>>,
    /// The rows are filled in: their first animations are over.
    drawn: bool,
    list_shown: bool,
    chosen: Option<i32>,
    marked: i32,
    top: i32,
    wait: i32,
    /// The question is asked, with the cursor on this answer.
    question: Option<usize>,
    /// A save was chosen: the game goes on from it. Otherwise back to the title.
    loaded: bool,
    back_to_title: bool,
}

/// The sequence's hooks.
pub fn hooks<C: LoadHost>() -> SequenceHooks<C> {
    SequenceHooks { start: Some(start::<C>), end: Some(end::<C>), check: Some(check::<C>) }
}

/// The hooks of the sequence going on from the suspended game.
pub fn suspended_hooks<C: LoadHost>() -> SequenceHooks<C> {
    SequenceHooks { start: Some(start_suspended::<C>), end: Some(end::<C>), check: Some(check::<C>) }
}

fn start<C: LoadHost>(ctx: &mut C, s: &mut Scheduler<C>, _back: bool, _data: Option<CallData>) -> i32 {
    begin(ctx, s, false)
}

fn start_suspended<C: LoadHost>(
    ctx: &mut C,
    s: &mut Scheduler<C>,
    _back: bool,
    _data: Option<CallData>,
) -> i32 {
    begin(ctx, s, true)
}

fn begin<C: LoadHost>(ctx: &mut C, s: &mut Scheduler<C>, suspended: bool) -> i32 {
    *ctx.load_game() = LoadGame { suspended, ..LoadGame::default() };
    s.start(PROCESS, PRIORITY, 0, 0, Some(ProcessFn(run::<C>)), None, None);
    ctx.fade().fade_in(0, 0, 0, FADE_IN);
    1
}

/// The hooks of saving after an ending.
pub fn ending_hooks<C: LoadHost>() -> SequenceHooks<C> {
    SequenceHooks { start: Some(start_ending::<C>), end: Some(end::<C>), check: Some(check::<C>) }
}

/// The hooks of the sequence other ones fall back to: after a while the title.
pub fn nowhere_hooks<C: LoadHost>() -> SequenceHooks<C> {
    SequenceHooks { start: Some(start_nowhere::<C>), end: Some(end_nowhere::<C>), check: None }
}

fn start_ending<C: LoadHost>(ctx: &mut C, s: &mut Scheduler<C>, _back: bool, _data: Option<CallData>) -> i32 {
    finish(ctx.global());
    begin(ctx, s, false);
    let l = ctx.load_game();
    (l.saving, l.ending) = (true, true);
    1
}

/// The game was finished: note which ending it was.
fn finish(g: &mut GlobalWork) {
    let ending = if g.flag(LAST_ENDING.0) {
        Some(LAST_ENDING.1 + i32::from(g.flag(OTHER_GUEST)))
    } else {
        ENDINGS_BY_STORY.iter().find(|e| g.flag(e.0)).map(|e| e.1)
    };
    if let Some(f) = ending {
        g.set_flag(f);
    }
    g.set_flag(ENDING_SEEN);
    (g.clears, g.cleared) = (g.clears + 1, true);
}

fn start_nowhere<C: LoadHost>(_: &mut C, s: &mut Scheduler<C>, _back: bool, _data: Option<CallData>) -> i32 {
    let wait: Box<i32> = Box::new(NOWHERE_WAIT);
    s.start(NOWHERE_PROCESS, NOWHERE_PRIORITY, 0, 0, Some(ProcessFn(wait_nowhere::<C>)), None, Some(wait));
    1
}

/// (Port design: the original's own way from here to the title could not be read.)
fn wait_nowhere<C: LoadHost>(_: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    let wait = s.data_mut(id)?.downcast_mut::<i32>()?;
    *wait -= 1;
    if *wait <= 0 {
        sequence::call(s, title::SEQUENCE, None, 0, false);
        s.request_end(id);
    }
    None
}

fn end_nowhere<C: LoadHost>(ctx: &mut C, s: &mut Scheduler<C>) -> i32 {
    s.kill_by_name(ctx, NOWHERE_PROCESS, 1);
    0
}

/// Open the screen over what is running, to save the game.
pub fn open_to_save<C: LoadHost>(ctx: &mut C, s: &mut Scheduler<C>) {
    begin(ctx, s, false);
    ctx.load_game().saving = true;
}

/// Whether the screen is open.
pub fn is_open<C>(s: &Scheduler<C>) -> bool {
    s.find_by_name(PROCESS).is_some()
}

/// Put the screen away at once.
pub fn close<C: LoadHost>(ctx: &mut C, s: &mut Scheduler<C>) {
    s.kill_by_name(ctx, PROCESS, 1);
    leave(ctx);
}

fn check<C: LoadHost>(_: &mut C, s: &mut Scheduler<C>) -> i32 {
    i32::from(s.find_by_name(PROCESS).is_none())
}

/// Leaving: on to the game, unless back to the title.
fn end<C: LoadHost>(ctx: &mut C, s: &mut Scheduler<C>) -> i32 {
    s.kill_by_name(ctx, PROCESS, 1);
    let l = ctx.load_game();
    if l.back_to_title || !l.loaded {
        return 0;
    }
    if l.chosen_header().is_some_and(|h| h.cleared) {
        // Over again: with downloadable stories the title asks which, else the difficulty is next.
        let (to, mode) = if ctx.dlc2_installed() || ctx.dlc9_installed() {
            (title::SEQUENCE, TITLE_STORIES)
        } else {
            (mode_select::SEQUENCE, OVER_AGAIN)
        };
        sequence::call(s, to, Some(Rc::new(mode) as CallData), 4, false);
        return 0;
    }
    ctx.global().set_flag(FLAG_LOADED);
    // Going on from a save starts the walk toward an encounter over (the saved counts are not used).
    crate::encounter::reset(ctx.global());
    if ctx.load_game().suspended {
        if let Some(place) = ctx.load_game().place.take() {
            field::call_place(ctx, s, &place);
        }
        return 0;
    }
    let slot = ctx.load_game().chosen.and_then(|c| ctx.saves()?.slot(c as usize).map(|s| s.terminal()));
    if let Some((small, terminal)) = slot {
        field::call_terminal(ctx, s, small, terminal);
    }
    0
}

/// Set when a game was loaded.
const FLAG_LOADED: i32 = 0xC0F;

impl LoadGame {
    fn rows(&self) -> i32 {
        if self.suspended { 1 } else { SLOTS as i32 }
    }

    fn header(&self, row: i32) -> Option<&Header> {
        self.headers.get(usize::try_from(row).ok()?)?.as_ref().filter(|h| h.play_time > 0)
    }

    fn chosen_header(&self) -> Option<&Header> {
        self.header(self.chosen?)
    }

    /// The list starts at the newest save.
    fn newest(&self) -> i32 {
        let mut best = (0, 0);
        for (i, h) in self.headers.iter().enumerate() {
            if let Some(h) = h
                && h.play_time > 0
                && best.0 <= h.time
            {
                best = (h.time, i as i32);
            }
        }
        best.1
    }

    /// Keep the chosen row in sight.
    fn follow(&mut self) {
        let chosen = self.chosen.unwrap_or(0);
        if chosen < self.top {
            self.top = chosen;
        } else if chosen > self.top + ROWS - 1 {
            self.top = chosen - (ROWS - 1);
        }
    }

    fn page_up(&mut self, chosen: i32) -> i32 {
        if (1..ROWS).contains(&self.top) {
            let to = (chosen - self.top).max(0);
            self.top = 0;
            return to;
        }
        self.top = (self.top - ROWS).max(0);
        (chosen - ROWS).max(0)
    }

    fn page_down(&mut self, chosen: i32) -> i32 {
        let last = SLOTS as i32 - 1;
        if self.top > LAST_TOP - ROWS && self.top < LAST_TOP {
            let to = (chosen + (LAST_TOP - self.top)).min(last);
            self.top = LAST_TOP;
            return to;
        }
        self.top = (self.top + ROWS).min(LAST_TOP);
        (chosen + ROWS).min(last)
    }
}

fn run<C: LoadHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    draw(ctx);
    match ctx.load_game().step {
        Step::First => {
            first(ctx);
            if ctx.load_game().ending {
                ask(ctx, Asked::Save, 0);
            }
        }
        Step::Check => ctx.load_game().step = Step::Headers,
        Step::Headers => read_header(ctx),
        Step::Select => choose(ctx, s),
        Step::Question => answer(ctx, s),
        Step::Ask => answer_suspended(ctx),
        Step::GoOn => ctx.load_game().step = Step::Open,
        Step::Open => {
            let l = ctx.load_game();
            let (chosen, suspended) = (l.chosen.unwrap_or(0) as usize, l.suspended);
            let slot = ctx
                .saves()
                .and_then(|f| if suspended { f.suspended().cloned() } else { f.slot(chosen).cloned() });
            if suspended {
                ctx.load_game().place = ctx.saves().map(|f| f.suspended_at.clone());
            }
            if let Some(slot) = slot {
                slot.restore(ctx.global());
                ctx.loaded(slot, suspended);
            }
            ctx.load_game().step = Step::Read;
        }
        Step::Write => {
            let i = ctx.load_game().chosen.unwrap_or(0) as usize;
            if ctx.save_game(i) {
                let l = ctx.load_game();
                (l.info, l.saved, l.step) = (Info::Saved, true, Step::SavedKey);
                let header = ctx.saves().and_then(|f| f.slot(i).map(|s| s.header.clone()));
                if let Some(h) = ctx.load_game().headers.get_mut(i) {
                    *h = header;
                }
            } else {
                // (Port design: the original tells of the error.)
                ctx.play_se(SE_NO);
                open_list(ctx);
            }
        }
        Step::SavedKey => {
            if ctx.pad_trigger(PAD_OK) || ctx.pad_trigger(PAD_CANCEL) {
                fade_away(ctx);
            }
        }
        Step::Away(n) => {
            if n > 0 {
                ctx.load_game().step = Step::Away(n - 1);
            } else {
                leave(ctx);
                s.request_end(id);
                return None;
            }
        }
        Step::Read => ctx.load_game().step = Step::Close,
        Step::Close => {
            let l = ctx.load_game();
            (l.info, l.step) = (Info::Loaded, Step::AnyKey);
        }
        Step::AnyKey => {
            if ctx.load_game().suspended || ctx.pad_trigger(PAD_OK) || ctx.pad_trigger(PAD_CANCEL) {
                let l = ctx.load_game();
                (l.info, l.drawn, l.loaded) = (Info::Nothing, false, true);
                s.request_end(id);
            }
        }
    }
    if ctx.load_game().back_to_title {
        s.request_end(id);
    }
    if ctx.load_game().back_to_title || ctx.load_game().loaded {
        leave(ctx);
    }
    None
}

/// The save screen goes dark and away.
fn fade_away<C: LoadHost>(ctx: &mut C) {
    ctx.fade().fade_out(0, 0, 0, SAVE_FADE);
    let l = ctx.load_game();
    (l.info, l.step) = (Info::Nothing, Step::Away(SAVE_WAIT));
}

/// The screen goes away.
fn leave<C: LoadHost>(ctx: &mut C) {
    ctx.guide(GuideOp::Off);
    ctx.notice(NoticeOp::End);
    ctx.load_view().unload();
    for (_, name) in TABLES {
        ctx.remove_messages(name);
    }
    if ctx.load_game().loaded {
        ctx.fade().fade_out(0, 0, 0, 0);
    }
}

fn first<C: LoadHost>(ctx: &mut C) {
    for (key, name) in TABLES {
        ctx.load_messages(key, name);
    }
    let suspended = ctx.load_game().suspended;
    ctx.notice(NoticeOp::Open(if suspended { NoticeFile::Continue } else { NoticeFile::Load }));
    ctx.load_view().load(suspended);
    let l = ctx.load_game();
    (l.info, l.step) = (Info::Checking, Step::Check);
    let name = if suspended { "CNT01" } else { "SAV01" };
    ctx.guide(GuideOp::Show { name, context: 0 });
}

/// Ask, with the cursor on answer `cursor`; the questions about the ending hide the list.
fn ask<C: LoadHost>(ctx: &mut C, asked: Asked, cursor: usize) {
    if matches!(asked, Asked::Save | Asked::Leave) {
        ctx.load_view().set_list_shown(false);
    }
    let l = ctx.load_game();
    (l.info, l.asked, l.question, l.step) = (Info::Nothing, asked, Some(cursor), Step::Question);
}

/// One slot a tick.
fn read_header<C: LoadHost>(ctx: &mut C) {
    let file = ctx.saves();
    let l = ctx.load_game();
    let (i, suspended) = (l.headers.len(), l.suspended);
    let slot = |f: &SaveFile| if suspended { f.suspended().cloned() } else { f.slot(i).cloned() };
    l.headers.push(file.and_then(|f| slot(&f)).map(|s| s.header));
    if l.headers.len() as i32 == l.rows() {
        open_list(ctx);
    }
}

/// Choose from the list.
fn open_list<C: LoadHost>(ctx: &mut C) {
    if !ctx.load_game().suspended {
        let id = if ctx.load_game().saving { SELECT_TO_SAVE } else { SELECT_TO_LOAD };
        let title = color_tag(&ctx.localize(id), 0);
        ctx.load_view().set_title(&title);
    }
    let l = ctx.load_game();
    (l.info, l.select, l.drawn, l.step) = (Info::Nothing, Select::Choosing, false, Step::Select);
    if l.suspended {
        l.chosen = Some(0);
    } else if l.chosen.is_none() {
        l.chosen = Some(l.newest());
        l.follow();
    }
    if !l.list_shown {
        l.list_shown = true;
        let mut animations = vec![0; l.rows() as usize];
        for (i, a) in animations.iter_mut().enumerate() {
            let place = i as i32 - l.top;
            *a = match l.header(i as i32) {
                None => ROW_EMPTY,
                Some(_) if (0..ROWS).contains(&place) => place,
                Some(_) => 0,
            };
        }
        ctx.load_view().show_list(&animations);
    }
    ctx.load_view().set_list_shown(true);
    let top = ctx.load_game().top;
    ctx.load_view().scroll_to(top);
}

fn choose<C: LoadHost>(ctx: &mut C, s: &mut Scheduler<C>) {
    let l = ctx.load_game();
    l.wait = (l.wait - 1).max(0);
    if l.select == Select::Choosing && l.wait == 0 && l.drawn {
        if !ctx.load_game().suspended {
            move_cursor(ctx);
        }
        if ctx.pad_trigger(PAD_OK) {
            let select = chosen(ctx);
            ctx.load_game().select = select;
        }
        if ctx.pad_trigger(PAD_CANCEL) {
            ctx.load_game().select = Select::Cancelled;
        }
    }
    match ctx.load_game().select {
        Select::Choosing => {}
        Select::Chosen => {
            ctx.load_game().info = Info::Nothing;
            if ctx.load_game().suspended {
                ctx.play_se(SE_OK);
                ctx.notice(NoticeOp::Ask(ASK_MESSAGE, ASK_SELECTION, SE_LOAD));
                ctx.load_game().step = Step::Ask;
                return;
            }
            if ctx.load_game().saving && ctx.load_game().chosen_header().is_none() {
                ctx.play_se(SE_OK);
                let l = ctx.load_game();
                (l.info, l.step) = (Info::Writing, Step::Write);
                return;
            }
            if ctx.load_game().chosen_header().is_none() {
                ctx.play_se(SE_NO);
                return open_list(ctx);
            }
            ctx.play_se(SE_OK);
            ask(ctx, Asked::Slot, 1);
        }
        Select::Cancelled => {
            ctx.play_se(SE_CANCEL);
            if ctx.load_game().ending {
                return ask(ctx, Asked::Leave, 1);
            }
            if ctx.load_game().saving {
                return fade_away(ctx);
            }
            ctx.load_game().back_to_title = true;
            sequence::call(s, title::SEQUENCE, Some(Rc::new(TITLE_MENU) as CallData), 4, false);
        }
        Select::LanguageShown => {
            if ctx.pad_trigger(PAD_OK) {
                let l = ctx.load_game();
                (l.info, l.select) = (Info::Nothing, Select::Chosen);
                ctx.load_view().set_lines(&[]);
                ctx.load_view().set_window_shown(false);
            }
        }
        Select::Missing(message) => {
            ctx.notice(NoticeOp::Start(message));
            ctx.load_game().select = Select::MissingShown;
        }
        Select::MissingShown => {
            if ctx.notice(NoticeOp::Update).is_some() {
                ctx.notice(NoticeOp::Close);
                ctx.load_game().select = Select::Choosing;
            }
        }
        Select::Language => {
            let l = ctx.load_game();
            (l.info, l.select) = (Info::Language, Select::LanguageShown);
        }
    }
}

fn move_cursor<C: LoadHost>(ctx: &mut C) {
    let mut chosen = ctx.load_game().chosen.unwrap_or(0);
    for (button, by) in [(PAD_UP, -1), (PAD_DOWN, 1)] {
        if ctx.pad_repeat(button) {
            ctx.play_se(SE_CURSOR);
            chosen += by;
        }
    }
    if chosen != 0 && ctx.pad_repeat(PAD_PAGE_UP) {
        ctx.play_se(SE_CURSOR);
        chosen = ctx.load_game().page_up(chosen);
    }
    if chosen != SLOTS as i32 - 1 && ctx.pad_repeat(PAD_PAGE_DOWN) {
        ctx.play_se(SE_CURSOR);
        chosen = ctx.load_game().page_down(chosen);
    }
    let l = ctx.load_game();
    l.chosen = Some(chosen.rem_euclid(SLOTS as i32));
    l.follow();
}

/// What choosing the row leads to.
fn chosen<C: LoadHost>(ctx: &mut C) -> Select {
    if ctx.load_game().saving {
        return Select::Chosen;
    }
    if let Some(message) = missing_content(ctx) {
        return Select::Missing(message);
    }
    let language = ctx.language();
    let other = ctx.load_game().chosen_header().is_some_and(|h| {
        let western = |l: usize| (1..=5).contains(&l);
        let saved = usize::try_from(h.name_language).unwrap_or(usize::MAX);
        saved != language && !(western(saved) && western(language))
    });
    if other { Select::Language } else { Select::Chosen }
}

/// The message about downloadable content the chosen save needs.
fn missing_content<C: LoadHost>(ctx: &mut C) -> Option<i32> {
    let h = ctx.load_game().chosen_header()?.clone();
    let suspended = ctx.load_game().suspended;
    let korean = ctx.language() as i32 == title::LANGUAGE_ID_KOREAN;
    let at = ctx.saves().map_or(0, |f| f.suspended_at.field);
    let labyrinth = match h.small_terminal {
        _ if suspended => LABYRINTH_FIELDS.contains(&at),
        false => matches!(h.terminal, 0x20 | 0x21),
        true => matches!(h.terminal, 0x3E | 0x3F),
    };
    let missing = |n: i32| !ctx.downloaded(n);
    let checks = [
        (h.difficulty == 0 && missing(1), NO_EASIEST),
        (h.story == 1 && missing(2), NO_CHRONICLE),
        (h.story == 2 && korean, NOT_KOREAN),
        (h.story == 2 && missing(9), NO_MANIAX),
        (labyrinth && missing(10), NO_LABYRINTH),
    ];
    checks.into_iter().find(|c| c.0).map(|c| c.1)
}

/// Whether to go on from the suspended game.
fn answer_suspended<C: LoadHost>(ctx: &mut C) {
    let Some(answer) = ctx.notice(NoticeOp::Update) else { return };
    ctx.notice(NoticeOp::Close);
    if answer == 0 {
        ctx.fade().fade_out(0, 0, 0, ASK_FADE);
        ctx.load_game().step = Step::GoOn;
    } else {
        open_list(ctx);
    }
}

fn answer<C: LoadHost>(ctx: &mut C, s: &mut Scheduler<C>) {
    let Some(cursor) = ctx.load_game().question else { return };
    // Later buttons are looked at only when the earlier ones are not pressed.
    let to = if ctx.pad_trigger(PAD_DOWN) {
        1
    } else if ctx.pad_trigger(PAD_UP) {
        0
    } else if ctx.pad_trigger(PAD_OK) {
        let l = ctx.load_game();
        // After an ending, only saving over a slot for good sounds like it.
        let goes_on = l.asked == Asked::Over || (l.asked == Asked::Slot && !l.ending);
        ctx.play_se(if cursor == 0 && goes_on { SE_LOAD } else { SE_OK });
        return answered(ctx, s, cursor == 0);
    } else if ctx.pad_trigger(PAD_CANCEL) {
        ctx.play_se(SE_CANCEL);
        return answered(ctx, s, false);
    } else {
        return;
    };
    if cursor != to {
        ctx.play_se(SE_CURSOR);
    }
    ctx.load_game().question = Some(to);
}

fn answered<C: LoadHost>(ctx: &mut C, s: &mut Scheduler<C>, yes: bool) {
    let l = ctx.load_game();
    l.question = None;
    match (l.asked, yes) {
        (Asked::Save, true) => {
            l.headers.clear();
            (l.chosen, l.top) = (None, 0);
            (l.info, l.step) = (Info::Checking, Step::Check);
            return;
        }
        (Asked::Save, false) => return ask(ctx, Asked::Leave, 1),
        (Asked::Leave, false) => return ask(ctx, Asked::Save, 0),
        (Asked::Leave, true) => {
            l.back_to_title = true;
            return sequence::call(s, title::SEQUENCE, Some(Rc::new(0) as CallData), 4, false);
        }
        (Asked::Slot, true) if l.ending => return ask(ctx, Asked::Over, 1),
        _ => {}
    }
    if yes && l.saving {
        (l.info, l.step) = (Info::Writing, Step::Write);
    } else if yes {
        l.step = Step::Open;
    } else {
        l.wait = SELECT_WAIT;
        open_list(ctx);
    }
}

fn draw<C: LoadHost>(ctx: &mut C) {
    let l = ctx.load_game();
    if !l.drawn && l.list_shown {
        let last = (l.top + ROWS).min(l.rows()) as usize - 1;
        if ctx.load_view().row_ready(last) {
            ctx.load_game().drawn = true;
        }
    }
    if ctx.load_game().drawn {
        draw_rows(ctx);
    }
    let info = draw_info(ctx);
    let question = draw_question(ctx);
    if !info && !question && ctx.load_game().step != Step::First {
        ctx.load_view().set_window_shown(false);
    }
}

fn draw_rows<C: LoadHost>(ctx: &mut C) {
    let l = ctx.load_game();
    let (marked, chosen, top) = (l.marked, l.chosen.unwrap_or(0), l.top);
    if marked != chosen {
        l.marked = chosen;
        ctx.load_view().set_row_cursor(marked as usize, false);
        ctx.load_view().scroll_to(top);
    }
    let rows = ctx.load_game().rows();
    for i in top..(top + ROWS).min(rows) {
        let selected = i == chosen;
        let row = i as usize;
        let header = ctx.load_game().header(i).cloned();
        if header.is_some() {
            ctx.load_view().set_row_animation(row, if selected { ROW_ON } else { ROW_OFF });
        }
        ctx.load_view().set_row_cursor(row, selected);
        match header {
            None => {
                let text = color_tag(&ctx.localize("MC_NDFILE"), usize::from(selected));
                ctx.load_view().set_empty_row(row, &text, selected);
            }
            Some(h) => {
                let data = row_data(ctx, &h, selected);
                ctx.load_view().set_row(row, &data, selected);
            }
        }
    }
}

/// Where the suspended game is, on its screen; not for the place named like the terminal.
fn suspended_place<C: LoadHost>(ctx: &mut C) -> Option<String> {
    if !ctx.load_game().suspended {
        return None;
    }
    let saves = ctx.saves()?;
    let at = &saves.suspended_at;
    if (at.field, at.name) == AT_TERMINAL {
        return None;
    }
    let field =
        ctx.field_name(at.field).filter(|n| !n.is_empty()).map_or_else(String::new, |n| ctx.localize(&n));
    let area = match at.name {
        1.. => ctx.localize(&format!("AREA{:02}_L{:04}", at.field, at.name)),
        _ => String::new(),
    };
    if area.is_empty() || area == field {
        return Some(field);
    }
    Some(format!("{field}{}{area}", ctx.localize(MIDDLE_MARK)))
}

fn row_data<C: LoadHost>(ctx: &mut C, h: &Header, selected: bool) -> Row {
    let at = suspended_place(ctx);
    let text = |id: &str| color_tag(&ctx.localize(id), usize::from(selected));
    let time = h.play_time.min(LONGEST);
    let laps = h.clears.max(-1) + 1;
    let place = if h.small_terminal { "SMLNM" } else { "NMLNM" };
    let difficulty = usize::try_from(h.difficulty).ok().and_then(|d| DIFFICULTIES.get(d));
    let name = match h.cleared {
        true => Some(text("MC_NEWGAME")),
        false if h.name_length != 0 => Some(color_tag(&h.name, usize::from(selected))),
        false => None,
    };
    Row {
        place: match at {
            _ if h.cleared => String::new(),
            Some(name) => color_tag(&name, usize::from(selected)),
            None => text(&format!("{place}_L{:04}", h.terminal)),
        },
        level: (!h.cleared).then(|| (h.level & 0xFF).min(HIGHEST_LEVEL)),
        hours: time / HOUR,
        minutes: time % HOUR / MINUTE,
        difficulty: match difficulty {
            Some(d) if !h.cleared => text(d),
            _ => String::new(),
        },
        name,
        story: h.story,
        endings: h.endings,
        laps: (laps >= 2).then(|| laps.min(MOST_LAPS)),
    }
}

fn draw_info<C: LoadHost>(ctx: &mut C) -> bool {
    let info = ctx.load_game().info;
    let (line, id) = match info {
        Info::Nothing => return false,
        // The suspended game's screen tells nothing else.
        i if ctx.load_game().suspended && i != Info::Language => return false,
        Info::Checking => (0, "MC_MSGNOWCHECKING"),
        Info::Loaded => (0, "MC_MSGLOADDONE"),
        Info::Writing => (0, "MC_MSGWRITING"),
        Info::Saved => (0, "MC_MSGSAVEDONE"),
        Info::Language => (1, "MC_MSGLANGUAGE"),
    };
    let text = color_tag(&ctx.localize(id), 0);
    let lines = if line == 0 { [text.as_str(), ""] } else { ["", text.as_str()] };
    ctx.load_view().set_lines(&lines);
    ctx.load_view().set_window_shown(true);
    true
}

fn draw_question<C: LoadHost>(ctx: &mut C) -> bool {
    let Some(cursor) = ctx.load_game().question else {
        if ctx.load_game().step != Step::First {
            ctx.load_view().set_answers(None);
        }
        return false;
    };
    let number = ctx.load_game().chosen.unwrap_or(0) + 1;
    let western = (1..=5).contains(&ctx.language());
    let l = ctx.load_game();
    let asked = match l.asked {
        Asked::Slot if l.saving => "MC_MSGQUERYOVERWRITE",
        Asked::Slot => "MC_MSGQUERYLOADFILE",
        Asked::Save => "MC_MSGENDING",
        Asked::Leave => "MC_MSGENDINGEXIT",
        Asked::Over => "MC_MSGENDINGQUERYOVERWRITE",
    };
    let text = ctx.localize(asked);
    let text = color_tag(&text.replacen("<V 0>", &digits(number, western), 1), 0);
    let (yes, no) = (ctx.localize("MC_MSGYES"), ctx.localize("MC_MSGNO"));
    ctx.load_view().set_first_line(&text);
    ctx.load_view().set_answers(Some((&yes, &no, cursor)));
    ctx.load_view().set_window_shown(true);
    true
}

/// A slot's number, in wide digits but for western languages.
fn digits(n: i32, western: bool) -> String {
    let s = n.to_string();
    if western {
        s
    } else {
        s.chars().filter_map(|c| char::from_u32(c as u32 - '0' as u32 + 0xFF10)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(times: &[i64]) -> LoadGame {
        let header = |&time: &i64| Some(Header { play_time: i32::from(time > 0), time, ..Header::default() });
        LoadGame { headers: times.iter().map(header).collect(), ..LoadGame::default() }
    }

    #[test]
    fn a_finished_game_notes_its_ending() {
        let mut g = GlobalWork::default();
        for f in [0x91, 0x92] {
            g.set_flag(f);
        }
        finish(&mut g);
        assert!(g.flag(0x8A1) && !g.flag(0x8A3) && g.flag(ENDING_SEEN));
        assert_eq!((g.clears, g.cleared), (1, true));
        g.set_flag(LAST_ENDING.0);
        g.set_flag(OTHER_GUEST);
        finish(&mut g);
        assert!(g.flag(0x8A7) && !g.flag(0x8A6));
        assert_eq!(g.clears, 2);
    }

    #[test]
    fn starts_at_the_newest_save() {
        let mut l = list(&[5, 0, 9, 9, 3]);
        assert_eq!(l.newest(), 3);
        assert_eq!(list(&[0, 0]).newest(), 0);
        l.chosen = Some(11);
        l.follow();
        assert_eq!(l.top, 8);
        l.chosen = Some(2);
        l.follow();
        assert_eq!(l.top, 2);
    }

    #[test]
    fn pages_through_the_list() {
        let mut l = LoadGame { top: 2, ..LoadGame::default() };
        assert_eq!((l.page_up(4), l.top), (2, 0));
        assert_eq!((l.page_up(2), l.top), (0, 0));
        assert_eq!((l.page_down(1), l.top), (5, 4));
        l.top = 14;
        assert_eq!((l.page_down(15), l.top), (17, 16));
        assert_eq!((l.page_down(17), l.top), (19, 16));
        assert_eq!((l.page_up(19), l.top), (15, 12));
    }

    #[test]
    fn slot_numbers() {
        assert_eq!(digits(12, true), "12");
        assert_eq!(digits(12, false), "１２");
    }
}
