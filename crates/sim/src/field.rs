//! The field sequence: entering an area, running its script, and walking around in it.

use std::collections::HashSet;
use std::rc::Rc;

use crate::automap;
use crate::battle;
use crate::blocks;
use crate::camp;
use crate::camp_rules::{self, SPELL_LIGHTOMA};
use crate::cathedral;
use crate::collision::Collision;
use crate::demon_search::{self, Search};
use crate::encounter;
use crate::event::{self, EventHost};
use crate::facility::Visit;
use crate::field_effects::{self, AreaEffectGroups};
use crate::field_files::{
    self, DOOR_AFTER_EVENT, Door, LEADS_TO_EVENT, LEADS_TO_FACILITY, LEADS_TO_FIELD, LEADS_TO_LIFT, Lift,
    Look, LookExtra, LookPack, LookView, MESSAGE_LINES, Sky,
};
use crate::field_fog;
use crate::field_music::{self, Special};
use crate::fountain;
use crate::global::{MOON_MOVES, MOON_SHOWN};
use crate::ground::{self, Area, Touch};
use crate::guide::{self, GuideOp};
use crate::hunter::{self, Hunter};
use crate::input::Check;
use crate::lift::{self, Ride, RideEnd, Sway};
use crate::map_screen::{self, MapScreen};
use crate::name_tags;
use crate::names::NameKind;
use crate::overview::Overview;
use crate::people::{self, Person, PersonKind};
use crate::process::{ProcessFn, ProcessId, Scheduler};
use crate::save::Place;
use crate::scene::{self, FieldModel, OwnLight};
use crate::scene_files::{self, AreaEffects, FieldObjects};
use crate::script::Script;
use crate::script_process::{self, ScriptProcessHost};
use crate::sequence::{self, CallData, SequenceHooks};
use crate::shop;
use crate::sky;
use crate::sound_packs;
use crate::steps;
use crate::talk::{self, Talk};
use crate::terminal;
use crate::title::color_tag;
use crate::trade;
use crate::treasure::{self, ItemBox, TreasureBox};
use crate::walk::{self, MotionChange, Walk, WalkInput};

/// Sequence number of the field.
pub const SEQUENCE: i32 = 7;
/// The field process and its priority.
const PROCESS: &str = "Field";
const PRIORITY: u32 = 0x3F7;
/// Priority of an area's scripts.
const SCRIPT_PRIORITY: u32 = 0x3EA;
/// Fields with doors.
const DOOR_FIELDS: i32 = 100;
/// Fields up to this number are the ones with sky tables.
const SKY_FIELDS: i32 = 200;
/// Sky changes are immediate at first in fields below this number.
const SKY_AT_ONCE_FIELDS: i32 = 50;
/// Ticks of a sky change that asks for a gradual one without saying how long.
const SKY_CHANGE: i32 = 15;
/// Ticks the first entry takes to load the player's files.
const FIRST_LOAD_TICKS: u32 = 2;
/// Ticks of the fade in on entering.
const FADE_IN: u16 = 8;
/// The area with no fade in on entering: the train of the opening.
const TRAIN: (i32, i32) = (11, 2);
/// Scene light, ambient and fog before a sky table is used.
const DEFAULT_LIGHT: [f32; 3] = [0.7; 3];
const DEFAULT_LIGHT_DIR: [f32; 3] = [0.5, 0.3, 0.5];
const DEFAULT_AMBIENT: [f32; 3] = [0.2; 3];
const DEFAULT_FOG: [f32; 4] = [255.0, 0.0, 19999.0, 20000.0];
const DEFAULT_FOG_COLOR: [f32; 3] = [0x40 as f32 / 255.0, 0x50 as f32 / 255.0, 0x60 as f32 / 255.0];
/// The player's models, the flag that chooses the first one, and their toon ramp.
const PLAYER_BUNDLE: &str = "fldplayer";
const FIRST_LOOK_FLAG: i32 = 0x8B0;
const PLAYER_RAMP: f32 = 7.0;
/// The music number of a field without a choice of music.
const FIRST_MUSIC: i32 = 1;
/// The fields that are the world's overview.
const OVERVIEWS: std::ops::RangeInclusive<i16> = 1..=9;
/// The script of things to look at; their lines from this number on have messages, this "line" is a door, and
/// the prompt number of none.
const LOOK_SCRIPT: &str = "npctalk_label";
/// No record found by name yet.
const NO_LOOK_RECORD: i32 = -1;
const FIRST_MESSAGE: usize = 10;
const LOOK_DOOR: i32 = 100;
const NO_PROMPT: i32 = 199;
/// The confirm and cancel buttons.
const CONFIRM: u32 = 1;
const CANCEL: u32 = 3;
/// The camera mode of doors looked at before leaving.
const CAMERA_AT_DOOR: u8 = 3;
/// Doors: the camera follows the player, always looking the same way.
const CAMERA_LOCKED: u8 = 2;
/// Ticks doors take to open: those with leaves of kinds 5 and 6, and the others.
const SLOW_DOOR: i32 = 0x28;
const QUICK_DOOR: i32 = 0x14;
/// A few doors open for longer (by field, area and name).
const HEAVY_DOOR: i32 = 0x32;
const HEAVY_DOORS: [(i32, i32, &str); 6] = [
    (13, 1, "01d_01"),
    (20, 14, "01d_01"),
    (20, 25, "01d_01"),
    (31, 1, "01d_03"),
    (31, 13, "01d_01"),
    (31, 13, "01d_02"),
];
/// Door events numbered from here on (or negative: the original compares unsigned) lead into the Amala pipes, numbered
/// from 0 at this value.
const PIPES: i32 = 1000;
/// The sound of a warp, and where the overview's mark is.
const WARP_SOUND: i32 = 0x38;
/// The sound of a pit opening, and the pit.
const PIT_SOUND: i32 = 0x26;
const PIT: (&str, &str) = ("charactor/e/hole", "hole");
/// Stairs: the ticks the picture takes to fade, and its colour on those with a warp's looks.
const STAIR_FADE: u16 = 15;
const STAIR_WARP: u8 = 0xC0;
/// How far a tick on a ladder takes the player.
const LADDER_STEP: f32 = 1.95;
/// In this field the player stands still on stairs.
const STILL_ON_STAIRS: i32 = 0x17;
const MARK_DIR: &str = "field/wpc";
/// The prompt's process.
const PROMPT_PROCESS: &str = "Prompt";
const PROMPT_PRIORITY: u32 = 0x2B0B;

/// Where to enter a field.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub field: i32,
    pub area: i32,
    pub point: String,
    pub camera_mode: u8,
    pub camera: String,
    /// Where the player stands, if not at the point.
    pub place: Option<([f32; 3], [f32; 4])>,
    /// The script that runs instead of the area's.
    pub script: Option<&'static str>,
    /// The player fell in from the floor above.
    pub fell: bool,
}

/// The camera mode of areas seen from one place.
const CAMERA_FIXED: u8 = 1;

/// Inside a lift: where one stands, and the script that runs.
const LIFT_POINT: &str = "01pos_01";
const LIFT_SCRIPT: &str = "elvstart_label";

/// How far a leaf of a door moves each tick: most of them, and the slow kinds.
const LEAF_STEP: f32 = 7.5;
const SLOW_LEAF_STEP: f32 = 3.75;
/// How much of its step a leaf of a slow door makes each tick (again and again).
const SLOW_LEAF: [f32; 10] = [0.5, 1.4, 1.0, 0.5, 1.0, 0.6, 1.2, 0.8, 1.2, 0.8];
/// The first of the leaf kinds that are slow.
const SLOW_KIND: i16 = 5;
/// The flag that makes doors open twice as fast and close again.
const QUICK_DOORS_FLAG: i32 = 0xAF3;

/// A leaf of a door that opens.
#[derive(Clone, Debug)]
struct Leaf {
    name: String,
    step: [f32; 3],
    at: [f32; 3],
    ticks: usize,
    max: i32,
    /// The first leaf of its door: twice as fast in a chase.
    first: bool,
    /// It slides shut again.
    closing: bool,
}

/// Which way a door's leaves move, by the direction (degrees) its area faces.
fn leaf_step(kind: i16, yaw: f32) -> [f32; 3] {
    let far = if kind >= SLOW_KIND { SLOW_LEAF_STEP } else { LEAF_STEP };
    let aside = match yaw {
        y if (45.0..=135.0).contains(&y) => [0.0, 0.0, far],
        y if (135.0..=225.0).contains(&y) => [-far, 0.0, 0.0],
        y if (225.0..=315.0).contains(&y) => [0.0, 0.0, -far],
        _ => [far, 0.0, 0.0],
    };
    match kind {
        1 | 5 => aside,
        2 | 6 => aside.map(|v| -v),
        3 | 7 => [0.0, -far, 0.0],
        4 | 8 => [0.0, far, 0.0],
        _ => [0.0; 3],
    }
}

/// The direction (degrees, 0..360) something with rotation `q` faces, as doors take it.
fn door_yaw(q: [f32; 4]) -> f32 {
    let [x, y, z, w] = q;
    let a = (2.0 * (x * z - y * w)).atan2(1.0 - 2.0 * (y * y + z * z));
    #[allow(clippy::approx_constant)]
    let degrees = a * 180.0 / 3.14;
    if degrees < 0.0 { degrees + 360.0 } else { degrees }
}

/// The field.
#[derive(Clone, Debug)]
pub struct FieldState {
    /// Field and area (from 1) of the last entry; field 0 before the first.
    pub field: i32,
    pub area: i32,
    /// Field and event to continue with when the running event ends.
    pub next: (i32, i32),
    entry: Entry,
    /// Where entering stands: one step per tick.
    phase: u32,
    /// Ticks the player's files have been loading.
    loaded: u32,
    start_script: String,
    skies: Vec<Sky>,
    /// The sky index in use.
    sky: i32,
    /// The last door led to a dark place, and the sky Lightoma has put up (0: none).
    pub dark: bool,
    lit_sky: i32,
    /// Sky changes may be gradual.
    gradual_sky: bool,
    script: Option<Rc<Script>>,
    scripts: Vec<ProcessId>,
    /// Music number (0x80 and up are special) and the one last played.
    music: i32,
    last_music: i32,
    /// The player may move; enemies may appear; the panels' mode.
    pub pad: bool,
    /// Areas on the ground; the one of the door being touched.
    pub(crate) areas: Vec<Area>,
    touched_door: Option<usize>,
    doors: Vec<Door>,
    /// Door leaves that opened.
    leaves: Vec<Leaf>,
    lifts: Vec<Lift>,
    /// The lift the player is in: its number, and the floor, counted from the lowest.
    lift: (usize, i32),
    ride: Option<Ride>,
    sway: Option<Sway>,
    /// The things to look at; the one being looked at, its area, and whether it leads on through a door.
    looks: Vec<Look>,
    look_packs: Vec<LookPack>,
    /// The record last found by name (-1: none yet; kept from field to field, as the finding depends on it).
    pub look_record: i32,
    look_views: Vec<LookView>,
    look_extras: Vec<LookExtra>,
    look: Option<usize>,
    touched_look: Option<usize>,
    look_exit: bool,
    /// The door last touched.
    door: Option<usize>,
    prompt: Prompt,
    /// Walking around, in the area entered.
    pub walk: Walk,
    /// The mark, when the field is the overview.
    pub(crate) overview: Option<Overview>,
    /// The next overview entered starts with the mark growing.
    arriving: bool,
    after: After,
    pub encounters: bool,
    /// The encounter pack of the area entered, or the one a script chose (0: none). Encounter areas on the ground
    /// override it.
    pub encounter_pack: i32,
    /// The battle the field is leaving for, and whether the last one came from walking.
    pub battle: Option<battle::Call>,
    pub random_battle: bool,
    /// The event that follows the battle an event called.
    pub after_battle: i32,
    /// The field is being rebuilt as it was left (after a battle), until the next ordinary entry; the player's
    /// place, rotation and heading when it was left; the heading to take once rebuilt.
    pub restoring: bool,
    /// The demon asked to dig, and how many there were to ask.
    pub digger: (usize, usize),
    /// The hunting guest as the suspended game kept him, and whether he moves; until the field is entered.
    pub chase_kept: Option<([u8; crate::chase::KEPT_BYTES], bool)>,
    left_at: Option<([f32; 3], [f32; 4], f32)>,
    restore_heading: Option<f32>,
    /// The player goes on by themselves until the next area.
    passage: Option<Passage>,
    /// The camp menu: the ticks before it opens, or that it is open; and the ticks before it can be asked for.
    camp: CampState,
    camp_wait: i32,
    /// Scripts asked for that the field does not have (each is told of once).
    missing_scripts: HashSet<String>,
    /// Development: a script to try, once the player walks about: they are put on the area that starts it.
    pub tried_script: Option<String>,
    /// The map, opening or open.
    map: MapState,
    /// The automap block the player last stood on.
    map_block: i32,
    /// What the facility the player is in and its scripts tell each other.
    pub facility: crate::terminal::Facility,
    pub panels: i32,
    /// The place panel: how far in it is (0 out, 1 in), the way it slides, and the lengths of the names of the
    /// field's places and areas (a name shows when its length is 2 or more).
    panel_in: f32,
    panel_way: i32,
    place_names: Vec<usize>,
    area_names: Vec<usize>,
    /// Ticks steps are not counted for, and where the player stood when they were last counted.
    uncounted: i32,
    counted_at: [f32; 3],
    /// How far in the moon's panel is.
    moon_in: f32,
    /// Pictures shown, whether the last one loaded is the one that does not darken the sky, and whether one
    /// darkens it (from when one is shown until one is removed).
    plain_picture: bool,
    picture_darkens: bool,
    /// How many pictures there are.
    pub pictures: i32,
    /// The base of the field's sound numbers, whether the field is still being entered (music waits), and the field
    /// before.
    sounds: i32,
    /// The kind of ground beyond the last door that named one, and the frame of the player's motion a tick ago.
    door_steps: i32,
    step_frame: i32,
    starting: bool,
    old_field: i32,
    /// The area (from 0) this one was entered from.
    pub old_area: i32,
    /// The guest who hunts the player here.
    pub hunter: Hunter,
    /// Spells whose wearing off is still to be told (field flags).
    spells_ended: u32,
    /// The demons' treasure search (kept from field to field).
    pub search: Search,
    /// Talking to people and opening boxes.
    pub talk: Talk,
    /// The area's models that scripts show, hide and fade.
    models: Vec<AreaModel>,
    /// The area's treasure boxes and people.
    pub boxes: Vec<TreasureBox>,
    /// The area's placed effects, by group.
    pub effect_groups: AreaEffectGroups,
    pub people: Vec<Person>,
}

impl Default for FieldState {
    fn default() -> Self {
        Self {
            field: 0,
            area: 0,
            next: (0, 0),
            entry: Entry::default(),
            phase: 0,
            loaded: 0,
            start_script: String::new(),
            skies: Vec::new(),
            sky: 0,
            dark: false,
            lit_sky: 0,
            gradual_sky: false,
            script: None,
            scripts: Vec::new(),
            music: FIRST_MUSIC,
            last_music: 0,
            pad: false,
            areas: Vec::new(),
            touched_door: None,
            doors: Vec::new(),
            leaves: Vec::new(),
            lifts: Vec::new(),
            lift: (0, 0),
            ride: None,
            sway: None,
            looks: Vec::new(),
            look_packs: Vec::new(),
            look_record: NO_LOOK_RECORD,
            look_views: Vec::new(),
            look_extras: Vec::new(),
            look: None,
            touched_look: None,
            look_exit: false,
            door: None,
            prompt: Prompt::default(),
            walk: Walk::default(),
            overview: None,
            arriving: false,
            after: After::default(),
            encounters: false,
            encounter_pack: 0,
            battle: None,
            random_battle: false,
            after_battle: 0,
            restoring: false,
            digger: (0, 0),
            chase_kept: None,
            left_at: None,
            restore_heading: None,
            passage: None,
            camp: CampState::Closed,
            camp_wait: 0,
            missing_scripts: HashSet::new(),
            tried_script: None,
            map: MapState::Closed,
            map_block: 0,
            facility: crate::terminal::Facility::default(),
            panels: 0,
            panel_in: 0.0,
            panel_way: 0,
            place_names: Vec::new(),
            area_names: Vec::new(),
            uncounted: 0,
            counted_at: [0.0; 3],
            moon_in: 0.0,
            plain_picture: false,
            picture_darkens: false,
            pictures: 0,
            sounds: 0,
            door_steps: 0,
            step_frame: 0,
            starting: false,
            old_field: 0,
            old_area: -1,
            hunter: Hunter::default(),
            spells_ended: 0,
            search: Search::default(),
            talk: Talk::default(),
            models: Vec::new(),
            boxes: Vec::new(),
            effect_groups: AreaEffectGroups::default(),
            people: Vec::new(),
        }
    }
}

/// What a door's terminal is.
const TERMINAL: i16 = 3;
const SMALL_TERMINAL: i16 = 4;

/// What follows going through a door: a script in place of the area's, and then another door.
#[derive(Clone, Debug, Default)]
struct After {
    flags: u8,
    script: String,
    door: usize,
    /// That door's script is running.
    leaving: bool,
}

/// [`After`]: the next door is gone through; the script replaces the area's.
const AFTER_DOOR: u8 = 1;
const AFTER_SCRIPT: u8 = 2;

/// The prompt saying what the confirm button does.
#[derive(Clone, Copy, Debug, Default)]
struct Prompt {
    message: i32,
    /// Asked for this tick.
    wanted: bool,
    shown: bool,
}

/// The place title and the prompt on the interface.
pub trait FieldView {
    /// Show the camp menu as it is this tick, or put it away.
    fn show_camp(&mut self, shown: Option<crate::camp::Shown>);
    /// Show the map as it is this tick, or put it away.
    fn show_map(&mut self, map: Option<&crate::map_screen::MapShown>);
    /// Show a terminal's interface as it is this tick, or put it away.
    fn show_terminal(&mut self, screen: Option<&crate::terminal::TerminalScreen>);
    /// Show a fountain's or shop's interface as it is this tick, or put it away.
    fn show_place(&mut self, screen: Option<&crate::facility::PlaceScreen>);
    /// Show the block puzzle's interface, or take it away.
    fn show_puzzle(&mut self, _screen: Option<&crate::puzzle_game::PuzzleScreen>) {}
    /// Show the frame pictures of some events stand in, or take it away.
    fn show_picture_frame(&mut self, _shown: bool) {}
    /// Show the sums won in a pipe, or take them away.
    fn show_sums(&mut self, _sums: Option<&[crate::pipe_game::Sum]>) {}
    /// Show the prompt; a prompt already shown keeps its text.
    fn show_prompt(&mut self, text: &str);
    fn hide_prompt(&mut self);
    /// Show where the player is, `offset` from its place, or not.
    fn show_location(&mut self, text: Option<&str>, offset: [i32; 2]);
    /// Show the moon in `phase` (0 new to 8 full), `offset` from its place, or not.
    fn show_moon(&mut self, at: Option<([i32; 2], i32)>);
    /// Load the picture at `path` (below the bundles' common folder, without its extension) of a bundle, hidden.
    /// Its number, 0 when there is none.
    fn load_picture(&mut self, bundle: &str, path: &str) -> i32;
    fn show_picture(&mut self, picture: i32, shown: bool);
    /// The number of images of picture `picture`'s file and the size of its first (pixels).
    fn picture_size(&self, picture: i32) -> Option<(usize, [f32; 2])>;
    /// Place picture `picture` on the interface.
    fn place_picture(&mut self, picture: i32, at: crate::picture::PicturePlace);
    fn remove_picture(&mut self, picture: i32);
    fn remove_pictures(&mut self);
    /// Make it, hidden. False when it cannot be made.
    fn create_place_title(&mut self) -> bool;
    /// Show place `place`'s name; `special` places have a card of their own.
    fn set_place_title(&mut self, place: i32, special: bool);
    fn play_place_title(&mut self);
    fn place_title_playing(&self) -> bool;
    fn destroy_place_title(&mut self);
}

/// What gives access to the field.
pub trait FieldHost {
    fn battle_view(&mut self) -> &mut dyn crate::battle_panel::BattleView;
    fn field_view(&mut self) -> &mut dyn FieldView;
    fn field(&mut self) -> &mut FieldState;
    /// The pad as walking reads it.
    fn walk_input(&self) -> WalkInput;
    /// The field terminal `terminal` is in; small terminals are numbered apart.
    /// With it: the flag of a large one having been used, or the large one a small one leads to.
    fn terminal(&mut self, small: bool, terminal: i32) -> Option<(i32, i32)>;
    /// What treasure number `n` holds.
    fn item_box(&mut self, n: u32) -> Option<ItemBox>;
    /// A kind of person, and the person a place sets for the point named `name` of an area.
    fn person_kind(&mut self, n: u32) -> Option<PersonKind>;
    fn person_here(&mut self, field: i32, area: i32, name: &str) -> Option<PersonKind>;
    /// The text of message id `id` (with angle brackets).
    fn localized(&self, id: &str) -> String;
    /// Downloadable content `n` is installed.
    fn has_content(&self, n: i32) -> bool;
    /// The number of the text language.
    fn text_language(&self) -> usize;
    /// The lengths of the names of a bank's places and areas, by number (0 when it has none).
    fn name_lengths(&mut self, bank: i32) -> (Vec<usize>, Vec<usize>);
    /// The name of the field a bank is.
    fn name_of_field(&self, bank: i32) -> String;
}

pub(crate) fn key(field: i32) -> String {
    format!("f{field:03}")
}

pub(crate) fn file<C: EventHost>(ctx: &mut C, field: i32, name: &str) -> Option<Vec<u8>> {
    let key = key(field);
    ctx.event_file(&key, &format!("dds3data/fld/f/{key}/{name}.bytes"))
}

/// Hooks of the field sequence.
pub fn hooks<C: EventHost>() -> SequenceHooks<C> {
    SequenceHooks { start: Some(start::<C>), end: Some(end::<C>), check: Some(check::<C>) }
}

/// Go to `entry`.
pub fn call<C>(s: &mut Scheduler<C>, entry: Entry) {
    sequence::call(s, SEQUENCE, Some(Rc::new(entry)), 2, false);
}

/// An event has ended: continue in the field it leads to. The number of steps left to take (0: none).
pub fn after_event<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>) -> i32 {
    let (field, event) = ctx.field().next;
    if field == 0 || sequence::next_sequence(s) > 0 {
        return 0;
    }
    if sequence::next_sequence(s) < 0 && sequence::previous_restore_mark(s) & 1 != 0 {
        return 0;
    }
    ctx.load_event_bundle(&key(field));
    leave_event(ctx, s, field, event);
    ctx.field().next = (0, 0);
    0
}

/// Leaving a facility: when an event there has named the place to go on in, go there rather than back to the door.
pub fn goes_on<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>) -> bool {
    let named = ctx.field().next.0 != 0;
    if named {
        after_event(ctx, s);
    }
    named
}

/// The doors of a field.
fn load_doors<C: EventHost>(ctx: &mut C, field: i32) -> Vec<Door> {
    let doors = (field < DOOR_FIELDS)
        .then(|| file(ctx, field, &format!("{}.wap", key(field))))
        .flatten()
        .map(|d| field_files::parse_doors(&d));
    match doors {
        Some(Ok(d)) => d,
        Some(Err(e)) => {
            log::error!("doors of field {field}: {e:#}");
            Vec::new()
        }
        None => Vec::new(),
    }
}

/// The lifts of a field.
fn load_lifts<C: EventHost>(ctx: &mut C, field: i32) -> Vec<Lift> {
    let file = (field < DOOR_FIELDS).then(|| file(ctx, field, &format!("{}.wap", key(field)))).flatten();
    file.and_then(|d| field_files::parse_lifts(&d).ok()).unwrap_or_default()
}

/// Continue from event `event` in field `field`.
fn leave_event<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, field: i32, event: i32) {
    let doors = load_doors(ctx, field);
    let open = |ctx: &mut C, d: &Door| d.flag == 0 || ctx.global().flag(i32::from(d.flag));
    let door = doors.iter().find(|d| {
        open(ctx, d)
            && d.kind == DOOR_AFTER_EVENT
            && i32::from(d.event) == event
            && matches!(d.leads_to, LEADS_TO_FIELD | LEADS_TO_FACILITY)
    });
    let Some(door) = door.cloned() else {
        return log::error!("field {field} has no door for event {event}");
    };
    go_through(ctx, s, 0, &door, field);
}

/// Go where a door of field `field` leads.
fn go_through<C: ScriptProcessHost>(
    ctx: &mut C,
    s: &mut Scheduler<C>,
    number: usize,
    door: &Door,
    field: i32,
) {
    // Some doors uncover a block of the map: the room of a facility, or what the door itself names.
    let block = match (door.kind, door.leads_to) {
        (field_files::DOOR_FALL, _) => door.event,
        (field_files::DOOR_WARP, _) => door.leaves,
        (_, LEADS_TO_FACILITY) => door.back,
        _ => 0,
    };
    let (here, area) = (ctx.field().field, ctx.field().area);
    automap::door_uncovers(&mut ctx.global().automap, here, area, i32::from(block));
    match door.leads_to {
        LEADS_TO_FIELD => {}
        LEADS_TO_LIFT => {
            ctx.field().dark = false;
            return enter_lift(ctx, s, door);
        }
        LEADS_TO_EVENT => return start_event(ctx, s, door, field),
        LEADS_TO_FACILITY => return enter_facility(ctx, s, door),
        k => return log::warn!("doors leading to {k} are not ported"),
    }
    let to = if door.field == 0 { field } else { i32::from(door.field) };
    let area = if door.area == 0 { ctx.field().area } else { i32::from(door.area) };
    if ctx.field().field != to {
        fade_music_out(ctx);
    }
    if i32::from(door.music) != ctx.field().music && door.music != 0 {
        fade_music_out(ctx);
        ctx.field().music = i32::from(door.music);
    }
    let f = ctx.field();
    if door.steps != 0 {
        f.door_steps = i32::from(door.steps) - 1;
    }
    f.dark = door.zone != 0;
    f.walk.lens = door.camera_lens.into();
    if door.after_flag != 0 {
        f.after = After {
            flags: door.after_flag,
            script: door.after_script.clone(),
            door: number + 1,
            leaving: false,
        };
    }
    f.arriving |= is_overview(to);
    let entry = Entry {
        field: to,
        area,
        point: door.point.clone(),
        camera_mode: door.camera_mode,
        camera: door.camera.clone(),
        ..Entry::default()
    };
    call(s, entry);
}

/// The facilities doors lead to: two kinds of shop, the cathedral, a terminal, a
/// small one, and a fountain.
const TO_SHOP: i16 = 0;
const TO_TRADE: i16 = 1;
const TO_CATHEDRAL: i16 = 2;
const TO_TERMINAL: i16 = 3;
const TO_SMALL_TERMINAL: i16 = 4;
const TO_FOUNTAIN: i16 = 5;

/// Go into the facility a door leads to.
fn enter_facility<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>, door: &Door) {
    let small = match door.field {
        TO_SHOP | TO_TRADE | TO_CATHEDRAL | TO_FOUNTAIN => {
            let f = ctx.field();
            let visit = Visit { field: f.field, area: f.area, kind: door.field, number: door.area };
            fade_music_out(ctx);
            let to = match door.field {
                TO_SHOP => shop::SEQUENCE,
                TO_TRADE => trade::SEQUENCE,
                TO_CATHEDRAL => cathedral::SEQUENCE,
                _ => fountain::SEQUENCE,
            };
            return sequence::call(s, to, Some(Rc::new(visit) as CallData), 4, false);
        }
        TO_TERMINAL => false,
        TO_SMALL_TERMINAL => true,
        k => return log::warn!("facilities of kind {k} are not ported"),
    };
    let number = i32::from(door.area);
    fade_music_out(ctx);
    let flag = ctx.terminal(small, number).map_or(0, |t| t.1);
    if !small && flag != 0 {
        ctx.global().set_flag(flag);
    }
    ctx.global().terminal = (small, number);
    sequence::call(s, terminal::SEQUENCE, Some(Rc::new((small, number)) as CallData), 4, false);
}

/// Go into the lift a door leads to.
fn enter_lift<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>, door: &Door) {
    let number = usize::from(door.field.max(1) as u16) - 1;
    let f = ctx.field();
    f.lift = (number, i32::from(door.area));
    let Some(lift) = f.lifts.get(number) else {
        return log::error!("field {} has no lift {number}", f.field);
    };
    let entry = Entry {
        field: f.field,
        area: lift.area,
        point: LIFT_POINT.into(),
        script: Some(LIFT_SCRIPT),
        ..Entry::default()
    };
    call(s, entry);
}

/// Entry `n` of the table of the lift the player is in.
pub fn lift_entry<C: ScriptProcessHost>(ctx: &mut C, n: i32) -> i32 {
    let f = ctx.field();
    f.lifts.get(f.lift.0).map_or(0, |l| l.entry(n, f.lift.1))
}

/// Ride the lift between two floors, counted from the top.
pub fn ride_lift<C: ScriptProcessHost>(ctx: &mut C, from: i32, to: i32) {
    let f = ctx.field();
    let Some(lift) = f.lifts.get(f.lift.0) else { return };
    let height = f.lift.1;
    let ride = if from == to {
        let at = lift.floor(from, height);
        Ride::new(at, at)
    } else {
        Ride::new(lift.floor(from, height), lift.floor(to, height))
    };
    f.ride = Some(ride);
    if ride.moves() {
        sway(ctx, ride.up(), false);
    }
}

fn sway<C: ScriptProcessHost>(ctx: &mut C, up: bool, stopping: bool) {
    let height = ctx.scene().camera_height();
    ctx.field().sway = height.map(|h| Sway::new(up, stopping, h));
}

/// What the ride has come to: 0 it goes on, 1 it has arrived, 2 the player stopped it.
pub fn ride_ended<C: ScriptProcessHost>(ctx: &mut C) -> i32 {
    let Some(ride) = ctx.field().ride else { return 0 };
    match ride.end() {
        RideEnd::Moving => 0,
        RideEnd::Arrived => {
            sway(ctx, ride.up(), true);
            1
        }
        RideEnd::Cancelled => 2,
    }
}

/// The ride is over.
pub fn end_ride<C: ScriptProcessHost>(ctx: &mut C) {
    let f = ctx.field();
    (f.ride, f.sway) = (None, None);
    let (sounds, backend) = ctx.sounds();
    sounds.stop_effects(backend, -1);
}

/// One tick of a ride: the floor is told.
fn tick_ride<C: ScriptProcessHost>(ctx: &mut C) {
    if ctx.field().ride.is_none() {
        return;
    }
    let cancel = ctx.name_pad(CANCEL, 0, Check::Trigger);
    let Some(ride) = &mut ctx.field().ride else { return };
    let floor = ride.tick(cancel);
    let text = lift::floor_name(floor, ctx.text_language());
    ctx.field_view().show_location(Some(&format!("<material=\"TMC00\">{text}")), [0, 0]);
}

/// Leave the lift at the floor `select`, counted from the top (any other: the one it is at).
pub fn leave_lift<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>, select: i32) {
    let f = ctx.field();
    let (number, height) = f.lift;
    let Some(lift) = f.lifts.get(number).copied() else { return };
    let count = i32::from(lift.count);
    let floor = if select >= count { height } else { count - select - 1 };
    let (field, doors) = (f.field, f.doors.clone());
    let door = doors.iter().enumerate().find(|(_, d)| {
        (d.flag == 0 || ctx.global().flag(i32::from(d.flag)))
            && d.kind == field_files::DOOR_LIFT
            && usize::from(d.event.max(1) as u16) - 1 == number
            && i32::from(d.leaves) == floor
            && matches!(d.leads_to, LEADS_TO_FIELD | LEADS_TO_EVENT)
    });
    match door {
        Some((i, d)) => go_through(ctx, s, i, d, field),
        None => log::error!("no way out of the lift at floor {floor}"),
    }
}

/// Leave by the way scripts know as number `n`.
pub fn leave_by<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>, n: i32) {
    let f = ctx.field();
    let (field, doors) = (f.field, f.doors.clone());
    let door = doors.iter().enumerate().find(|(_, d)| {
        (d.flag == 0 || ctx.global().flag(i32::from(d.flag)))
            && d.kind == field_files::DOOR_SCRIPT
            && i32::from(d.event) == n
    });
    if let Some((i, d)) = door {
        go_through(ctx, s, i, d, field);
    }
}

/// Message variable kinds: names of a demon, an item, a skill, a terminal (and a small one), a race, a magatama, and
/// the player's nickname.
pub const VARIABLE_NUMBER: i32 = 0;
pub const VARIABLE_DEMON: i32 = 1;
pub const VARIABLE_ITEM: i32 = 3;
pub const VARIABLE_SKILL: i32 = 5;
const VARIABLE_TERMINAL: i32 = 6;
const VARIABLE_SMALL_TERMINAL: i32 = 7;
pub const VARIABLE_RACE: i32 = 8;
const VARIABLE_MAGATAMA: i32 = 9;
pub const VARIABLE_NICKNAME: i32 = 10;
/// Items of downloadable content 10, named as another item without it.
const CONTENT_ITEMS: [i32; 5] = [0x59, 0x5A, 0x5B, 0x5C, 0x5D];
const ITEMS_CONTENT: i32 = 10;
const STAND_IN_ITEM: i32 = 0x5E;

/// The text of a message variable of kind `kind` with value `n`.
pub fn variable_text<C: ScriptProcessHost>(ctx: &mut C, kind: i32, n: i32) -> Option<String> {
    let plain = ctx.global().flag(name_tags::EDITION_FLAG);
    match kind {
        VARIABLE_NUMBER => Some(n.to_string()),
        VARIABLE_DEMON => match name_tags::demon_tag(n, plain) {
            Some(tag) => Some(ctx.localized(&tag)),
            None => {
                log::warn!("demon {n} has no name");
                None
            }
        },
        VARIABLE_SKILL => Some(ctx.localized(&name_tags::skill_tag(n, plain))),
        VARIABLE_TERMINAL => Some(ctx.localized(&format!("<NMLNM_L{n:04}>"))),
        VARIABLE_SMALL_TERMINAL => Some(ctx.localized(&format!("<SMLNM_L{n:04}>"))),
        VARIABLE_RACE => Some(ctx.localized(&name_tags::race_tag(n, plain))),
        VARIABLE_NICKNAME => {
            let names = ctx.global().names.clone();
            let language = ctx.text_language();
            Some(names.text(NameKind::Nick, 0, language, &|id| ctx.localized(id)))
        }
        VARIABLE_ITEM => {
            let content_item = CONTENT_ITEMS.contains(&n) && !ctx.has_content(ITEMS_CONTENT);
            let n = if content_item { STAND_IN_ITEM } else { n };
            Some(ctx.localized(&format!("<ITEM_L{n:04}>")))
        }
        4 => Some(lift::floor_name(n, ctx.text_language())),
        VARIABLE_MAGATAMA => Some(ctx.localized(&format!("<HEARTS_L{n:04}>"))),
        _ => {
            log::warn!("message variables of kind {kind} are not ported");
            None
        }
    }
}

/// Events a field goes on with after a level of the block puzzle.
const PUZZLE_EVENTS: i32 = 1000;

/// Play a level of the block puzzle.
pub fn call_puzzle<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>, level: i32) {
    fade_music_out(ctx);
    let f = ctx.field();
    f.next = (f.field, level + PUZZLE_EVENTS);
    let call = crate::puzzle_game::Call { level };
    sequence::call(s, crate::puzzle_game::SEQUENCE, Some(Rc::new(call) as CallData), 4, false);
}

/// Start event `event`; scripts end.
pub fn call_event<C: ScriptProcessHost>(s: &mut Scheduler<C>, event: i32) {
    sequence::call(s, event::SEQUENCE, Some(Rc::new(event)), 4, false);
}

/// Go to a field.
pub fn call_field<C: ScriptProcessHost>(
    ctx: &mut C,
    s: &mut Scheduler<C>,
    field: i32,
    area: i32,
    point: String,
) {
    fade_music_out(ctx);
    call(s, Entry { field, area, point, ..Entry::default() });
}

/// Fall to another area of the field.
pub fn fall<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>, area: i32, point: String) {
    let field = ctx.field().entry.field;
    call(s, Entry { field, area, point, fell: true, ..Entry::default() });
}

/// Whether the player came to this area by falling.
pub fn fell<C: ScriptProcessHost>(ctx: &mut C) -> bool {
    let f = ctx.field();
    f.entry.fell && !f.restoring
}

/// Stop the field's music, or fade it out.
pub fn end_music<C: ScriptProcessHost>(ctx: &mut C, fade: bool) {
    if fade {
        return fade_music_out(ctx);
    }
    let last = ctx.field().last_music;
    let (sounds, backend) = ctx.sounds();
    sounds.stop_music_number(backend, last);
    ctx.field().music = 0;
}

/// Keep the camera where camera `id` stands, looking at the player.
pub fn fix_camera<C: ScriptProcessHost>(ctx: &mut C, id: i32) {
    let Some(eye) = ctx.scene().camera_pos(id) else {
        return log::warn!("fixed camera: {id} is not a camera");
    };
    place_player(ctx);
    let w = &mut ctx.field().walk;
    w.fix_camera(eye);
    let view = w.camera_view();
    ctx.scene().follow = Some(view);
}

impl FieldState {
    /// The player walks about freely.
    pub fn in_control(&self) -> bool {
        self.phase == 6 && self.pad && self.battle.is_none()
    }

    /// Where the player (or the mark on the overview) is, and the camera's way.
    pub fn place(&self) -> ([f32; 3], f32) {
        self.overview.as_ref().map_or_else(|| (self.walk.pos, self.walk.camera()), |o| (o.pos, 0.0))
    }

    /// Whether the prompt is up.
    pub fn prompts(&self) -> bool {
        self.prompt.shown
    }

    pub fn in_battle(&self) -> bool {
        self.battle.is_some()
    }

    /// Another game begins.
    pub fn reset(&mut self) {
        let (loaded, search, look_record, talk) =
            (self.loaded, self.search, self.look_record, self.talk.entering());
        *self = Self { loaded, search, look_record, talk, ..Self::default() };
    }
}

/// Begin at a terminal, in a game that was loaded.
pub fn call_terminal<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, small: bool, terminal: i32) {
    ctx.field().reset();
    let Some(field) = ctx.terminal(small, terminal).map(|t| t.0).filter(|&f| f != 0) else {
        return log::error!("no field has terminal {terminal} (small: {small})");
    };
    ctx.load_event_bundle(&key(field));
    let kind = if small { SMALL_TERMINAL } else { TERMINAL };
    let doors = load_doors(ctx, field);
    let found = doors.into_iter().enumerate().find(|(_, d)| {
        (d.flag == 0 || ctx.global().flag(i32::from(d.flag)))
            && d.kind == field_files::DOOR_TERMINAL
            && d.event == kind
            && i32::from(d.leaves) == terminal
            && d.leads_to == LEADS_TO_FIELD
    });
    let Some((number, door)) = found else {
        return log::error!("field {field} has no door for terminal {terminal} (small: {small})");
    };
    ctx.field().area = 1;
    go_through(ctx, s, number, &door, field);
}

/// Back from a fountain or shop, to where it was entered from.
pub fn call_visited<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, v: Visit) {
    let f = ctx.field();
    let (loaded, search, look_record, talk) = (f.loaded, f.search, f.look_record, f.talk.entering());
    *f = FieldState { loaded, search, look_record, talk, ..FieldState::default() };
    ctx.load_event_bundle(&key(v.field));
    let doors = load_doors(ctx, v.field);
    let found = doors.into_iter().enumerate().find(|(_, d)| {
        (d.flag == 0 || ctx.global().flag(i32::from(d.flag)))
            && d.kind == field_files::DOOR_TERMINAL
            && i32::from(d.from) == v.area
            && (d.event, d.leaves) == (v.kind, v.number)
            && d.leads_to == LEADS_TO_FIELD
    });
    let Some((number, door)) = found else {
        return log::error!("field {} has no door for {v:?}", v.field);
    };
    ctx.field().area = v.area;
    go_through(ctx, s, number, &door, v.field);
}

/// Go on where a game was suspended.
pub fn call_place<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, at: &Place) {
    let f = ctx.field();
    let (loaded, search, look_record, talk) = (f.loaded, f.search, f.look_record, f.talk.entering());
    *f = FieldState { loaded, search, look_record, talk, ..FieldState::default() };
    ctx.field().dark = at.dark;
    if at.music != 0 {
        ctx.field().music = at.music;
    }
    let g = ctx.global();
    let kept = std::mem::replace(&mut g.chase, [0; crate::chase::KEPT_BYTES]);
    let hunted = kept.iter().any(|&b| b != 0) && g.flag(crate::chase::ABOUT_FLAG);
    let moves = g.flag(crate::chase::MOVES_FLAG);
    ctx.field().chase_kept = hunted.then_some((kept, moves));
    ctx.load_event_bundle(&key(at.field));
    let entry = Entry {
        field: at.field,
        area: at.area,
        point: String::new(),
        camera_mode: at.camera_mode,
        camera: format!("01cam_{:02}", at.camera),
        place: Some((at.pos, at.rot)),
        script: None,
        fell: false,
    };
    call(s, entry);
}

/// Start the event a door leads to; the field goes on after it.
fn start_event<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>, door: &Door, field: i32) {
    let event = i32::from(door.field);
    let back = if door.area == 0 && door.back != 0 { i32::from(door.back) } else { field };
    ctx.field().next = (back, event);
    fade_music_out(ctx);
    if !(0..PIPES).contains(&event) {
        return crate::pipe_game::call(s, event - PIPES, field);
    }
    sequence::call(s, event::SEQUENCE, Some(Rc::new(event)), 4, false);
}

fn is_overview(field: i32) -> bool {
    i16::try_from(field).is_ok_and(|f| OVERVIEWS.contains(&f))
}

/// The open door of the area named `name`.
fn find_door<C: ScriptProcessHost>(ctx: &mut C, name: &str) -> Option<usize> {
    let area = ctx.field().area;
    let doors = ctx.field().doors.clone();
    doors.iter().position(|d| {
        (d.flag == 0 || ctx.global().flag(i32::from(d.flag)))
            && i32::from(d.from) == area
            && d.name == name
            && door_script(d, false).is_some()
    })
}

/// The script procedure of a door.
fn door_script(d: &Door, overview: bool) -> Option<&'static str> {
    use field_files as f;
    Some(match d.kind {
        // Doors to the world's overview ask first.
        f::DOOR if overview => "dinwarp_label",
        f::DOOR if d.leads_to == LEADS_TO_FIELD && OVERVIEWS.contains(&d.field) => "dexitwarp_label",
        f::DOOR => "doorwarp_label",
        f::DOOR_RUN => "runwarp_label",
        f::DOOR_FALL => "anawarp_label",
        f::DOOR_JUMP => "tobiwarp_label",
        f::DOOR_LADDER => "hasigo_label",
        f::DOOR_WARP => "warp_label",
        _ => return None,
    })
}

/// What the player's step touches: scripts start and end.
fn check_ground<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>) {
    let f = ctx.field();
    let (old, pos) = match &f.overview {
        Some(o) => (o.old, o.pos),
        None => (f.walk.old, f.walk.pos),
    };
    for a in &mut f.areas {
        a.process = a.process.filter(|&p| s.exists(p));
    }
    let mut door = None;
    let mut look = None;
    let (field, area) = (f.field, f.area);
    for i in 0..f.areas.len() {
        // A hidden person's talk area does nothing.
        if let Some(b) = ctx.field().areas[i].person
            && ctx.global().blocks.get(field, (field, area), blocks::Kind::PersonOff, b)
        {
            continue;
        }
        let a = &mut ctx.field().areas[i];
        let touch = a.touch(old, pos);
        let (name, script) = (a.name.clone(), a.script.clone());
        // Standing in a ball, it is a person's record that is sought; else an area's.
        let what = if a.is_ball() && touch == Touch::Inside { LookFor::Person } else { LookFor::Area };
        if find_look(ctx.field(), &name, what).is_some() {
            if matches!(touch, Touch::Inside | Touch::Through) {
                look = Some(i);
            }
            continue;
        }
        match touch {
            Touch::Nothing => {}
            Touch::Through => {
                if let Some(script) = script {
                    start_area_script(ctx, s, i, &script);
                }
            }
            Touch::Inside => match (find_door(ctx, &name), script) {
                (Some(d), _) => {
                    ctx.field().door = Some(d);
                    door = Some(i);
                }
                (None, Some(script)) => start_area_script(ctx, s, i, &script),
                (None, None) => {}
            },
            // Leaving a ball ends only its own script (others of the same name, as the boxes' share, run on).
            Touch::Outside if ctx.field().areas[i].is_ball() => end_own_script(ctx, s, i),
            Touch::Outside => {
                if find_door(ctx, &name).is_none()
                    && let Some(script) = script
                {
                    end_area_script(ctx, s, i, &script);
                }
            }
        }
    }
    let label = |ctx: &mut C, i: usize| {
        let name = ctx.field().areas[i].name.clone();
        find_door(ctx, &name).and_then(|d| {
            let f = ctx.field();
            door_script(&f.doors[d], is_overview(f.field))
        })
    };
    if let Some(i) = look {
        // The script goes by the record found for the area's name, of either kind.
        let name = ctx.field().areas[i].name.clone();
        let f = ctx.field();
        f.look = find_look(f, &name, LookFor::Either);
        if let Some(id) = start_script(ctx, s, LOOK_SCRIPT) {
            let f = ctx.field();
            f.areas[i].process = Some(id);
            talk::started(f, i);
            (f.touched_look, f.look_exit) = (Some(i), false);
        }
        return;
    }
    if let Some(i) = ctx.field().touched_look.take() {
        end_area_script(ctx, s, i, LOOK_SCRIPT);
    }
    if let Some(i) = door {
        if let Some(script) = label(ctx, i) {
            start_area_script(ctx, s, i, script);
            ctx.field().touched_door = Some(i);
        }
    } else if let Some(i) = ctx.field().touched_door.take()
        && let Some(script) = label(ctx, i)
    {
        end_area_script(ctx, s, i, script);
    }
}

/// Which records a search by name finds: an area's, a person's, either.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LookFor {
    Area,
    Person,
    Either,
}

/// The record (by number) of what is to be looked at at the area named `name`: first by the packs of names, then by
/// the records' own names. The record found is kept; the packs follow the original's way of checking the kind of the
/// record last found rather than of the pack's own (the person search first takes the pack's when none was found
/// yet).
fn find_look(f: &mut FieldState, name: &str, what: LookFor) -> Option<usize> {
    use field_files::{LOOK_AT_AREA, LOOK_AT_PERSON};
    let kind_of =
        |f: &FieldState, n: i32| usize::try_from(n).ok().and_then(|n| f.looks.get(n)).map(|l| l.kind);
    let packs = f.look_packs.clone();
    for p in packs.iter().filter(|p| p.record != 0) {
        for _ in p.names.iter().filter(|(area, n)| *area == f.area && n == name) {
            let found = match what {
                LookFor::Either => true,
                LookFor::Area => {
                    f.look_record != NO_LOOK_RECORD && kind_of(f, f.look_record) == Some(LOOK_AT_AREA)
                }
                LookFor::Person => {
                    if f.look_record == NO_LOOK_RECORD {
                        f.look_record = p.record;
                    }
                    kind_of(f, f.look_record) == Some(LOOK_AT_PERSON)
                }
            };
            if found {
                f.look_record = p.record;
                return usize::try_from(p.record).ok();
            }
        }
    }
    let wanted = |k: i16| match what {
        LookFor::Area => k == LOOK_AT_AREA,
        LookFor::Person => k == LOOK_AT_PERSON,
        LookFor::Either => k == LOOK_AT_AREA || k == LOOK_AT_PERSON,
    };
    let n = f.looks.iter().position(|l| wanted(l.kind) && l.area == f.area && l.name == name)?;
    f.look_record = n as i32;
    Some(n)
}

/// Where line `line` of what is looked at goes on: after a message, by answer.
fn look_on<C: ScriptProcessHost>(ctx: &mut C, look: &Look, line: i32, answer: i32) -> i32 {
    let line = line as usize;
    let go = if line < FIRST_MESSAGE {
        let Some(l) = line.checked_sub(1).and_then(|i| look.flags.get(i)) else { return 0 };
        l.go[usize::from(l.flag != 0 && ctx.global().flag(i32::from(l.flag)))]
    } else {
        let Some(l) = look.messages.get(line - FIRST_MESSAGE) else { return 0 };
        l.go.get(answer.max(0) as usize).copied().unwrap_or(0)
    };
    i32::from(go)
}

/// The next line of what is looked at; arriving at a line changes its flags.
pub fn look_next<C: ScriptProcessHost>(ctx: &mut C, line: i32, answer: i32) -> i32 {
    let f = ctx.field();
    let Some(look) = f.look.and_then(|l| f.looks.get(l)).cloned() else { return 0 };
    let to = look_on(ctx, &look, line, answer);
    let arrived = usize::try_from(to).ok().and_then(|t| t.checked_sub(FIRST_MESSAGE));
    if to != LOOK_DOOR
        && let Some(l) = arrived.and_then(|i| look.messages.get(i))
    {
        if l.flags[0] != 0 {
            ctx.global().clear_flag(i32::from(l.flags[0]));
        }
        if l.flags[1] != 0 {
            ctx.global().set_flag(i32::from(l.flags[1]));
        }
        look_extra(ctx, usize::from(l.extra));
        if l.view != 0 {
            look_view(ctx, usize::from(l.view));
        }
    } else if to == 0 && !ctx.scene().following {
        reset_camera_mode(ctx);
    }
    to
}

/// Things lines of things to look at do besides: an item (number and how many).
const EXTRA_ITEM: i32 = 2;

fn look_extra<C: ScriptProcessHost>(ctx: &mut C, n: usize) {
    if n == 0 {
        return;
    }
    match ctx.field().look_extras.get(n).copied() {
        Some([EXTRA_ITEM, item, count, ..]) => ctx.global().add_item(item, count),
        Some([0, ..]) | None => {}
        Some([k, ..]) => log::warn!("extras of kind {k} of things to look at are not ported"),
    }
}

fn look_view<C: ScriptProcessHost>(ctx: &mut C, n: usize) {
    let Some(v) = ctx.field().look_views.get(n).cloned() else { return };
    let scene = ctx.scene();
    let player = scene.player;
    if let Some(u) = scene.player_unit() {
        u.shown = v.player;
    }
    if let Some(player) = player.filter(|_| !v.point.is_empty()) {
        let point = scene.search(&v.point);
        scene.place_unit(player, point);
    }
    if v.camera.is_empty() {
        scene.select_follow_camera();
        reset_camera_mode(ctx);
    } else {
        scene.select_camera_named(&v.camera);
    }
}

/// Put the camera that follows the player, or stands, where it belongs.
fn reset_camera_mode<C: ScriptProcessHost>(ctx: &mut C) {
    let w = &mut ctx.field().walk;
    if let Some(eye) = w.fixed() {
        w.fix_camera(eye);
        let view = w.camera_view();
        ctx.scene().follow = Some(view);
    } else {
        reset_camera(ctx);
    }
}

/// The kind (`column` 0) or message (1) of a line of what is looked at.
pub fn look_line<C: ScriptProcessHost>(ctx: &mut C, line: i32, column: i32) -> i32 {
    let f = ctx.field();
    let look = f.look.and_then(|l| f.looks.get(l));
    let i = usize::try_from(line).ok().and_then(|l| l.checked_sub(FIRST_MESSAGE));
    let Some(l) = look.zip(i).and_then(|(k, i)| k.messages.get(i)) else { return 0 };
    match column {
        0 => i32::from(l.kind),
        1 => i32::from(l.message),
        _ => 0,
    }
}

/// Which prompt what is looked at has.
pub fn look_prompt<C: ScriptProcessHost>(ctx: &mut C) -> i32 {
    let f = ctx.field();
    let Some(look) = f.look.and_then(|l| f.looks.get(l)).cloned() else { return 0 };
    let mut line = 1;
    // (A bound for files that go in circles; port design.)
    for _ in 0..FIRST_MESSAGE + MESSAGE_LINES {
        line = look_on(ctx, &look, line, 0);
        match line {
            0 => return 0,
            LOOK_DOOR if look.action == 0 => return NO_PROMPT,
            LOOK_DOOR => {
                let Some(d) = find_door(ctx, &look.name) else { return LOOK_DOOR };
                let f = ctx.field();
                let (overview, kind) = (is_overview(f.field), f.doors[d].kind);
                let exit = door_script(&f.doors[d], overview) == Some("dexitwarp_label");
                return match kind {
                    field_files::DOOR if overview => LOOK_DOOR + 7,
                    field_files::DOOR if exit => LOOK_DOOR + 6,
                    field_files::DOOR_JUMP => LOOK_DOOR + 2,
                    _ => LOOK_DOOR,
                };
            }
            l if l > LOOK_DOOR => return l,
            l if (l as usize) < FIRST_MESSAGE => {}
            l => match look.messages.get(l as usize - FIRST_MESSAGE).map(|m| m.kind) {
                Some(-1) => {}
                Some(0 | 1) => {
                    return match look.action {
                        0 => NO_PROMPT,
                        1 => 2,
                        2 => LOOK_DOOR,
                        3 => 1,
                        _ => 0,
                    };
                }
                _ => return 0,
            },
        }
    }
    0
}

/// Go on through the door of what is looked at.
pub fn look_door<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>) {
    let Some(i) = ctx.field().touched_look else { return };
    let name = ctx.field().areas[i].name.clone();
    let Some(d) = find_door(ctx, &name) else { return };
    let f = ctx.field();
    f.door = Some(d);
    let script = door_script(&f.doors[d], is_overview(f.field));
    f.look_exit = true;
    if let Some(script) = script {
        start_area_script(ctx, s, i, script);
    }
}

fn start_area_script<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>, area: usize, script: &str) {
    if let Some(id) = start_script(ctx, s, script) {
        let f = ctx.field();
        f.areas[area].process = Some(id);
        talk::started(f, area);
    }
}

fn end_area_script<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>, area: usize, script: &str) {
    ctx.field().areas[area].process = None;
    ctx.scene().script.clear();
    if let Some(id) = s.find_by_name(script) {
        s.kill(ctx, id, 0);
    }
}

/// End the script process area `area` started, if it still runs.
fn end_own_script<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>, area: usize) {
    if let Some(id) = ctx.field().areas[area].process.take()
        && s.exists(id)
    {
        s.kill(ctx, id, 0);
    }
}

/// The area whose script process `id` runs.
fn area_of<C: ScriptProcessHost>(ctx: &mut C, id: ProcessId) -> Option<usize> {
    ctx.field().areas.iter().position(|a| a.process == Some(id))
}

/// Whether the player faces the area whose script is running.
pub fn faces_area<C: ScriptProcessHost>(ctx: &mut C, id: ProcessId) -> bool {
    // On the overview the mark faces everything.
    if ctx.field().overview.is_some() {
        return true;
    }
    let Some(i) = area_of(ctx, id) else { return false };
    let Some((pos, way)) = ctx.scene().player_unit().map(|u| (u.place.pos, u.way())) else { return false };
    ctx.field().areas[i].faced(pos, way)
}

/// The same with a prompt for an area only somewhere in front.
pub fn prompt_loosely<C: ScriptProcessHost>(ctx: &mut C, id: ProcessId, message: i32) -> bool {
    let Some(i) = area_of(ctx, id) else { return false };
    let faced = ctx.field().overview.is_some()
        || ctx
            .scene()
            .player_unit()
            .map(|u| (u.place.pos, u.way()))
            .is_some_and(|(pos, way)| ctx.field().areas[i].faced_loosely(pos, way));
    faced && prompt_anywhere(ctx, message)
}

/// Show prompt `message` at the area whose script is running. Whether the player confirms.
pub fn prompt<C: ScriptProcessHost>(ctx: &mut C, id: ProcessId, message: i32) -> bool {
    if camp_holds(ctx) {
        return false;
    }
    if area_of(ctx, id).is_none() || !faces_area(ctx, id) {
        return false;
    }
    let shown = ctx.walk_input().shown;
    let confirmed = shown && (ctx.field().look_exit || ctx.name_pad(CONFIRM, 0, Check::Trigger));
    ctx.field().prompt.message = message;
    ctx.field().prompt.wanted = !confirmed;
    confirmed
}

/// The name of the area whose script is running.
fn area_name<C: ScriptProcessHost>(ctx: &mut C, id: ProcessId) -> Option<String> {
    area_of(ctx, id).map(|i| ctx.field().areas[i].name.clone())
}

/// The door the running script is about.
fn door_of<C: ScriptProcessHost>(ctx: &mut C, id: ProcessId) -> Option<usize> {
    if ctx.field().after.leaving {
        return ctx.field().door;
    }
    area_name(ctx, id).and_then(|n| find_door(ctx, &n))
}

/// Whether the door the running script is about has the warp's looks.
pub fn door_effect<C: ScriptProcessHost>(ctx: &mut C) -> i32 {
    let f = ctx.field();
    f.door.map_or(0, |d| i32::from(f.doors[d].event))
}

/// The player is back in control after a door's script: go on through the next door. Whether there is one.
fn leave_again<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>) -> bool {
    let after = ctx.field().after.clone();
    if after.flags & AFTER_DOOR == 0 {
        return false;
    }
    if after.flags & AFTER_SCRIPT != 0
        && let Some(id) = s.find_by_name(&after.script)
    {
        s.kill(ctx, id, 0);
    }
    let f = ctx.field();
    f.after = After::default();
    let area = f.area;
    let next =
        f.doors.get(after.door).filter(|d| i32::from(d.from) == area && d.kind == field_files::DOOR_WARP);
    if next.is_none() {
        log::warn!("no door to go on through");
        return false;
    }
    f.door = Some(after.door);
    f.after.leaving = true;
    start_script(ctx, s, "warp_label");
    true
}

/// A way out that leads elsewhere in the game's first edition (unless a flag says otherwise): field, area, its name,
/// that flag, the name of the other door, and the flag cleared on the way.
const OTHER_WAY: (i32, i32, &str, i32, &str, i32) = (18, 9, "01d_13", 0xE86, "01d_13a", 0x50C);

/// The door that door `d` stands for.
fn other_way<C: ScriptProcessHost>(ctx: &mut C, d: usize) -> usize {
    let (field, area, name, unless, other, cleared) = OTHER_WAY;
    let f = ctx.field();
    if (f.field, f.area) != (field, area) || f.doors[d].name != name {
        return d;
    }
    let g = ctx.global();
    if g.flag(name_tags::EDITION_FLAG) || g.flag(unless) {
        return d;
    }
    g.clear_flag(cleared);
    find_door(ctx, other).unwrap_or(d)
}

/// Go through the door of the area whose script is running.
pub fn enter_door<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) {
    let Some(d) = door_of(ctx, id) else {
        return log::error!("no door to go through");
    };
    let d = other_way(ctx, d);
    let field = ctx.field().field;
    let door = ctx.field().doors[d].clone();
    go_through(ctx, s, d, &door, field);
}

/// Begin opening the door of the area whose script is running.
pub fn open_door<C: ScriptProcessHost>(ctx: &mut C, id: ProcessId) {
    if let Some(o) = &mut ctx.field().overview {
        return o.leave();
    }
    let Some(d) = door_of(ctx, id) else { return };
    ctx.field().door = Some(d);
    let door = ctx.field().doors[d].clone();
    match door.kind {
        field_files::DOOR_WARP => sound(ctx, WARP_SOUND, true),
        field_files::DOOR => {
            sound(ctx, i32::from(door.sound), true);
            move_leaves(ctx, &door);
        }
        field_files::DOOR_RUN => {
            let turn = ctx.field().areas.iter().find(|a| a.name == door.name).map(|a| a.turn);
            ctx.field().passage = turn.map(Passage::Stairs);
            let mut tint = 0;
            if door.event == 1 {
                sound(ctx, WARP_SOUND, true);
                tint = STAIR_WARP;
            }
            ctx.fade().fade_out(tint, tint, tint, STAIR_FADE);
        }
        field_files::DOOR_FALL => {
            ctx.fade().set_color(0, 0, 0);
            place_player(ctx);
            let at = ctx.field().walk.pos;
            scene::add_box(ctx, "fldplayer", PIT.0, PIT.1, at, [0.0, 0.0, 0.0, 1.0]);
            sound(ctx, PIT_SOUND, true);
        }
        field_files::DOOR_LADDER => {
            let step = if door.event == 0 { -LADDER_STEP } else { LADDER_STEP };
            ctx.field().passage = Some(Passage::Ladder(step));
        }
        // The other ways do nothing here.
        _ => {}
    }
}

/// The door named `name` in this area opens by itself.
pub(crate) fn open_door_named<C: ScriptProcessHost>(ctx: &mut C, name: &str) {
    let Some(d) = find_door(ctx, name) else { return log::warn!("there is no door {name} to open") };
    let door = ctx.field().doors[d].clone();
    if door.kind == field_files::DOOR {
        sound(ctx, i32::from(door.sound), true);
        move_leaves(ctx, &door);
    }
}

/// Start the leaves of a door.
fn move_leaves<C: ScriptProcessHost>(ctx: &mut C, door: &Door) {
    let kinds = [door.event, door.leaves];
    let (field, area) = (ctx.field().field, ctx.field().area);
    let max = if HEAVY_DOORS.contains(&(field, area, door.name.as_str())) {
        HEAVY_DOOR
    } else if kinds.iter().any(|k| (SLOW_KIND..=SLOW_KIND + 3).contains(k)) {
        SLOW_DOOR
    } else {
        QUICK_DOOR
    };
    let rot = ctx.scene().objects().points.iter().find(|p| p.name == door.name).map(|p| p.rot);
    let Some(yaw) = rot.map(door_yaw) else { return };
    let f = ctx.field();
    for (n, (kind, name)) in kinds.into_iter().zip(&door.leaf_names).enumerate() {
        if kind == 0 || name.is_empty() || f.leaves.iter().any(|l| l.name == *name) {
            continue;
        }
        let step = leaf_step(kind, yaw);
        f.leaves.push(Leaf {
            name: name.clone(),
            step,
            at: [0.0; 3],
            ticks: 0,
            max,
            first: n == 0,
            closing: false,
        });
    }
}

/// How an area's model is shown (the original's modes): opaque, shown, see-through, fading in by 4 or 2, fading out
/// by 4 or 2, switched on or off, and moved to or away from its place.
const MODE_OPAQUE: u32 = 0;
const MODE_SHOWN: u32 = 1;
const MODE_CLEAR: u32 = 2;
const MODE_FADE_IN: u32 = 5;
const MODE_FADE_OUT: u32 = 6;
const MODE_SLOW_FADE_IN: u32 = 7;
const MODE_SLOW_FADE_OUT: u32 = 8;
const MODE_ON: u32 = 9;
const MODE_OFF: u32 = 10;
const MODE_PLACED: u32 = 11;
const MODE_AWAY: u32 = 12;
/// The modes scripts pick by speed (0 to 4) to show and to hide a block's models.
pub const SHOW_MODES: [u32; 5] = [MODE_SHOWN, MODE_FADE_IN, MODE_SLOW_FADE_IN, MODE_ON, MODE_PLACED];
pub const HIDE_MODES: [u32; 5] = [MODE_CLEAR, MODE_FADE_OUT, MODE_SLOW_FADE_OUT, MODE_OFF, MODE_AWAY];
/// A model's colour alpha when opaque.
const MODEL_OPAQUE: u8 = 0x80;
/// Models a hidden block leaves at entry: see-through, but switched off in field 8, field 18 areas 1, 2 and 7, and
/// field 28 areas 6, 9 and 10.
const OFF_AT_ENTRY: [(i32, &[i32]); 3] = [(8, &[]), (18, &[1, 2, 7]), (28, &[6, 9, 10])];
/// The blocks whose models may be hidden or moved at entry (`md_hoji_NN`, along `path_hoji_NN`).
/// The field and areas where paths turn parts too (elsewhere they only move them).
const TURNING: (i32, std::ops::RangeInclusive<i32>) = (20, 18..=20);
const ENTRY_BLOCKS: std::ops::Range<i32> = 1..blocks::BLOCKS;

/// A model of the area: its name, block, mode, colour alpha, and whether it was switched on or off.
#[derive(Clone, Debug, PartialEq)]
struct AreaModel {
    name: String,
    block: i32,
    mode: u32,
    alpha: u8,
    on: Option<bool>,
    /// The see-through alpha last given to the view (None: as its materials say).
    drawn: Option<f32>,
    run: Run,
}

/// How a model's animation runs: its mode, and its speed (1: as made).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Run {
    mode: u8,
    speed: f32,
}

/// The modes of an animation: running, starting by a twentieth or a fortieth a tick, stopped, stopping by a
/// twentieth or a fiftieth, held at rest, and let on to what follows.
const RUNS: u8 = 0;
const RUNS_UP: u8 = 1;
const RUNS_UP_SLOWLY: u8 = 2;
const STOPPED: u8 = 3;
const RUNS_DOWN: u8 = 4;
const RUNS_DOWN_SLOWLY: u8 = 5;
const HELD: u8 = 6;
const GOES_ON: u8 = 7;
/// The modes scripts pick by speed to run and to stop a model's animation.
const RUN_MODES: [u8; 5] = [RUNS, RUNS_UP, RUNS_UP_SLOWLY, HELD, GOES_ON];
const STOP_MODES: [u8; 3] = [STOPPED, RUNS_DOWN, RUNS_DOWN_SLOWLY];
/// The fields (and the one area of field 20) whose models have animations of their own.
const RUN_FIELDS: [i32; 11] = [31, 34, 35, 38, 39, 40, 41, 42, 43, 44, 45];
const RUN_AREA: (i32, i32) = (20, 5);

impl Run {
    fn new(mode: u8) -> Self {
        Self {
            mode,
            speed: if matches!(mode, RUNS | RUNS_DOWN | RUNS_DOWN_SLOWLY | GOES_ON) { 1.0 } else { 0.0 },
        }
    }

    /// One tick; `off`: scripts switched the block's animation off.
    fn tick(&mut self, off: bool) {
        if off {
            match self.mode {
                RUNS | RUNS_UP | RUNS_UP_SLOWLY => *self = Self::new(STOPPED),
                STOPPED => self.speed = 0.0,
                RUNS_DOWN => self.speed = (self.speed - 0.05).max(0.0),
                RUNS_DOWN_SLOWLY => self.speed = (self.speed - 0.02).max(0.0),
                _ => {}
            }
        } else {
            match self.mode {
                RUNS => self.speed = 1.0,
                RUNS_UP => self.speed = (self.speed + 0.05).min(1.0),
                RUNS_UP_SLOWLY => self.speed = (self.speed + 0.025).min(1.0),
                _ => {}
            }
        }
    }
}

/// Run or stop (`off`) the animation of the area's model `name`, the way `speed` says.
pub fn run_model<C: ScriptProcessHost>(ctx: &mut C, name: &str, off: bool, speed: i32) {
    let modes: &[u8] = if off { &STOP_MODES } else { &RUN_MODES };
    let mode = usize::try_from(speed).ok().and_then(|s| modes.get(s));
    if let (Some(&mode), Some(m)) = (mode, ctx.field().models.iter_mut().find(|m| m.name == name)) {
        m.run = Run::new(mode);
    }
}

/// One tick of the animations of the area's models that belong to a block, while they can be seen.
fn run_models<C: ScriptProcessHost>(ctx: &mut C) {
    let (field, area) = (ctx.field().field, ctx.field().area);
    if !RUN_FIELDS.contains(&field) && (field, area) != RUN_AREA {
        return;
    }
    for i in 0..ctx.field().models.len() {
        let m = &ctx.field().models[i];
        let block = m.block;
        if block < 1 || m.alpha == 0 {
            continue;
        }
        let off = ctx.global().blocks.get(field, (field, area), blocks::Kind::AnimationOff, block);
        let m = &mut ctx.field().models[i];
        m.run.tick(off);
        let (name, run) = (m.name.clone(), m.run);
        let state = format!("f{field:03}_{area:03}_{name}");
        ctx.scene_view().1.run_field_part(&name, &state, run.speed, run.mode == GOES_ON);
    }
}

impl AreaModel {
    fn new(name: String) -> Self {
        Self {
            block: blocks::block_of(&name),
            name,
            mode: MODE_OPAQUE,
            alpha: MODEL_OPAQUE,
            on: None,
            drawn: None,
            run: Run::new(RUNS),
        }
    }
}

/// Put a model in a mode; the modes that show it whole (or switch it) first give its materials back.
fn set_model_mode<C: ScriptProcessHost>(ctx: &mut C, i: usize, mode: u32) {
    let m = &mut ctx.field().models[i];
    let restores = mode < MODE_CLEAR || (MODE_ON..=MODE_AWAY).contains(&mode);
    if m.mode != mode && restores && m.drawn.is_some() {
        m.drawn = None;
        let name = m.name.clone();
        ctx.scene_view().1.field_part_alpha(&name, None);
    }
    ctx.field().models[i].mode = mode;
}

/// Put the current area's models of `block` in `mode`.
pub fn set_block_mode<C: ScriptProcessHost>(ctx: &mut C, block: i32, mode: u32) {
    for i in 0..ctx.field().models.len() {
        if ctx.field().models[i].block == block {
            set_model_mode(ctx, i, mode);
        }
    }
}

/// At entry: blocks left at their path's end are moved there, and hidden blocks' models are hidden.
fn set_up_models<C: ScriptProcessHost>(ctx: &mut C, field: i32, area: i32) {
    ctx.scene().paths_turn_parts = field == TURNING.0 && TURNING.1.contains(&area);
    for block in ENTRY_BLOCKS {
        let place = (field, area);
        if ctx.global().blocks.get(field, place, blocks::Kind::AtPathEnd, block) {
            let path = format!("path_hoji_{block:02}");
            if !ctx.scene().part_at_path_end(&format!("md_hoji_{block:02}"), &path) {
                log::warn!("field {field} area {area}: no path {path}");
            }
        }
        if ctx.global().blocks.get(field, place, blocks::Kind::ModelOff, block) {
            let off = OFF_AT_ENTRY
                .iter()
                .any(|&(f, areas)| f == field && (areas.is_empty() || areas.contains(&area)));
            let mode = if off { MODE_OFF } else { MODE_CLEAR };
            let name = format!("md_hoji_{block:02}");
            match ctx.field().models.iter().position(|m| m.name == name) {
                Some(i) => set_model_mode(ctx, i, mode),
                None => log::warn!("field {field} area {area}: no model {name}"),
            }
        }
    }
}

/// One tick of the area's models in their modes.
fn tick_models<C: ScriptProcessHost>(ctx: &mut C) {
    for i in 0..ctx.field().models.len() {
        let m = ctx.field().models[i].clone();
        let alpha = |v: i32| v as u8;
        let (see_through, switch) = match m.mode {
            MODE_OPAQUE => {
                ctx.field().models[i].alpha = MODEL_OPAQUE;
                (false, None)
            }
            MODE_SHOWN => {
                ctx.field().models[i].alpha = MODEL_OPAQUE;
                (true, Some(true))
            }
            MODE_CLEAR => {
                ctx.field().models[i].alpha = 0;
                (true, None)
            }
            MODE_FADE_IN | MODE_SLOW_FADE_IN => {
                let step = if m.mode == MODE_FADE_IN { 4 } else { 2 };
                let cur = i32::from(m.alpha);
                let v = if cur > 0x7F { cur } else { cur + step };
                ctx.field().models[i].alpha = alpha(v.min(i32::from(MODEL_OPAQUE)));
                (true, None)
            }
            MODE_FADE_OUT | MODE_SLOW_FADE_OUT => {
                let step = if m.mode == MODE_FADE_OUT { 4 } else { 2 };
                let cur = i32::from(m.alpha);
                ctx.field().models[i].alpha = alpha(if cur == 0 { 0 } else { cur - step });
                (true, None)
            }
            MODE_ON => (false, Some(true)),
            MODE_OFF => (false, Some(false)),
            k => {
                log::warn!("model {}: mode {k} is not ported", m.name);
                ctx.field().models[i].mode = MODE_OPAQUE;
                (false, None)
            }
        };
        if let Some(on) = switch
            && m.on != Some(on)
        {
            ctx.field().models[i].on = Some(on);
            ctx.scene_view().1.show_field_part(&m.name, on);
        }
        if see_through {
            let a = f32::from(ctx.field().models[i].alpha) / f32::from(MODEL_OPAQUE);
            let drawn = (a < 1.0).then_some(a);
            if drawn != ctx.field().models[i].drawn {
                ctx.field().models[i].drawn = drawn;
                ctx.scene_view().1.field_part_alpha(&m.name, drawn);
            }
        }
    }
}

/// One tick of the leaves that open (and, in a chase, slide shut again).
fn tick_leaves<C: ScriptProcessHost>(ctx: &mut C) {
    let chased = ctx.global().flag(QUICK_DOORS_FLAG);
    let mut leaves = std::mem::take(&mut ctx.field().leaves);
    leaves.retain_mut(|l| {
        if !l.tick(chased) {
            return false;
        }
        ctx.scene().place_part(&l.name, l.at);
        true
    });
    ctx.field().leaves = leaves;
}

impl Leaf {
    /// One tick, in a chase or not; whether it is still open or moving.
    fn tick(&mut self, chased: bool) -> bool {
        if self.ticks as i32 >= if self.closing { QUICK_DOOR } else { self.max } {
            if self.closing {
                return false;
            }
            if chased {
                (self.closing, self.ticks) = (true, 0);
            }
            return true;
        }
        let slow = self.max == SLOW_DOOR && !self.closing;
        let share = if slow { SLOW_LEAF[self.ticks % SLOW_LEAF.len()] } else { 1.0 };
        let twice = if chased && self.first && !slow { 2.0 } else { 1.0 };
        let way = if self.closing { -1.0 } else { 1.0 };
        for (at, step) in self.at.iter_mut().zip(self.step) {
            *at += step * share * twice * way;
        }
        self.ticks += 1;
        true
    }
}

/// How many ticks the door last touched takes to open.
pub fn door_time<C: ScriptProcessHost>(ctx: &mut C) -> i32 {
    let f = ctx.field();
    let Some(d) = f.door.map(|d| &f.doors[d]) else { return 0 };
    match (d.kind, d.event, d.leaves) {
        (field_files::DOOR, 5 | 6, _) | (field_files::DOOR, _, 5 | 6) => SLOW_DOOR,
        (field_files::DOOR, ..) => QUICK_DOOR,
        _ => 0,
    }
}

/// Look at the door of the area whose script is running, without the player.
pub fn door_camera<C: ScriptProcessHost>(ctx: &mut C, id: ProcessId) {
    let Some(d) = area_name(ctx, id).and_then(|n| find_door(ctx, &n)) else { return };
    let door = ctx.field().doors[d].clone();
    if door.leads_to == LEADS_TO_FIELD && door.camera_mode == CAMERA_AT_DOOR {
        let scene = ctx.scene();
        scene.select_camera_named(&door.camera);
        if let Some(u) = scene.player_unit() {
            u.shown = false;
        }
    }
}

/// Load the picture a script names by its old path (`/fld/f/f001/name.tmx`, `/event/e601/name.tmx`).
/// Whether a picture darkens the sky filter (from when one is shown until one is removed).
fn picture_darkens<C: ScriptProcessHost>(ctx: &mut C) -> bool {
    ctx.field().picture_darkens
}

/// The place of person `person` among the area's people and boxes, in the order of their points.
pub fn person_slot(f: &FieldState, person: usize) -> Option<usize> {
    let point = f.people.get(person)?.point;
    let before = f.people.iter().filter(|p| p.point < point).count();
    Some(before + f.boxes.iter().filter(|b| b.point < point).count())
}

impl FieldState {
    /// Add a ground area (a treasure box's).
    pub fn add_area(&mut self, a: ground::Area) {
        self.areas.push(a);
    }

    /// The treasure number of the box whose script process `id` runs.
    pub fn treasure_of(&self, id: ProcessId) -> Option<u32> {
        self.areas.iter().find(|a| a.process == Some(id)).and_then(|a| a.treasure)
    }

    /// The last picture loaded is the one that does not darken the sky (or not).
    pub fn set_plain_picture(&mut self, plain: bool) {
        self.plain_picture = plain;
    }

    /// A picture is shown this tick.
    pub fn picture_shown(&mut self) {
        if !self.plain_picture {
            self.picture_darkens = true;
        }
    }

    /// A picture was removed; whether it was the last.
    pub fn picture_removed(&mut self) -> bool {
        self.picture_darkens = false;
        self.pictures = (self.pictures - 1).max(0);
        self.pictures == 0
    }
}

pub fn load_picture<C: ScriptProcessHost>(ctx: &mut C, path: &str) -> i32 {
    let path = path.to_lowercase();
    let path = path.rsplit_once('.').map_or(path.as_str(), |p| p.0);
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    let bundle = match parts.as_slice() {
        ["fld", _, bundle, ..] | ["event", bundle, ..] => bundle,
        // The guest's partner, the only picture battles show.
        ["battle", _] => "extrar_o",
        _ => {
            log::warn!("picture {path} is not ported");
            return 0;
        }
    };
    ctx.field_view().load_picture(bundle, &format!("dds3data{path}"))
}

/// The prompt's process.
fn run_prompt<C: ScriptProcessHost>(ctx: &mut C, _: &mut Scheduler<C>, _: ProcessId) -> Option<ProcessFn<C>> {
    let p = ctx.field().prompt;
    if p.wanted {
        let n = p.message.max(1);
        if !p.shown {
            let text = ctx.name_text(&format!("PANELMES_L{n:04}"));
            ctx.field_view().show_prompt(&format!("<material=\"TMC00\">{text}"));
        }
        ctx.field().prompt = Prompt { wanted: false, shown: true, ..p };
    } else if p.shown {
        ctx.field_view().hide_prompt();
        ctx.field().prompt.shown = false;
    }
    None
}

/// Go to another area of the field.
pub fn call_area<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>, area: i32, point: String) {
    let field = ctx.field().field;
    call(s, Entry { field, area, point, ..Entry::default() });
}

/// Play or stop the field's sound `n`.
pub fn sound<C: ScriptProcessHost>(ctx: &mut C, n: i32, play: bool) {
    let f = ctx.field();
    let (field, area, base) = (f.field, f.area - 1, f.sounds);
    let g = ctx.global();
    let found = if play {
        field_music::sound(field, area, base, n, g)
    } else {
        field_music::stop(field, area, base, n, g)
    };
    let Some((is_id, v)) = found else { return };
    let (sounds, backend) = ctx.sounds();
    match (play, is_id) {
        (true, true) => sounds.play_effect_with_id(backend, v),
        (true, false) => sounds.play_effect(backend, v),
        (false, true) => sounds.stop_effects(backend, v),
        (false, false) => {
            let id = sounds.effect_id(v);
            sounds.stop_effects(backend, id);
        }
    }
}

/// Play motion sound `n`, `sub`.
pub fn motion_sound<C: ScriptProcessHost>(ctx: &mut C, n: i32, sub: i32) {
    let id = field_music::motion_sound(n, sub);
    let (sounds, backend) = ctx.sounds();
    sounds.play_effect_with_id(backend, id);
}

/// Stop motion sound `n`, `sub` (and music playing under its id).
pub fn stop_motion_sound<C: ScriptProcessHost>(ctx: &mut C, n: i32, sub: i32) {
    let id = field_music::motion_sound(n, sub);
    let (sounds, backend) = ctx.sounds();
    sounds.stop_sound(backend, id);
}

/// The motion sound in field 37 area 7 that marks the end of a fight there, for a look of the field's.
const MARKING_SOUND: (i32, i32, i32) = (37, 7, 0x4C);

/// What follows motion sound `n` of a script.
pub fn after_motion_sound<C: ScriptProcessHost>(ctx: &mut C, n: i32) {
    let f = ctx.field();
    if (f.field, f.area, n) == MARKING_SOUND {
        log::info!("field 37: the look this sound marks is not ported yet");
    }
}

/// The script's music command: music id `id` from now on.
pub fn play_field_music<C: ScriptProcessHost>(ctx: &mut C, id: i32) {
    ctx.field().music = id;
    play_music(ctx);
}

/// The place title process.
const TITLE_PROCESS: &str = "PlaceTitle";
const TITLE_PRIORITY: u32 = 0x2B0A;
/// Places with a title card of their own.
const SPECIAL_TITLES: std::ops::RangeInclusive<i32> = 0x28..=0x2D;

/// Where the place title stands: the place, the ticks still to wait, and whether it has been prepared and started.
struct Title {
    place: i32,
    wait: i32,
    step: u8,
}

/// Show the title of `place` after `wait` ticks.
pub fn start_title<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>, place: i32, wait: i32) {
    if !ctx.field_view().create_place_title() || s.find_by_name(TITLE_PROCESS).is_some() {
        return;
    }
    let data = Box::new(Title { place, wait, step: 0 });
    s.start(TITLE_PROCESS, TITLE_PRIORITY, 0, 1, Some(ProcessFn(title::<C>)), None, Some(data));
}

fn title<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    let t = s.data_mut(id)?.downcast_mut::<Title>()?;
    match t.step {
        0 => {
            t.step = 1;
            ctx.field_view().set_place_title(t.place, SPECIAL_TITLES.contains(&t.place));
        }
        1 => {
            t.wait -= 1;
            if t.wait <= 0 {
                t.step = 2;
                ctx.field_view().play_place_title();
            }
        }
        2 => {
            if !ctx.field_view().place_title_playing() {
                t.step = 3;
            }
        }
        _ => {
            ctx.field_view().destroy_place_title();
            s.request_end(id);
        }
    }
    None
}

fn fade_music_out<C: ScriptProcessHost>(ctx: &mut C) {
    let last = ctx.field().last_music;
    if last != 0 {
        let (sounds, backend) = ctx.sounds();
        sounds.fade_out_music_number(backend, last);
    }
    let f = ctx.field();
    if f.music > 0x7F {
        f.music = FIRST_MUSIC;
    }
    f.last_music = 0;
}

fn start<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, back: bool, data: Option<CallData>) -> i32 {
    let f = ctx.field();
    if back {
        // Rebuilt as it was left: the same entry, the player where they stood. The rotation is given half a turn
        // the other way, as placing the player adds one; no entry script.
        let Some((pos, rot, heading)) = f.left_at else {
            log::error!("field rebuilt without a place it was left at");
            return 1;
        };
        log::info!("field {} area {} rebuilt", f.entry.field, f.entry.area);
        f.entry.place = Some((pos, scene::quat_mul(scene::quat_y(std::f32::consts::PI), rot)));
        f.entry.script = None;
        (f.restoring, f.restore_heading) = (true, Some(heading));
    } else {
        let Some(entry) = data.as_ref().and_then(|d| d.downcast_ref::<Entry>()).cloned() else {
            log::error!("field entered without a place");
            return 1;
        };
        log::info!("field {} area {} at {}", entry.field, entry.area, entry.point);
        (f.entry, f.restoring, f.restore_heading, f.passage) = (entry, false, None, None);
    }
    let field = ctx.field().entry.field;
    for key in sound_packs::of_field(field) {
        ctx.sounds().0.load_effects(&key);
    }
    let f = ctx.field();
    f.phase = 0;
    s.start(PROCESS, PRIORITY, 0, 0, Some(ProcessFn(run::<C>)), None, None);
    if s.find_by_name(SKY_PROCESS).is_none() {
        s.start(SKY_PROCESS, SKY_PRIORITY, 0, 0, Some(ProcessFn(draw_sky::<C>)), None, None);
    }
    1
}

/// The camp menu over a field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum CampState {
    #[default]
    Closed,
    Opening(i32),
    Open,
}

#[derive(Clone, Debug, Default)]
enum MapState {
    #[default]
    Closed,
    Opening(i32),
    Open(Box<MapScreen>),
}

/// The map's button, and the field standing still while the map is open. Whether it does.
fn map_button<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>) -> bool {
    match std::mem::take(&mut ctx.field().map) {
        MapState::Closed => {
            let f = ctx.field();
            let free = f.phase == 6
                && f.pad
                // (The wait is counted down after this.)
                && f.camp_wait <= 1
                && f.battle.is_none()
                && f.look.is_none()
                && matches!(f.camp, CampState::Closed)
                && map_screen::offered(f.field, f.area);
            if !(free && ctx.name_pad(map_screen::MAP.0, map_screen::MAP.1, Check::Trigger)) {
                return false;
            }
            script_control(ctx, false);
            ctx.fade().fade_out(0, 0, 0, CAMP_DARK);
            let f = ctx.field();
            (f.map, f.camp_wait) = (MapState::Opening(CAMP_WAIT), CAMP_REST);
        }
        MapState::Opening(n) if n > 1 => ctx.field().map = MapState::Opening(n - 1),
        MapState::Opening(_) => {
            let f = ctx.field();
            let at = map_screen::Whereabouts {
                field: f.field,
                area: f.area,
                block: f.map_block,
                pos: [f.walk.pos[0], f.walk.pos[2]],
                heading: f.walk.heading,
                camera: f.walk.camera(),
                dark: f.dark && f.lit_sky == 0,
            };
            match map_screen::open(ctx, at) {
                Some(m) => ctx.field().map = MapState::Open(Box::new(m)),
                None => {
                    close_map(ctx);
                    return true;
                }
            }
            ctx.field_view().hide_prompt();
            ctx.field_view().show_location(None, [0, 0]);
            ctx.field_view().show_moon(None);
            ctx.set_scene_aside(true);
            ctx.fade().fade_in_from_current(CAMP_DARK);
        }
        MapState::Open(mut m) => {
            if sequence::next_sequence(s) == -1 && map_screen::tick(ctx, &mut m) {
                ctx.field().map = MapState::Open(m);
            } else {
                ctx.set_scene_aside(false);
                close_map(ctx);
            }
        }
    }
    true
}

/// Back to the field from the map.
fn close_map<C: EventHost>(ctx: &mut C) {
    ctx.field_view().show_map(None);
    script_control(ctx, true);
    ctx.fade().fade_out_from_current(0);
    ctx.fade().fade_in_from_current(CAMP_BACK);
    let f = ctx.field();
    f.camp_wait = CAMP_REST;
    if let Some(name) = guide::of_field(f.field) {
        ctx.guide(GuideOp::Idle(name));
    }
}

/// Development: put the player where the script to try starts, or start it.
fn try_script<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>) {
    if ctx.field().tried_script.is_none() || !ctx.field().in_control() {
        return;
    }
    let Some(name) = ctx.field().tried_script.take() else { return };
    let areas = &ctx.field().areas;
    let at = areas.iter().find(|a| a.script.as_deref() == Some(name.as_str())).map(ground::Area::stand_at);
    match at {
        Some((at, way)) => {
            let heading = way[0].atan2(-way[2]).to_degrees();
            log::info!("script {name}: the player is put at {at:?}, heading {heading}");
            ctx.field().walk.place(at, heading);
        }
        None => {
            log::info!("script {name} is started by itself");
            start_script(ctx, s, &name);
        }
    }
}

/// Opening the menu: its button (in its own context), the ticks the picture takes to go dark and those until it
/// opens, those the button rests, and those the field takes to come back.
const MENU: (u32, i32) = (0, 1);
const CAMP_SOUND: i32 = 0xE;
const CAMP_DARK: u16 = 4;
const CAMP_WAIT: i32 = 5;
const CAMP_REST: i32 = 4;
const CAMP_BACK: u16 = 8;

/// The camp menu's button, and the field standing still while the menu is open. Whether it does.
fn camp_menu<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>) -> bool {
    match ctx.field().camp {
        CampState::Closed => {
            let f = ctx.field();
            f.camp_wait = (f.camp_wait - 1).max(0);
            // Not while scripts or something looked at hold the player, nor before the Vortex World.
            let free = f.phase == 6 && f.pad && f.camp_wait == 0 && f.battle.is_none() && f.look.is_none();
            if !(free && vortex(f.field) && ctx.name_pad(MENU.0, MENU.1, Check::Trigger)) {
                return false;
            }
            let (sounds, backend) = ctx.sounds();
            sounds.play_effect(backend, CAMP_SOUND);
            script_control(ctx, false);
            ctx.fade().fade_out(0, 0, 0, CAMP_DARK);
            let f = ctx.field();
            (f.camp, f.camp_wait) = (CampState::Opening(CAMP_WAIT), CAMP_REST);
        }
        CampState::Opening(n) if n > 1 => ctx.field().camp = CampState::Opening(n - 1),
        CampState::Opening(_) => {
            ctx.field().camp = CampState::Open;
            ctx.field_view().hide_prompt();
            ctx.field_view().show_location(None, [0, 0]);
            ctx.field_view().show_moon(None);
            ctx.set_scene_aside(true);
            ctx.fade().fade_in_from_current(CAMP_DARK);
            camp::open(ctx, s);
        }
        CampState::Open => {
            if camp::is_open(s) {
                return true;
            }
            ctx.set_scene_aside(false);
            ctx.field().camp = CampState::Closed;
            if sequence::next_sequence(s) != -1 {
                return true;
            }
            script_control(ctx, true);
            ctx.fade().fade_out_from_current(0);
            ctx.fade().fade_in_from_current(CAMP_BACK);
        }
    }
    true
}

/// Whether the camp menu is open, or about to be.
fn camp_holds<C: ScriptProcessHost>(ctx: &mut C) -> bool {
    let f = ctx.field();
    f.camp != CampState::Closed || !matches!(f.map, MapState::Closed)
}

/// A spell cast from the menu: its wearing off is no longer to be told.
pub fn spell_cast<C: ScriptProcessHost>(ctx: &mut C, skill: u16) {
    if let Some(bit) = camp_rules::spell(skill) {
        // The field's flags go the other way round.
        ctx.field().spells_ended &= !(8 / bit);
        if bit == SPELL_LIGHTOMA {
            sound(ctx, LIGHT_SOUND, true);
        }
    }
}

/// Keep the game suspended where the player is. Whether it was written.
pub fn suspend<C: EventHost>(ctx: &mut C) -> bool {
    ctx.set_scene_aside(false);
    let player = ctx.scene().player_unit().map(|u| (u.place.pos, u.place.rot));
    ctx.set_scene_aside(true);
    let Some((pos, rot)) = player else {
        log::error!("no player to suspend the game with");
        return false;
    };
    let f = ctx.field();
    let place = f.overview.as_ref().map_or_else(|| f.walk.names(), |o| o.names()).0;
    let camera = f.entry.camera.rsplit('_').next().and_then(|n| n.parse().ok()).unwrap_or(0);
    let place = Place {
        field: f.field,
        area: f.area,
        music: f.music,
        pos,
        rot,
        camera,
        camera_mode: f.entry.camera_mode,
        name: place.map_or(0, i32::from),
        dark: f.dark,
    };
    hunter::keep(ctx);
    ctx.suspend_game(place)
}

fn end<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>) -> i32 {
    ctx.guide(GuideOp::Off);
    camp::close(ctx, s);
    if matches!(std::mem::take(&mut ctx.field().map), MapState::Open(_)) {
        ctx.field_view().show_map(None);
        ctx.set_scene_aside(false);
    }
    if std::mem::take(&mut ctx.field().camp) == CampState::Open {
        ctx.set_scene_aside(false);
    }
    // Where the player stood and how they faced, for rebuilding the field as it was.
    if let Some(u) = ctx.scene().player_unit() {
        let (pos, rot, heading) = (u.place.pos, scene::quat_normalized(u.place.rot), u.heading());
        ctx.field().left_at = Some((pos, rot, heading));
    }
    s.kill_by_name(ctx, PROCESS, 1);
    s.kill_by_name(ctx, SKY_PROCESS, 1);
    s.kill_by_name(ctx, PROMPT_PROCESS, 1);
    if ctx.field().prompt.shown {
        ctx.field_view().hide_prompt();
    }
    ctx.field().prompt = Prompt::default();
    s.kill_by_name(ctx, ADDRESS_PROCESS, 1);
    ctx.field_view().show_location(None, [0, 0]);
    show_moon(ctx, false);
    for id in std::mem::take(&mut ctx.field().scripts) {
        if s.exists(id) {
            s.kill(ctx, id, 0);
        }
    }
    ctx.field().encounters = false;
    ctx.field_view().remove_pictures();
    ctx.field().picture_darkens = false;
    ctx.scene().begin(0);
    0
}

fn check<C: EventHost>(_: &mut C, _: &mut Scheduler<C>) -> i32 {
    0
}

fn run<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    if sequence::next_sequence(s) != -1 {
        return None;
    }
    try_script(ctx, s);
    if map_button(ctx, s) || camp_menu(ctx, s) {
        return None;
    }
    ctx.scene().sky.breathe();
    if ctx.field().phase > 1 {
        tick_ride(ctx);
        tick_leaves(ctx);
        tick_models(ctx);
        run_models(ctx);
        field_effects::tick(ctx);
    }
    let phase = ctx.field().phase;
    // A rebuilt field: the player faces the nearest of eight ways to how they faced when it was left (at the start
    // of this tick, so whatever the area's script did to the facing before is undone).
    if phase == 3
        && let Some(h) = ctx.field().restore_heading.take()
        && ctx.field().overview.is_none()
        && let Some(u) = ctx.scene().player_unit()
    {
        u.place.rot = scene::quat_y(walk::snapped(h, 8) * HALF_TURN / 180.0);
    }
    match phase {
        0 => {
            let k = key(ctx.field().entry.field);
            ctx.load_event_bundle(&k);
        }
        1 => {
            let f = ctx.field();
            if f.loaded < FIRST_LOAD_TICKS {
                f.loaded += 1;
                return None;
            }
            f.gradual_sky = false;
            f.starting = true;
            let through = f.field == f.entry.field && !f.restoring;
            if !f.restoring {
                f.old_area = f.area - 1;
            }
            enter(ctx);
            let from = ctx.field().old_area;
            hunter::enter(ctx, from, through);
            if s.find_by_name(PROMPT_PROCESS).is_none() {
                let f = ProcessFn(run_prompt::<C>);
                s.start(PROMPT_PROCESS, PROMPT_PRIORITY, 1, 1, Some(f), None, None);
            }
            init_panels(ctx, s);
            ctx.fade().fade_out_from_current(0);
        }
        2 => run_start_script(ctx, s),
        3 => {
            ctx.field().starting = false;
            if ctx.field().restoring {
                continue_music(ctx);
            } else {
                play_music(ctx);
            }
        }
        5 => {
            let train = (ctx.field().field, ctx.field().area) == TRAIN;
            if !train && !ctx.fade().is_fading() {
                ctx.fade().fade_in_from_current(FADE_IN);
            }
            // A running script gives the player control itself.
            if s.find_by_priority(SCRIPT_PRIORITY as i32).is_none() {
                set_control(ctx, true);
            }
            ctx.field().encounters = true;
        }
        6 => {
            ctx.field().gradual_sky = true;
            if ctx.field().pad && leave_again(ctx, s) {
                return None;
            }
            talk::hold_player(ctx);
            count_steps(ctx, s);
            // An encounter: its blur starts and the field leaves for the battle (no walking this tick).
            if ctx.field().battle.is_some() {
                ctx.scene().effects.encounter.start(true);
                ctx.field().phase = 7;
                return None;
            }
            if !hunter::reeling(ctx) {
                walk(ctx);
            }
            hunter::tick(ctx);
            if ctx.field().pad {
                check_ground(ctx, s);
            }
            if !talk::quiet(s) {
                talk::tick(ctx);
                let running = ctx.field().pad;
                treasure::tick(ctx, running);
            }
            camera(ctx);
            talk::show_bodies(ctx);
            talk::draw(ctx);
            return None;
        }
        7..=9 => {
            leave_for_battle(ctx, s, id);
            return None;
        }
        _ => {}
    }
    if matches!(phase, 2 | 5) {
        camera(ctx);
    }
    ctx.field().phase += 1;
    None
}

/// Give the player control of their unit, or take it.
fn set_control<C: ScriptProcessHost>(ctx: &mut C, on: bool) {
    place_player(ctx);
    pause_steps(ctx);
    ctx.field().pad = on;
    if ctx.field().overview.is_some() {
        if on && let Some(o) = &mut ctx.field().overview {
            o.give_control();
        }
        let (scene, view) = ctx.scene_view();
        if let Some(id) = scene.player {
            view.hold_motion(id, !on);
        }
        return;
    }
    if on {
        ctx.field().walk.give_control();
    }
    let control = on.then(|| ctx.field().walk.controlled());
    if let Some(u) = ctx.scene().player_unit() {
        u.controlled = control;
    }
}

/// One tick of the mark on the overview.
fn move_mark<C: ScriptProcessHost>(ctx: &mut C) {
    let input = ctx.walk_input();
    let f = ctx.field();
    let pad = f.pad;
    let Some(o) = &mut f.overview else { return };
    if pad {
        o.tick(&input);
    } else {
        o.tick_waiting();
    }
    let (pos, shown, size) = (o.pos, o.shown(), o.size());
    if let Some(u) = ctx.scene().player_unit() {
        u.place.pos = pos;
        if pad {
            u.shown = true;
        }
        if let Some(c) = &mut u.controlled {
            c.pos.to(shown);
            if let Some(m) = &mut c.mark {
                m.size.to(size);
            }
        }
    }
}

/// Scripts give the player control and take it.
pub fn script_control<C: ScriptProcessHost>(ctx: &mut C, on: bool) {
    place_player(ctx);
    let free = ctx.scene().following;
    if ctx.field().overview.is_none() {
        let change = ctx.field().walk.held_motion(free);
        change_motion(ctx, change);
    }
    set_control(ctx, on);
}

/// Without control, the player is where scripts put them.
fn place_player<C: ScriptProcessHost>(ctx: &mut C) {
    let control = ctx.field().pad;
    let Some(u) = ctx.scene().player_unit() else { return };
    let (pos, heading, scripted) = (u.place.pos, u.heading(), u.take_scripted());
    let w = &mut ctx.field().walk;
    if scripted {
        w.forget_motion();
    }
    if !control {
        w.place(pos, heading);
    }
}

pub(crate) fn change_motion<C: ScriptProcessHost>(ctx: &mut C, change: MotionChange) {
    let Some((motion, blend)) = change else { return };
    let (scene, view) = ctx.scene_view();
    if let Some(u) = scene.player_unit() {
        u.set_motion(motion);
        view.change_motion(u.id, motion, blend);
    }
}

/// How the player goes on by themselves.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Passage {
    /// Along stairs: the way they lead (degrees).
    Stairs(f32),
    /// On a ladder: up or down by this much a tick.
    Ladder(f32),
}

/// Show the player where they have walked.
fn show_walked<C: ScriptProcessHost>(ctx: &mut C) {
    let w = &ctx.field().walk;
    let (pos, shown, heading) = (w.pos, w.shown(), w.heading);
    if let Some(u) = ctx.scene().player_unit() {
        u.shown = true;
        u.stand(pos, heading);
        if let Some(c) = &mut u.controlled {
            c.pos.to(shown);
            c.heading.to(heading);
        }
    }
}

/// One tick of the player.
fn walk<C: ScriptProcessHost>(ctx: &mut C) {
    if ctx.field().overview.is_some() {
        return move_mark(ctx);
    }
    match ctx.field().passage {
        Some(Passage::Stairs(way)) => {
            let still = ctx.field().field == STILL_ON_STAIRS;
            let change = ctx.field().walk.walk_on(way, still);
            show_walked(ctx);
            footsteps(ctx, None);
            return change_motion(ctx, change);
        }
        Some(Passage::Ladder(step)) => {
            if let Some(u) = ctx.scene().player_unit() {
                u.place.pos[1] += step;
            }
        }
        None => {}
    }
    place_player(ctx);
    let parts = ctx.scene().parts_moved();
    let by = ctx.field().walk.carry(|name| parts.iter().find(|p| p.0 == name).map(|p| p.1));
    if by != [0.0; 3]
        && let Some(u) = ctx.scene().player_unit()
    {
        u.place.pos = std::array::from_fn(|k| u.place.pos[k] + by[k]);
    }
    if !ctx.field().pad {
        return footsteps(ctx, None);
    }
    let input = ctx.walk_input();
    let free = ctx.scene().following;
    let w = &mut ctx.field().walk;
    let change = w.tick_player(&input, free);
    // Floors that name an automap block uncover it.
    let blocks = w.blocks().to_vec();
    let (field, area) = (ctx.field().field, ctx.field().area);
    for b in blocks {
        if b != 0 {
            ctx.field().map_block = i32::from(b);
        }
        automap::walked_onto(&mut ctx.global().automap, field, area, i32::from(b));
    }
    show_walked(ctx);
    let wanted = ctx.field().walk.wanted;
    footsteps(ctx, Some(wanted));
    change_motion(ctx, change);
}

/// The player's steps are heard; `wanted`: the motion walking asks for (none: a script moves them).
fn footsteps<C: ScriptProcessHost>(ctx: &mut C, wanted: Option<i32>) {
    let (scene, view) = ctx.scene_view();
    let (eye, target) = scene.view_from();
    let Some(u) = scene.player_unit() else { return };
    let (motion, frame) = (u.motion(), view.frame(u.id));
    let away = (0..3).map(|i| (eye[i] - target[i]).powi(2)).sum::<f32>().sqrt();
    let f = ctx.field();
    let frames = [std::mem::replace(&mut f.step_frame, frame), frame];
    let ground = (f.walk.ground(), f.door_steps);
    let away = f.walk.fixed().map(|_| away);
    let wanted = wanted.unwrap_or(motion);
    for (n, loud) in steps::heard((motion, wanted), frames, ground, away, &mut ctx.scene().random) {
        let f = ctx.field();
        let (field, area, base) = (f.field, f.area - 1, f.sounds);
        let Some((is_id, v)) = field_music::sound(field, area, base, n, ctx.global()) else { continue };
        let (sounds, backend) = ctx.sounds();
        let id = if is_id { v } else { sounds.effect_id(v) };
        sounds.play_effect_loud(backend, id, loud as f32 / 128.0);
    }
}

/// One tick of the camera following the player.
fn camera<C: ScriptProcessHost>(ctx: &mut C) {
    if !ctx.scene().following {
        if let Some(height) = ctx.field().sway.as_mut().and_then(Sway::tick) {
            ctx.scene().set_camera_height(height);
        }
        return;
    }
    place_player(ctx);
    let input = ctx.walk_input();
    // Off the overview, someone being talked to has the camera.
    let talking = if ctx.field().overview.is_none() { talk::camera(ctx) } else { None };
    let f = ctx.field();
    let control = f.pad;
    let (eye, target, fovy) = match (&mut f.overview, talking) {
        (Some(o), _) => {
            o.tick_camera();
            let (eye, target) = o.eye_and_target();
            (eye, target, None)
        }
        (None, Some(view)) => (view.0, view.1, Some(view.2)),
        (None, None) => {
            f.walk.tick_camera(&input, control);
            let (eye, target) = f.walk.eye_and_target();
            (eye, target, Some(f.walk.view_angle()))
        }
    };
    if let Some(c) = &mut ctx.scene().follow {
        c.eye.to(eye);
        c.target.to(target);
        if let Some(fovy) = fovy {
            c.fovy = fovy.to_radians();
        }
    }
}

/// Put the camera that follows the player behind them.
pub fn reset_camera<C: ScriptProcessHost>(ctx: &mut C) {
    if ctx.field().overview.is_some() {
        return;
    }
    place_player(ctx);
    let w = &mut ctx.field().walk;
    if !w.holds_still() {
        w.stand();
    }
    w.reset_camera();
    let (pos, view) = (w.pos, w.camera_view());
    let control = w.controlled();
    let scene = ctx.scene();
    scene.follow = Some(view);
    if let Some(u) = scene.player_unit() {
        u.place.pos = pos;
        if u.controlled.is_some() {
            u.controlled = Some(control);
        }
    }
}

/// Sky colours at full strength.
const FULL_SKY: i32 = 0x80;
/// Fields whose sky tables have variants that flags pick: (field, flag set, flag clear (0: none), variant).
const SKY_VARIANTS: [(i32, i32, i32, &str); 3] =
    [(0x19, 0x599, 0x743, "b"), (0x18, 0x4F, 0, "b"), (0x18, 0x16, 0x3E, "c")];

/// The letter of the variant of field `field`'s sky table in use ("" for the usual one).
fn sky_variant<C: ScriptProcessHost>(ctx: &mut C, field: i32) -> &'static str {
    let g = ctx.global();
    let found = SKY_VARIANTS.iter().find(|v| v.0 == field && g.flag(v.1) && (v.2 == 0 || !g.flag(v.2)));
    found.map_or("", |v| v.3)
}

/// Load the area and place its objects.
fn enter<C: EventHost>(ctx: &mut C) {
    let Entry { field, area, .. } = ctx.field().entry.clone();
    let k = key(field);
    let same = ctx.field().field == field;
    ctx.field().old_field = ctx.field().field;
    ctx.field().field = field;
    ctx.field().area = area;
    // Changing fields starts the walk toward an encounter over; the area's pack is in force (fields past the table
    // keep the one they had; a rebuilt field keeps its pack).
    if !same {
        encounter::reset(ctx.global());
    }
    if let Some(p) = encounter::field_pack(ctx.global(), field, area).filter(|_| !ctx.field().restoring) {
        ctx.field().encounter_pack = p;
    }
    let name = format!("{k}_{area:03}");
    // The field's texts, effects and voices.
    if !same {
        let sounds = format!("e{field:03}");
        let texts = format!("{sounds}{}", ctx.language_appendix());
        ctx.load_event_bundle(&sounds);
        ctx.load_event_bundle(&texts);
        ctx.load_event_text(&texts, &sounds.to_uppercase());
        // What is said at things to look at.
        ctx.load_more_text(&texts, &format!("{}INF", sounds.to_uppercase()));
    }
    if !same {
        // A new field's sky table is used at full colour.
        ctx.scene().sky.alpha = FULL_SKY;
    }
    if !same && field < SKY_FIELDS {
        let name = format!("{k}{}.sky", sky_variant(ctx, field));
        match file(ctx, field, &name).map(|d| field_files::parse_skies(&d)) {
            Some(Ok(mut v)) => {
                for (row, sky) in v.iter_mut().enumerate().take(sky::LIGHT_ROWS) {
                    sky::change_lights(field, row, &mut sky.light, &mut sky.ambient);
                }
                ctx.field().skies = v;
            }
            Some(Err(e)) => log::error!("sky table of field {field}: {e:#}"),
            None => log::error!("field {field} has no sky table"),
        }
    }
    let objects = file(ctx, field, &format!("{name}.f2")).map(|d| FieldObjects::parse(&d));
    let mut objects = match objects {
        Some(Ok(o)) => o,
        Some(Err(e)) => {
            log::error!("objects of area {name}: {e:#}");
            FieldObjects::default()
        }
        None => FieldObjects::default(),
    };
    ctx.field().start_script = objects.start_script.clone();
    let sky = file(ctx, field, &format!("{name}.f1")).map(|d| field_files::area_sky(&d));
    let sky = match sky {
        Some(Ok(i)) => i,
        Some(Err(e)) => {
            log::error!("area {name}: {e:#}");
            0
        }
        None => 0,
    };
    let effects = file(ctx, field, &format!("{name}.f1")).map(|d| scene_files::parse_effects(&d));
    let effects = match effects {
        Some(Ok(e)) => e,
        Some(Err(e)) => {
            log::error!("effects of area {name}: {e:#}");
            AreaEffects::default()
        }
        None => AreaEffects::default(),
    };
    let models = file(ctx, field, &format!("{name}.f1")).map(|d| field_files::area_models(&d));
    if let Some(Ok(m)) = &models {
        // Scripts move the area's models by name too, those with nothing to bump into as well.
        for n in m.iter().filter(|n| !n.is_empty()) {
            if !objects.collision_names.contains(n) {
                objects.collision_names.push(n.clone());
            }
        }
    }
    ctx.field().models = match models {
        Some(Ok(m)) => m.into_iter().map(AreaModel::new).collect(),
        Some(Err(e)) => {
            log::error!("models of area {name}: {e:#}");
            Vec::new()
        }
        None => Vec::new(),
    };
    let scene = ctx.scene();
    scene.begin_area((field, area));
    scene.set_light_color(0, DEFAULT_LIGHT);
    scene.set_light_dir(0, DEFAULT_LIGHT_DIR);
    scene.set_ambient(0, DEFAULT_AMBIENT);
    scene.set_fog_color(0, DEFAULT_FOG_COLOR);
    scene.set_fog(0, DEFAULT_FOG);
    let model = FieldModel { bundle: k.clone(), dir: format!("field/f/{k}"), prefab: name };
    scene::place_area(ctx, objects, model);
    set_up_models(ctx, field, area);
    field_effects::place(ctx, field, &effects, |ctx, name| file(ctx, field, name));
    let first = ctx.global().flag(FIRST_LOOK_FLAG);
    let overview = is_overview(field);
    let prefab = match field {
        _ if overview => "mark_wpc",
        11 | 14 if first => "player_first",
        11 | 14 => "player_first2",
        _ => "player_tatoo",
    };
    let light = OwnLight { color: [0.0; 3], dir: [0.0; 3], ambient: [0.0; 3], ramp: PLAYER_RAMP };
    let point = ctx.field().entry.point.clone();
    let dir = if overview { MARK_DIR.to_string() } else { format!("charactor/f/{prefab}") };
    scene::add_player(ctx, PLAYER_BUNDLE, &dir, prefab, &point, light);
    if let Some((pos, rot)) = ctx.field().entry.place {
        ctx.scene().place_player(pos, rot);
    }
    ctx.scene().overview = overview;
    ctx.scene().glow_power = treasure::GLOW_FIELDS.contains(&field).then_some(treasure::GLOW_POWER);
    set_sky(ctx, sky, 0);
    ctx.field().lit_sky = 0;
    if ctx.field().dark {
        // The player casts no shadow in the dark.
        if let Some(u) = ctx.scene().player_unit() {
            u.casts = scene::Casts::Nothing;
        }
        if ctx.global().spells & SPELL_LIGHTOMA != 0 {
            put_up_light(ctx, 0);
        }
    }
    show_dark(ctx);
    let doors = load_doors(ctx, field);
    let looks = file(ctx, field, &format!("{k}.inf")).map(|d| {
        let (views, extras) = field_files::parse_views(&d)?;
        let looks = (field_files::parse_looks(&d)?, field_files::parse_look_packs(&d)?);
        Ok::<_, anyhow::Error>((looks, views, extras))
    });
    let ((looks, packs), views, extras) = match looks {
        Some(Ok(l)) => l,
        Some(Err(e)) => {
            log::error!("things to look at of field {field}: {e:#}");
            Default::default()
        }
        None => Default::default(),
    };
    let areas = ground::areas(ctx.scene().objects());
    let (boxes, people): (Vec<_>, Vec<_>) = {
        let o = ctx.scene().objects();
        let point = |p: usize| o.points.get(p).cloned();
        (
            o.boxes.iter().filter_map(|&(p, n)| Some((point(p)?, n, p))).collect(),
            o.people.iter().filter_map(|(p, k, s)| Some((point(*p)?, *k, s.clone(), *p))).collect(),
        )
    };
    let lifts = load_lifts(ctx, field);
    let f = ctx.field();
    (f.doors, f.areas, f.door, f.touched_door) = (doors, areas, None, None);
    let area = f.area;
    let mut walls = Vec::new();
    treasure::place_boxes(ctx, field, area, &boxes, &mut walls);
    people::place_people(ctx, (field, area), &people, &mut walls);
    let f = ctx.field();
    (f.lifts, f.ride, f.sway) = (lifts, None, None);
    (f.look_views, f.look_extras) = (views, extras);
    f.leaves.clear();
    (f.looks, f.look_packs, f.look, f.touched_look, f.look_exit) = (looks, packs, None, None, false);
    // A new area: nobody is talked to and its camera is the door's.
    f.talk = f.talk.entering();
    let scene = ctx.scene();
    let mut collision = Collision::of_pieces(
        scene.collision(),
        &scene.objects().collision_names,
        &scene.objects().collision_models,
    );
    for (at, half, height, block) in walls {
        collision.add_prism(at, half, height, block);
    }
    collision.hidden_people = hidden_people(ctx);
    collision.off_pieces = off_pieces(ctx);
    log::debug!("{} collision faces", collision.face_count());
    let scene = ctx.scene();
    let Some((pos, heading)) = scene.player_unit().map(|u| (u.place.pos, u.heading())) else { return };
    log::debug!("player at {pos:?}, heading {heading}");
    if overview {
        let o = Overview::new(field, collision, pos, std::mem::take(&mut ctx.field().arriving));
        let scene = ctx.scene();
        scene.follow = Some(o.camera_view());
        scene.select_follow_camera();
        if let Some(u) = scene.player_unit() {
            u.controlled = Some(o.controlled());
        }
        let f = ctx.field();
        (f.overview, f.pad) = (Some(o), false);
    } else {
        ctx.field().overview = None;
        let Entry { camera_mode, camera, .. } = ctx.field().entry.clone();
        if ctx.field().restoring {
            // A rebuilt field keeps its camera as it was.
            let w = Walk::restored(&ctx.field().walk, collision, pos, heading);
            let scene = ctx.scene();
            scene.follow = Some(w.camera_view());
            scene.select_follow_camera();
            let f = ctx.field();
            (f.walk, f.pad) = (w, false);
            return;
        }
        let lens = Walk::lasting(ctx.field().walk.lens);
        let scene = ctx.scene();
        let mut w = Walk::new(collision, pos, heading, lens);
        if camera_mode == CAMERA_FIXED {
            let eye = scene.objects().cameras.iter().find(|c| c.place.name == camera).map(|c| c.place.pos);
            match eye {
                Some(eye) => w.fix_camera(eye),
                None => log::error!("area {field}/{area} has no camera {camera}"),
            }
        } else if camera_mode == CAMERA_LOCKED {
            w.lock_camera();
        }
        scene.follow = Some(w.camera_view());
        scene.select_follow_camera();
        let f = ctx.field();
        (f.walk, f.pad) = (w, false);
    }
}

impl FieldState {
    /// Sky changes may be gradual.
    pub fn gradual_sky(&self) -> bool {
        self.gradual_sky
    }
}

/// The sound of Lightoma beginning, and ending.
const LIGHT_SOUND: i32 = 0x29;
const LIGHT_ENDS_SOUND: i32 = 0x2A;
/// The ticks the sky takes to change with it.
const LIGHT_TICKS: i32 = 0x14;

/// Lightoma's sky for this area.
fn put_up_light<C: ScriptProcessHost>(ctx: &mut C, ticks: i32) {
    let f = ctx.field();
    let (own, lit) = (f.sky, field_fog::lit_sky(f.field, f.area));
    f.lit_sky = lit;
    set_sky(ctx, lit, ticks);
    ctx.field().sky = own;
}

/// One tick of a dark place: its sky as Lightoma comes and goes.
fn light_dark<C: ScriptProcessHost>(ctx: &mut C) {
    let lightoma = ctx.global().spells & SPELL_LIGHTOMA != 0;
    let (dark, lit) = (ctx.field().dark, ctx.field().lit_sky != 0);
    if lit && !(dark && lightoma) {
        ctx.field().lit_sky = 0;
        let own = ctx.field().sky;
        set_sky(ctx, own, if dark { LIGHT_TICKS } else { 0 });
        if dark {
            sound(ctx, LIGHT_ENDS_SOUND, true);
        }
    } else if !lit && dark && lightoma {
        put_up_light(ctx, LIGHT_TICKS);
    }
    show_dark(ctx);
}

/// What the scene draws of it.
fn show_dark<C: ScriptProcessHost>(ctx: &mut C) {
    let lightoma = ctx.global().spells & SPELL_LIGHTOMA != 0;
    let dark = ctx.field().dark && ctx.field().lit_sky == 0;
    let scene = ctx.scene();
    (scene.dark, scene.lightoma) = (dark, lightoma);
}

/// Use sky `index` of the field, changing over `ticks` (0 and 1 mean at once and the usual time).
pub fn set_sky<C: ScriptProcessHost>(ctx: &mut C, index: i32, ticks: i32) {
    let f = ctx.field();
    if f.field >= SKY_FIELDS {
        return;
    }
    let (mut ticks, gradual) = (ticks, f.gradual_sky);
    if !gradual && f.field < SKY_AT_ONCE_FIELDS {
        ticks = 0;
    }
    if ticks == 1 {
        ticks = SKY_CHANGE;
    }
    f.sky = index;
    let Some(sky) = usize::try_from(index).ok().and_then(|i| f.skies.get(i)).copied() else {
        return log::error!("field {} has no sky {index}", f.field);
    };
    let scene = ctx.scene();
    scene.set_table_sky(
        sky.filter as usize,
        sky.filter_mode,
        sky.filter_alpha,
        sky.filter_anime,
        ticks,
        gradual,
    );
    scene.set_fog_color(ticks, sky.fog_color.map(|v| v as f32 / 256.0));
    scene.set_fog(ticks, sky.fog);
    scene.set_light_dir(ticks, sky.light_dir);
    scene.set_light_color(ticks, sky.light);
    scene.set_ambient(ticks, sky.ambient);
    // The player has a light of their own (kept in bytes), changed at once.
    let bytes = |c: [f32; 3]| c.map(|v| (v * 128.0) as i32 as f32 / 128.0);
    let player = scene.player;
    if let Some(u) = scene.units.iter_mut().find(|u| Some(u.id) == player) {
        u.light = Some(OwnLight {
            color: bytes(sky.player_light),
            dir: sky.player_light_dir,
            ambient: bytes(sky.player_ambient),
            ramp: PLAYER_RAMP,
        });
    }
}

/// Start the area's script.
fn run_start_script<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>) {
    let f = ctx.field();
    let after = f.after.flags & AFTER_SCRIPT != 0 && !f.after.script.is_empty();
    // A door's script first, then the entry's own, then the area's.
    let name = match f.entry.script {
        _ if after => {
            let name = f.after.script.clone();
            // It runs once, unless the next door is to be gone through.
            if f.after.flags & AFTER_DOOR == 0 {
                f.after.script.clear();
                f.after.flags &= !AFTER_SCRIPT;
            }
            name
        }
        Some(script) => script.into(),
        None => f.start_script.clone(),
    };
    let field = f.field;
    if name.is_empty() {
        return;
    }
    let script = file(ctx, field, &format!("{}.bf", key(field))).map(|d| Script::parse(&d));
    let script = match script {
        Some(Ok(v)) => Rc::new(v),
        Some(Err(e)) => return log::error!("scripts of field {field}: {e}"),
        None => return log::error!("field {field} has no scripts"),
    };
    ctx.field().script = Some(script.clone());
    start_script(ctx, s, &name);
}

/// Start the script procedure named `name`.
pub fn start_script<C: ScriptProcessHost>(
    ctx: &mut C,
    s: &mut Scheduler<C>,
    name: &str,
) -> Option<ProcessId> {
    let script = ctx.field().script.clone()?;
    if s.find_by_name(name).is_some() {
        return None;
    }
    let found = script.procedures.iter().position(|p| p.name.trim_end_matches('\0') == name);
    let Some(p) = found else {
        // (Some areas name procedures their field does not have.)
        if ctx.field().missing_scripts.insert(name.into()) {
            log::warn!("field script {name} not found");
        }
        return None;
    };
    ctx.scene().script = name.into();
    let id = script_process::start(ctx, s, SCRIPT_PRIORITY, script, p, 1)?;
    ctx.field().scripts.push(id);
    Some(id)
}

fn play_music<C: ScriptProcessHost>(ctx: &mut C) {
    let f = ctx.field();
    let (field, area, old, id) = (f.field, f.area - 1, f.old_field, f.music);
    let Some(choice) = field_music::choose(ctx.global(), field, area, old, id) else { return };
    if let Some(base) = choice.sounds {
        ctx.field().sounds = base;
    }
    let number = match choice.music {
        Some(Special::Number(n)) => n,
        Some(Special::Named(name)) => ctx.sounds().0.music_number(name),
        None => -1,
    };
    if ctx.field().starting {
        return;
    }
    ctx.field().music = choice.kept;
    if ctx.field().last_music != number {
        fade_music_out(ctx);
    }
    ctx.field().last_music = number;
    let (sounds, backend) = ctx.sounds();
    sounds.play_music(backend, number);
}

/// A rebuilt field's music goes on from where it was stopped.
fn continue_music<C: ScriptProcessHost>(ctx: &mut C) {
    let f = ctx.field();
    let (field, area, old, id) = (f.field, f.area - 1, f.old_field, f.music);
    let Some(choice) = field_music::choose_resumed(ctx.global(), field, area, old, id) else { return };
    let number = match choice.music {
        Some(Special::Number(n)) => n,
        Some(Special::Named(name)) => ctx.sounds().0.music_number(name),
        None => return,
    };
    ctx.field().music = choice.kept;
    ctx.field().last_music = number;
    let (sounds, backend) = ctx.sounds();
    sounds.continue_music_number(backend, number, CONTINUE_FADE);
}

/// Seconds the music that goes on fades in over.
const CONTINUE_FADE: f32 = 1.0;
/// Half a turn, as the original works out a rebuilt field's facing.
#[expect(clippy::approx_constant, reason = "the original uses this rounded value")]
const HALF_TURN: f32 = 3.14;

/// The process that keeps the place panel up to date.
const ADDRESS_PROCESS: &str = "Address";
const ADDRESS_PRIORITY: u32 = 0x2B0B;
/// Fields from this number on show no place names.
const NAMELESS_FIELDS: i32 = 200;
/// The place panel slides by this much a tick, over this many units, scaled to the interface.
const PANEL_STEP: f32 = 0.1;
const PANEL_SLIDE: f32 = 250.0;
const PANEL_SCALE: f32 = 3.75;
/// Names of places in a field are read from the field's bank: its number modulo this.
const NAME_BANKS: i32 = 100;
/// The colours of place names and area names.
const PLACE_COLOR: usize = 9;
const AREA_COLOR: usize = 0;
/// A name shows when its length is at least this.
const SHOWN_NAME: usize = 2;

/// Panel modes: out, in, sliding out, sliding in (the rest go on sliding the way they did).
const PANELS_OUT: i32 = 0;
const PANELS_IN: i32 = 1;
const PANELS_SLIDE_OUT: i32 = 2;
const PANELS_SLIDE_IN: i32 = 3;

/// Steps: shorter moves do not count, ticks after control changes that are not counted, and the overview's
/// steps (fields below this) count this many times.
const SHORT_STEP: f32 = 0.2;
const UNCOUNTED_TICKS: i32 = 4;
pub const OVERVIEW_FIELDS: i32 = 10;
const OVERVIEW_STEP: f32 = 4.0;

/// Fields that are not the Vortex World: these, and the ones between.
const NOT_VORTEX: [i32; 3] = [1, 11, 14];
const NOT_VORTEX_RANGE: std::ops::RangeInclusive<i32> = 601..=616;
/// The moon panel slides in from this far left.
const MOON_SLIDE: f32 = -250.0;

/// The panels and the moon after entering a field: names read, the panel in, the moon shown.
fn init_panels<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>) {
    if let Some(name) = guide::of_field(ctx.field().field) {
        ctx.guide(GuideOp::Idle(name));
    }
    let field = ctx.field().field;
    let (places, areas) = ctx.name_lengths(field % NAME_BANKS);
    let f = ctx.field();
    (f.place_names, f.area_names, f.panels) = (places, areas, PANELS_IN);
    show_moon(ctx, true);
    if s.find_by_name(ADDRESS_PROCESS).is_none() {
        let f = ProcessFn(address::<C>);
        s.start(ADDRESS_PROCESS, ADDRESS_PRIORITY, 1, 1, Some(f), None, None);
    }
}

/// Show the moon or not; with `at_once` it is in or out at once, else it slides.
fn moon_shown<C: ScriptProcessHost>(ctx: &mut C, shown: bool, at_once: bool) {
    let m = &mut ctx.global().moon;
    if shown {
        m.state |= MOON_SHOWN;
    } else {
        m.state &= !MOON_SHOWN;
    }
    if at_once {
        ctx.field().moon_in = if shown { 1.0 } else { 0.0 };
    }
}

pub fn show_moon<C: ScriptProcessHost>(ctx: &mut C, shown: bool) {
    moon_shown(ctx, shown, true);
}

/// Set the panels' mode (and show or hide the moon with it).
pub fn set_panels<C: ScriptProcessHost>(ctx: &mut C, mode: i32) {
    ctx.field().panels = mode;
    match mode {
        PANELS_OUT => moon_shown(ctx, false, true),
        PANELS_IN => moon_shown(ctx, true, true),
        PANELS_SLIDE_OUT => moon_shown(ctx, false, false),
        PANELS_SLIDE_IN => moon_shown(ctx, true, false),
        _ => {}
    }
}

/// Stop counting steps for a few ticks (control was given or taken).
fn pause_steps<C: ScriptProcessHost>(ctx: &mut C) {
    ctx.field().uncounted = UNCOUNTED_TICKS;
}

/// Count the player's steps under the moon (before they move this tick).
fn count_steps<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>) {
    let f = ctx.field();
    if f.uncounted > 0 {
        f.uncounted -= 1;
    }
    if !f.pad {
        return;
    }
    let pos = f.overview.as_ref().map_or(f.walk.pos, |o| o.pos);
    let d = std::array::from_fn::<f32, 3, _>(|i| pos[i] - f.counted_at[i]);
    let mut step = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    f.counted_at = pos;
    if step < SHORT_STEP {
        step = 0.0;
    }
    if f.uncounted > 0 {
        return;
    }
    let walked = step;
    if f.field < OVERVIEW_FIELDS {
        step *= OVERVIEW_STEP;
    }
    let ended = ctx.global().moon_walked(step);
    ctx.field().spells_ended |= ended;
    // A spell wore off: the player stops and the field says so.
    if ctx.field().spells_ended != 0 {
        script_control(ctx, false);
        start_script(ctx, s, SPELL_ENDED_SCRIPT);
        return;
    }
    // On the overview, with no ground event's script running, a change of the moon may let a demon find treasure.
    let moon = ctx.global().moon;
    if ctx.field().field < OVERVIEW_FIELDS
        && !ground_script_running(ctx, s)
        && ctx.field().search.last_age != moon.age
        && moon.treasure == 0
    {
        let mut rng = ctx.scene().random;
        let finder = demon_search::finder(ctx.global(), &mut rng);
        ctx.scene().random = rng;
        ctx.field().search.finder = finder;
        if finder != 0 {
            script_control(ctx, false);
            start_script(ctx, s, demon_search::SCRIPT);
            ctx.field().search.last_age = moon.age;
            return;
        }
    }
    ctx.field().search.last_age = moon.age;
    if !hunter::catches(ctx, s) {
        random_encounter(ctx, s, walked);
    }
}

/// On the easiest difficulty, walking counts this much toward encounters.
const EASIEST_WALK: f32 = 0.3;

/// Walking `walked` (this tick's step) toward a random encounter, while scripts allow encounters.
fn random_encounter<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>, walked: f32) {
    if !ctx.field().encounters {
        return;
    }
    let mut length = walked;
    if ctx.config_value(script_process::CONFIG_DIFFICULTY) == 0 {
        length *= EASIEST_WALK;
    }
    let f = ctx.field();
    let area = f.overview.as_ref().map_or_else(|| f.walk.encounter_area(), |o| o.encounter_area());
    let pack = if area != 0 { area } else { f.encounter_pack };
    let mut rng = ctx.scene().random;
    let rolled = encounter::roll(ctx.global(), &mut rng, pack, length);
    ctx.scene().random = rng;
    let Some(rolled) = rolled else { return };
    log::info!("encounter {} of pack {pack}", rolled.encounter);
    // The field leaves for the battle.
    stop_for_battle(ctx, s);
    ctx.field().battle = Some(battle::Call { pack, encounter: rolled.packed() });
}

/// A battle begins: the player stops and the field's scripts end.
pub(crate) fn stop_for_battle<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>) {
    script_control(ctx, false);
    for id in std::mem::take(&mut ctx.field().scripts) {
        if s.exists(id) {
            s.kill(ctx, id, 0);
        }
    }
}

/// The sound of a battle starting.
const BATTLE_SOUND: i32 = 15;

/// A battle a script calls. With `rebuilt` the field comes back after it, as it was left, and its music with it; with
/// `event` that event follows; else the way on is the one the script gave before.
pub fn script_battle<C: ScriptProcessHost>(
    ctx: &mut C,
    s: &mut Scheduler<C>,
    encounter: i32,
    event: i32,
    rebuilt: bool,
) {
    log::info!("battle {encounter} called by a script");
    if rebuilt {
        let last = std::mem::take(&mut ctx.field().last_music);
        if last != 0 {
            let (sounds, backend) = ctx.sounds();
            sounds.stop_music_number(backend, last);
        }
    } else {
        end_music(ctx, false);
    }
    let (sounds, backend) = ctx.sounds();
    sounds.play_effect(backend, BATTLE_SOUND);
    ctx.scene().effects.encounter.start(false);
    ctx.field().after_battle = event;
    let call = battle::Call { pack: 0, encounter };
    sequence::call(s, battle::SEQUENCE, Some(Rc::new(call)), 0, rebuilt || event > 0);
}

/// Leaving for a battle: the encounter's blur, the field's music paused with the battle's sound, then the battle.
fn leave_for_battle<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) {
    match ctx.field().phase {
        7 => {
            let last = std::mem::take(&mut ctx.field().last_music);
            let (sounds, backend) = ctx.sounds();
            if last != 0 {
                sounds.stop_music_number(backend, last);
            }
            sounds.play_effect(backend, BATTLE_SOUND);
        }
        8 => {}
        _ => {
            let Some(call) = ctx.field().battle.take() else { return };
            ctx.field().random_battle = true;
            sequence::call(s, battle::SEQUENCE, Some(Rc::new(call)), 0, true);
            s.request_end(id);
            return;
        }
    }
    ctx.field().phase += 1;
}

/// The blocks of the area's people their bits hide.
fn hidden_people<C: ScriptProcessHost>(ctx: &mut C) -> Vec<i32> {
    let (field, area) = (ctx.field().field, ctx.field().area);
    let blocks: Vec<i32> = ctx.field().people.iter().map(|p| p.block).filter(|&b| b > 0).collect();
    blocks
        .into_iter()
        .filter(|&b| ctx.global().blocks.get(field, (field, area), blocks::Kind::PersonOff, b))
        .collect()
}

/// The pieces of the area whose walls are switched off.
fn off_pieces<C: ScriptProcessHost>(ctx: &mut C) -> Vec<i32> {
    let (field, area) = (ctx.field().field, ctx.field().area);
    let off = |b: &i32| ctx.global().blocks.get(field, (field, area), blocks::Kind::CollisionOff, *b);
    (0..blocks::BLOCKS).filter(off).collect()
}

/// Switch the walls of the area's pieces by their bits.
pub fn refresh_walls<C: ScriptProcessHost>(ctx: &mut C) {
    let off = off_pieces(ctx);
    ctx.field().walk.collision_mut().off_pieces = off;
}

/// Show and hide the area's people by their bits (their walls too).
pub fn refresh_people<C: ScriptProcessHost>(ctx: &mut C) {
    people::refresh(ctx);
    let hidden = hidden_people(ctx);
    ctx.field().walk.collision_mut().hidden_people = hidden;
}

/// Whether a script a ground event started still runs.
fn ground_script_running<C: ScriptProcessHost>(ctx: &mut C, s: &Scheduler<C>) -> bool {
    ctx.field().areas.iter().any(|a| a.process.is_some_and(|id| s.exists(id)))
}

/// The script telling that a spell wore off.
const SPELL_ENDED_SCRIPT: &str = "kireta_label";
/// The field flag of each spell asked about (Estoma, Riberama, Liftoma, Lightoma ask 3, 2, 1, 0).
const SPELL_FLAGS: [u32; 4] = [1, 2, 4, 8];

/// Whether spell `n`'s wearing off is still to be told (it is told now).
pub fn spell_ended<C: ScriptProcessHost>(ctx: &mut C, n: i32) -> bool {
    let Some(&flag) = usize::try_from(n).ok().and_then(|i| SPELL_FLAGS.get(i)) else { return false };
    let f = ctx.field();
    let ended = f.spells_ended & flag != 0;
    f.spells_ended &= !flag;
    ended
}

/// A prompt shown wherever the player stands; whether it was answered.
pub fn prompt_anywhere<C: ScriptProcessHost>(ctx: &mut C, message: i32) -> bool {
    if camp_holds(ctx) {
        return false;
    }
    let shown = ctx.walk_input().shown;
    let confirmed = shown && (ctx.field().look_exit || ctx.name_pad(CONFIRM, 0, Check::Trigger));
    ctx.field().prompt.message = message;
    ctx.field().prompt.wanted = !confirmed;
    confirmed
}

/// What a ladder door being used holds: 0 its number, 1 its first part (else its second), 2 its second part
/// (the parts as object numbers, 0: none).
pub fn ladder<C: ScriptProcessHost>(ctx: &mut C, what: i32) -> i32 {
    let f = ctx.field();
    let Some(door) = f.door.and_then(|d| f.doors.get(d)).cloned() else { return 0 };
    let find = |ctx: &mut C, name: &str| Some(ctx.scene().search(name)).filter(|&id| id > 0);
    match what {
        0 => i32::from(door.event),
        1 => find(ctx, &door.leaf_names[0]).or_else(|| find(ctx, &door.leaf_names[1])).unwrap_or(0),
        2 => find(ctx, &door.leaf_names[1]).unwrap_or(0),
        _ => 0,
    }
}

fn address<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>, _: ProcessId) -> Option<ProcessFn<C>> {
    if camp_holds(ctx) {
        return None;
    }
    if s.find_by_name(TITLE_PROCESS).is_some() {
        ctx.field_view().show_location(None, [0, 0]);
    } else if ctx.field().ride.is_none() {
        place_panel(ctx);
    }
    None
}

/// Slide the place panel and show the name of where the player is.
fn place_panel<C: ScriptProcessHost>(ctx: &mut C) {
    let f = ctx.field();
    if f.field >= NAMELESS_FIELDS {
        return ctx.field_view().show_location(None, [0, 0]);
    }
    let (c, way) = (&mut f.panel_in, &mut f.panel_way);
    let slide = |c: &mut f32, way: &mut i32, by: i32| {
        *way = by;
        *c += PANEL_STEP * by as f32;
        if *c < 0.0 {
            (*c, *way) = (0.0, 0);
        } else if *c > 1.0 {
            (*c, *way) = (1.0, 0);
        }
    };
    match f.panels {
        PANELS_OUT => (*c, *way) = (0.0, 0),
        PANELS_IN => (*c, *way) = (1.0, 0),
        PANELS_SLIDE_OUT if *c > 0.0 => slide(c, way, -1),
        PANELS_SLIDE_IN if *c < 1.0 => slide(c, way, 1),
        4..=7 if *c < 0.99 && *c > 0.01 && *way != 0 => {
            let by = *way;
            slide(c, way, by);
        }
        _ => {}
    }
    let x = ((1.0 - f.panel_in) * PANEL_SLIDE * PANEL_SCALE) as i32;
    let (place, area) = f.overview.as_ref().map_or_else(|| f.walk.names(), |o| o.names());
    let field = f.field;
    let shown = |lengths: &[usize], n: u8, kind: &str| match lengths.get(usize::from(n)) {
        Some(&l) => l >= SHOWN_NAME,
        None => {
            // The original fails here.
            log::warn!("{kind} name {n} of field {field} is beyond its table");
            false
        }
    };
    let name = if let Some(n) = place {
        shown(&f.place_names.clone(), n, "place").then(|| (format!("BASYO{field:02}_L{n:04}"), PLACE_COLOR))
    } else if let Some(n) = area {
        shown(&f.area_names.clone(), n, "area").then(|| (format!("AREA{field:02}_L{n:04}"), AREA_COLOR))
    } else {
        return;
    };
    match name {
        Some((id, color)) => {
            let text = color_tag(&ctx.name_text(&id), color);
            ctx.field_view().show_location(Some(&text), [x, 0]);
        }
        None => ctx.field_view().show_location(None, [0, 0]),
    }
}

/// Whether `field` is in the Vortex World.
fn vortex(field: i32) -> bool {
    !NOT_VORTEX.contains(&field) && !NOT_VORTEX_RANGE.contains(&field)
}

const MOON_PROCESS: &str = "Moon";
const MOON_PRIORITY: u32 = 0x2B0B;

/// Start the moon (once, at start-up): it moves with steps, hidden, new.
pub fn start_moon<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>) {
    let m = &mut ctx.global().moon;
    m.state = (m.state | MOON_MOVES) & !MOON_SHOWN;
    m.set_age(0);
    (m.treasure, m.digging) = (0, 0);
    ctx.field().moon_in = 0.0;
    s.start(MOON_PROCESS, MOON_PRIORITY, 1, 1, Some(ProcessFn(moon::<C>)), None, None);
}

fn moon<C: ScriptProcessHost>(ctx: &mut C, _: &mut Scheduler<C>, _: ProcessId) -> Option<ProcessFn<C>> {
    // (The save screen, which stops it too, is not ported.)
    if !vortex(ctx.field().field) || camp_holds(ctx) {
        return None;
    }
    let m = ctx.global().moon;
    let shown = m.state & MOON_SHOWN != 0;
    let f = ctx.field();
    f.moon_in = (f.moon_in + if shown { PANEL_STEP } else { -PANEL_STEP }).clamp(0.0, 1.0);
    let x = ((1.0 - f.moon_in) * MOON_SLIDE) as i32;
    let at = shown.then_some(([x, 0], m.phase()));
    ctx.field_view().show_moon(at);
    None
}

/// The process drawing the sky filter in fields.
const SKY_PROCESS: &str = "FieldSky";
const SKY_PRIORITY: u32 = 11000;

fn draw_sky<C: ScriptProcessHost>(ctx: &mut C, _: &mut Scheduler<C>, _: ProcessId) -> Option<ProcessFn<C>> {
    let f = ctx.field();
    if f.camp == CampState::Open || matches!(f.map, MapState::Open(_)) {
        return None;
    }
    light_dark(ctx);
    // (Encounters, which stop it, are not ported.)
    let picture = picture_darkens(ctx);
    ctx.scene().draw_sky(picture);
    None
}

/// The event's sky: its process, which changes the filter's alpha and draws it.
const EVENT_SKY_PROCESS: &str = "EventSky";
const EVENT_SKY_PRIORITY: u32 = 0x2B0E;

pub fn start_event_sky<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>) {
    ctx.scene().start_event_sky();
    s.start(EVENT_SKY_PROCESS, EVENT_SKY_PRIORITY, 1, 1, Some(ProcessFn(event_sky::<C>)), None, None);
}

pub fn end_event_sky<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>) {
    s.kill_by_name(ctx, EVENT_SKY_PROCESS, 1);
    ctx.scene().end_event_sky();
}

fn event_sky<C: ScriptProcessHost>(ctx: &mut C, _: &mut Scheduler<C>, _: ProcessId) -> Option<ProcessFn<C>> {
    let picture = picture_darkens(ctx);
    ctx.scene().event_sky(picture);
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use field_files::{LOOK_AT_AREA, LOOK_AT_PERSON};

    fn record(kind: i16, area: i32, name: &str) -> Look {
        Look { kind, area, name: name.into(), ..Look::default() }
    }

    #[test]
    fn animations_of_models_start_and_stop_by_their_mode() {
        let after = |mode, off, ticks| {
            let mut r = Run::new(mode);
            (0..ticks).for_each(|_| r.tick(off));
            r
        };
        assert_eq!(after(RUNS, false, 1), Run { mode: RUNS, speed: 1.0 });
        assert_eq!(after(RUNS, true, 1), Run { mode: STOPPED, speed: 0.0 });
        assert!((after(RUNS_UP, false, 10).speed - 0.5).abs() < 1e-4);
        assert_eq!(
            (after(RUNS_UP_SLOWLY, false, 60).speed, after(RUNS_DOWN_SLOWLY, true, 60).speed),
            (1.0, 0.0)
        );
        assert!((after(RUNS_DOWN, true, 10).speed - 0.5).abs() < 1e-4);
        assert_eq!((after(HELD, false, 9).speed, after(GOES_ON, true, 9).speed), (0.0, 1.0));
    }

    #[test]
    fn people_and_areas_are_found_by_their_own_kind() {
        let mut f = FieldState { area: 1, ..FieldState::default() };
        f.looks =
            vec![record(-1, 0, ""), record(LOOK_AT_AREA, 1, "01d_08"), record(LOOK_AT_PERSON, 1, "01npc_02")];
        assert_eq!(find_look(&mut f, "01npc_02", LookFor::Area), None);
        assert_eq!(find_look(&mut f, "01npc_02", LookFor::Person), Some(2));
        assert_eq!(find_look(&mut f, "01d_08", LookFor::Either), Some(1));
        assert_eq!(f.look_record, 1);
        // Another area's record is not found.
        f.area = 2;
        assert_eq!(find_look(&mut f, "01d_08", LookFor::Either), None);
    }

    #[test]
    fn doors_shut_again_in_a_chase() {
        let leaf = |first| Leaf {
            name: String::new(),
            step: [7.5, 0.0, 0.0],
            at: [0.0; 3],
            ticks: 0,
            max: QUICK_DOOR,
            first,
            closing: false,
        };
        let mut l = leaf(true);
        assert!((0..60).all(|_| l.tick(false)));
        assert_eq!(l.at[0], 150.0);
        for (first, far) in [(true, 300.0), (false, 150.0)] {
            let mut l = leaf(first);
            (0..20).for_each(|_| assert!(l.tick(true)));
            assert_eq!(l.at[0], far);
            (0..21).for_each(|_| assert!(l.tick(true)));
            assert_eq!(l.at[0], 0.0);
            assert!(!l.tick(true));
        }
    }

    #[test]
    fn packs_go_by_the_kind_of_the_record_last_found() {
        let mut f = FieldState { area: 5, ..FieldState::default() };
        f.looks = vec![record(-1, 0, ""), record(LOOK_AT_AREA, 9, "x"), record(LOOK_AT_PERSON, 9, "y")];
        f.look_packs = vec![LookPack { record: 2, names: vec![(5, "01npc_03".into())] }];
        // Nothing found yet: an area search finds nothing by pack; a person search takes the pack's record first.
        assert_eq!(find_look(&mut f, "01npc_03", LookFor::Area), None);
        assert_eq!(find_look(&mut f, "01npc_03", LookFor::Person), Some(2));
        // After an area's record, the person search finds nothing by pack, the area search does.
        f.look_record = 1;
        assert_eq!(find_look(&mut f, "01npc_03", LookFor::Person), None);
        assert_eq!(find_look(&mut f, "01npc_03", LookFor::Area), Some(2));
        assert_eq!(find_look(&mut f, "01npc_03", LookFor::Either), Some(2));
    }
}
