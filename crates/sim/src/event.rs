//! The event sequence: loading an event's script and text, then running its script.

use std::rc::Rc;

use crate::config::ConfigHost;
use crate::field;
use crate::global::GlobalWork;
use crate::process::{ProcessFn, ProcessId, Scheduler};
use crate::scene;
use crate::script::Script;
use crate::script_process::{self, EVENT_SCRIPT_PRIORITY, ScriptProcessHost};
use crate::sequence::{CallData, SequenceHooks};
use crate::sound_packs;

/// Sequence number of events.
pub const SEQUENCE: i32 = 8;
/// Priority of the event loader.
const LOADER_PRIORITY: u32 = 0x3EB;
/// Events without a text table.
const NO_TEXT_EVENTS: [i32; 13] =
    [0x262, 0x2A4, 699, 700, 701, 702, 0x2EF, 0x2F0, 0x2F1, 0x2F2, 0x2F3, 0x2F4, 0x32A];
/// The event whose loader stays alive after starting the script.
const LOADER_KEPT_EVENT: i32 = 0x329;
/// Special-event numbers: event text tables are this plus the event number.
const SPECIAL_TEXT_BASE: i32 = 5000;
/// Events from this number on have no special loads.
const SPECIAL_EVENT_LIMIT: i32 = 900;

/// What events need from the game.
pub trait EventHost: ScriptProcessHost + ConfigHost {
    fn event(&mut self) -> &mut EventState;
    /// The language's bundle appendix (e.g. "_en") and whether the language is Japanese.
    fn language_appendix(&self) -> String;
    fn event_bundle_loaded(&self, key: &str) -> bool;
    fn load_event_bundle(&mut self, key: &str);
    /// Bytes of file `path` (without the bundle's asset prefix) in bundle `key`.
    fn event_file(&mut self, key: &str, path: &str) -> Option<Vec<u8>>;
    /// The file of the enemies' scripts: the usual one, or the second.
    fn enemy_scripts(&mut self, second: bool) -> Option<Vec<u8>>;
    /// The game's message file `n`, in the order they are kept.
    fn message_file(&mut self, n: usize) -> Option<Vec<u8>>;
    /// Load what the enemies say in battle: one of two tables with the same labels, by the edition played.
    fn load_enemy_texts(&mut self, edition: bool);
    /// Load event text table `name` from bundle `key`.
    fn load_event_text(&mut self, key: &str, name: &str);
    /// Load text table `name` of bundle `key`, if there is one.
    fn load_more_text(&mut self, key: &str, name: &str);
    /// Put the scene aside for another, or bring it back.
    fn set_scene_aside(&mut self, aside: bool);
    /// Keep the game as it is, suspended at `place`. Whether it was written.
    fn suspend_game(&mut self, place: crate::save::Place) -> bool;
}

/// The event being loaded or run.
#[derive(Clone, Debug, Default)]
pub struct EventState {
    pub number: i32,
    /// Script file path in its bundle.
    pub path: String,
    step: i32,
    special: Vec<i32>,
    special_index: usize,
    special_phase: i32,
}

/// Hooks of the event sequence.
pub fn hooks<C: EventHost>() -> SequenceHooks<C> {
    SequenceHooks { start: Some(start::<C>), end: Some(end::<C>), check: Some(check::<C>) }
}

/// Entering: the call data is the event number; back from a battle, the event that follows it.
fn start<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, back: bool, data: Option<CallData>) -> i32 {
    let given = data.as_ref().and_then(|d| d.downcast_ref::<i32>()).copied();
    let Some(no) = given.or_else(|| back.then(|| ctx.field().after_battle)) else {
        log::error!("event sequence entered without an event number");
        return 1;
    };
    if no > 0 {
        field::start_event_sky(ctx, s);
        start_event(ctx, s, no);
    }
    1
}

/// Leaving: on to the field the event leads to.
fn end<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>) -> i32 {
    field::end_event_sky(ctx, s);
    ctx.scene().begin(0);
    field::after_event(ctx, s)
}

fn check<C: EventHost>(_: &mut C, _: &mut Scheduler<C>) -> i32 {
    0
}

/// The DLC tag of an event's files (none for the events of the main game in this port).
fn dlc_tag(no: i32) -> &'static str {
    let in_set = (0x2CA..0x2CA + 0x11).contains(&no) && 0x1C203u32 >> ((no - 0x2CA) & 0x1F) & 1 != 0;
    if in_set || no == 0x2DB {
        log::warn!("event {no}: downloadable-content events are not ported");
    }
    ""
}

/// Start loading event `no`.
pub fn start_event<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, no: i32) {
    let tag = dlc_tag(no);
    ctx.scene().begin(no);
    let e = ctx.event();
    e.number = no;
    e.path = format!("dds3data/event/e{no:03}{tag}/e{no:03}.bf");
    e.step = 0;
    s.start("EventLoad", LOADER_PRIORITY, 0, 0, Some(ProcessFn(load::<C>)), None, None);
}

/// End the event running: its loader, its script and its scene.
pub fn stop<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>) {
    s.kill_by_name(ctx, "EventLoad", 0);
    let no = ctx.event().number;
    for part in ["main", "trm"] {
        s.kill_by_name(ctx, &format!("e{no}_{part}"), 0);
    }
    scene::clear(ctx);
    ctx.scene().begin(0);
}

/// The loader, one step per tick.
fn load<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    let no = ctx.event().number;
    let tag = dlc_tag(no);
    let akey = format!("e{no:03}{tag}");
    let tkey = format!("{akey}{}", ctx.language_appendix());
    match ctx.event().step {
        0 => {
            if !ctx.event_bundle_loaded(&akey) {
                ctx.load_event_bundle(&akey);
            }
            ctx.event().step = 1;
        }
        1 => {
            if !ctx.event_bundle_loaded(&akey) {
                return None;
            }
            let no_text = NO_TEXT_EVENTS.contains(&no)
                || tkey.to_uppercase() == format!("E715M{}", ctx.language_appendix()).to_uppercase();
            if ctx.event_bundle_loaded(&tkey) {
                ctx.event().step = 3;
            } else if no_text {
                ctx.event().step = 4;
            } else {
                ctx.load_event_bundle(&tkey);
                ctx.event().step = 3;
            }
        }
        3 => {
            if !ctx.event_bundle_loaded(&tkey) {
                return None;
            }
            ctx.load_event_text(&tkey, &akey.to_uppercase());
            ctx.event().step = 4;
        }
        4 => {
            let special = special_loads(no);
            for key in sound_packs::of_event(no) {
                ctx.sounds().0.load_effects(key);
            }
            let e = ctx.event();
            e.step = if special.is_empty() { 6 } else { 5 };
            e.special = special;
            e.special_index = 0;
            e.special_phase = 0;
        }
        5 => {
            if special_load_step(ctx) {
                ctx.event().step = 6;
            }
        }
        6 => {
            // The event's text (already loaded above), its sound keys and voices.
            ctx.load_event_text(&tkey, &akey.to_uppercase());
            if no == CHOICE_OF_ENDINGS {
                give_an_ending(ctx.global());
            }
            let path = ctx.event().path.clone();
            match ctx.event_file(&akey, &format!("{path}.bytes")).map(|d| Script::parse(&d)) {
                Some(Ok(script)) => {
                    script_process::start(ctx, s, EVENT_SCRIPT_PRIORITY, Rc::new(script), 0, 1);
                }
                Some(Err(e)) => log::error!("event script {path}: {e}"),
                None => log::error!("event script {path} not found in bundle {akey}"),
            }
            if no != LOADER_KEPT_EVENT {
                s.kill(ctx, id, 0);
            }
        }
        _ => {}
    }
    None
}

/// The event that leads to the endings, the flags of the ways it goes on, and the two it falls back to: the usual one, and
/// the one taken when both these things have happened.
const CHOICE_OF_ENDINGS: i32 = 705;
const ENDINGS: [i32; 6] = [0x126, 0x95, 0x94, 0x92, 0x93, 0x91];
const USUAL_ENDING: i32 = 0x94;
const OTHER_ENDING: i32 = 0x95;
const FOR_THE_OTHER: [i32; 2] = [0x4E, 0x71];

/// When nothing has decided how the game ends, decide it.
fn give_an_ending(g: &mut GlobalWork) {
    if ENDINGS.iter().any(|&f| g.flag(f)) {
        return;
    }
    let other = FOR_THE_OTHER.iter().all(|&f| g.flag(f));
    g.set_flag(if other { OTHER_ENDING } else { USUAL_ENDING });
}

/// The special loads an event needs before its script starts.
fn special_loads(no: i32) -> Vec<i32> {
    let mut v = Vec::new();
    if no < SPECIAL_EVENT_LIMIT && !NO_TEXT_EVENTS.contains(&no) {
        v.push(SPECIAL_TEXT_BASE + no);
    }
    if no == 0x2CA || no == 0x2CB || no == 0x2D0 {
        log::warn!("event {no}: its additional special loads are not ported yet");
    }
    v
}

/// One tick of the special loads; true when all are done.
fn special_load_step<C: EventHost>(ctx: &mut C) -> bool {
    let e = ctx.event();
    let Some(&n) = e.special.get(e.special_index) else {
        return true;
    };
    let phase = e.special_phase;
    if !(SPECIAL_TEXT_BASE..SPECIAL_TEXT_BASE + 1000).contains(&n) {
        log::warn!("special event load {n} is not ported yet");
        return true;
    }
    let event = n - SPECIAL_TEXT_BASE;
    let key = format!("e{event:03}{}{}", dlc_tag(event), ctx.language_appendix());
    match phase {
        0 => {
            if !ctx.event_bundle_loaded(&key) {
                ctx.load_event_bundle(&key);
            }
            ctx.event().special_phase = 1;
            false
        }
        _ => {
            if !ctx.event_bundle_loaded(&key) {
                return false;
            }
            ctx.load_event_text(&key, &format!("E{event:03}"));
            let e = ctx.event();
            e.special_index += 1;
            if e.special_index >= e.special.len() {
                return true;
            }
            e.special_phase = 0;
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_game_always_has_an_ending() {
        let after = |flags: &[i32]| {
            let mut g = GlobalWork::default();
            flags.iter().for_each(|&f| g.set_flag(f));
            give_an_ending(&mut g);
            ENDINGS.into_iter().filter(|&f| g.flag(f)).collect::<Vec<_>>()
        };
        assert_eq!(after(&[]), [USUAL_ENDING]);
        assert_eq!(after(&[0x4E]), [USUAL_ENDING]);
        assert_eq!(after(&[0x4E, 0x71]), [OTHER_ENDING]);
        assert_eq!(after(&[0x91, 0x4E, 0x71]), [0x91]);
    }
}
