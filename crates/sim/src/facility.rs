//! What the places with someone to talk to share: the event they stand in, what they say, and their screens.

use std::rc::Rc;

use crate::battle_panel::Gauge;
use crate::camp::{CHOSEN, PLAIN, REFUSED, Row};
use crate::event::{self, EventHost};
use crate::field;
use crate::fusion::Way;
use crate::guide::StepHint;
use crate::input::Check;
use crate::process::{ProcessId, Scheduler};
use crate::script::Script;
use crate::script_process;
use crate::terminal::Facility;

const SCRIPT_PRIORITY: u32 = 2000;
/// Signals: what is said was said, the event is ready (or over), and an answer was no.
pub const SAID: usize = 0;
pub const READY: usize = 1;
pub const NO: usize = 2;
/// Values: the menu goes on, and whether someone is talked to.
const GOES_ON: usize = 1;
pub const TALK: usize = 2;
/// Ticks until the menu answers.
const ANSWERS_AFTER: i32 = 5;

const SE_CURSOR: &str = "COMSE_SE00";
const SE_NUMBER: &str = "COMSE_SE15";
const SE_OK: &str = "COMSE_SE08";
const SE_CANCEL: &str = "COMSE_SE0A";
const SE_REFUSED: &str = "COMSE_SE0D";
pub const SE_PAY: &str = "COMSE_SE05";

/// Where the guest came from: the field, the area, and the facility's kind and number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Visit {
    pub field: i32,
    pub area: i32,
    pub kind: i16,
    pub number: i16,
}

/// A place as it is set up.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub event: i32,
    pub bundle: &'static str,
    pub music: &'static str,
}

/// What opens the place, lets it speak and closes it.
#[derive(Clone, Debug, Default)]
pub struct Keeper {
    script: Option<Rc<Script>>,
    saying: Option<ProcessId>,
    started: bool,
    waited: i32,
    leaving: bool,
    hint: StepHint,
}

/// A row of the fountain's list.
#[derive(Clone, Debug, PartialEq)]
pub struct Patient {
    pub name: String,
    pub color: u8,
    pub life: Gauge,
    pub magic: Gauge,
    /// The most life and magic.
    pub most: [i32; 2],
    pub sign: i32,
    pub fallen: bool,
}

/// A row of a shop's list; no price for what is not bought.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Goods {
    pub name: String,
    pub color: u8,
    pub price: Option<i32>,
}

/// A row of what gems are traded for; a demon's level, and whether it is above its kind's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub name: String,
    pub color: u8,
    pub level: Option<(i32, bool)>,
}

/// A gem an offer takes, how many, and how many there are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gem {
    pub name: String,
    pub takes: i32,
    pub held: i32,
}

/// A demon named in a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub race: String,
    pub name: String,
    pub level: i32,
    pub color: u8,
}

/// A row of the cathedral's lists: how it goes with each of the others (none: itself), or with the ones chosen and
/// what they give.
#[derive(Clone, Debug, PartialEq)]
pub struct FusionRow {
    pub unit: Named,
    pub ways: Vec<Option<Way>>,
    pub result: Option<Named>,
}

/// The cathedral's list, with the hero, the demons chosen, and what its signs mean while that is asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Chamber {
    pub rows: Vec<FusionRow>,
    pub results: bool,
    pub hero: (String, i32),
    pub picked: [Option<Named>; 2],
    /// How far the first of them is from being there.
    pub fading: i32,
    pub legend: Option<[String; 4]>,
}

/// A row of the compendium's lists; whether a group of its order begins there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookRow {
    pub unit: Named,
    /// The most life and magic.
    pub most: [i32; 2],
    pub price: i32,
    pub begins: bool,
}

/// The units to register, or the registered demons: how complete they are in percent, and the names of their orders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Records {
    pub rows: Vec<BookRow>,
    pub registering: bool,
    pub ratio: i32,
    pub sorts: [String; 2],
    pub by_level: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Rows {
    Records(Records),
    Fusion(Box<Chamber>),
    Patients(Vec<Patient>),
    /// An item is told about, with how many are there already.
    Offers {
        rows: Vec<Offer>,
        help: Option<(Vec<String>, i32)>,
        gems: Vec<Gem>,
    },
    Goods {
        rows: Vec<Goods>,
        selling: bool,
        help: Vec<String>,
        /// How many are there already; none for some.
        held: Option<i32>,
        /// How many are chosen, and whether it could be more and fewer.
        count: Option<(i32, [bool; 2])>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct List {
    pub title: String,
    /// None: only the title.
    pub rows: Option<Rows>,
    /// The row of the window chosen, and whether the cursor shows there.
    pub row: usize,
    pub cursor: bool,
    /// There is more above and below.
    pub more: [bool; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceKind {
    Fountain,
    Shop,
    Trade,
    Cathedral,
}

/// The screen as it is one tick.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaceScreen {
    pub kind: PlaceKind,
    pub entries: Option<(Vec<Row>, Option<usize>)>,
    pub list: Option<List>,
    pub macca: i32,
    pub fee: i32,
    pub fee_shown: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Ok,
    Cancel,
    /// Up and down.
    Row(i32),
    /// Ten less and more.
    Ten(i32),
}

/// The key pressed; `tens` asks for those of ten too.
pub fn key<C: EventHost>(ctx: &C, tens: bool) -> Option<Key> {
    let pad = |b, context, check| ctx.name_pad(b, context, check);
    if pad(1, 0, Check::Trigger) {
        Some(Key::Ok)
    } else if pad(3, 0, Check::Trigger) {
        Some(Key::Cancel)
    } else if pad(6, 0, Check::Repeat) {
        Some(Key::Row(-1))
    } else if pad(7, 0, Check::Repeat) {
        Some(Key::Row(1))
    } else if tens && pad(10, 1, Check::Repeat) {
        Some(Key::Ten(1))
    } else if tens && pad(8, 1, Check::Repeat) {
        Some(Key::Ten(-1))
    } else {
        None
    }
}

pub fn held<C: EventHost>(ctx: &C) -> bool {
    ctx.name_pad(6, 0, Check::Press) || ctx.name_pad(7, 0, Check::Press)
}

#[derive(Clone, Copy, Debug)]
pub enum Se {
    Cursor,
    Number,
    Ok,
    Cancel,
    Refused,
}

pub fn se<C: EventHost>(ctx: &mut C, se: Se) {
    let name = match se {
        Se::Cursor => SE_CURSOR,
        Se::Number => SE_NUMBER,
        Se::Ok => SE_OK,
        Se::Cancel => SE_CANCEL,
        Se::Refused => SE_REFUSED,
    };
    se_named(ctx, name);
}

pub fn se_named<C: EventHost>(ctx: &mut C, name: &str) {
    let (sounds, backend) = ctx.sounds();
    sounds.play_effect_named(backend, name);
}

/// The colour of a row: one refused is grey, the chosen one lit.
pub fn color(chosen: bool, refused: bool) -> u8 {
    match (chosen, refused) {
        (_, true) => REFUSED,
        (true, _) => CHOSEN,
        _ => PLAIN,
    }
}

/// The entries of a menu.
pub fn entries<C: EventHost>(ctx: &C, ids: &[String], at: usize) -> Vec<Row> {
    let row = |(i, id): (usize, &String)| Row {
        text: ctx.localized(id),
        color: color(i == at, false),
        number: None,
    };
    ids.iter().enumerate().map(row).collect()
}

/// The help of an item, by lines.
pub fn item_help<C: EventHost>(ctx: &C, item: u16) -> Vec<String> {
    let help = ctx.localized(&format!("<DATITEMHELP_L{item:04}>"));
    help.split("<AF_DEL>").next().unwrap_or_default().split('\n').map(str::to_string).collect()
}

/// Set up a place: its files, and what its scripts are told.
pub fn enter<C: EventHost>(ctx: &mut C, place: &Place, visit: Visit) {
    ctx.scene().remove_sky_filter();
    ctx.load_event_bundle(place.bundle);
    ctx.load_more_text("common", "FACILITY");
    let mut f = Facility::visited(visit);
    f.values[GOES_ON] = 1;
    ctx.field().facility = f;
}

/// Leave a place for the door it was entered by.
pub fn leave<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, place: &Place, process: &str) -> i32 {
    s.kill_by_name(ctx, process, 1);
    let (sounds, backend) = ctx.sounds();
    let n = sounds.music_number(place.music);
    sounds.fade_out_music_number(backend, n);
    event::stop(ctx, s);
    ctx.field_view().show_place(None);
    let visit = ctx.field().facility.visit;
    ctx.field().facility = Facility::default();
    ctx.with_messages(|m, env| m.put_away(env.view));
    if crate::sequence::next_sequence(s) <= 0 && !field::goes_on(ctx, s) {
        field::call_visited(ctx, s, visit);
    }
    0
}

impl Keeper {
    /// The button hint of the step the visit is at (none: it goes).
    pub fn hint<C: EventHost>(&mut self, ctx: &mut C, name: Option<&'static str>) {
        if let Some(op) = self.hint.step(name) {
            ctx.guide(op);
        }
    }

    pub fn new<C: EventHost>(ctx: &mut C, bundle: &str, path: &str) -> Self {
        let script = ctx.event_file(bundle, path).map(|d| Script::parse(&d));
        let script = match script {
            Some(Ok(s)) => Some(Rc::new(s)),
            Some(Err(e)) => {
                log::error!("{path}: {e}");
                None
            }
            None => None,
        };
        Self { script, ..Self::default() }
    }

    /// Say something: a procedure of the place's script (none: end what is said).
    pub fn say<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>, procedure: Option<usize>) {
        if let Some(id) = self.saying.take().filter(|&id| s.exists(id)) {
            s.kill(ctx, id, 0);
        }
        if let Some((n, script)) = procedure.zip(self.script.clone()) {
            ctx.field().facility.signals[SAID] = false;
            self.saying = script_process::start(ctx, s, SCRIPT_PRIORITY, script, n, 0);
        }
    }

    /// Set a variable of what is being said.
    pub fn tell<C: EventHost>(&self, ctx: &mut C, s: &mut Scheduler<C>, n: i32, text: String) {
        if let Some(id) = self.saying {
            script_process::set_variable(ctx, s, id, n, text);
        }
    }

    pub fn started(&self) -> bool {
        self.started
    }

    /// Whether it is still being said.
    pub fn speaks<C>(&self, s: &Scheduler<C>) -> bool {
        self.saying.is_some_and(|id| s.exists(id))
    }

    /// Whether the menu runs this tick; the first tick begins the event and the music.
    pub fn open<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>, place: &Place) -> bool {
        if !self.started {
            self.started = true;
            event::start_event(ctx, s, place.event);
            let (sounds, backend) = ctx.sounds();
            sounds.load_effects(place.bundle);
            sounds.play_music_named(backend, place.music);
            return false;
        }
        if !ctx.field().facility.signals[READY] || self.leaving {
            return false;
        }
        self.waited += 1;
        self.waited >= ANSWERS_AFTER
    }

    /// The last words were said: the event is to end.
    pub fn close<C: EventHost>(&mut self, ctx: &mut C) {
        let f = &mut ctx.field().facility;
        (f.signals[READY], f.values[GOES_ON]) = (false, 0);
        self.leaving = true;
    }

    /// Whether the event has ended.
    pub fn closed<C: EventHost>(&self, ctx: &mut C) -> bool {
        self.leaving && ctx.field().facility.signals[READY]
    }

    /// The menu is there to be seen.
    pub fn shows<C: EventHost>(&self, ctx: &mut C) -> bool {
        self.started && !self.leaving && ctx.field().facility.signals[READY]
    }
}
