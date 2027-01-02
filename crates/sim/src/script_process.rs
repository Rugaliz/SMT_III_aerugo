//! Script processes: each runs one procedure of a flow script, a slice per tick, and carries out the
//! script's commands.

use std::collections::HashSet;
use std::rc::Rc;

use crate::blocks;
use crate::cut;
use crate::demon_search;
use crate::effects;
use crate::fade::FadeHost;
use crate::field::{self, FieldHost};
use crate::global::{GlobalHost, MOON_MOVES};
use crate::input::Check;
use crate::load_game;
use crate::message::{MessageEnv, MessageHost, MessageManager};
use crate::movie::{self, MovieHost};
use crate::name_entry::{self, NameEntryHost};
use crate::party;
use crate::picture;
use crate::process::{ProcessFn, ProcessId, Scheduler};
use crate::scene::{self, SceneHost};
use crate::script::{GLOBAL_VARIABLES, Script, ScriptHost, ScriptWork, Trace};
use crate::script_commands::COMMAND_ARGUMENTS;
use crate::script_params as params;
use crate::sequence;
use crate::sound::{self, SoundBackend, Sounds};

/// Priority of an event's main script.
pub const EVENT_SCRIPT_PRIORITY: u32 = 0x3EB;

/// The sound of the party healed.
const HEAL_SOUND: i32 = 0x10;

/// A direction this short along every axis is none.
const LEAST_DIRECTION: f32 = 0.01;

/// Script command numbers the port carries out.
/// The setting of how loud voices are.
const CONFIG_VOICE_VOLUME: u32 = 2;
/// The language voices speak.
const CONFIG_VOICES: u32 = 4;

mod cmd {
    pub const MESSAGE: u16 = 0;
    pub const OPEN_WINDOW: u16 = 1;
    pub const CLOSE_WINDOW: u16 = 2;
    pub const SELECT: u16 = 3;
    /// Options of the next choice are left out (bits).
    pub const LEAVE_OUT: u16 = 6;
    pub const SELECT_CAMERA_GLIDING: u16 = 194;
    /// The belief the hero leans to most, second and least.
    pub const FIRST_BELIEF: u16 = 319;
    pub const SECOND_BELIEF: u16 = 320;
    pub const THIRD_BELIEF: u16 = 321;
    /// Wait: so long, or so long where voices are heard in another language than the text's.
    pub const WAIT_SPOKEN: u16 = 412;
    pub const FLAG_CHECK: u16 = 7;
    pub const FLAG_SET: u16 = 8;
    pub const NEXT_FRAME: u16 = 13;
    pub const SELECT_CAMERA_ZOOMED: u16 = 25;
    pub const WALK: u16 = 23;
    pub const SHOW_UNIT_NUMBERED: u16 = 21;
    pub const PROMPT: u16 = 94;
    pub const FACES_AREA: u16 = 95;
    pub const PROMPT_LOOSELY: u16 = 539;
    pub const ADD_ITEM: u16 = 112;
    pub const ADD_MAGATAMA: u16 = 290;
    pub const WEAR_MAGATAMA: u16 = 32;
    pub const SELECT_KEY: u16 = 316;
    /// A terminal and the scripts in it: its menu, entries refused and none any longer, a signal, a value, and the
    /// talk entry shown and hidden.
    pub const TERMINAL: u16 = 282;
    pub const REFUSE_ENTRY: u16 = 283;
    pub const REFUSE_NONE: u16 = 284;
    pub const SIGNAL: u16 = 285;
    pub const VALUE: u16 = 286;
    pub const SHOW_TALK: u16 = 287;
    pub const HIDE_TALK: u16 = 288;
    pub const VALIDATE_NEXT: u16 = 281;
    pub const FACILITY_WINDOW: u16 = 315;
    pub const ENTER_DOOR: u16 = 514;
    pub const PRELOAD_DOOR: u16 = 515;
    pub const OPEN_DOOR: u16 = 516;
    pub const DOOR_TIME: u16 = 524;
    pub const DOOR_CAMERA: u16 = 525;
    pub const LOAD_PICTURE: u16 = 42;
    pub const SHOW_PICTURE: u16 = 43;
    pub const HIDE_PICTURE: u16 = 44;
    pub const REMOVE_PICTURE: u16 = 45;
    pub const LOWER_MUSIC: u16 = 145;
    pub const RAISE_MUSIC: u16 = 146;
    pub const DOOR_EFFECT: u16 = 537;
    pub const RANDOM: u16 = 10;
    pub const LOOK_NEXT: u16 = 517;
    pub const LOOK_LINE: u16 = 518;
    pub const LOOK_PROMPT: u16 = 519;
    pub const LOOK_DOOR: u16 = 526;
    pub const RESET_CAMERA: u16 = 164;
    pub const WAIT_UNIT: u16 = 73;
    pub const PLAYER: u16 = 104;
    pub const PAD_OFF: u16 = 96;
    pub const PAD_ON: u16 = 97;
    pub const ENCOUNTERS_ON: u16 = 110;
    pub const ENCOUNTERS_OFF: u16 = 111;
    pub const ENCOUNTER_PACK: u16 = 540;
    pub const CALL_AREA: u16 = 152;
    pub const PANELS: u16 = 195;
    pub const MOON_PHASE: u16 = 37;
    pub const FIELD_MUSIC: u16 = 528;
    pub const PICTURE_SIZE: u16 = 482;
    pub const PICTURE_POS: u16 = 483;
    pub const PICTURE_ALPHA: u16 = 484;
    pub const PICTURE_ZOOM: u16 = 485;
    pub const PICTURE_PRIORITY: u16 = 481;
    pub const PICTURE_ORDER: u16 = 486;
    pub const PICTURE_SWAP: u16 = 480;
    pub const PICTURE_CHANGING: u16 = 487;
    pub const PLAY_PUZZLE: u16 = 87;
    pub const PACK_PICTURE: u16 = 204;
    pub const PRELOAD_AREA: u16 = 190;
    pub const ADD_MACCA: u16 = 313;
    pub const SPELL_ENDED: u16 = 497;
    pub const PROMPT_ANYWHERE: u16 = 541;
    pub const LADDER: u16 = 520;
    /// These set a mark on a unit that nothing looks at.
    pub const MARK_FRAMES: u16 = 406;
    pub const UNMARK_FRAMES: u16 = 407;
    pub const UNIT_SCALE: u16 = 27;
    pub const MOTION_SOUND: u16 = 535;
    pub const MOTION_SOUND_2: u16 = 499;
    pub const MOON_AGE: u16 = 39;
    pub const MOON_START: u16 = 99;
    pub const MOON_STOP: u16 = 100;
    pub const MOON_SET_AGE: u16 = 101;
    pub const FIELD_SKY: u16 = 257;
    pub const PLACE_TITLE: u16 = 496;
    pub const PLACE_TITLE_NOW: u16 = 538;
    pub const FIELD_SOUND: u16 = 532;
    pub const DEMON_SEARCH: u16 = 543;
    pub const PERSON_CAMERA: u16 = 501;
    pub const EVERYONE_TALKS: u16 = 536;
    pub const TREASURE: u16 = 276;
    pub const TAKE_TREASURE: u16 = 277;
    pub const TREASURE_TAKEN: u16 = 278;
    pub const TREASURE_CHANCE: u16 = 498;
    pub const MODEL_ON: u16 = 259;
    pub const MODEL_OFF: u16 = 260;
    pub const ANIMATION_ON: u16 = 261;
    pub const ANIMATION_OFF: u16 = 262;
    pub const COLLISION_ON: u16 = 263;
    pub const COLLISION_OFF: u16 = 264;
    pub const EFFECTS_ON: u16 = 265;
    pub const EFFECTS_OFF: u16 = 266;
    pub const EFFECT_ANIMATION_ON: u16 = 267;
    pub const EFFECT_ANIMATION_OFF: u16 = 268;
    pub const EFFECT_ANIMATION: u16 = 269;
    pub const PEOPLE_ON: u16 = 270;
    pub const PEOPLE_OFF: u16 = 271;
    pub const PATH_END: u16 = 272;
    pub const FIELD_SOUND_STOP: u16 = 533;
    pub const WAIT: u16 = 14;
    pub const FADE_IN: u16 = 15;
    pub const FADE_OUT: u16 = 16;
    pub const RUN_PROCEDURE: u16 = 165;
    pub const WAIT_PROCESS: u16 = 167;
    pub const EXIT_EVENT: u16 = 46;
    pub const SELECT_CAMERA: u16 = 18;
    pub const MOVE_CAMERA: u16 = 19;
    pub const SET_SKY: u16 = 20;
    pub const QUAKE_ON: u16 = 171;
    pub const QUAKE_OFF: u16 = 172;
    pub const REMOVE_UNIT: u16 = 22;
    /// As REMOVE_UNIT (the original frees less memory with it).
    pub const REMOVE_UNIT_KEEP: u16 = 404;
    pub const TRACE_PATH: u16 = 139;
    pub const CREATE_CAMERA: u16 = 117;
    pub const CAMERA_POSITION: u16 = 119;
    pub const CAMERA_TURN: u16 = 218;
    pub const SCREEN_FOVY: u16 = 109;
    pub const UNIT_COLOR: u16 = 178;
    /// Frees unused memory in the original.
    pub const FREE_MEMORY: u16 = 403;
    pub const MOTION_SOUND_STOP: u16 = 500;
    pub const PARTY_DAMAGE: u16 = 314;
    pub const ADD_DEMON: u16 = 225;
    pub const UNIQUE_LEAVES: u16 = 335;
    pub const UNIQUE_IN_STOCK: u16 = 336;
    pub const UNIQUE_DISMISSABLE: u16 = 337;
    pub const UNIQUE_KEPT: u16 = 338;
    pub const UNIQUE_DEMON: u16 = 346;
    pub const BLURS_OFF: u16 = 67;
    pub const SCREEN_BLUR: u16 = 189;
    pub const BLUR_ON: u16 = 65;
    pub const BLUR_OFF: u16 = 66;
    pub const DISTORTION_SWAP: u16 = 296;
    pub const BLUR: u16 = 297;
    pub const BLUR_COLOR: u16 = 298;
    pub const BLUR_AREA: u16 = 299;
    pub const BLUR_SWAP: u16 = 300;
    pub const FILTER_SWAP: u16 = 303;
    pub const RIPPLE_ON: u16 = 322;
    pub const RIPPLE_OFF: u16 = 323;
    pub const RIPPLE: u16 = 324;
    pub const RIPPLE_COLOR: u16 = 325;
    pub const RIPPLE_AREA: u16 = 326;
    pub const RIPPLE_SWAP: u16 = 327;
    pub const SOFTEN: u16 = 71;
    pub const SKY_ALPHA: u16 = 72;
    pub const PLACE_UNIT: u16 = 74;
    pub const WAIT_MOTION: u16 = 75;
    pub const REMOVE_FIELD: u16 = 78;
    pub const SHOW_UNIT: u16 = 105;
    pub const HIDE_UNIT: u16 = 106;
    pub const MOTION: u16 = 115;
    pub const SEARCH: u16 = 148;
    pub const FADE_UNIT: u16 = 179;
    pub const LIGHT_COLOR: u16 = 180;
    pub const LIGHT_DIRECTION: u16 = 181;
    pub const AMBIENT: u16 = 182;
    pub const FOG_COLOR: u16 = 187;
    pub const FOG: u16 = 188;
    pub const LOAD_PACK: u16 = 200;
    pub const ADD_UNIT: u16 = 201;
    pub const SHOW_FIELD: u16 = 202;
    pub const SHOW_STAGE: u16 = 77;
    pub const EFFECT_ENDS: u16 = 159;
    pub const EFFECT_LINK: u16 = 160;
    pub const EFFECT_PUT: u16 = 156;
    pub const UNIT_LIGHT_COLOR: u16 = 175;
    pub const UNIT_LIGHT_DIRECTION: u16 = 176;
    pub const CAMERA_LENS: u16 = 275;
    pub const STOP_PICTURE: u16 = 362;
    pub const RUSH_RECORD: u16 = 368;
    pub const PLACE_WINDOW: u16 = 279;
    pub const GUEST: u16 = 502;
    pub const GUEST_STOPS: u16 = 503;
    pub const GUEST_MOVES: u16 = 504;
    pub const GUEST_STANCE: u16 = 505;
    pub const LOAD_MUSIC: u16 = 506;
    pub const MUSIC_LOADED: u16 = 507;
    pub const TRAILS: u16 = 214;
    pub const STRING_TRAILS: u16 = 216;
    pub const UNDER_WAY: u16 = 227;
    pub const WINDOW_BACK: u16 = 280;
    pub const ENDING_SEEN: u16 = 405;
    pub const WAIT_VOICE: u16 = 411;
    pub const WAIT_MUSIC_FADE: u16 = 402;
    pub const LOOP_PATH: u16 = 232;
    pub const MULTI_BLUR: u16 = 234;
    pub const MULTI_BLUR_COLOR: u16 = 235;
    pub const MULTI_BLUR_AREA: u16 = 236;
    pub const MULTI_BLUR_ON: u16 = 237;
    pub const DISTORTION: u16 = 239;
    pub const DISTORTION_COLOR: u16 = 240;
    pub const DISTORTION_AREA: u16 = 241;
    pub const DISTORTION_ON: u16 = 242;
    pub const UNIT_SHADOW_OFF: u16 = 292;
    pub const UNIT_POSITION: u16 = 121;
    pub const UNIT_ROTATION: u16 = 122;
    pub const GROUP_MOTION: u16 = 149;
    pub const UNIT_LIGHT: u16 = 174;
    pub const PAUSE_PATH: u16 = 183;
    pub const RESUME_PATH: u16 = 184;
    pub const LINK_LIGHT: u16 = 196;
    pub const UNIT_SHADOW: u16 = 221;
    pub const LIPS: u16 = 351;
    pub const SET_LIPS: u16 = 357;
    pub const SKY_BLUR_ON: u16 = 293;
    pub const FILTER: u16 = 301;
    pub const FILTER_COLOR: u16 = 302;
    pub const FILTER_ON: u16 = 304;
    pub const FILTER_OFF: u16 = 305;
    pub const LOAD_SOUND: u16 = 141;
    pub const PLAY_MUSIC: u16 = 142;
    pub const PLAY_EFFECT: u16 = 143;
    pub const FADE_OUT_MUSIC: u16 = 144;
    pub const NAME_ENTRY: u16 = 289;
    pub const CHANGE_MUSIC: u16 = 312;
    pub const WINDOW_TYPE: u16 = 352;
    pub const IGNORE_CONFIG: u16 = 147;
    pub const PARTICLES: u16 = 203;
    pub const PARTICLES_AT: u16 = 157;
    pub const PARTICLES_ON: u16 = 158;
    pub const EFFECT_REMOVE: u16 = 155;
    pub const EFFECT_FILE: u16 = 205;
    pub const EFFECT_FILE_START: u16 = 206;
    pub const EFFECT_FILE_ON_DEMON: u16 = 360;
    pub const EFFECT_FILE_OF_PACK: u16 = 208;
    pub const FLAG_CLEAR: u16 = 9;
    pub const PLAY_MUSIC_NUMBER: u16 = 12;
    pub const RUMBLE: u16 = 26;
    pub const TO_TITLE: u16 = 70;
    pub const BUTTON_HELD: u16 = 84;
    pub const LOAD_CUT: u16 = 33;
    pub const RUN_CUT: u16 = 34;
    pub const PLAY_CUT: u16 = 170;
    pub const CLEAR_SCENE: u16 = 35;
    pub const START_CHOICE: u16 = 64;
    pub const STOP_MUSIC: u16 = 69;
    pub const WAIT_CAMERA_PATH: u16 = 85;
    pub const TURN_UNIT: u16 = 86;
    pub const CALL_FIELD: u16 = 93;
    pub const FALL: u16 = 256;
    pub const FELL: u16 = 254;
    pub const DIGGERS: u16 = 353;
    pub const DIGGER: u16 = 354;
    pub const NEXT_DIGGER: u16 = 355;
    pub const SEND_DIGGER: u16 = 356;
    pub const ENDING_SAVE: u16 = 350;
    pub const CALL_EVENT: u16 = 102;
    pub const MOVE_PART: u16 = 107;
    pub const WAIT_PART: u16 = 108;
    pub const SET_VARIABLE: u16 = 113;
    pub const WAIT_BLEND: u16 = 116;
    pub const PLAY_MOVIE: u16 = 80;
    pub const STOP_MOVIE: u16 = 81;
    pub const MOVIE_PLAYS: u16 = 82;
    pub const WAIT_MOVIE: u16 = 363;
    pub const WAIT_GROUP: u16 = 68;
    pub const GROUP_WAIT: u16 = 150;
    pub const CALL_NEXT: u16 = 151;
    /// Battles: one the event or the field does not come back from, one an event follows, and one the field is
    /// rebuilt after.
    pub const BATTLE: u16 = 103;
    pub const BATTLE_THEN_EVENT: u16 = 40;
    pub const BATTLE_IN_FIELD: u16 = 358;
    pub const BUTTON_PRESSED: u16 = 83;
    pub const PLAY_SOUND: u16 = 11;
    pub const CREDITS: u16 = 343;
    /// Beliefs: points added, and asked for.
    pub const ADD_BELIEF: u16 = 317;
    pub const BELIEF: u16 = 318;
    /// The party: macca there is, a full stock, a wider one, everyone healed (with and without its sound), macca by
    /// percent.
    pub const HAS_MACCA: u16 = 28;
    pub const STOCK_FULL: u16 = 29;
    pub const WIDEN_STOCK: u16 = 344;
    pub const HEAL_PARTY: u16 = 374;
    pub const HEAL_PARTY_SILENT: u16 = 390;
    pub const CHANGE_MACCA: u16 = 387;
    /// The hero: a stat raised, a stat, the level, and which way they lean.
    pub const RAISE_STAT: u16 = 30;
    pub const HERO_STAT: u16 = 348;
    pub const HERO_LEVEL: u16 = 386;
    pub const LEANING: u16 = 370;
    /// Demons of the stock: whether there is one, one made like another, a stat, one struck down, whether one is the
    /// first unique demon, and that demon's number.
    pub const HAS_DEMON: u16 = 388;
    pub const BECOME_LIKE: u16 = 375;
    pub const DEMON_STAT: u16 = 369;
    pub const STRIKE_DOWN: u16 = 371;
    pub const IS_FIRST_UNIQUE: u16 = 372;
    pub const FIRST_UNIQUE: u16 = 373;
    /// What a puzzle's scripts keep.
    pub const KEEP_PUZZLE: u16 = 400;
    pub const PUZZLE: u16 = 401;
    pub const MULTI_BLUR_SWAP: u16 = 295;
    pub const MULTI_BLUR_OFF: u16 = 238;
    pub const SKY_BLUR_OFF: u16 = 294;
    pub const UNLINK_LIGHT: u16 = 197;
    pub const PATH_SHARE: u16 = 185;
    pub const PATH_BACK: u16 = 186;
    /// Event packs: loaded, whether one is, and given up.
    pub const READ_PACK: u16 = 247;
    pub const PACK_READ: u16 = 248;
    pub const DROP_PACK: u16 = 249;
    pub const FILTERS_OFF: u16 = 153;
    pub const STOP_EFFECT: u16 = 217;
    pub const FIX_CAMERA: u16 = 163;
    pub const END_PROCESS: u16 = 166;
    pub const MOVE_LIGHT: u16 = 198;
    pub const DISTORTION_OFF: u16 = 243;
    pub const DISTORTION_PICTURE: u16 = 328;
    pub const DISTORTION_OWN_PICTURE: u16 = 329;
    pub const MAP_SEEN: u16 = 273;
    pub const MAP_UNSEEN: u16 = 274;
    pub const CAST_SHADOW: u16 = 291;
    pub const LIFT_ENTRY: u16 = 512;
    pub const LEAVE_LIFT: u16 = 513;
    pub const RIDE_LIFT: u16 = 521;
    pub const END_RIDE: u16 = 522;
    pub const RIDE_ENDED: u16 = 523;
    pub const LEAVE_BY: u16 = 527;
    pub const FIELD_MUSIC_STOP: u16 = 531;
    pub const FIELD_MUSIC_FADE: u16 = 534;
    pub const LIGHT_PERSON: u16 = 542;
}

/// The music played by number that fades in, and over how many seconds.
const FADED_IN_MUSIC: i32 = 0x46_0002;
const MUSIC_FADE_IN: f32 = 2.0;
/// The flag-check command reads a configuration bit instead of an event flag for this flag number.
/// Effect files scripts load by path: their bundle and the folder their paths start in.
const EFFECT_FILES_BUNDLE: &str = "f_bin";
const EFFECT_FILES_FOLDER: &str = "dds3data";
/// An effect file placed by path is not turned.
const IDENTITY: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
/// The last cut an effect file can start.
const LAST_EFFECT_CUT: i32 = 2;
const CONFIG_FLAG: i32 = 0xAF2;
/// That configuration bit: the difficulty (0 the easiest).
const CONFIG_FLAG_BIT: u32 = 9;
pub const CONFIG_DIFFICULTY: u32 = CONFIG_FLAG_BIT;

/// What script processes need from the game.
pub trait ScriptProcessHost:
    MessageHost + FadeHost + GlobalHost + NameEntryHost + SceneHost + FieldHost + MovieHost + 'static
{
    /// The sound system and what plays its clips.
    fn sounds(&mut self) -> (&mut Sounds, &mut dyn SoundBackend);
    /// A game configuration value, by the number scripts and the game logic ask it by.
    fn config_value(&self, n: u32) -> i32;
    /// A random number below `limit`.
    fn random(&mut self, limit: u32) -> u32;
    /// The generator those come from.
    fn generator(&mut self) -> &mut crate::rng::Rng;
    /// Commands already reported as not ported (each is reported once).
    fn unported_commands(&mut self) -> &mut HashSet<u16>;
}

/// A script process's data.
type Data = Option<ScriptWork>;

/// Start a script process running procedure `start` of `script`: messages get their own instance. Returns
/// the process.
pub fn start<C: ScriptProcessHost>(
    ctx: &mut C,
    s: &mut Scheduler<C>,
    priority: u32,
    script: Rc<Script>,
    start: usize,
    start_delay: i32,
) -> Option<ProcessId> {
    let name: String = script
        .procedures
        .get(start)
        .map(|p| p.name.chars().filter(|&c| c != '\0').collect())
        .unwrap_or_default();
    let messages = script.messages.clone();
    let mut work = ScriptWork::new(script, start);
    if !messages.is_empty() {
        work.message_handle = ctx.with_messages(|m, _| m.initialize(messages));
    }
    let data: Box<Data> = Box::new(Some(work));
    s.start(
        &name,
        priority,
        start_delay,
        1,
        Some(ProcessFn(run::<C>)),
        Some(ProcessFn(shutdown::<C>)),
        Some(data),
    )
}

/// Set a variable of the messages a script process shows.
pub fn set_variable<C: ScriptProcessHost>(
    ctx: &mut C,
    s: &mut Scheduler<C>,
    id: ProcessId,
    n: i32,
    text: String,
) {
    let work = s.data_mut(id).and_then(|d| d.downcast_mut::<Data>()).and_then(|d| d.as_ref());
    if let Some(h) = work.map(|w| w.message_handle).filter(|&h| h >= 0) {
        ctx.with_messages(|m, _| m.set_variable(h, n, text));
    }
}

fn take_work<C>(s: &mut Scheduler<C>, id: ProcessId) -> Option<ScriptWork> {
    s.data_mut(id).and_then(|d| d.downcast_mut::<Data>()).and_then(Option::take)
}

fn run<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    let mut work = take_work(s, id)?;
    let trace = {
        let mut r = Runner { ctx, s, me: id };
        work.trace(&mut r)
    };
    if let Some(d) = s.data_mut(id).and_then(|d| d.downcast_mut::<Data>()) {
        *d = Some(work);
    }
    if trace == Trace::Ended {
        s.request_end(id);
    }
    None
}

/// The script ended: its message instance is released.
fn shutdown<C: ScriptProcessHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    if let Some(work) = take_work(s, id)
        && work.message_handle >= 0
    {
        let h = work.message_handle;
        ctx.with_messages(|m, env| m.release(h, env.view));
    }
    s.set_data(id, None);
    None
}

/// The script host while one process runs.
struct Runner<'a, C> {
    ctx: &'a mut C,
    s: &'a mut Scheduler<C>,
    me: ProcessId,
}

impl<C: ScriptProcessHost> Runner<'_, C> {
    /// All scripts end: the game goes elsewhere. The others at once, the running one when it returns.
    fn end_scripts(&mut self) {
        for id in self.s.holding::<Data>() {
            if id != self.me {
                self.s.kill(self.ctx, id, 0);
            }
        }
        self.s.request_end(self.me);
    }

    fn messages<R>(&mut self, f: impl FnOnce(&mut MessageManager, &mut MessageEnv) -> R) -> R {
        self.ctx.with_messages(f)
    }
}

impl<C: ScriptProcessHost> Runner<'_, C> {
    /// Arguments `from`, `from + 1` and so on as floats.
    fn floats<const N: usize>(&mut self, work: &ScriptWork, from: usize) -> [f32; N] {
        let mut v = [0.0; N];
        for (i, x) in v.iter_mut().enumerate() {
            *x = work.float_arg(self, from + i);
        }
        v
    }

    /// Parts of a field stay where their path took them: the block of `name` is at its path's end when the area is entered again (or
    /// is not).
    fn keep_path_end(&mut self, name: Option<String>, at_end: bool) {
        let block = name.map_or(0, |n| blocks::block_of(&n));
        if block > 0 {
            let (field, area) = (self.ctx.field().field, self.ctx.field().area);
            self.ctx.global().blocks.set(field, (field, area), blocks::Kind::AtPathEnd, block, at_end);
        }
    }

    /// The first four arguments as a color.
    fn rgba(&mut self, work: &ScriptWork) -> [u8; 4] {
        let mut v = [0; 4];
        for (i, x) in v.iter_mut().enumerate() {
            *x = work.int_arg(self, i) as u8;
        }
        v
    }

    /// The field and area a block command names (0: the current ones; areas from 1).
    fn block_place(&mut self, work: &mut ScriptWork) -> (i32, i32) {
        let (field, area) = (work.int_arg(self, 0), work.int_arg(self, 1));
        let f = self.ctx.field();
        (if field == 0 { f.field } else { field }, if area == 0 { f.area } else { area })
    }

    /// Commands of the 3D scene. False when `index` is none of them.
    fn scene_command(&mut self, index: u16, work: &mut ScriptWork) -> bool {
        let mut i = [0; 6];
        // (The search command's argument is a string.)
        let count = if index == cmd::SEARCH { 0 } else { self.command_arguments(index).min(i.len()) };
        for (n, v) in i.iter_mut().enumerate().take(count) {
            *v = work.int_arg(self, n);
        }
        match index {
            cmd::DROP_PACK => {
                self.ctx.scene().packs.remove(&i[0]);
            }
            cmd::PACK_READ => {
                let there = self.ctx.scene().packs.contains_key(&i[0]);
                work.set_return(i32::from(there));
            }
            cmd::LOAD_PACK | cmd::READ_PACK => {
                let english = self.ctx.sounds().0.english();
                scene::load_pack(self.ctx, i[0], english);
            }
            cmd::SHOW_FIELD => scene::load_field(self.ctx, i[0], i[1]),
            cmd::SHOW_STAGE => scene::load_numbered_stage(self.ctx, i[0], i[1]),
            cmd::EFFECT_ENDS => self.ctx.scene().end_effect_loop(i[0]),
            cmd::EFFECT_LINK => self.ctx.scene().link_effect(i[0], i[1]),
            cmd::EFFECT_PUT => {
                let v = self.floats(work, 1);
                self.ctx.scene().put_effect(i[0], v);
            }
            cmd::UNIT_LIGHT_COLOR => {
                let [r, g, b, ar, ag, ab] = self.floats(work, 2);
                self.ctx.scene().change_unit_light(i[0], i[1], [[r, g, b], [ar, ag, ab]]);
            }
            cmd::UNIT_LIGHT_DIRECTION => {
                let v: [f32; 3] = self.floats(work, 2);
                if v.iter().any(|c| c.abs() > LEAST_DIRECTION) {
                    self.ctx.scene().change_unit_light_dir(i[0], i[1], v);
                }
            }
            cmd::STOP_PICTURE => self.ctx.scene().stop_picture(i[0]),
            cmd::REMOVE_FIELD => scene::clear_field(self.ctx),
            cmd::CLEAR_SCENE => scene::clear(self.ctx),
            cmd::ADD_UNIT => {
                let id = scene::add_unit(self.ctx, i[0], i[1]);
                work.set_return(id);
            }
            cmd::REMOVE_UNIT | cmd::REMOVE_UNIT_KEEP => scene::remove_unit(self.ctx, i[0]),
            cmd::TRACE_PATH => self.ctx.scene().trace(i[0], i[1], i[2], i[3], i[4]),
            cmd::CREATE_CAMERA => {
                let id = self.ctx.scene().create_camera();
                work.set_return(id);
            }
            cmd::CAMERA_POSITION => {
                let v = self.floats(work, 1);
                self.ctx.scene().set_camera_pos(i[0], v);
            }
            cmd::CAMERA_TURN => {
                let q = [1, 2, 3, 4].map(|n| work.float_arg(self, n));
                self.ctx.scene().set_camera_rot(i[0], q);
            }
            cmd::SCREEN_FOVY => {
                let degrees = work.float_arg(self, 0);
                self.ctx.scene().set_screen_fovy(degrees);
            }
            cmd::UNIT_COLOR => {
                let rgb = [2, 3, 4].map(|n| work.float_arg(self, n));
                self.ctx.scene().color_unit(i[0], i[1], rgb);
            }
            cmd::SEARCH => {
                let name = String::from_utf8_lossy(work.str_arg(0)).trim_end_matches('\0').to_string();
                let id = self.ctx.scene().search(&name);
                work.set_return(id);
            }
            cmd::SELECT_CAMERA if i[0] < 0 => self.ctx.scene().select_follow_camera(),
            cmd::SELECT_CAMERA => self.ctx.scene().select_camera(i[0]),
            cmd::MOVE_CAMERA => self.ctx.scene().move_camera(i[0], i[1]),
            cmd::LOOP_PATH => self.ctx.scene().loop_path(i[0]),
            cmd::PLACE_UNIT => self.ctx.scene().place_unit(i[0], i[1]),
            cmd::SHOW_UNIT => self.ctx.scene().show_unit(i[0], true),
            cmd::HIDE_UNIT => self.ctx.scene().show_unit(i[0], false),
            cmd::WAIT_MOTION => self.ctx.scene().set_wait_motion(i[0], i[1]),
            cmd::MOTION => self.ctx.scene().start_motion(i[0], i[1], i[2], i[3], i[4]),
            cmd::UNIT_POSITION => {
                let v = self.floats(work, 1);
                self.ctx.scene().set_unit_pos(i[0], v);
            }
            cmd::UNIT_ROTATION => {
                let v = self.floats(work, 1);
                self.ctx.scene().set_unit_rot(i[0], v);
            }
            cmd::GROUP_MOTION => {
                let mode = work.int_arg(self, 5);
                self.ctx.scene().start_group(i[0], i[1], i[2], i[3] + i[4], mode);
            }
            cmd::UNIT_LIGHT => self.ctx.scene().light_unit(i[0]),
            cmd::UNIT_SHADOW => self.ctx.scene().shade_unit(i[0], true),
            cmd::UNLINK_LIGHT => self.ctx.scene().unlink_light(i[0], i[1]),
            cmd::PAUSE_PATH => self.ctx.scene().pause_path(i[0], true),
            cmd::RESUME_PATH => self.ctx.scene().pause_path(i[0], false),
            cmd::LIPS => self.ctx.scene().set_lips(i[0], i[1], i[2], true),
            cmd::SET_LIPS => self.ctx.scene().set_lips(i[0], i[1], i[2], false),
            cmd::LINK_LIGHT => {
                self.ctx.scene().link_light(i[0], i[1], i[2]);
            }
            cmd::SOFTEN => {
                let [soften, bias] = self.floats(work, 1);
                self.ctx.scene().set_soften(i[0], soften, bias);
            }
            cmd::FADE_UNIT => {
                let alpha = work.float_arg(self, 2);
                self.ctx.scene().fade_unit(i[0], i[1], alpha);
            }
            cmd::LIGHT_COLOR => {
                let v = self.floats(work, 1);
                self.ctx.scene().set_light_color(i[0], v);
            }
            cmd::LIGHT_DIRECTION => {
                let v = self.floats(work, 1);
                if v.iter().all(|k| k.abs() <= 0.01) {
                    log::warn!("scene light direction of no length");
                } else {
                    self.ctx.scene().set_light_dir(i[0], v);
                }
            }
            cmd::AMBIENT => {
                let v = self.floats(work, 1);
                self.ctx.scene().set_ambient(i[0], v);
            }
            cmd::FOG_COLOR => {
                let v = self.floats(work, 1);
                self.ctx.scene().set_fog_color(i[0], v);
            }
            cmd::FOG => {
                // Maximum, near, minimum, far.
                let v = [i[1], i[3], i[2], i[4]].map(|v| v as f32);
                self.ctx.scene().set_fog(i[0], v);
            }
            cmd::SET_SKY => {
                let gradual = self.ctx.field().gradual_sky();
                self.ctx.scene().set_sky(i[0], i[1], i[2], gradual);
            }
            // Ticks (0: until stopped), range (0: stop).
            cmd::QUAKE_ON => self.ctx.scene().quake.set(i[0], i[1]),
            cmd::QUAKE_OFF => self.ctx.scene().quake.stop(),
            // Ticks, alpha (at most a byte either way).
            cmd::SKY_ALPHA => {
                let downloaded = self.ctx.global().downloaded_story();
                self.ctx.scene().set_sky_alpha(i[0], i[1].clamp(-255, 255), downloaded);
            }
            cmd::MULTI_BLUR => {
                let [rotation, scale] = self.floats(work, 0);
                self.ctx.scene().effects.set_multi_blur(rotation, scale, i[2]);
            }
            cmd::MULTI_BLUR_COLOR => {
                let c = self.rgba(work);
                self.ctx.scene().effects.set_multi_blur_color(c);
            }
            cmd::MULTI_BLUR_AREA => self.ctx.scene().effects.set_multi_blur_area(i[0], [i[1], i[2]]),
            cmd::MULTI_BLUR_ON => self.ctx.scene().effects.multi_blur_on(i[0]),
            cmd::DISTORTION => {
                // Number, width, interval, speed, rotation, distortion, blend.
                let [speed, _, distortion] = self.floats(work, 3);
                let blend = work.int_arg(self, 6);
                self.ctx.scene().effects.set_distortion(i[1], speed, distortion, blend);
            }
            cmd::DISTORTION_COLOR => {
                let c = self.rgba(work);
                self.ctx.scene().effects.set_distortion_color(c);
            }
            cmd::DISTORTION_AREA => self.ctx.scene().effects.set_distortion_area(i[0], [i[1], i[2]]),
            cmd::DISTORTION_ON => self.ctx.scene().effects.distortion_on(i[0]),
            cmd::BLURS_OFF => self.ctx.scene().effects.blurs_off(),
            // Ticks, alpha, scale.
            cmd::SCREEN_BLUR => self.ctx.scene().effects.screen_blur.set(i[0], i[1], i[2]),
            cmd::FILTER => self.ctx.scene().effects.set_filter(i[0]),
            cmd::FILTER_COLOR => {
                let c = self.rgba(work);
                self.ctx.scene().effects.set_filter_color(c);
            }
            cmd::FILTER_ON => self.ctx.scene().effects.filter_on(i[0]),
            cmd::FILTER_OFF => self.ctx.scene().effects.filter_off(i[0]),
            cmd::UNIT_SHADOW_OFF | cmd::CAST_SHADOW => self.ctx.scene().shade_unit(i[0], false),
            cmd::GROUP_WAIT => self.ctx.scene().set_group_wait(i[0], i[1], i[2]),
            cmd::FILTERS_OFF => self.ctx.scene().effects.filter_off(0),
            cmd::TURN_UNIT => self.ctx.scene().turn_unit(i[0], i[1], i[2]),
            cmd::MOVE_LIGHT => self.ctx.scene().move_light(i[0], i[1]),
            cmd::MOVE_PART => {
                self.ctx.scene().move_part(i[0], i[1], i[2] != 0);
                let path = self.ctx.scene().object_name(i[1]);
                self.keep_path_end(path, i[2] == 0);
            }
            cmd::WAIT_BLEND => self.ctx.scene().set_wait_blend(i[0], i[1] + i[2]),
            cmd::LIGHT_PERSON => self.ctx.scene().light_person(i[0]),
            cmd::MULTI_BLUR_SWAP => self.ctx.scene().effects.multi_blur_swap(i[0]),
            cmd::MULTI_BLUR_OFF => self.ctx.scene().effects.multi_blur_off(i[0]),
            cmd::DISTORTION_OFF => self.ctx.scene().effects.distortion_off(i[0]),
            cmd::DISTORTION_SWAP => self.ctx.scene().effects.distortion_swap(i[0]),
            cmd::FILTER_SWAP => self.ctx.scene().effects.filter_swap(i[0]),
            cmd::BLUR => {
                let [rotate, scale] = self.floats(work, 0);
                self.ctx.scene().effects.set_blur(rotate, scale, i[2]);
            }
            cmd::BLUR_COLOR => {
                let c = self.rgba(work);
                self.ctx.scene().effects.set_blur_color(c);
            }
            cmd::BLUR_AREA => self.ctx.scene().effects.set_blur_area([i[0], i[1]]),
            cmd::BLUR_ON => self.ctx.scene().effects.blur_on(i[0]),
            cmd::BLUR_OFF => self.ctx.scene().effects.blur_off(i[0]),
            cmd::BLUR_SWAP => self.ctx.scene().effects.blur_swap(i[0]),
            cmd::RIPPLE => {
                // Parts, then speed, interval, turn, strength and frequency, then the blend.
                let f: [f32; 5] = self.floats(work, 1);
                let blend = work.int_arg(self, 6);
                self.ctx.scene().effects.set_ripple(i[0], f, blend);
            }
            cmd::RIPPLE_COLOR => {
                let c = self.rgba(work);
                self.ctx.scene().effects.set_ripple_color(c);
            }
            cmd::RIPPLE_AREA => self.ctx.scene().effects.set_ripple_area(i[0], [i[1], i[2]]),
            cmd::RIPPLE_ON => self.ctx.scene().effects.ripple_on(i[0]),
            cmd::RIPPLE_OFF => self.ctx.scene().effects.ripple_off(i[0]),
            cmd::RIPPLE_SWAP => self.ctx.scene().effects.ripple_swap(i[0]),
            // The sky's blur is not ported.
            cmd::SKY_BLUR_ON | cmd::SKY_BLUR_OFF => {}
            _ => return false,
        }
        true
    }
}

impl<C: ScriptProcessHost> ScriptHost for Runner<'_, C> {
    fn global_ints(&mut self) -> &mut [i32; GLOBAL_VARIABLES] {
        &mut self.ctx.global().ints
    }

    fn global_floats(&mut self) -> &mut [f32; GLOBAL_VARIABLES] {
        &mut self.ctx.global().floats
    }

    fn command_arguments(&self, index: u16) -> usize {
        COMMAND_ARGUMENTS.get(usize::from(index)).map_or(0, |&n| usize::from(n))
    }

    fn command(&mut self, index: u16, work: &mut ScriptWork) -> bool {
        let handle = work.message_handle;
        match index {
            cmd::MESSAGE => {
                if handle < 0 {
                    return true;
                }
                let n = work.int_arg(self, 0);
                self.messages(|m, env| m.message_command(handle, n, env))
            }
            cmd::OPEN_WINDOW => {
                if handle >= 0 {
                    self.messages(|m, _| m.open_window_command(handle));
                }
                true
            }
            cmd::CLOSE_WINDOW => {
                if handle < 0 {
                    return true;
                }
                self.messages(|m, env| m.close_window_command(handle, env.view))
            }
            cmd::SELECT => {
                if handle < 0 {
                    return true;
                }
                let n = work.int_arg(self, 0);
                match self.messages(|m, env| m.select_command(handle, n, env)) {
                    Some(chosen) => {
                        work.set_return(chosen);
                        true
                    }
                    None => false,
                }
            }
            cmd::LEAVE_OUT => {
                let mask = work.int_arg(self, 0);
                if handle >= 0 {
                    self.messages(|m, _| m.leave_out(handle, mask as u32));
                }
                true
            }
            cmd::PARTICLES => {
                let (event, id) = (work.int_arg(self, 0), work.int_arg(self, 1));
                let n = self.ctx.scene().add_particles(event, id);
                work.set_return(n);
                true
            }
            cmd::CAMERA_LENS => {
                let n = work.int_arg(self, 0);
                self.ctx.field().walk.lens = usize::try_from(n).unwrap_or(0);
                true
            }
            cmd::RUSH_RECORD => {
                let (n, kind) = (work.int_arg(self, 0), work.int_arg(self, 1));
                work.set_return(crate::battle_rewards::rush_record(self.ctx.global(), n, kind));
                true
            }
            cmd::TRAILS => {
                let (event, id) = (work.int_arg(self, 0), work.int_arg(self, 1));
                let n = self.ctx.scene().add_particles(event, id);
                work.set_return(n);
                true
            }
            cmd::STRING_TRAILS => {
                let n = work.int_arg(self, 0);
                let balls = std::array::from_fn(|i| work.int_arg(self, i + 1));
                self.ctx.scene().string_trails(n, balls);
                true
            }
            cmd::UNDER_WAY => {
                let n = work.int_arg(self, 0);
                self.ctx.scene().begin_under_way(n);
                true
            }
            // The guest who hunts the player: his unit, whether he moves, and what he does.
            cmd::GUEST => {
                let n = crate::hunter::unit(self.ctx);
                work.set_return(n);
                true
            }
            cmd::GUEST_STOPS | cmd::GUEST_MOVES => {
                self.ctx.global().put_flag(crate::chase::MOVES_FLAG, index == cmd::GUEST_MOVES);
                true
            }
            cmd::GUEST_STANCE => {
                let n = work.int_arg(self, 0);
                crate::hunter::set_stance(self.ctx, n);
                true
            }
            // Music is loaded as it is played.
            cmd::LOAD_MUSIC | cmd::MUSIC_LOADED => true,
            cmd::PLACE_WINDOW => {
                if handle >= 0 {
                    // (How far across is given too; the original does not use it.)
                    let y = work.int_arg(self, 1);
                    self.messages(|m, env| m.place_command(Some(y), env.view));
                }
                true
            }
            cmd::WINDOW_BACK => {
                if handle >= 0 {
                    self.messages(|m, env| m.place_command(None, env.view));
                }
                true
            }
            // Only the store's achievements go by the endings noted here.
            cmd::ENDING_SEEN => {
                log::info!("ending {} seen (achievements are not ported)", work.int_arg(self, 0));
                true
            }
            // While voices are on, until the one speaking is through. (The message it also waits for is that of shops,
            // which no event opens.)
            cmd::WAIT_VOICE => {
                self.ctx.config_value(CONFIG_VOICE_VOLUME) == 0 || !self.ctx.sounds().0.voice_playing()
            }
            cmd::WAIT_MUSIC_FADE => !self.ctx.sounds().0.music_fading_out(),
            cmd::PARTICLES_AT => {
                let (n, point) = (work.int_arg(self, 0), work.int_arg(self, 1));
                self.ctx.scene().place_particles(n, point);
                true
            }
            // Particle effects run from the start; turning their loop on changes nothing.
            cmd::PARTICLES_ON => true,
            cmd::EFFECT_REMOVE => {
                let n = work.int_arg(self, 0);
                self.ctx.scene().remove_effect_object(n);
                true
            }
            // A path under the game's data, in the field files' bundle.
            cmd::EFFECT_FILE => {
                let path = String::from_utf8_lossy(work.str_arg(0)).trim_end_matches('\0').to_string();
                let data =
                    self.ctx.scene_file(EFFECT_FILES_BUNDLE, &format!("{EFFECT_FILES_FOLDER}{path}.bytes"));
                let n = match data {
                    Some(d) => self.ctx.scene().add_script_effect(&path, d, IDENTITY),
                    None => {
                        log::warn!("effect file {path} not found");
                        0
                    }
                };
                work.set_return(n);
                true
            }
            // Event, item of its pack. (The original also sets up the pack's sprite pictures, and the sprites' alpha
            // for two items of event 0x2D3; sprite parts are not ported.)
            cmd::EFFECT_FILE_OF_PACK => {
                let (event, id) = (work.int_arg(self, 0), work.int_arg(self, 1));
                let n = match self.ctx.scene().pack_item(event, id) {
                    Some(d) => self.ctx.scene().add_script_effect(&format!("{event}/{id}"), d, [0.0; 4]),
                    None => {
                        log::warn!("event {event} has no item {id} for an effect file");
                        0
                    }
                };
                work.set_return(n);
                true
            }
            // Effect, cut (0 to 2); and the demon it is as large as (negative: its own size).
            cmd::EFFECT_FILE_START | cmd::EFFECT_FILE_ON_DEMON => {
                let (n, cut) = (work.int_arg(self, 0), work.int_arg(self, 1));
                if !(0..=LAST_EFFECT_CUT).contains(&cut) {
                    log::warn!("effect {n}: no cut {cut}");
                    return true;
                }
                let alpha = effects::band_alpha(self.ctx.global().flag(effects::OPAQUE_BANDS));
                self.ctx.scene().start_script_effect(n, cut as u8, alpha);
                if index == cmd::EFFECT_FILE_ON_DEMON
                    && let Ok(demon) = usize::try_from(work.int_arg(self, 2))
                    && let Some(scale) = effects::demon_scale(demon)
                {
                    self.ctx.scene().scale_script_effect(n, scale);
                }
                true
            }
            cmd::IGNORE_CONFIG => {
                if handle >= 0 {
                    let on = work.int_arg(self, 0) != 0;
                    self.messages(|m, _| m.ignore_config_command(handle, on));
                }
                true
            }
            cmd::WINDOW_TYPE => {
                if handle >= 0 {
                    let (t, a) = (work.int_arg(self, 0), work.int_arg(self, 1));
                    self.messages(|m, _| m.window_type_command(handle, t, a));
                }
                true
            }
            cmd::FLAG_CHECK => {
                let n = work.int_arg(self, 0);
                let v = if n == CONFIG_FLAG {
                    self.ctx.config_value(CONFIG_FLAG_BIT) == 0
                } else {
                    self.ctx.global().flag(n)
                };
                work.set_return(i32::from(v));
                true
            }
            cmd::FLAG_SET => {
                let n = work.int_arg(self, 0);
                self.ctx.global().set_flag(n);
                true
            }
            cmd::NEXT_FRAME => work.command_timer != 0,
            cmd::WAIT_SPOKEN => {
                let own = match self.ctx.language_id() {
                    1..=5 => 1,
                    _ => usize::from(
                        self.ctx.config_value(CONFIG_VOICES) == 1
                            && self.ctx.config_value(CONFIG_VOICE_VOLUME) != 0,
                    ),
                };
                let (first, n) = (work.int_arg(self, 0), work.int_arg(self, own));
                first < 1 || work.command_timer >= n
            }
            cmd::FIRST_BELIEF | cmd::SECOND_BELIEF | cmd::THIRD_BELIEF => {
                let mut rng = *self.ctx.generator();
                let order = params::beliefs_in_order(self.ctx.global(), &mut rng);
                *self.ctx.generator() = rng;
                work.set_return(order[usize::from(index - cmd::FIRST_BELIEF)]);
                true
            }
            cmd::SELECT_CAMERA_GLIDING => {
                let id = work.int_arg(self, 0);
                if id < 0 {
                    // (No script asks for that.)
                    log::warn!("gliding back to the camera that follows is not ported: it is there at once");
                    self.ctx.scene().select_follow_camera();
                } else {
                    self.ctx.scene().select_camera(id);
                }
                true
            }
            cmd::WAIT => {
                let n = work.int_arg(self, 0);
                n < 1 || work.command_timer >= n
            }
            cmd::FADE_IN | cmd::FADE_OUT => {
                // Starts the fade and goes on the next tick (it does not wait for the fade).
                if work.command_timer != 0 {
                    return true;
                }
                let c = match work.int_arg(self, 0) {
                    0 => 0,
                    1 => 0xFF,
                    _ => return true,
                };
                let ticks = work.int_arg(self, 1).clamp(0, i32::from(u16::MAX)) as u16;
                let f = self.ctx.fade();
                if index == cmd::FADE_IN {
                    f.fade_in(c, c, c, ticks);
                } else {
                    f.fade_out(c, c, c, ticks);
                }
                false
            }
            cmd::RUN_PROCEDURE => {
                let proc = work.int_arg(self, 0);
                let Ok(p) = usize::try_from(proc) else {
                    log::warn!("script: run procedure {proc} (negative) is not ported");
                    return true;
                };
                if p >= work.script.procedures.len() {
                    return true;
                }
                let priority = self.s.priority(self.me).wrapping_sub(work.int_arg(self, 1) as u32);
                let script = work.script.clone();
                if let Some(child) = start(self.ctx, self.s, priority, script, p, 0) {
                    work.set_return(self.s.unique_id(child));
                }
                true
            }
            cmd::EXIT_EVENT => {
                sequence::exit(self.s);
                true
            }
            // Event music is loaded with the event's files.
            cmd::LOAD_SOUND => work.command_timer != 0,
            cmd::PLAY_MUSIC | cmd::PLAY_EFFECT | cmd::FADE_OUT_MUSIC => {
                let (event, n) = (work.int_arg(self, 0), work.int_arg(self, 1));
                if let Some(n) = sound::event_sound(event, n) {
                    let (sounds, backend) = self.ctx.sounds();
                    match index {
                        cmd::PLAY_MUSIC => sounds.play_music(backend, n),
                        cmd::PLAY_EFFECT => sounds.play_effect(backend, n),
                        _ => sounds.fade_out_music_number(backend, n),
                    }
                }
                true
            }
            cmd::CHANGE_MUSIC => {
                let (event, n) = (work.int_arg(self, 0), work.int_arg(self, 1));
                let id = if n < 0 { Some(-1) } else { sound::event_sound(event, n) };
                if let Some(id) = id {
                    let (sounds, backend) = self.ctx.sounds();
                    sounds.change_music(backend, id);
                }
                true
            }
            cmd::NAME_ENTRY => {
                let (who, mode) = (work.int_arg(self, 0), work.int_arg(self, 1));
                let done = name_entry::command(self.ctx, self.s, who, mode);
                work.set_return(i32::from(!done));
                done
            }
            cmd::WAIT_PROCESS => {
                let unique = work.int_arg(self, 0);
                !self.s.find_by_unique_id(unique).is_some_and(|p| self.s.exists(p))
            }
            cmd::SELECT_CAMERA_ZOOMED => {
                let id = work.int_arg(self, 0);
                if id < 0 {
                    self.ctx.scene().select_follow_camera();
                } else {
                    self.ctx.scene().select_camera(id);
                }
                true
            }
            cmd::SHOW_UNIT_NUMBERED => {
                let (kind, number) = (work.int_arg(self, 0), work.int_arg(self, 1));
                let id = scene::add_numbered_unit(self.ctx, kind, number);
                work.set_return(id);
                true
            }
            cmd::PROMPT_LOOSELY => {
                let message = work.int_arg(self, 0);
                let confirmed = field::prompt_loosely(self.ctx, self.me, message);
                work.set_return(i32::from(confirmed));
                true
            }
            cmd::PROMPT => {
                let message = work.int_arg(self, 0);
                let confirmed = field::prompt(self.ctx, self.me, message);
                work.set_return(i32::from(confirmed));
                true
            }
            cmd::FACES_AREA => {
                let faces = field::faces_area(self.ctx, self.me);
                work.set_return(i32::from(faces));
                true
            }
            cmd::ADD_ITEM => {
                let (id, n) = (work.int_arg(self, 0), work.int_arg(self, 1));
                self.ctx.global().add_item(id, n);
                true
            }
            cmd::ADD_MAGATAMA => {
                let id = work.int_arg(self, 0);
                self.ctx.global().add_magatama(id);
                true
            }
            // 0 takes the worn one off.
            cmd::WEAR_MAGATAMA => {
                let id = work.int_arg(self, 0);
                match id {
                    0 => self.ctx.global().remove_magatama(),
                    _ => self.ctx.global().wear_magatama(id),
                }
                true
            }
            cmd::SELECT_KEY => {
                let (key, index) = (work.int_arg(self, 0), work.int_arg(self, 1));
                if handle >= 0 {
                    self.messages(|m, _| m.set_select_key(handle, key, index));
                }
                true
            }
            cmd::TERMINAL => {
                let answer = self.ctx.field().facility.ask();
                if let Some(v) = answer {
                    work.set_return(v);
                }
                answer.is_some()
            }
            cmd::REFUSE_ENTRY | cmd::REFUSE_NONE => {
                let n = (index == cmd::REFUSE_ENTRY).then(|| work.int_arg(self, 0) as usize);
                self.ctx.field().facility.refuse(n);
                true
            }
            cmd::SHOW_TALK | cmd::HIDE_TALK => {
                self.ctx.field().facility.show_talk(index == cmd::SHOW_TALK);
                true
            }
            cmd::SIGNAL => {
                let n = work.int_arg(self, 0) as usize;
                if let Some(v) = self.ctx.field().facility.signals.get_mut(n) {
                    *v = true;
                }
                true
            }
            cmd::VALUE => {
                let values = self.ctx.field().facility.values;
                let n = work.int_arg(self, 0).clamp(0, values.len() as i32 - 1);
                work.set_return(values[n as usize]);
                true
            }
            cmd::VALIDATE_NEXT => {
                let on = work.int_arg(self, 0) != 0;
                if handle >= 0 {
                    self.messages(|m, _| m.validate_next(handle, on));
                }
                true
            }
            cmd::FACILITY_WINDOW => {
                let kind = work.int_arg(self, 0);
                if handle >= 0 {
                    self.messages(|m, _| m.window_type_command(handle, kind, 0));
                }
                true
            }
            cmd::ENTER_DOOR => {
                field::enter_door(self.ctx, self.s, self.me);
                true
            }
            // Files are read when they are needed.
            cmd::PRELOAD_DOOR => true,
            cmd::OPEN_DOOR => {
                field::open_door(self.ctx, self.me);
                true
            }
            cmd::DOOR_TIME => {
                let ticks = field::door_time(self.ctx);
                work.set_return(ticks);
                true
            }
            cmd::LOAD_PICTURE => {
                let path = String::from_utf8_lossy(work.str_arg(0)).trim_end_matches('\0').to_string();
                let picture = picture::load(self.ctx, self.s, self.me, &path);
                work.set_return(picture);
                true
            }
            cmd::SHOW_PICTURE | cmd::HIDE_PICTURE => {
                let picture = work.int_arg(self, 0);
                picture::show(self.ctx, self.s, picture, index == cmd::SHOW_PICTURE);
                true
            }
            cmd::REMOVE_PICTURE => {
                let picture = work.int_arg(self, 0);
                picture::remove(self.ctx, self.s, picture);
                true
            }
            // Picture, then the sizes of the original's screen (their pictures always take their own size).
            cmd::PICTURE_SIZE => true,
            cmd::PICTURE_POS => {
                let p = work.int_arg(self, 0);
                let v = [1, 2, 3, 4, 5].map(|n| work.int_arg(self, n));
                picture::set_pos(self.s, p, [v[0], v[1]], [v[2], v[3]], v[4]);
                true
            }
            cmd::PICTURE_ALPHA | cmd::PICTURE_ZOOM => {
                let p = work.int_arg(self, 0);
                let v = [1, 2, 3].map(|n| work.int_arg(self, n));
                if index == cmd::PICTURE_ALPHA {
                    picture::set_alpha(self.s, p, v[0], v[1], v[2]);
                } else {
                    picture::set_zoom(self.s, p, v[0], v[1], v[2]);
                }
                true
            }
            cmd::PICTURE_PRIORITY => {
                let (p, priority) = (work.int_arg(self, 0), work.int_arg(self, 1));
                picture::set_priority(self.s, p, priority);
                true
            }
            // Its draw order and the swapping of two pictures have no effect in the original.
            cmd::PICTURE_ORDER | cmd::PICTURE_SWAP => true,
            cmd::PICTURE_CHANGING => {
                let (p, what) = (work.int_arg(self, 0), work.int_arg(self, 1));
                let changing = picture::changing(self.s, p, what);
                work.set_return(i32::from(changing));
                true
            }
            // A picture of the event's pack: the original finds it but starts none.
            cmd::PACK_PICTURE => {
                let (event, id) = (work.int_arg(self, 0), work.int_arg(self, 1));
                if scene::pack_has(self.ctx, event, id) {
                    work.set_return(0);
                }
                true
            }
            cmd::LOWER_MUSIC | cmd::RAISE_MUSIC => {
                let (sounds, _) = self.ctx.sounds();
                sounds.set_music_quiet(index == cmd::LOWER_MUSIC);
                true
            }
            cmd::RANDOM => {
                let limit = work.int_arg(self, 0);
                let n = self.ctx.random(limit as u32) as i32 + 1;
                work.set_return(n);
                true
            }
            cmd::LOOK_NEXT => {
                let (line, answer) = (work.int_arg(self, 0), work.int_arg(self, 1));
                let next = field::look_next(self.ctx, line, answer);
                work.set_return(next);
                true
            }
            cmd::LOOK_LINE => {
                let (line, column) = (work.int_arg(self, 0), work.int_arg(self, 1));
                let v = field::look_line(self.ctx, line, column);
                work.set_return(v);
                true
            }
            cmd::LOOK_PROMPT => {
                let prompt = field::look_prompt(self.ctx);
                work.set_return(prompt);
                true
            }
            cmd::LOOK_DOOR => {
                field::look_door(self.ctx, self.s);
                true
            }
            cmd::DOOR_EFFECT => {
                let effect = field::door_effect(self.ctx);
                work.set_return(effect);
                true
            }
            cmd::DOOR_CAMERA => {
                field::door_camera(self.ctx, self.me);
                true
            }
            cmd::RESET_CAMERA => {
                self.ctx.field().talk.person_camera = None;
                field::reset_camera(self.ctx);
                true
            }
            cmd::PERSON_CAMERA => {
                let name = String::from_utf8_lossy(work.str_arg(0)).trim_end_matches('\0').to_string();
                self.ctx.field().talk.person_camera = Some(name);
                true
            }
            cmd::EVERYONE_TALKS => {
                let on = work.int_arg(self, 0) != 0;
                self.ctx.field().talk.forced = on;
                true
            }
            cmd::PLACE_TITLE => {
                let (place, wait) = (work.int_arg(self, 0), work.int_arg(self, 1));
                field::start_title(self.ctx, self.s, place, wait);
                true
            }
            // The title starts with the wait given before; this one does nothing more.
            cmd::PLACE_TITLE_NOW => true,
            cmd::PLAYER => {
                let id = self.ctx.scene().player.unwrap_or(-1);
                work.set_return(id);
                true
            }
            cmd::WALK => {
                let i = [0, 1, 2, 3, 4].map(|n| work.int_arg(self, n));
                self.ctx.scene().walk(i[0], i[1], i[2], i[3], i[4]);
                true
            }
            cmd::WAIT_UNIT => {
                let unit = work.int_arg(self, 0);
                self.ctx.scene().unit_rests(unit)
            }
            cmd::PAD_OFF | cmd::PAD_ON => {
                field::script_control(self.ctx, index == cmd::PAD_ON);
                true
            }
            cmd::ENCOUNTERS_OFF | cmd::ENCOUNTERS_ON => {
                self.ctx.field().encounters = index == cmd::ENCOUNTERS_ON;
                true
            }
            cmd::ENCOUNTER_PACK => {
                self.ctx.field().encounter_pack = work.int_arg(self, 0);
                true
            }
            cmd::PANELS => {
                let mode = work.int_arg(self, 0);
                field::set_panels(self.ctx, mode);
                true
            }
            // Files are read when they are needed.
            cmd::PRELOAD_AREA => true,
            // Memory is the port's own business.
            cmd::FREE_MEMORY => true,
            cmd::PARTY_DAMAGE => {
                let mode = work.int_arg(self, 0);
                let difficulty = self.ctx.config_value(CONFIG_DIFFICULTY);
                party::party_damage(self.ctx.global(), mode, difficulty);
                true
            }
            cmd::ADD_DEMON => {
                let a = [0, 1, 2].map(|n| work.int_arg(self, n));
                party::add_demon_command(self.ctx.global(), a[0], a[1], a[2]);
                true
            }
            cmd::UNIQUE_LEAVES => {
                let unique = work.int_arg(self, 0);
                party::unique_leaves(self.ctx.global(), unique);
                true
            }
            cmd::UNIQUE_IN_STOCK => {
                let unique = work.int_arg(self, 0);
                let found = party::find_unique(self.ctx.global(), unique).is_some();
                work.set_return(i32::from(found));
                true
            }
            cmd::UNIQUE_DISMISSABLE | cmd::UNIQUE_KEPT => {
                let unique = work.int_arg(self, 0);
                party::keep_unique(self.ctx.global(), unique, index == cmd::UNIQUE_KEPT);
                true
            }
            cmd::UNIQUE_DEMON => {
                let unique = work.int_arg(self, 0);
                let id = party::unique_id(self.ctx.global(), unique);
                work.set_return(id);
                true
            }
            cmd::MOTION_SOUND_STOP => {
                let (n, sub) = (work.int_arg(self, 0), work.int_arg(self, 1));
                field::stop_motion_sound(self.ctx, n, sub);
                true
            }
            cmd::ADD_MACCA => {
                let n = work.int_arg(self, 0);
                self.ctx.global().add_macca(n);
                true
            }
            cmd::SPELL_ENDED => {
                let n = work.int_arg(self, 0);
                let ended = field::spell_ended(self.ctx, n);
                work.set_return(i32::from(ended));
                true
            }
            cmd::PROMPT_ANYWHERE => {
                let message = work.int_arg(self, 0);
                let confirmed = field::prompt_anywhere(self.ctx, message);
                work.set_return(i32::from(confirmed));
                true
            }
            cmd::MARK_FRAMES | cmd::UNMARK_FRAMES => true,
            cmd::LADDER => {
                let what = work.int_arg(self, 0);
                let v = field::ladder(self.ctx, what);
                work.set_return(v);
                true
            }
            cmd::UNIT_SCALE => {
                let unit = work.int_arg(self, 0);
                let scale: [f32; 3] = self.floats(work, 1);
                self.ctx.scene().set_unit_scale(unit, scale);
                true
            }
            cmd::FIELD_MUSIC => {
                let id = work.int_arg(self, 0);
                field::play_field_music(self.ctx, id);
                true
            }
            // Sound and its second number (the first command has none).
            cmd::MOTION_SOUND | cmd::MOTION_SOUND_2 => {
                let n = work.int_arg(self, 0);
                let sub = if index == cmd::MOTION_SOUND_2 { work.int_arg(self, 1) } else { 0 };
                field::motion_sound(self.ctx, n, sub);
                if index == cmd::MOTION_SOUND {
                    field::after_motion_sound(self.ctx, n);
                }
                true
            }
            cmd::MOON_PHASE => {
                let phase = self.ctx.global().moon.phase();
                work.set_return(phase);
                true
            }
            cmd::MOON_AGE => {
                let age = self.ctx.global().moon.age;
                work.set_return(age);
                true
            }
            cmd::MOON_START | cmd::MOON_STOP => {
                let m = &mut self.ctx.global().moon;
                if index == cmd::MOON_START {
                    m.state |= MOON_MOVES;
                } else {
                    m.state &= !MOON_MOVES;
                }
                true
            }
            cmd::MOON_SET_AGE => {
                let age = work.int_arg(self, 0);
                self.ctx.global().moon.set_age(age);
                true
            }
            cmd::FIELD_SKY => {
                let (sky, ticks) = (work.int_arg(self, 0), work.int_arg(self, 1));
                field::set_sky(self.ctx, sky, ticks);
                true
            }
            // Field, area (0: the current ones), a model's name (none: every block) and, for models, a speed.
            cmd::MODEL_ON
            | cmd::MODEL_OFF
            | cmd::ANIMATION_ON
            | cmd::ANIMATION_OFF
            | cmd::COLLISION_ON
            | cmd::COLLISION_OFF
            | cmd::PEOPLE_ON
            | cmd::PEOPLE_OFF => {
                use crate::blocks::Kind;
                let (kind, off) = match index {
                    cmd::MODEL_ON | cmd::MODEL_OFF => (Kind::ModelOff, index == cmd::MODEL_OFF),
                    cmd::ANIMATION_ON | cmd::ANIMATION_OFF => {
                        (Kind::AnimationOff, index == cmd::ANIMATION_OFF)
                    }
                    cmd::COLLISION_ON | cmd::COLLISION_OFF => {
                        (Kind::CollisionOff, index == cmd::COLLISION_OFF)
                    }
                    _ => (Kind::PersonOff, index == cmd::PEOPLE_OFF),
                };
                let place = self.block_place(work);
                let name = String::from_utf8_lossy(work.str_arg(2)).trim_end_matches('\0').to_string();
                let current = self.ctx.field().field;
                let blocks = if name.is_empty() {
                    0..blocks::BLOCKS
                } else {
                    let b = blocks::block_of(&name);
                    b..b + 1
                };
                // Without a name the block left for what follows is one past the last.
                let block = if name.is_empty() { blocks::BLOCKS } else { blocks.start };
                for b in blocks {
                    self.ctx.global().blocks.set(current, place, kind, b, off);
                }
                let here = place == (current, self.ctx.field().area);
                match kind {
                    Kind::ModelOff if here => {
                        let modes = if off { field::HIDE_MODES } else { field::SHOW_MODES };
                        let speed = work.int_arg(self, 3);
                        if let Some(&mode) = usize::try_from(speed).ok().and_then(|s| modes.get(s)) {
                            field::set_block_mode(self.ctx, block, mode);
                        }
                    }
                    Kind::AnimationOff if here => {
                        let speed = work.int_arg(self, 3);
                        field::run_model(self.ctx, &name, off, speed);
                    }
                    Kind::CollisionOff if here => field::refresh_walls(self.ctx),
                    Kind::PersonOff if here => field::refresh_people(self.ctx),
                    _ => {}
                }
                true
            }
            // Field, area (0: the current ones), effect group (0: none).
            cmd::EFFECTS_ON | cmd::EFFECTS_OFF | cmd::EFFECT_ANIMATION_ON | cmd::EFFECT_ANIMATION_OFF => {
                use crate::blocks::Kind;
                let place = self.block_place(work);
                let group = work.int_arg(self, 2);
                if group != 0 {
                    let kind = match index {
                        cmd::EFFECTS_ON | cmd::EFFECTS_OFF => Kind::EffectOff,
                        _ => Kind::EffectAnimationOff,
                    };
                    let off = matches!(index, cmd::EFFECTS_OFF | cmd::EFFECT_ANIMATION_OFF);
                    let current = self.ctx.field().field;
                    self.ctx.global().blocks.set(current, place, kind, group, off);
                }
                true
            }
            // Field, area, effect group (0: none), animation number.
            cmd::EFFECT_ANIMATION => {
                let place = self.block_place(work);
                let group = work.int_arg(self, 2);
                if group != 0 {
                    let n = work.int_arg(self, 3);
                    let current = self.ctx.field().field;
                    self.ctx.global().blocks.set_effect_animation(current, place, group, n);
                }
                true
            }
            // Field, area, block (0: all), whether the block's model is left at its path's end.
            cmd::PATH_END => {
                let place = self.block_place(work);
                let (block, at_end) = (work.int_arg(self, 2), work.int_arg(self, 3) != 0);
                let current = self.ctx.field().field;
                let blocks = if block == 0 { 0..blocks::BLOCKS } else { block..block + 1 };
                for b in blocks {
                    self.ctx.global().blocks.set(current, place, crate::blocks::Kind::AtPathEnd, b, at_end);
                }
                true
            }
            // What the box whose script this is holds: 0 kind, 1 item, 2 count, 3 trap, 4 number (others: nothing).
            cmd::TREASURE => {
                let what = work.int_arg(self, 0);
                match self.ctx.field().treasure_of(self.me).map(|n| (n, self.ctx.item_box(n))) {
                    Some((_, Some(b))) => {
                        if let Some(v) = b.field(what) {
                            work.set_return(v);
                        }
                    }
                    Some((n, None)) => log::warn!("treasure {n}: no such box"),
                    None => log::warn!("a treasure command outside a box's script"),
                }
                true
            }
            cmd::TAKE_TREASURE => {
                match self.ctx.field().treasure_of(self.me) {
                    Some(n) => {
                        self.ctx.global().take_treasure(n);
                        crate::treasure::open(self.ctx.field(), n);
                    }
                    None => log::warn!("a treasure command outside a box's script"),
                }
                true
            }
            cmd::TREASURE_TAKEN => {
                let taken = match self.ctx.field().treasure_of(self.me) {
                    Some(n) => self.ctx.global().treasure_taken(n),
                    None => {
                        log::warn!("a treasure command outside a box's script");
                        false
                    }
                };
                work.set_return(i32::from(taken));
                true
            }
            cmd::TREASURE_CHANCE => {
                let mut rng = self.ctx.scene().random;
                let holds = crate::treasure::holds_something(self.ctx.global(), &mut rng);
                self.ctx.scene().random = rng;
                work.set_return(i32::from(holds));
                true
            }
            // 0: the demon that found treasure; else the item it found.
            cmd::DEMON_SEARCH => {
                let n = if work.int_arg(self, 0) == 0 {
                    self.ctx.field().search.finder
                } else {
                    let mut rng = self.ctx.scene().random;
                    let item = demon_search::found_item(self.ctx.global(), &mut rng);
                    self.ctx.scene().random = rng;
                    item
                };
                work.set_return(n);
                true
            }
            cmd::FIELD_SOUND | cmd::FIELD_SOUND_STOP => {
                let n = work.int_arg(self, 0);
                field::sound(self.ctx, n, index == cmd::FIELD_SOUND);
                true
            }
            cmd::CALL_AREA => {
                let area = work.int_arg(self, 0);
                let point = String::from_utf8_lossy(work.str_arg(1)).trim_end_matches('\0').to_string();
                field::call_area(self.ctx, self.s, area, point);
                self.end_scripts();
                true
            }
            cmd::FLAG_CLEAR => {
                let n = work.int_arg(self, 0);
                self.ctx.global().clear_flag(n);
                true
            }
            cmd::PLAY_MUSIC_NUMBER => {
                let n = work.int_arg(self, 0);
                let (sounds, backend) = self.ctx.sounds();
                if n == FADED_IN_MUSIC {
                    sounds.fade_in_music_number(backend, n, MUSIC_FADE_IN);
                } else {
                    sounds.play_music(backend, n);
                }
                true
            }
            cmd::STOP_MUSIC => {
                let (sounds, backend) = self.ctx.sounds();
                sounds.stop_music_number(backend, -1);
                true
            }
            cmd::LOAD_CUT => {
                let (event, n) = (work.int_arg(self, 0), work.int_arg(self, 1));
                let id = cut::load(self.ctx, self.s, self.me, event, n);
                work.set_return(id);
                true
            }
            cmd::PLAY_CUT => {
                let (n, event) = (work.int_arg(self, 1), work.int_arg(self, 0));
                let id = cut::load(self.ctx, self.s, self.me, event, n);
                cut::start(self.s, id);
                work.set_return(id);
                true
            }
            // The original keeps another picture for the distortion here, which it never draws with.
            cmd::DISTORTION_PICTURE | cmd::DISTORTION_OWN_PICTURE => true,
            cmd::RUN_CUT => {
                let id = work.int_arg(self, 0);
                cut::start(self.s, id);
                work.set_return(id);
                true
            }
            cmd::PLAY_MOVIE => {
                let id = work.int_arg(self, 0);
                movie::play(self.ctx, self.s, id) == 1
            }
            cmd::STOP_MOVIE => {
                movie::stop(self.ctx, self.s);
                true
            }
            cmd::MOVIE_PLAYS => {
                let ended = movie::check_end(self.ctx);
                work.set_return(i32::from(ended == 0));
                true
            }
            // The movie is playing already once the command that starts it is done.
            cmd::WAIT_MOVIE => true,
            cmd::WAIT_GROUP => {
                let (unit, group) = (work.int_arg(self, 0), work.int_arg(self, 1));
                let (scene, view) = self.ctx.scene_view();
                scene.group_rests(unit, group, view)
            }
            cmd::STOP_EFFECT => {
                let (event, n) = (work.int_arg(self, 0), work.int_arg(self, 1));
                if let Some(n) = sound::event_sound(event, n) {
                    let (sounds, backend) = self.ctx.sounds();
                    sounds.stop_effects(backend, n);
                }
                true
            }
            cmd::START_CHOICE => {
                let n = work.int_arg(self, 0);
                if handle >= 0 {
                    self.messages(|m, _| m.start_choice_at(handle, n));
                }
                true
            }
            cmd::SET_VARIABLE => {
                let i = [0, 1, 2].map(|n| work.int_arg(self, n));
                let text = field::variable_text(self.ctx, i[2], i[1]);
                if let Some(text) = text.filter(|_| handle >= 0) {
                    self.messages(|m, _| m.set_variable(handle, i[0], text));
                }
                true
            }
            cmd::WAIT_CAMERA_PATH | cmd::WAIT_PART => {
                let id = work.int_arg(self, 0);
                self.ctx.scene().path_ended(id)
            }
            cmd::CALL_NEXT => {
                let (field, event) = (work.int_arg(self, 1), work.int_arg(self, 2));
                self.ctx.field().next = (field, event);
                true
            }
            cmd::PLAY_PUZZLE => {
                let level = work.int_arg(self, 0);
                field::call_puzzle(self.ctx, self.s, level);
                self.end_scripts();
                true
            }
            cmd::CALL_EVENT => {
                let event = work.int_arg(self, 0);
                field::call_event(self.s, event);
                self.end_scripts();
                true
            }
            cmd::CALL_FIELD => {
                let (field, area) = (work.int_arg(self, 0), work.int_arg(self, 1));
                let point = String::from_utf8_lossy(work.str_arg(2)).trim_end_matches('\0').to_string();
                field::call_field(self.ctx, self.s, field, area, point);
                self.end_scripts();
                true
            }
            cmd::FALL => {
                let area = work.int_arg(self, 0);
                let point = String::from_utf8_lossy(work.str_arg(1)).trim_end_matches('\0').to_string();
                field::fall(self.ctx, self.s, area, point);
                self.end_scripts();
                true
            }
            cmd::FELL => {
                let v = field::fell(self.ctx);
                work.set_return(i32::from(v));
                true
            }
            cmd::DIGGERS => {
                let count = party::digger_count(self.ctx.global());
                self.ctx.field().digger = (0, count);
                true
            }
            cmd::DIGGER => {
                let (n, count) = self.ctx.field().digger;
                let id = party::digger(self.ctx.global(), n, count);
                work.set_return(i32::from(id));
                true
            }
            cmd::NEXT_DIGGER => {
                let (n, count) = &mut self.ctx.field().digger;
                *n = if *n + 1 >= *count { 0 } else { *n + 1 };
                true
            }
            cmd::SEND_DIGGER => {
                let (n, _) = self.ctx.field().digger;
                party::send_digger(self.ctx.global(), n);
                true
            }
            cmd::ENDING_SAVE => {
                sequence::call(self.s, load_game::SEQUENCE_ENDING, None, 0, false);
                true
            }
            cmd::FIX_CAMERA => {
                let id = work.int_arg(self, 0);
                field::fix_camera(self.ctx, id);
                true
            }
            cmd::LIFT_ENTRY => {
                let n = work.int_arg(self, 0);
                let v = field::lift_entry(self.ctx, n);
                work.set_return(v);
                true
            }
            cmd::LEAVE_LIFT => {
                let floor = work.int_arg(self, 0);
                field::leave_lift(self.ctx, self.s, floor);
                true
            }
            cmd::RIDE_LIFT => {
                let (from, to) = (work.int_arg(self, 0), work.int_arg(self, 1));
                field::ride_lift(self.ctx, from, to);
                true
            }
            cmd::END_RIDE => {
                field::end_ride(self.ctx);
                true
            }
            cmd::RIDE_ENDED => {
                let v = field::ride_ended(self.ctx);
                work.set_return(v);
                true
            }
            cmd::LEAVE_BY => {
                let n = work.int_arg(self, 0);
                field::leave_by(self.ctx, self.s, n);
                true
            }
            cmd::FIELD_MUSIC_STOP | cmd::FIELD_MUSIC_FADE => {
                field::end_music(self.ctx, index == cmd::FIELD_MUSIC_FADE);
                true
            }
            cmd::END_PROCESS => {
                let unique = work.int_arg(self, 0);
                if let Some(p) = self.s.find_by_unique_id(unique) {
                    self.s.kill(self.ctx, p, 0);
                }
                true
            }
            cmd::BUTTON_PRESSED => {
                let button = work.int_arg(self, 0).max(0) as u32;
                let on = self.ctx.name_pad(button, 0, Check::Trigger);
                work.set_return(i32::from(on));
                true
            }
            cmd::PLAY_SOUND => {
                let n = work.int_arg(self, 0);
                let (sounds, backend) = self.ctx.sounds();
                sounds.play_effect(backend, n);
                true
            }
            cmd::CREDITS => {
                sequence::call(self.s, crate::credits::SEQUENCE, None, 0, false);
                true
            }
            cmd::BATTLE | cmd::BATTLE_THEN_EVENT | cmd::BATTLE_IN_FIELD => {
                let encounter = work.int_arg(self, 0);
                let event = if index == cmd::BATTLE_THEN_EVENT { work.int_arg(self, 1) } else { 0 };
                field::script_battle(self.ctx, self.s, encounter, event, index == cmd::BATTLE_IN_FIELD);
                self.end_scripts();
                true
            }
            cmd::PATH_SHARE | cmd::PATH_BACK => {
                let object = work.int_arg(self, 0);
                let (name, at_end) = if index == cmd::PATH_SHARE {
                    let share = work.float_arg(self, 1);
                    (self.ctx.scene().place_on_path(object, share), share > 0.5)
                } else {
                    let back = work.int_arg(self, 1) != 0;
                    (self.ctx.scene().turn_path(object, back), !back)
                };
                self.keep_path_end(name, at_end);
                true
            }
            cmd::HEAL_PARTY | cmd::HEAL_PARTY_SILENT => {
                params::heal_party(self.ctx.global());
                if index == cmd::HEAL_PARTY {
                    let (sounds, backend) = self.ctx.sounds();
                    sounds.play_effect(backend, HEAL_SOUND);
                }
                true
            }
            cmd::ADD_BELIEF
            | cmd::WIDEN_STOCK
            | cmd::CHANGE_MACCA
            | cmd::RAISE_STAT
            | cmd::BECOME_LIKE
            | cmd::STRIKE_DOWN
            | cmd::KEEP_PUZZLE => {
                let n = work.int_arg(self, 0);
                let two = !matches!(index, cmd::WIDEN_STOCK | cmd::CHANGE_MACCA | cmd::STRIKE_DOWN);
                let m = if two { work.int_arg(self, 1) } else { 0 };
                let at = usize::try_from(n).unwrap_or(usize::MAX);
                let g = self.ctx.global();
                match index {
                    cmd::ADD_BELIEF => params::add_belief(g, at, m),
                    cmd::WIDEN_STOCK => params::widen_stock(g, n),
                    cmd::CHANGE_MACCA => params::change_macca(g, n),
                    cmd::RAISE_STAT => params::raise_hero_stat(g, at, m),
                    cmd::BECOME_LIKE => params::become_like(g, n, m),
                    cmd::STRIKE_DOWN => params::strike_down(g, n),
                    _ => {
                        if let Some(p) = g.puzzle.get_mut(at) {
                            *p = m;
                        }
                    }
                }
                true
            }
            cmd::HAS_MACCA | cmd::BELIEF | cmd::HERO_STAT | cmd::HAS_DEMON | cmd::IS_FIRST_UNIQUE => {
                let n = work.int_arg(self, 0);
                let at = usize::try_from(n).unwrap_or(usize::MAX);
                let g = self.ctx.global();
                work.set_return(match index {
                    cmd::HAS_MACCA => i32::from(n <= g.macca),
                    cmd::BELIEF => g.talks.beliefs.get(at).map_or(0, |&b| b.into()),
                    cmd::HERO_STAT => params::hero_stat(g, at),
                    cmd::HAS_DEMON => i32::from(crate::party::find_demon(g, n).is_some()),
                    _ => i32::from(params::first_unique(g, Some(n)) != 0),
                });
                true
            }
            cmd::PUZZLE => {
                let n = work.int_arg(self, 0);
                let kept = usize::try_from(n).ok().and_then(|n| self.ctx.global().puzzle.get(n).copied());
                if let Some(v) = kept {
                    work.set_return(v);
                }
                true
            }
            cmd::DEMON_STAT => {
                let (id, i) = (work.int_arg(self, 0), work.int_arg(self, 1));
                let v = params::demon_stat(self.ctx.global(), id, usize::try_from(i).unwrap_or(usize::MAX));
                work.set_return(v);
                true
            }
            cmd::STOCK_FULL | cmd::HERO_LEVEL | cmd::LEANING | cmd::FIRST_UNIQUE => {
                let g = self.ctx.global();
                work.set_return(match index {
                    cmd::STOCK_FULL => i32::from(params::stock_full(g)),
                    cmd::HERO_LEVEL => g.party.first().map_or(0, |u| u.level.into()),
                    cmd::LEANING => params::leaning(g),
                    _ => params::first_unique(g, None),
                });
                true
            }
            cmd::BUTTON_HELD => {
                let button = work.int_arg(self, 0).max(0) as u32;
                let on = self.ctx.name_pad(button, 0, Check::Press);
                work.set_return(i32::from(on));
                true
            }
            cmd::TO_TITLE => {
                sequence::call(self.s, crate::title::SEQUENCE, None, 0, false);
                true
            }
            // Controllers' rumbling is not ported.
            cmd::RUMBLE => true,
            // Field (0: this one), area (0: this one), block (0: none).
            cmd::MAP_SEEN | cmd::MAP_UNSEEN => {
                let [field, area, block] = [0, 1, 2].map(|n| work.int_arg(self, n));
                let f = self.ctx.field();
                let field = if field == 0 { f.field } else { field };
                let area = if area == 0 { f.area } else { area };
                if block != 0 {
                    self.ctx.global().automap.set(field, area, block, index == cmd::MAP_SEEN);
                }
                true
            }
            _ if self.scene_command(index, work) => true,
            _ => {
                if self.ctx.unported_commands().insert(index) {
                    log::warn!("script command {index} is not ported yet (skipped)");
                }
                true
            }
        }
    }
}
