//! The battle once both sides stand: its phases (press turns counted, a unit's action, end checks, the side's turn
//! ending), each action's steps (choosing, getting ready, striking, waiting out what it set off), the timed effects
//! actions leave behind (life taken, icons used up, units falling and leaving), and the way out (won or escaped).
//!
//! Ported: the attack, pass and escape of the player's units, enemies choosing by their tables and calling others, attacks, enemies' skills,
//! statuses (panicking and charmed units acting on their own), falling,
//! the camera's shot changes as far as they move units, winning and escaping. The battle holds with a log line where
//! it needs what is not ported yet (other skills and actions, some statuses, events at a fall, game over).

pub mod calling;
pub mod changing;
mod copies;
pub mod merging;
pub mod parts;
pub use copies::hides_shadow;

use std::rc::Rc;

use crate::battle_ai::{self, Choice, Place, Situation};
use crate::battle_events::{self, FallScene};
use crate::battle_menu::{self, Menu, Pad, Targets};
use crate::battle_panel::{
    self, About, Banner, Icons, Label, Rising, WORD_BLOCK, WORD_CRITICAL, WORD_MISS, WORD_WEAK,
};
use crate::battle_rewards::{Rewards, Terms};
use crate::battle_rule_tables::{DEMON_RULES, SPECIAL_VALUES};
use crate::battle_rules::{self, Fighter, Hit, Strike, Taker};
use crate::battle_script::{self, Running};
use crate::battle_shots::{self, Body, Shots};
use crate::battle_skill_looks::{
    HERO_ITEM_MOTION, HERO_SKILL_MOTIONS, HERO_SUMMON_MOTION, MOTION_KINDS, SKILL_LOOKS, SKILL_MOTIONS,
};
use crate::battle_talk::{self, Ask, Talk, Why};
use crate::battle_turns::{Outcome, Press, Waiting, order};
use crate::devil_ai_tables::{DEVIL_AI, ENEMY_FORMATS};
use crate::effect_files::CutTimes;
use crate::encounter_tables::{ENCOUNTERS, PACKS};
use crate::global::LastCommand;
use crate::global::Unit;
use crate::item_tables::ITEMS;
use crate::party;
use crate::rng::Rng;
use crate::script::Script;
use crate::unit_sounds;
use crate::unit_visuals::Visual;

/// Places: the player's side (0 to 3) and the enemies' (4 to 13) of 16.
pub const PLACES: usize = 16;
/// The first of the enemies' places.
pub const FIRST_ENEMY: usize = 4;
const PLAYER: std::ops::Range<usize> = 0..4;
const ENEMY: std::ops::Range<usize> = 4..14;
/// The order list's length.
const ORDER: usize = 12;

/// Place bits: in the battle, the enemies' side, not counted, returned, falling (and fallen).
const IN: u32 = 1;
const ENEMY_SIDE: u32 = 2;
const UNCOUNTED: u32 = 4;
const RETURNED: u32 = 8;
const FALLING: u32 = 0x30;
/// Form bits: used, shown, moved up to a target, hit-free (cleared as a hit lands).
const F_USED: u32 = 1;
const F_SHOWN: u32 = 0x40;
const F_MOVED: u32 = 0x10;
const F_HIT: u32 = 0x2000;
const F_STAY: u32 = 0x4000;
const F_MODEL: u32 = 2;
const F_PLAYER_SIDE: u32 = 0x100;
const F_ENEMY_SIDE: u32 = 0x200;
/// Unit bits: the hero; a demon that acts twice (its table flag).
pub const HERO: u32 = 4;
const TWICE: u32 = 0x10;
/// Statuses (low twelve bits): those that keep a unit from acting, from leaving and poison.
const STATUS: u16 = 0xFFF;
const NO_ACTION: [u16; 6] = [1, 2, 4, 0x10, 0x80, 0x400];
const NO_ESCAPE: [u16; 6] = [1, 2, 4, 0x10, 0x100, 0x400];
const SHOCK: u16 = 1;
const FREEZE: u16 = 2;
const SLEEP: u16 = 4;
const PANIC: u16 = 8;
const CHARM: u16 = 0x80;
/// The status bit of a curse.
const CURSED: u16 = 0x8000;
/// Stats by number.
const AGILITY: usize = 4;
const LUCK: usize = 5;
const BIND: u16 = 0x10;
const POISON: u16 = 0x40;
const DEAD: u16 = 0x800;
/// The statuses skills may put on a unit: shock, freeze, sleep, panic, bind, mute, poison, charm, paralysis, being a
/// fly, stone and death.
const ILL_PORTED: u16 = 0xFFF;
/// The melodies, and what a skill may do besides damage.
const MELODIES: [usize; 2] = [battle_rules::HOLY_MELODY, battle_rules::EVIL_MELODY];
/// Those that only do that.
const NO_BLOW: [u8; 3] = [RETREAT, AURORA, PHASE_SHIFT];
const PROGRAMS: [u8; 6] = [0, MORE_ICONS, ON_SLEEPERS, RETREAT, AURORA, PHASE_SHIFT];
/// Those a unit waits in another motion under, and those it stands still under.
const ILL_WAIT: u16 = 0x1EC;
const ILL_STILL: [u16; 4] = [SHOCK, FREEZE, BIND, 0x400];
/// A turn lost to a status: how long it takes; when shock and freeze end in it; when a sleeper's rest heals it, and
/// the share (of the most life and magic); the ticks a side's statuses end within.
const ILL_TICKS: i32 = 30;
const ILL_END_AT: i32 = 5;
const REST_AT: i32 = 10;
const REST_SHARE: u16 = 8;
const WEAR_OFF_WITHIN: u32 = 7;
/// Poison's share of the most life after an action, and how long it shows.
const POISON_SHARE: u16 = 8;

/// Battle state bits: enemies act, back attack, enemies struck first, no icons used by effects, the order kept.
const ENEMY_TURN: u32 = battle_ai::ENEMY_TURN;
pub const BACK_ATTACK: u32 = battle_ai::BACK_ATTACK;
const FIRST_STRIKE: u32 = battle_ai::FIRST_STRIKE;
const KEEP_ICONS: u32 = 0x10000;
const KEEP_ORDER: u32 = 0x40000;
/// The battle state bit that blocks leaving.
const NO_LEAVE: u32 = 1;

/// Counters: the AI's action counts (all actions, press-turn actions), being aimed at, the turn's repel guards.
const ALL_ACTIONS: usize = 0x11;
const PRESS_ACTIONS: usize = 0x12;
const AIMED_AT: usize = 0x10;
const REPEL_MAGIC: usize = 0xD;
const REPEL_PHYSICAL: usize = 0xE;
const COUNT_MOST: i16 = 0x7F;

/// How a battle ends: won, the hero fell, escaped, every unit unable, a chain battle.
pub const WON: u8 = 1;
pub const HERO_FELL: u8 = 2;
pub const ESCAPED: u8 = 3;
pub const ALL_UNABLE: u8 = 6;
/// Nobody is left after a talk.
const TALKED_AWAY: u8 = 9;
const CHAIN: u8 = 5;

/// Action steps.
const NON: u8 = 0;
const COMM: u8 = 1;
const AI: u8 = 2;
const AISCR: u8 = 3;
const TARSEL: u8 = 5;
const READY: u8 = 7;
/// A unit out of its mind, before it acts.
const OUT_OF_MIND: u8 = 11;
const SKILL: u8 = 8;
const WAIT: u8 = 12;
const ESCAPE: u8 = 13;
const LEAVE: u8 = 14;
const CHECK1: u8 = 18;
const CHECK3: u8 = 20;
/// The script of an enemy that fell, and the kind of action that runs it.
const FALL_SCRIPT: u8 = 19;
/// The step of an enemy that ends its side's turn instead of acting.
const GIVE_UP: u8 = NEGO_RESULT;
/// How the battle stands while a fall leads to its scene.
const SCENE_NEXT: u8 = 7;
const KIND_FALL: u8 = 5;
/// A blow struck back at an attacker, the skills that let a unit do so (the strongest first), and the blows.
const KIND_COUNTER: u8 = 4;
const COUNTERS: [(i32, usize); 3] = [(0x133, 0xA6), (0x132, 0xA5), (0x131, 0xA4)];
/// Skills that take on the user's own attack: its hits, their gap and its attribute.
const BY_ATTACK: std::ops::RangeInclusive<usize> = 0xA4..=0xA7;
/// The first of the skills with a special value.
const SPECIAL_SKILLS: usize = 0x120;
/// Statuses that keep a unit from striking back.
const NO_COUNTER: [u16; 7] = [1, 2, 4, 0x10, 0x80, 0x100, 0x400];
/// The hero falls: his motion, and the ticks until the screen goes white and until the end. Every unit turned to stone:
/// the ticks of the view of the party, the white screen and the end.
const HERO_FALLS: i32 = 0x17;
const HERO_WHITE_AT: u32 = 0x32;
const HERO_ENDS_AT: u32 = 0x50;
const STONE_VIEW_AT: u32 = 10;
const STONE_MESSAGE_AT: u32 = 0x1E;
const STONE_WHITE_AT: u32 = 0x46;
const STONE_ENDS_AT: u32 = 100;
const END_WHITE: u16 = 0x1E;
const ATO: u8 = 21;
const END: u8 = 22;
/// The last step before which the next action waits to get ready.
const READY_AFTER: u8 = 0x12;

/// Commands: attack, skill, escape, pass.
const C_ATTACK: i32 = 0;
const C_SKILL: i32 = 1;
const C_ITEM: i32 = 5;
/// The item that works as one of six skills, drawn anew each action.
const CHANCE_ITEM: i32 = 1;
const CHANCE_SKILLS: [u16; 6] = [0xED, 0xEE, 0xEF, 0xF0, 0xF6, 0xF8];
/// Item flag: it is used up.
const USED_UP: u8 = 4;
const C_ESCAPE: i32 = 2;
const C_PASS: i32 = 3;
const C_TALK: i32 = 4;
const C_SUMMON: i32 = 6;
const C_LEAVE: i32 = 7;
/// The skill a demon of the stock is called with.
const CALL_A_DEMON: i32 = 0xFF;
/// The banner's words for the player's calling a demon and sending one away.
const NAME_SUMMON: u8 = 3;
const NAME_DISMISS: u8 = 4;
/// How far aside of the last unit a called one is to stand while its place is chosen (besides that one's size).
const CALL_ASIDE: f32 = 150.0;
const C_DAZED: i32 = 8;
/// Hurt by its curse: this much of its most life (percent).
const C_HURT: i32 = 10;
const CURSE_HURTS: i32 = 15;
/// Nothing but asking for a scene.
const C_SCENE: i32 = -1;
/// What a unit out of its mind may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Whim {
    Attack,
    Heal,
    Raise,
    Macca,
    Talk,
    Leave,
    Nothing,
    /// The curse hurts it.
    Hurt,
}
/// How likely each is (weights): charmed; panicking as the hero, as an enemy and as a demon of the party (talking not
/// where the battle can't be left).
const CURSED_WHIMS: [(Whim, u32); 2] = [(Whim::Attack, 50), (Whim::Hurt, 50)];
const CHARMED: [(Whim, u32); 4] =
    [(Whim::Attack, 40), (Whim::Heal, 20), (Whim::Raise, 20), (Whim::Nothing, 20)];
const HERO_PANICS: [(Whim, u32); 3] = [(Whim::Macca, 20), (Whim::Talk, 30), (Whim::Nothing, 20)];
const ENEMY_PANICS: [(Whim, u32); 3] = [(Whim::Macca, 30), (Whim::Leave, 20), (Whim::Nothing, 40)];
const DEMON_PANICS: [(Whim, u32); 4] =
    [(Whim::Macca, 20), (Whim::Talk, 20), (Whim::Leave, 10), (Whim::Nothing, 20)];
/// A panicking unit acts by its own will this often (percent): an enemy, the player's side; a cursed one is taken
/// over one time in this many.
const WILL_ENEMY: u32 = 10;
const WILL_PLAYER: u32 = 30;
const CURSE_TAKES: u32 = 4;
/// Tries at finding something to do; ticks before it is done (doing nothing, else).
const WHIMS: u32 = 11;
const DAZED_TICKS: u32 = 0x1F;
const WHIM_TICKS: u32 = 0x29;
/// The healing and strengthening skills a charmed unit turns to, and the macca scattered in panic.
const HEALS: std::ops::RangeInclusive<i32> = 0x24..=0x29;
const RAISES: std::ops::RangeInclusive<i32> = 0x40..=0x44;
const SCATTER: usize = 0xF7;
/// Place bit: it has scattered macca (an enemy does so once).
const SCATTERED: u32 = 0x800;
const SCATTER_TICKS: i32 = 0x1E;
/// The kinds of skill result: another unit called, macca scattered. Demons past the first 256 don't leave in panic.
const R_CALL: u8 = 6;
const R_SCATTER: u8 = 9;
const LEAVES_BELOW: u16 = 0x100;
/// A called enemy: how long its caller is locked and done, when it starts to show and by how much, and its colour.
const CALL_LOCK: i32 = 0xF;
const CALL_END: i32 = 0x14;
const CALL_ALPHA: i32 = 0xF;
const CALL_COLOUR_AT: i32 = 0x10;
const CALL_COLOUR: i32 = 0x14;
/// The full alpha as the timed effects carry it, and the model's own colour.
const FULL_ALPHA: i32 = 0x80 << 24;
const OWN_COLOUR: i32 = 0x80;
/// A unit that leaves: the fade to black and the one to clear, when each starts, when it is gone, how long its action
/// takes and when its icon is used up; its place bit from the start.
const LEAVE_FADE: i32 = 6;
const LEAVE_CLEAR_AT: i32 = 6;
const LEAVE_GONE_AT: i32 = 13;
const LEAVE_TICKS: i32 = 40;
const LEAVE_PRESS_AT: i32 = 10;
const LEAVING: u32 = 0x20;
/// The statuses a unit of the party that leaves is rid of.
const LEFT_BEHIND: [u16; 6] = [1, 2, 4, 8, 0x10, 0x80];
/// The hit effect of a unit that leaves.
const LEAVE_EFFECT: i32 = 5;
const LEAVE_EFFECT_TICKS: i32 = 30;
/// The effects of a critical hit, of a talk's healing and draining, and of a curse, with how long the last three run.
const CRITICAL_EFFECT: i32 = 7;
const TALK_EFFECTS: [(i32, i32); 3] = [(8, 40), (9, 50), (10, 40)];
/// The flee script, the skill that makes escapes likelier (its special value row), and the one that makes back
/// attacks rarer.
const FLEE_SCRIPT: u16 = 70;
const ESCAPE_SKILL: i32 = 0x128;
const ESCAPE_SKILL_ROW: usize = 8;
const BACK_SKILL: i32 = 0x12A;
const BACK_SKILL_ROW: usize = 10;

/// Effect kinds of the timed queue.
const K_MOVE: u8 = 1;
const K_TURN: u8 = 3;
const K_COLOUR: u8 = 5;
const K_ALPHA: u8 = 7;
const K_HURT: u8 = 9;
const K_FALL: u8 = 0xA;
const K_RETURN: u8 = 0xB;
const K_HIT_EFFECT: u8 = 0xF;
const K_NUMBER: u8 = 0x10;
const K_HP: u8 = 0x11;
const K_OLD_PRESS: u8 = 0x12;
const K_WORD: u8 = 0x16;
const K_SE: u8 = 0x19;
const K_PRESS: u8 = 0x1F;
const K_VOICE: u8 = 0x24;
const K_FORM_BITS: u8 = 0x2C;
const K_MOTION: u8 = 0x37;
const K_EFFECT_END: u8 = 0x3A;
const K_EVADE: u8 = 0xD;
const K_SKILL_EFFECT: u8 = 0;
const K_TARGET_EFFECT: u8 = 0x15;
const K_LET_GO: u8 = 0x21;
/// Packets of the port's own numbering: magic paid, and a skill's named sound (its value: 0 start, 1 target).
const K_MP: u8 = 0xF0;
/// Analyze's panel comes.
const K_ANALYZE: u8 = 0x22;
const K_MOON: u8 = 0x33;
/// Another enemy joins at a place (its value: the demon).
const K_CALL: u8 = 0xC;
const K_SKILL_SE: u8 = 0xF1;
/// The fall of an enemy whose script is still to run.
const K_SCRIPTED_FALL: u8 = 0xF3;
/// The screen fades out to white or back in, and the start of the scene a fall leads to.
const K_FADE_OUT: u8 = 0x2F;
const K_FADE_IN: u8 = 0x30;
const K_SCENE: u8 = 0x2E;
/// (Of a talk: a motion of its own, once.)
const K_TALK_MOTION: u8 = 0xF4;
/// Forced actions: the last enemy begs for its life, another wants what one that was talked to got, an enemy talks
/// after a failed escape.
const KIND_BEG: u8 = 1;
const KIND_JOIN_IN: u8 = 2;
const KIND_FAILED_ESCAPE: u8 = 3;
/// Statuses a talk leaves a demon's motion alone in.
const TALK_STILL: [u16; 3] = [SLEEP, PANIC, 0x200];
/// All a demon's enemies leave within these ticks once it has joined.
const ALL_LEAVE_WITHIN: u32 = 20;
/// What a stepping talker keeps clear, how fast the demon turns to it, and the word over whoever begins.
const TALK_REACH: f32 = 100.0;
const TALK_TURN: i32 = 25;
const TALK_WORD_AT: i32 = 30;
const WORD_TALK: i32 = 0;
/// Begging: the life left (percent) it takes at most, and its chance (percent); the chance of wanting the same; the
/// place bit of one that has asked; demons that never do.
const BEG_LIFE: i32 = 24;
const BEG_CHANCE: u32 = 6;
const JOIN_IN_CHANCE: u32 = 2;
/// The chance (percent, among all enemies) of a talk where the enemies strike first, and the battle state bit of one
/// having come up.
const STRIKE_UP_CHANCE: u32 = 21;
const STRUCK_UP: u32 = 0x100;
/// Ticks the party's macca stays once it is not asked for any more.
const MACCA_STAYS: u32 = 20;
const HAS_ASKED: u32 = 0x40;
const SILENT: std::ops::Range<u16> = 0x170..0x190;
const SILENT_AREAS: std::ops::RangeInclusive<i32> = 0xF0..=0xF6;
/// Ticks before a demon that asks to talk does.
const TALK_ASKED_TICKS: u32 = 0x23;
/// Talkers changing places: how fast they step, and their fades.
const SWAP_SPEED: f32 = 0.05;
const SWAP_FADE: i32 = 5;
const SWAP_FADE_AT: i32 = 4;
/// The ticks the ending waits for the sound of a fall at most.
const FALL_WAITED_MOST: u32 = 180;
/// The status whose units have the sounds of another shape, and its number.
const CHANGED: u16 = 0x200;
const CHANGED_SOUNDS: u16 = FLY_DEMON;
/// The demon a fly looks and moves like, and its figure.
pub const FLY_DEMON: u16 = 0xFF;
pub const FLY_FIGURE: Visual = crate::unit_visuals::VISUALS[FLY_DEMON as usize];
/// A talk's blows: when life goes, and when one who has none left falls.
const TALK_DRAIN_AT: i32 = 0x2D;
const TALK_FALL_AT: i32 = 0x4B;
const SHOT_BUTT_IN: u8 = SHOT_MOVE_IN;
/// What happens, on the banner. (Each message has a second wording, one further, for the enemies' turn.)
const K_MESSAGE: u8 = 0x23;
/// A copy fades away.
const K_COPY_FADES: u8 = 0x2A;
const SAYS_FLED: u8 = 0xA;
/// (Already in the enemies' wording.)
pub const SAYS_BEHIND: u8 = 7;
const SAYS_DODGED: u8 = 2;
const SAYS_DODGED_BY_ENEMY: u8 = 4;
const SAYS_CALLED: u8 = 8;
const SAYS_CALLED_BY_ENEMY: u8 = 0x40;
const SAYS_SCATTERED: u8 = 0x2C;
const SAYS_CONFUSED: u8 = 0x2E;
const SAYS_DUMBFOUNDED: u8 = 0x30;
const SAYS_RETURNED: u8 = 0x32;
const SAYS_WANDERED: u8 = 0x34;
const SAYS_TURNED: u8 = 0x36;
const SAYS_STRANGE: u8 = 0x38;
const SAYS_STONE: u8 = 0x3A;
/// More enemies come (one more: after the enemies' turn).
const SAYS_MORE: u8 = 0x48;
/// The side of a remembered target among the enemies.
const AIMED_AT_ENEMIES: usize = 1;
const SAYS_NOTHING: u8 = 0x3E;
/// Why a skill cannot be used.
const SAYS_SEALED: u8 = 0x3C;
const SAYS_NO_HP: u8 = 0xE;
const SAYS_NO_MP: u8 = 0xC;
const SAYS_LIMIT: u8 = 0x44;
const SAYS_CURSED: u8 = 0x4A;
const SAYS_CURSE_HURTS: u8 = 0x4C;
const SAYS_REVIVED: u8 = 0x4E;
/// The message comes this long after a unit starts to rave.
const RAVES_SAID_AT: u32 = 5;
/// Skills that raise the fallen: their message comes later, and holds the user.
const REVIVALS: [usize; 2] = [0x31, 0x32];
const REVIVED_SAID_AT: i32 = 0x14;
const REVIVED_TICKS: i32 = 0x28;
/// A skill that says it pierced, and one that says it took the enemies' raises away, when it hits.
const PIERCING: usize = 0x111;
const CLEARING: usize = 0x11A;
/// What skills say once used.
const SKILL_SAYS: [(usize, u8); 23] = [
    (0x34, 0x10),
    (0x35, 0x14),
    (0x36, 0x12),
    (0x39, 0x16),
    (0x40, 0x18),
    (0x41, 0x1A),
    (0x42, 0x1C),
    (0x43, 0x1E),
    (0x44, 0x20),
    (0x45, 0x24),
    (0x46, 0x22),
    (0x4D, 0x5C),
    (0xCB, 0x50),
    (0xCC, 0x52),
    (0xCD, 0x54),
    (0xCE, 0x56),
    (0x109, 0x54),
    (0x110, 0x60),
    (PIERCING, 0x64),
    (0x112, 0x5C),
    (0x114, 0x62),
    (CLEARING, 0x16),
    (0xE0, 0x58),
];
/// A skill's name on the banner.
const K_NAME: u8 = 0x31;
const K_APART: u8 = 0x1B;
/// The motion of falling apart.
const APART_MOTION: i32 = 0x17;
/// Ticks a scene takes to get going, and the one that ends every enemy's status.
const SCENE_START: i32 = 2;
/// A status put on a unit (its value) or ended, the motions that go with them, and a hurt that shakes only.
const K_ILL: u8 = 0x13;
/// A unit turns into a fly.
const K_FLY: u8 = 0x2D;
/// A support skill's effect (its bits, its steps).
const K_SUPPORT: u8 = 0x32;
/// The kind of skill that only gives its side more icons (its support bits are not used), and how long after the
/// action's own icon they come.
const MORE_ICONS: u8 = 13;
/// It only strikes sleepers.
const ON_SLEEPERS: u8 = 6;
/// How a motion ends that fades its unit out as it leaps, and back in at its place: when each demon's does (frames of its
/// motion, for its attack and for its skills), how long the colour and the opacity take, and the ticks it is back for.
const FADES: i8 = 2;
const FADES_AT: [(u16, [f32; 2]); 12] = [
    (32, [45.0, 45.0]),
    (76, [57.0, 57.0]),
    (78, [37.0, 37.0]),
    (83, [32.0, 32.0]),
    (85, [27.0, 39.0]),
    (92, [34.0, 40.0]),
    (148, [30.0, 30.0]),
    (151, [32.0, 32.0]),
    (161, [30.0, 30.0]),
    (265, [37.0, 37.0]),
    (287, [30.0, 30.0]),
    (297, [37.0, 37.0]),
];
const FADE_DARK: i32 = 2;
const FADE_CLEAR: i32 = 4;
const FADED_BACK: i32 = 6;
const MORE_ICONS_AFTER: i32 = 20;
/// Every support bit the original knows.
const SUPPORT_PORTED: u32 = 0x107_F7FF;
/// A healed target is locked and done after these; one whose counters change after those.
const HEAL_LOCK: i32 = 15;
const HEAL_END: i32 = 20;
const SUPPORT_LOCK: i32 = 10;
const SUPPORT_END: i32 = 15;
const K_ILL_END_MOTION: u8 = 0x14;
const K_ILL_HURT: u8 = 0xF2;
const K_SHAKE: u8 = 0x35;
const POISON_SHAKE: f32 = 10.0;
/// The words over a unit: missed, blocked.
/// Ticks an evading or missed target is locked and done after, and the sound of evading.
const MISS_LOCK: i32 = 10;
const MISS_END: i32 = 20;
const SE_EVADE: i32 = 0x10010;
/// The camera shots of a skill's effect: on its user, on a target.
const SHOT_USER_CUT: u8 = 8;
const SHOT_TARGET_CUT: u8 = 9;
/// Ticks between two hits of a skill on one target, at least; the share (percent) of the action after which a motion
/// that is held until then is let go of; the turn speeds of a skill aimed from the spot.
const SKILL_GAP: i32 = 10;
const LET_GO_PERCENT: i32 = 60;
const AIM_SPEED: i32 = 25;
/// Skill flag: its cost is all of its user's life.
const GIVES_LIFE: u16 = 8;
/// Cosine of the angle (70 degrees) past which a unit aiming from the spot turns another way.
const AIM_WIDE: f32 = 0.342_020_14;
const AIM_DEGREES: f32 = 70.0;
/// How far from the middle a unit striking a whole side stands: this less half the distance between the sides.
const SWEEP: f32 = 600.0;
const SIDES: f32 = 800.0;
/// Swaps that shuffle the targets of skills reaching them in a random order.
const SHUFFLES: u32 = 32;
const FOG_BREATH: usize = 0xCC;
/// Ticks later each further target is reached, by a skill's order.
const ORDER_GAPS: [i32; 16] = [0, 5, 8, 10, 1, 5, 8, 10, 1, 5, 8, 10, 1, 5, 8, 10];
/// How long numbers and words stay.
const NUMBER_TICKS: i32 = 45;
/// Sounds: a hit, a critical hit, a fall (and the escape).
const SE_HIT: i32 = 0x10002;
const SE_CRITICAL: i32 = 0x10003;
const SE_FALL: i32 = 0x10000;
/// A block's sound.
const SE_BLOCK: i32 = 0x1000A;
/// The names of commands on the banner: attack, pass and retreat; a skill that names nothing.
const NAMES: [(i32, u8); 3] = [(C_ATTACK, 0), (C_PASS, 2), (C_ESCAPE, 14)];
const NAMELESS: i32 = 0xF7;
/// No sound of the same number within this many start ticks of another.
const SE_WINDOW: i32 = 5;

/// One step of the shake of a hurt unit, how long it shakes, and a falling unit's colour and alpha fades.
const SHAKE: f32 = 17.0;
const SHAKE_LESS: f32 = 0.7;
const HURT_TICKS: u32 = 20;
const FALL_DARK_AT: i32 = 7;
const FALL_CLEAR_AT: i32 = 17;
const FALL_FADE: i32 = 10;
/// A stone unit shattering: its fades (one after the other), its effect and sound.
const SHATTER_FADE: i32 = 2;
const SHATTER_EFFECT: i32 = 6;
const SHATTER_EFFECT_TICKS: i32 = 50;
const SE_SHATTER: i32 = 0x10004;
/// A fall with a script: its shake, and after the script its fades and when it is gone.
const SCRIPTED_SHAKE: f32 = 30.0;
const SCRIPTED_FADE: i32 = 10;
const SCRIPTED_GONE_AT: i32 = 25;
/// When a skill that costs its user's life takes it, after the blow frame (Sacrifice and Kamikaze, others).
const SACRIFICE: usize = 0x73;
/// The skill that makes an attack hit everyone.
const ATTACK_ALL: i32 = 0x130;
/// Ticks a closed menu is still shown.
const MENU_STAYS: u8 = 3;
/// The skill that leaves the battle.
const TRAFURI: usize = 0x48;
const KAMIKAZE: usize = 0x74;
const LIFE_AT: [i32; 2] = [0x53, 0x3C];
const ALL_LIFE: i32 = 0x7FFF;
/// What a user drains comes to it this long after the last blow; its time list.
const DRAIN_AT: i32 = 15;
const DRAIN_TIME_AT: i32 = 5;
/// Time list: the attacker's own entry, a hit target's least gap, a fall, a pass, the escape's, the move back.
const ATTACKER_TICKS: i32 = 10;
const HIT_LEAST: i32 = 5;
const HERO_GAP: i32 = 10;
const FALL_TICKS: i32 = 30;
const FALL_AFTER: i32 = 20;
const PASS_TICKS: i32 = 5;
const ESCAPE_TICKS: i32 = 0x11;
const BACK_TICKS: i32 = 4;
/// What CHECK1 counts down to before letting go, and when the effects' end is sent (percent of it).
const PACKET_WAIT: u32 = 15;
const EFFECT_END_PERCENT: u32 = 70;
/// The escape's step ticks and its white fade.
const ESCAPE_STEP: u32 = 15;
const ESCAPE_FADE: u16 = 0x14;
/// Attacks in auto battle: how much faster the motion and the move are, and the demon whose motion is not.
const FAST_MOTION: f32 = 3.0;
const FAST_MOVE: f32 = 1.5;
const UNHURRIED: u16 = 0xC0;
/// Skills whose use clears what a unit did last, and those that leave it as it was.
const FORGOTTEN: [i32; 2] = [0x31, 0x32];
const UNREMEMBERED: [i32; 4] = [0xA4, 0xA5, 0xA6, 0xF7];
/// Analyze: its handler, when its panel comes after it lands, and the ticks after the panel goes.
const R_ANALYZE: u8 = 7;
const ANALYZE: u8 = 1;
const ANALYZE_AT: i32 = 2;
/// Retreat (its program and its handler): a unit leaves as when it flees, and how long that holds its place.
const RETREAT: u8 = 7;
const R_RETREAT: u8 = 10;
const RETREAT_TICKS: i32 = 30;
/// Aurora: the affinities its user takes on in turn (rows of the table).
const AURORA: u8 = 0xC;
const AURORA_ROWS: [i16; 4] = [0xF8, 0xF9, 0xFA, 0xFB];
const SAYS_AURORA: u8 = 0x5A;
/// Phase Shift: the moon moves on by two of its sixteen ages.
const PHASE_SHIFT: u8 = 0xE;
const MOON_STEP: i32 = 2;
const MOON_AGES: i32 = 16;
const ANALYZE_AFTER: u32 = 0x15;
/// The pad's button for auto battle (in the menus' context).
const PAD_AUTO: (u32, i32) = (2, 2);
const PAD_CONFIRM: u32 = 1;
const PAD_CANCEL: u32 = 3;
/// The move toward a target: its speed per tick and growth, the least step, the turn speed.
const MOVE_SPEED: f32 = 0.2;
const MOVE_GROWS: f32 = 0.02;
const MOVE_LEAST: f32 = 0.01;
/// Ticks a phase waits for the end checks.
const END_WAIT: u32 = 8;
/// The press camera's frames: when the phase moves on, when it stops.
const PRESS_CAMERA_ON: u32 = 10;
const PRESS_CAMERA_END: u32 = 20;
/// Camera shots: start, command, command (status), targets, attack, skill start, skill end, talk end, enemy side,
/// enemy (status).
const SHOT_START: u8 = 1;
const SHOT_COMMAND: u8 = 2;
const SHOT_COMMAND_BAD: u8 = 3;
const SHOT_TARGETS: u8 = 4;
const SHOT_ATTACK: u8 = 5;
const SHOT_SKILL_START: u8 = 6;
const SHOT_SKILL_END: u8 = 10;
const SHOT_NEGO_END: u8 = 0x11;
const SHOT_ENEMY_SIDE: u8 = 0x15;
const SHOT_SCENE: u8 = 0x17;
const SHOT_ENEMY_BAD: u8 = 0x19;
/// The view moving in on a fallen hero.
const SHOT_MOVE_IN: u8 = 13;
const SHOT_CLOSE_UP: u8 = 26;
const SHOT_SIDE: u8 = 27;
const SHOT_SCRIPT: u8 = 28;
/// Turning: the speed of the turn toward a target (hundredths of the angle left per tick), its most a tick (a
/// twentieth of a half turn), and when a unit faces its direction.
const TURN_SPEED: i32 = 0x14;
const FRIEND_TURN: i32 = 0x28;
const TURN_MOST: f32 = 0.157_079_64;
const TURN_DONE: f32 = 0.9998;
/// The steps a status keeps a unit in, and a talk's result.
const BAD: u8 = 4;
const TALKING: u8 = 9;
const NEGO_RESULT: u8 = 10;
/// The skill colour's end (it ends the skill's shot).
const K_SKILL_COLOUR_OFF: u8 = 0xE;
/// How long a hit's effect lasts. A critical hit's is taken from the game's first release.
const HIT_EFFECT_TICKS: i32 = 0x14;
/// The share of the effects' end the attacker stays locked for.
const ATTACKER_LOCK_SHARE: f32 = 0.8;

/// The first-strike table (by a rate entry's value) and its chance range.
const FIRST_STRIKE_SCALE: [f32; 6] = [1.0, 0.9, 0.8, 0.6, 0.0, 3.0];
const FIRST_STRIKE_RANGE: (i32, i32) = (70, 85);
const BACK_ATTACK_CHANCE: u32 = 12;
/// The moon's full age.
const FULL_MOON: i32 = 8;
/// Encounter flags: never first-struck, always first-struck, always escapable.
const NO_FIRST_STRIKE: u16 = 4;
const ALWAYS_FIRST_STRIKE: u16 = 2;
const ALWAYS_ESCAPE: u16 = 0x20;

/// What a tick of the battle asks of the game.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Play sound effect `n`.
    Se(i32),
    /// Start a motion of a place's unit (mode 0 once then waiting, 1 looping, 3 held).
    Motion {
        place: usize,
        motion: i32,
        mode: i32,
        /// How fast it plays.
        speed: f32,
    },
    /// A place's unit stands still where its motion is.
    Stop(usize),
    /// A place's held motion is let go of.
    Release(usize),
    /// A demon's fall is heard, unless another's still is.
    Fall(u16),
    /// Play the sound effect of this name.
    SeNamed(&'static str),
    /// Play the sound effect of this name, a skill's (loaded for it).
    SkillSe(&'static str),
    /// A place's unit leaves the battle.
    Hide(usize),
    /// The screen fades out to white over these ticks.
    WhiteOut(u16),
    /// The screen fades back in over these ticks.
    FadeIn(u16),
    /// The camera looks at a point along a direction.
    Look {
        target: [f32; 3],
        direction: [f32; 3],
    },
    /// The camera looks at a point along a direction, from this far.
    LookFrom {
        target: [f32; 3],
        direction: [f32; 3],
        distance: f32,
    },
    /// The boss at place `from` goes to `to`, and copies of it come to these places.
    Split {
        from: usize,
        to: usize,
        copies: Vec<usize>,
        demon: u16,
    },
    /// The enemies stand in line anew, as if some (bit per place) were not there.
    LineUp {
        without: u16,
    },
    /// A place's unit takes this much room from now on.
    Room {
        place: usize,
        size: f32,
    },
    /// The points a scene's units follow start to move; they are gone.
    /// The camera goes with two points of a model of an event's files (none: no longer).
    ModelCamera(Option<(i32, &'static str, [usize; 2])>),
    /// The enemies are shown, the party not.
    ShowEnemies,
    /// The enemy at `place` becomes `demon`, and the battle counts as another encounter from then on.
    Becomes {
        place: usize,
        demon: u16,
        encounter: i32,
    },
    /// An enemy is at `place`, unseen, where the last one there stood (the others stay where they are).
    Appears {
        place: usize,
        demon: u16,
    },
    /// The enemies stand in their places again, by who is there.
    EnemiesLineUp,
    /// The effects of an event's files with these numbers (the end not counted) end in this many ticks.
    EffectsEnd {
        event: i32,
        items: (i32, i32),
        ticks: i32,
    },
    /// The unit at `place` is a fly from now on.
    TurnsToFly(usize),
    /// The unit at `place` is as large as what it is now.
    Resized(usize),
    /// The music of that encounter starts.
    MusicOf(i32),
    /// The moon is full.
    FullMoon,
    /// The moon is this old now.
    Moon(i32),
    /// The files of a scene and its sounds are needed.
    PackLoads(i32),
    PathStarts,
    PathEnds,
    /// The scene's effect starts; it is gone.
    PathLight,
    PathGone,
    /// This encounter's enemies come in the place of those before.
    Follows(i32),
    /// An encounter follows the one won: its enemies come in as at the start.
    Chains(Chain),
    /// The screen shakes.
    Shake {
        ticks: i32,
        range: i32,
    },
    /// The boss has split: whose side goes next is asked for.
    SplitOver,
    /// Only this place's unit is shown.
    ShowOnly(usize),
    /// From where it is, the camera moves in on a place's unit.
    MoveIn(usize),
    /// The battle's music fades out.
    MusicFade,
    /// The camera leaves the view a script gave it.
    ViewBack,
    /// The camera shows a place's unit, or does not.
    Show {
        place: usize,
        shown: bool,
    },
    /// Skill `0` (0: an attack) starts to play, and lights the stage; the one playing is over.
    SkillStart(usize),
    SkillEnd,
    /// The encounter counts start over.
    EncounterReset,
    /// Demon `demon` joins the enemies at `place`, or the party when it is a unit of its stock.
    Call {
        place: usize,
        demon: u16,
        stock: Option<usize>,
    },
    /// A unit of the party's stock is out of the battle, as it is now.
    Stored {
        stock: usize,
        unit: Unit,
    },
    /// The battle is won: the results screen comes.
    Results,
    /// An effect plays on a place's unit for these ticks (none: as long as its file says): a cut of a skill's file or one
    /// of the battle's own; `user` acts, and the targets stand on the enemies' side or the party's.
    Effect {
        what: Effect,
        place: usize,
        ticks: i32,
        user: usize,
        on_enemies: bool,
        /// The first the skill reaches.
        target: usize,
    },
    /// The demon `0` talked to joins the party's stock.
    Joins(u16),
    /// The music plays quietly under a talk, or as loud as before.
    MusicQuiet(bool),
    /// The party's macca changes by this much.
    Macca(i32),
    /// One of this item is used up.
    ItemUsed(i32),
}

/// What plays on a unit: a skill's first or second cut, or one of the battle's own effects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Skill {
        skill: usize,
        on_target: bool,
    },
    Own(i32),
    /// An effect of an event's files.
    Pack {
        event: i32,
        item: i32,
    },
}

/// An entry of an action's time list: when its place is free again, when it is done, and its life as the action
/// counts it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Times {
    lock: i32,
    end: i32,
    hp: i32,
}

/// One action being done.
#[derive(Clone, Debug, Default)]
struct Action {
    id: u32,
    seq: u8,
    next: u8,
    passed: bool,
    seqtime: u32,
    seqcnt: u8,
    kind: u8,
    actor: usize,
    command: i32,
    index: i32,
    select: u16,
    /// The demon an enemy calls.
    summon: u16,
    /// The script a fallen enemy runs, or the skill of a forced blow, and the place it goes to.
    script: u16,
    target: usize,
    /// Its script ended the side's turn.
    gives_up: bool,
    /// The item it uses: its skill then costs nothing and cannot be sealed.
    item: Option<u16>,
    /// The unit of the stock it calls.
    stock: Option<usize>,
    /// Why its unit talks, and how the talk ended.
    why: Why,
    talk_result: u8,
    talk_paid: bool,
    /// Whether a panic or a curse was checked for.
    minded: bool,
    /// It acts out of its mind.
    raves: bool,
    /// What the banner is to say of it.
    message: Option<(u8, About)>,
    /// Auto battle chose for it; its attack plays faster; Analyze's panel waits to be closed.
    auto: bool,
    fast: bool,
    /// Its motion fades it out: how long after the blow (ticks).
    faded: Option<f32>,
    /// The sound its unit makes.
    sound: Option<i32>,
    analyzing: bool,
    /// The side (own, other) and the place its target was chosen on.
    aimed: Option<(usize, usize)>,
    timer: u32,
    times: [Times; PLACES],
    packettime: u32,
    escaped: bool,
    /// The step running ends the action next tick.
    /// Ended (1), and gone at the end of the next tick (2).
    over: u8,
}

/// A timed effect.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Packet {
    start: i32,
    len: i32,
    kind: u8,
    id: u32,
    place: usize,
    a: i32,
    b: i32,
    f: f32,
    v: [f32; 3],
    time: u32,
    /// What a message speaks of.
    about: About,
    /// A number's second value, and which copy shows it.
    c: i32,
    copy: usize,
}

/// A colour or alpha fade: from, to (bytes, 128 = the model's own), its tick and length.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Fade {
    base: u8,
    target: u8,
    frame: i32,
    max: i32,
    on: bool,
}

impl Fade {
    fn now(&self) -> u8 {
        let t = if self.max == 0 { 1.0 } else { self.frame as f32 / self.max as f32 };
        let v = f32::from(self.base) / 128.0 * (1.0 - t) + f32::from(self.target) / 128.0 * t;
        ((v * 128.0) as i32 & 0xFF) as u8
    }
}

/// A move toward a point.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Move {
    from: [f32; 3],
    to: [f32; 3],
    add: f32,
    t: f32,
}

/// A shake: hurt (back to waiting at the end) or falling (frozen at the end), its tick, end and size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Shake {
    falling: bool,
    time: u32,
    until: u32,
    range: f32,
}

/// A place's figure: where it stands, its look, and what moves it.
/// Stepping aside from a blow: quickly out along x, and back.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Aside {
    range: f32,
    /// How far out it is (0 to 1), and its speed: negative on the way back.
    part: f32,
    speed: f32,
}

/// Its reach in radii and at most, how fast it starts, and how fast it comes back.
const ASIDE_RADII: f32 = 0.9;
const ASIDE_MOST: f32 = 100.0;
const ASIDE_SPEED: f32 = 0.3;
const ASIDE_BACK: f32 = 0.6;

impl Aside {
    fn new(radius: f32) -> Self {
        Self { range: (radius * ASIDE_RADII).min(ASIDE_MOST), part: 0.0, speed: ASIDE_SPEED }
    }

    /// The offset of this tick; `None` once it is back.
    fn tick(&mut self) -> Option<f32> {
        let (x, v) = (self.part * self.range, self.speed);
        if v >= 0.0 {
            self.speed += 0.02;
            self.part += (1.0 - self.part) * v;
            if self.part >= 0.99 {
                self.speed = -ASIDE_SPEED * ASIDE_BACK;
            }
        } else {
            self.speed -= 0.01;
            self.part += v * self.part;
            if self.part <= 0.01 {
                return None;
            }
        }
        Some(x)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Form {
    pub stat: u32,
    pub visual: Option<Visual>,
    pub home: [f32; 3],
    /// Facing the other way (the player's side).
    pub back: bool,
    pub pos: [f32; 3],
    /// The shake's offset along x.
    pub shake_x: f32,
    /// A step aside from a blow.
    aside: Option<Aside>,
    pub aside_x: f32,
    /// The colour and alpha (bytes, 128 = the model's own), and whether effects have changed them.
    pub colour: u8,
    pub alpha: u8,
    pub tinted: bool,
    /// How much it ripples (0: not at all).
    pub ripple: f32,
    /// The unit of the party it stands for (the player's side).
    pub stock: Option<usize>,
    /// Its rotation and the one it was placed with; the direction it is turning toward.
    pub rot: [f32; 4],
    pub home_rot: [f32; 4],
    turn: Option<([f32; 3], f32)>,
    /// How its last skill motion ends (3: held until the camera's next shot).
    motion_end: i8,
    /// How far its motion reaches (scaled), and whether the camera shows it.
    reach: f32,
    shown: Option<bool>,
    /// It fell and waits for its script, in the motion of the ill.
    fallen_wait: bool,
    /// It was turned into a fly: its size follows at the camera's next change, and it turns as fast as it likes.
    resizes: bool,
    light: bool,
    rgb: Fade,
    a: Fade,
    mv: Option<Move>,
    shake: Option<Shake>,
}

/// The press camera between sides: running, its frame, and whether the next one is skipped.
#[derive(Clone, Copy, Debug, Default)]
struct PressCamera {
    run: bool,
    frame: u32,
    through: bool,
}

/// What a battle starts with besides its units.
#[derive(Clone, Copy, Debug, Default)]
pub struct Setup {
    pub encounter: i32,
    pub difficulty: i32,
    pub moon_age: i32,
    pub magatama: u8,
    /// The extra icon some story battles give the player's side.
    pub extra_icon: bool,
    pub state: u32,
    /// The battle is part of the boss rush.
    pub boss_rush: bool,
    /// Units start from what they did last: when the player chooses, and in auto battle.
    pub remembers: [bool; 2],
    /// The battle's area.
    pub area: i32,
    /// The edition with the other guest.
    pub edition: bool,
}

/// The encounter that may follow a won one: its number, its entry in the rate table, and the chance of it in a hundred
/// (none: it always does).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chain {
    pub encounter: i32,
    pub entry: i32,
    pub chance: Option<u32>,
}

/// A unit's skills for talking, each with the reason it is refused; and that reason for the plain talk.
fn listed_talks(u: &Unit) -> Vec<(u16, u8)> {
    let own = u.skills.iter().filter(|&&s| s > battle_talk::TALK && battle_talk::listed(s));
    own.map(|&s| (s as u16, mute(u))).collect()
}

/// A flying unit does not talk.
fn mute(u: &Unit) -> u8 {
    if u.bad_status & STATUS == 0x200 { 5 } else { 0 }
}

/// How a skill's user moves: Sacrifice always goes to its targets.
fn move_kind(skill: usize, kind: i16) -> i16 {
    if skill == SACRIFICE { 2 } else { kind }
}

/// What the interface shows: the open menu with its unit, the party's rows (unit, look, place in the order), the icons
/// and the enemies aimed at.
#[derive(Debug)]
pub struct Panel<'a> {
    pub menu: Option<(&'a Menu, &'a Unit)>,
    pub members: Vec<(Option<&'a Unit>, i32, Option<usize>)>,
    pub icons: Option<Icons>,
    pub aimed: Vec<usize>,
    pub auto: bool,
}

/// The battle from its first turn on.
#[derive(Clone, Debug, Default)]
pub struct Fight {
    /// Auto battle is on; the place Analyze shows; confirm or cancel was pressed this tick.
    pub auto: bool,
    pub analyzed: Option<usize>,
    /// How far apart the enemies stand.
    pub enemy_gap: f32,
    /// The party's macca is shown (for so many ticks more).
    pub macca_shown: Option<Option<u32>>,
    pressed: bool,
    /// The encounter that may follow this one.
    pub chain: Option<Chain>,
    pub places: Vec<Place>,
    pub forms: Vec<Form>,
    pub setup: Setup,
    pub phase: u8,
    phasetime: u32,
    pub state: u32,
    pub end: u8,
    pub turn: i32,
    escapes: i32,
    pub press: Press,
    /// The icons the player's side has used up in all.
    pub icons_used: i32,
    order: [i8; ORDER],
    order_index: i32,
    stack: Vec<Waiting>,
    actions: Vec<Action>,
    last_id: u32,
    packets: Vec<Packet>,
    menu: Option<Menu>,
    targets: Option<Targets>,
    camera: PressCamera,
    players: i32,
    enemies: i32,
    /// Ticks the ending still runs.
    after: Option<u32>,
    /// The battle is over (the field may come back); it holds on something not ported.
    pub done: bool,
    pub held: bool,
    menu_new: bool,
    targets_new: bool,
    /// Who the talk's camera shows: the one before the demon (or the helper it looks past) and its targets.
    talk_view: (usize, u16),
    shot: ShotState,
    /// How often enemies may still call others (below 0: no end), the party's macca, and its change to be told.
    calls: i32,
    pub macca: i32,
    /// How many of each item the party carries.
    pub items: Vec<u8>,
    chance_skill: u16,
    /// The units of the stock that may be called, in order (kept up by the game).
    pub stock: Vec<(usize, Unit)>,
    /// What the fallen enemies gave, whether the flag of each place's special item is set, and whether the results
    /// screen is still counting.
    pub rewards: Rewards,
    pub special_flags: Vec<bool>,
    pub counting: bool,
    macca_change: i32,
    /// A called enemy's model is still loading.
    pub loading: bool,
    /// The sound of a fall plays; the ticks the ending has waited for it.
    pub fall_plays: bool,
    fall_waited: u32,
    /// The effect timings of the skills the enemies know.
    cuts: std::collections::BTreeMap<usize, CutTimes>,
    /// The enemies' scripts, and the step some of them count.
    scripts: Option<Rc<Script>>,
    script_step: i32,
    /// The script an enemy is choosing by.
    running: Option<Running>,
    /// A talk under way, and whether the party's rows are shown for it.
    talk: Option<Talk>,
    talk_rows: bool,
    /// Whether the panels are shown, whether the last icons went by a miss or a block, and the ticks a closed menu
    /// stays.
    panels: bool,
    pub banner: Banner,
    /// The camera's shots, the points close-ups look at by place, where the camera stands now, and whether the last
    /// skill was sent back or drained.
    pub shots: Shots,
    pub marks: Vec<Option<[f32; 3]>>,
    /// Where the first enemy is looked at as it strikes, if it has such a point.
    pub striking_mark: Option<[f32; 3]>,
    pub view: Option<([f32; 3], [f32; 3], f32, f32)>,
    returned: bool,
    icons_lost: bool,
    menu_stays: u8,
    /// The scene a fall leads to once the screen is white, and the one playing with its tick.
    coming: Option<FallScene>,
    scene: Option<(FallScene, i32)>,
    /// The scene a script asked for (0: none), and the boss's splitting under way.
    asked_scene: u16,
    split: Option<copies::Split>,
    merging: Option<merging::Merging>,
    changing: Option<changing::Changing>,
    calling: Option<calling::Calling>,
    parts: Option<parts::Parts>,
    /// The same as it stands each tick.
    pub looks: Option<changing::Pose>,
    /// Where the points that lead a scene's units are.
    pub path_points: Option<[[f32; 3]; merging::POINTS]>,
    /// The player's side goes next once the boss has split.
    pub players_next: bool,
}

/// The camera's shot state as far as units are concerned: the shot, the one asked for, the ticks until the attacked
/// side is put back and that side.
#[derive(Clone, Copy, Debug, Default)]
struct ShotState {
    state: u8,
    change: u8,
}

/// The way a unit placed with rotation `q` faces about the vertical axis (0: from the player's side to the enemies').
fn heading([_, y, _, w]: [f32; 4]) -> f32 {
    2.0 * w.atan2(y)
}

fn facing(heading: f32) -> [f32; 4] {
    let (s, c) = (heading * 0.5).sin_cos();
    [0.0, c, 0.0, s]
}

/// A unit's facing: its rotation applied to the way models look (toward -z).
fn forward(q: [f32; 4]) -> [f32; 3] {
    let [x, y, z, w] = q;
    // The rotated (0, 0, -1).
    [-(2.0 * (x * z + w * y)), -(2.0 * (y * z - w * x)), -(1.0 - 2.0 * (x * x + y * y))]
}

/// How many the enemies may call in an encounter (-1: any number).
fn most_calls(n: i32) -> i32 {
    encounter(n).map_or(0, |e| match e.max_calls {
        0 => -1,
        n => i32::from(n),
    })
}

/// Start state bits: who strikes first (from `first_strike`).
#[allow(clippy::too_many_arguments)]
pub fn first_strike(
    enc: i32,
    pack: i32,
    table: i32,
    entry: i32,
    hero: &Unit,
    party: &[&Unit],
    difficulty: i32,
    rng: &mut Rng,
) -> u32 {
    let Some(e) = usize::try_from(enc).ok().and_then(|i| ENCOUNTERS.get(i)) else { return 0 };
    let sensei = if e.flags & NO_FIRST_STRIKE != 0 {
        false
    } else if e.flags & ALWAYS_FIRST_STRIKE != 0 {
        true
    } else {
        let ids: Vec<usize> = e.demons.iter().filter(|&&d| d != 0).map(|&d| usize::from(d)).collect();
        let avg = |f: &dyn Fn(usize) -> i32| -> i32 {
            if ids.is_empty() { 0 } else { ids.iter().map(|&i| f(i)).sum::<i32>() / ids.len() as i32 }
        };
        let demon = |i: usize| party_tables_demon(i);
        let e_lv = avg(&|i| i32::from(demon(i).level));
        let e_ag = avg(&|i| i32::from(demon(i).stats[4]));
        let e_lu = avg(&|i| i32::from(demon(i).stats[5]));
        let lv = i32::from(hero.level);
        let (ag, lu) = (party::stat(hero, 4), party::stat(hero, 5));
        let mut z = (lu / 2 - e_lu / 2 - e_ag - e_lv + 72 + ag + lv)
            .clamp(FIRST_STRIKE_RANGE.0, FIRST_STRIKE_RANGE.1);
        if lv < e_lv + 15 {
            let k = usize::try_from(pack)
                .ok()
                .and_then(|p| PACKS.get(p))
                .and_then(|p| p.rates.get(table as usize))
                .and_then(|r| r.entries.get(entry as usize))
                .map_or(0, |r| usize::from(r.first_strike));
            z = (z as f32 * FIRST_STRIKE_SCALE.get(k).copied().unwrap_or(1.0)) as i32;
        }
        if (rng.below(128) as i32) < z {
            false
        } else {
            match difficulty {
                0 => rng.below(128) & 3 == 0,
                1 => rng.below(128) & 1 != 0,
                _ => true,
            }
        }
    };
    if !sensei {
        return 0;
    }
    let mut state = FIRST_STRIKE;
    let back = match e.back_attack {
        -1 => false,
        1 => true,
        _ => {
            let r = rng.below(100);
            let b = if party.iter().any(|u| party::has_skill(u, BACK_SKILL)) {
                BACK_ATTACK_CHANCE / SPECIAL_VALUES[BACK_SKILL_ROW] as u32
            } else {
                BACK_ATTACK_CHANCE
            };
            r < b
        }
    };
    if back {
        state |= BACK_ATTACK;
        log::debug!("battle: a back attack");
    }
    state | ENEMY_TURN
}

fn party_tables_demon(i: usize) -> crate::party_tables::Demon {
    crate::party_tables::DEMONS.get(i).copied().unwrap_or(crate::party_tables::DEMONS[0])
}

/// An enemy as it enters: the demon's unit with the table's life and magic.
pub fn enemy_unit(g: &crate::global::GlobalWork, id: u16) -> Unit {
    let mut u = party::demon_unit(g, id);
    if let Some(f) = ENEMY_FORMATS.get(usize::from(id)) {
        (u.max_hp, u.hp, u.max_mp, u.mp) = (f.max_hp, f.hp, f.max_mp, f.mp);
    }
    u.flag |= 2 | 0x20;
    u
}

/// The leave chance check. `esc` counts this try.
fn can_escape(f: &Fight, rng: &mut Rng) -> bool {
    let enc = usize::try_from(f.setup.encounter).ok().and_then(|i| ENCOUNTERS.get(i));
    if enc.is_some_and(|e| e.flags & ALWAYS_ESCAPE != 0) {
        return true;
    }
    if ENEMY
        .clone()
        .filter(|&i| f.places[i].alive())
        .all(|i| NO_ESCAPE.contains(&(f.places[i].unit.bad_status & STATUS)))
    {
        return true;
    }
    let avg = |enemy: bool, n: usize| -> i32 {
        let v: Vec<i32> = (0..14)
            .filter(|&i| {
                let p = &f.places[i];
                p.flag & IN != 0 && p.flag & UNCOUNTED == 0 && (p.flag & ENEMY_SIDE != 0) == enemy
            })
            .map(|i| party::stat(&f.places[i].unit, n))
            .collect();
        if v.is_empty() { 0 } else { v.iter().sum::<i32>() / v.len() as i32 }
    };
    let (p, e) = (avg(false, 4) + avg(false, 5), avg(true, 4) + avg(true, 5));
    let mut rate = f.escapes * 20 - (p as f32 / e as f32 * -20.0) as i32;
    if PLAYER.clone().any(|i| f.places[i].flag & IN != 0 && party::has_skill(&f.places[i].unit, ESCAPE_SKILL))
    {
        rate = SPECIAL_VALUES[ESCAPE_SKILL_ROW] * rate / 100;
    }
    let d = f.setup.difficulty;
    match d {
        0 => return true,
        1 => rate *= 2,
        2 => return false,
        _ => {}
    }
    if rng.below(100) as i32 > rate {
        return false;
    }
    if f.setup.moon_age == FULL_MOON && rng.below(4) != 1 {
        return d == 1 && rng.below(2) & 1 != 0;
    }
    true
}

/// A fighter for the rules: its place, unit, counters and bits, its life as the action counts it.
fn fighter<'a>(
    i: usize,
    u: &'a Unit,
    hp: i32,
    p: &Place,
    magatama: Option<usize>,
    difficulty: i32,
) -> Fighter<'a> {
    Fighter { counters: p.counters, bits: p.flag, hp, ..Fighter::new(i, u, magatama, difficulty) }
}

/// The targets a skill that strikes at random hits, in the order they are first picked, and how often each: never the
/// same twice in a row while there is another, and a pick past a target's share is lost.
fn random_targets(from: &[usize], hits: u32, rng: &mut Rng) -> Vec<(usize, u32)> {
    let mut list: Vec<(usize, u32)> = Vec::new();
    let n = from.len() as u32;
    if n == 0 {
        return list;
    }
    let most = n + rng.below(2);
    let mut last = None;
    for _ in 0..hits {
        let mut d = from[rng.below(n) as usize];
        while n > 1 && last == Some(d) {
            d = from[rng.below(n) as usize];
        }
        last = Some(d);
        match list.iter_mut().find(|t| t.0 == d) {
            Some(t) if t.1 < most => t.1 += 1,
            Some(_) => {}
            None => list.push((d, 1)),
        }
    }
    list
}

/// The affinities after `row` (none: the first).
fn next_aurora(row: i16) -> i16 {
    let at = AURORA_ROWS.iter().position(|&r| r == row);
    match (at, row) {
        (Some(i), _) => AURORA_ROWS[(i + 1) % AURORA_ROWS.len()],
        (None, 0) => AURORA_ROWS[0],
        _ => row,
    }
}

/// The one a melody is for: the unit with the smallest share of its life, a drawn one of several.
fn weakest(from: &[usize], places: &[Place], rng: &mut Rng) -> Option<usize> {
    let share = |i: usize| u32::from(places[i].unit.hp) * 100 / u32::from(places[i].unit.max_hp).max(1);
    let up: Vec<usize> = from.iter().copied().filter(|&i| places[i].unit.hp != 0).collect();
    let least = up.iter().map(|&i| share(i)).min()?;
    let them: Vec<usize> = up.into_iter().filter(|&i| share(i) == least).collect();
    let n = them.len() as u32;
    Some(them[(rng.below(n * 10) % n) as usize])
}

fn tl_set(t: &mut Times, start: i32, lock: i32, end: i32) {
    let start = start.max(t.lock);
    if lock >= 0 && t.lock < start + lock {
        t.lock = start + lock;
    }
    if end < 0 {
        return;
    }
    if t.end < start + end {
        t.end = start + end;
    }
    if t.end < t.lock {
        t.end = t.lock;
    }
}

/// A unit's centre in the battle: its place plus its centre, scaled and turned with it.
fn centre(f: &Form) -> [f32; 3] {
    let v = f.visual.unwrap_or(crate::unit_visuals::HERO);
    let c = [v.center[0] * v.scale, v.center[1] * v.scale, v.center[2] * v.scale];
    let c = battle_shots::rot_y(heading(f.home_rot), c);
    [f.home[0] + c[0], f.home[1] + c[1], f.home[2] + c[2]]
}

fn flat_dir(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    let (x, z) = (a[0] - b[0], a[2] - b[2]);
    let l = (x * x + z * z).sqrt();
    if l == 0.0 { [0.0, 0.0, 0.0] } else { [x / l, 0.0, z / l] }
}

impl Form {
    /// A place's figure standing at `home` (facing the other way: `back`).
    pub fn new(
        visual: Option<Visual>,
        home: [f32; 3],
        rot: [f32; 4],
        back: bool,
        stock: Option<usize>,
    ) -> Self {
        Self { visual, home, back, stock, rot, home_rot: rot, ..Self::default() }
    }
}

fn encounter(n: i32) -> Option<&'static crate::encounter_tables::Encounter> {
    usize::try_from(n).ok().and_then(|i| ENCOUNTERS.get(i))
}

impl Fight {
    /// The battle as both sides stand: places by number with their units (empty places: none).
    pub fn new(setup: Setup, units: Vec<Option<Unit>>, forms: Vec<Form>) -> Self {
        let mut places = vec![Place::default(); PLACES];
        let (mut players, mut enemies) = (0, 0);
        for (i, u) in units.into_iter().enumerate().take(PLACES) {
            let Some(u) = u else { continue };
            let enemy = ENEMY.contains(&i);
            places[i].flag = IN | if enemy { ENEMY_SIDE } else { 0 };
            places[i].skills_owned = u.skills.clone();
            places[i].unit = u;
            if enemy {
                enemies += 1;
            } else {
                players += 1;
            }
        }
        let mut forms = forms;
        forms.resize(PLACES, Form::default());
        for (i, f) in forms.iter_mut().enumerate() {
            if places[i].flag & IN != 0 {
                f.stat |= F_USED | F_MODEL | F_SHOWN | if i < 4 { F_PLAYER_SIDE } else { F_ENEMY_SIDE };
                if f.visual.is_some_and(|v| v.auto_wait) {
                    log::warn!("place {i}: a self-waiting unit's motion replay is not ported");
                }
                (f.colour, f.alpha, f.pos) = (128, 128, f.home);
            }
        }
        let fight = Self {
            places,
            forms,
            setup,
            phase: 0,
            state: setup.state | if setup.encounter == copies::ENCOUNTER { copies::STAGED } else { 0 },
            order: [-1; ORDER],
            order_index: -1,
            camera: PressCamera { through: true, ..PressCamera::default() },
            players,
            enemies,
            calls: most_calls(setup.encounter),
            ..Self::default()
        };
        let mut f = fight;
        f.enter(3);
        f
    }

    fn alive(&self, i: usize) -> bool {
        self.places.get(i).is_some_and(|p| p.alive())
    }

    fn hero(&self, i: usize) -> bool {
        self.places[i].unit.flag & HERO != 0
    }

    /// One tick, in the original's order: the actions, the target cursor and units, the turn's phases, the press
    /// camera, colours, the timed effects, then the menu.
    pub fn tick(&mut self, pad: Pad, rng: &mut Rng, ev: &mut Vec<Event>) {
        if self.done || self.held {
            return;
        }
        self.pressed = [PAD_CONFIRM, PAD_CANCEL].iter().any(|&b| pad(b, 0, crate::input::Check::Trigger));
        self.actions_tick(rng, ev);
        self.auto_tick(pad, ev);
        self.macca_shown = match self.macca_shown {
            Some(Some(1)) => None,
            Some(Some(n)) => Some(Some(n - 1)),
            m => m,
        };
        // Processes started this tick first run the next one.
        if let Some(t) = self.targets.as_mut().filter(|_| !std::mem::take(&mut self.targets_new)) {
            let mut se = Vec::new();
            t.tick(pad, &mut se);
            ev.extend(se.into_iter().map(Event::Se));
        }
        self.units_tick(rng, ev);
        self.scene_tick(ev);
        self.split_tick(rng, ev);
        self.merging_tick(rng, ev);
        self.changing_tick(ev);
        self.calling_tick(ev);
        self.parts_tick(ev);
        self.main_tick(rng, ev);
        self.shots_tick(rng, ev);
        if self.camera.run {
            self.camera.frame += 1;
            if self.camera.frame > PRESS_CAMERA_END {
                self.camera.run = false;
            }
        }
        self.banner_tick();
        self.colours_tick();
        self.turns_tick();
        self.packets_tick(ev);
        if let Some(m) = self.menu.as_mut().filter(|_| !std::mem::take(&mut self.menu_new)) {
            let mut se = Vec::new();
            m.tick(pad, &mut se);
            ev.extend(se.into_iter().map(Event::Se));
        }
        self.menu_stays = match &self.menu {
            Some(m) if m.stat != battle_menu::CLOSING => MENU_STAYS,
            _ => self.menu_stays.saturating_sub(1),
        };
        // An action process that ended is gone at the end of the next tick.
        self.actions.retain(|a| a.over < 2);
        for a in &mut self.actions {
            if a.over == 1 {
                a.over = 2;
            }
        }
    }

    /// Stop here: something the battle needs next is not ported.
    fn hold(&mut self, what: &str) {
        log::warn!("{what} is not ported: the battle holds here");
        self.held = true;
    }

    // ---- The camera's shots, as far as they move units (the shots themselves are not ported).

    fn shot(&mut self, state: u8) {
        self.shot.change = state;
        if state == SHOT_ENEMY_BAD {
            self.shot.state = 0;
        }
    }

    /// One tick of the camera's shot changes: the shot the acting unit's step asks for, then a change puts held
    /// motions back to waiting and the new shot puts units back where they were placed.
    fn shots_tick(&mut self, rng: &mut Rng, ev: &mut Vec<Event>) {
        self.shot_from_step();
        if self.shot.state != self.shot.change {
            let (old, new) = (self.shot.state, self.shot.change);
            if ![SHOT_SKILL_START, 8, 9, 0, SHOT_SKILL_END].contains(&new) {
                self.restart_motions(ev);
            }
            self.shot.state = new;
            self.shots.state = 0;
            if new == SHOT_START {
                log::warn!("the start shot after the intro is not ported");
            }
            if (SHOT_CLOSE_UP..=SHOT_SCRIPT).contains(&old) && !(SHOT_CLOSE_UP..=SHOT_SCRIPT).contains(&new) {
                ev.push(Event::ViewBack);
            }
            log::debug!("battle: camera shot {new}");
        }
        if matches!(
            self.shot.state,
            SHOT_COMMAND
                ..=SHOT_SKILL_END
                    | battle_shots::TALK_BOTH
                    | battle_shots::TALK_ONE
                    | battle_shots::TALK_HELP
                    | battle_shots::PLAYER_SIDE
                    | SHOT_ENEMY_SIDE
                    | SHOT_ENEMY_BAD
                    | battle_shots::AFTER_SPLIT
                    | battle_shots::CALLING
        ) {
            self.run_shot(rng, ev);
        }
    }

    /// The units as the camera sees them.
    fn bodies(&self) -> Vec<Body> {
        let there = |f: &Form| f.stat & (F_USED | F_MODEL) == F_USED | F_MODEL;
        (0..PLACES)
            .map(|i| {
                let f = &self.forms[i];
                let v = f.visual.unwrap_or(crate::unit_visuals::HERO);
                Body {
                    there: there(f),
                    enemy: f.stat & F_ENEMY_SIDE != 0,
                    id: if self.hero(i) { 0 } else { self.places[i].unit.id },
                    pos: f.pos,
                    home: f.home,
                    heading: heading(f.rot),
                    home_heading: heading(f.home_rot),
                    center: [v.center[0], v.center[1], v.center[2]],
                    r: v.size,
                    h: v.height,
                    scale: v.scale,
                    reach: f.reach,
                    one_shot: v.one_shot,
                    mark: self.marks.get(i).copied().flatten(),
                    shown: None,
                }
            })
            .collect()
    }

    /// The first target of the action under way.
    pub fn target_of_action(&self) -> Option<usize> {
        self.actions.last().filter(|a| a.select != 0).map(|a| a.select.trailing_zeros() as usize)
    }

    /// One tick of the shot on, with the units it moves, turns, shows and hides.
    fn run_shot(&mut self, rng: &mut Rng, ev: &mut Vec<Event>) {
        let mut bodies = self.bodies();
        let before = bodies.clone();
        let commander = usize::try_from(self.order_index)
            .ok()
            .and_then(|i| self.order.get(i))
            .and_then(|&o| usize::try_from(o).ok());
        let action = self.actions.last();
        let user = action.map(|a| a.actor).or(commander).unwrap_or(0);
        let talk = (battle_shots::TALK_BOTH..=battle_shots::TALK_HELP).contains(&self.shot.state);
        let user = if talk { self.talk_view.0 } else { user };
        let info = battle_shots::Info {
            user,
            targets: match &self.targets {
                _ if talk => self.talk_view.1,
                Some(t) if self.shot.state == SHOT_TARGETS => t.all(),
                _ => action.map_or(0, |a| a.select),
            },
            commander,
            turn: self.order_index,
            rounds: self.turn,
            players_turn: self.state & ENEMY_TURN == 0,
            formation: encounter(self.setup.encounter).map_or(0, |e| e.formation.into()),
            skill: action.filter(|a| a.command == C_SKILL).map_or(0, |a| a.index.max(0) as usize),
            poisoned: self.places[user].unit.bad_status & STATUS == POISON,
            returned: self.returned,
            calling: action.is_some_and(|a| a.stock.is_some()),
            interval: self.enemy_gap,
            striking_mark: self.striking_mark,
        };
        if !self.shots.seeded() {
            // The original seeds this generator by the clock; here it follows the battle's, without drawing from it.
            let mut from = *rng;
            self.shots = Shots::new(std::array::from_fn(|_| from.below(u32::MAX) | 1));
        }
        let started = self.shots.state != self.shot.state;
        let next = self.shots.tick(self.shot.state, &mut bodies, &info, rng);
        if let Some(n) = next.filter(|_| self.shot.change == self.shot.state) {
            self.shot.change = n;
        }
        for (i, (b, was)) in bodies.iter().zip(&before).enumerate() {
            let f = &mut self.forms[i];
            if b.pos != was.pos {
                f.pos = b.pos;
            }
            if b.heading != was.heading {
                f.rot = facing(b.heading);
            }
            if let Some(shown) = b.shown.filter(|&s| started || f.shown != Some(s)) {
                f.shown = Some(shown);
                ev.push(Event::Show { place: i, shown });
            }
        }
        if self.shots.on {
            self.view = Some((self.shots.target, self.shots.direction, self.shots.distance, self.shots.fovy));
        }
    }

    /// The shot the current action's step asks for (the unit whose turn it is on the player's side).
    fn shot_from_step(&mut self) {
        let Some(a) = self.actions.last() else { return };
        let seq = a.seq;
        let tea = |f: &mut Self| {
            if seq == NEGO_RESULT {
                f.shot.change = SHOT_NEGO_END;
            }
        };
        if self.order_index == -1 {
            return tea(self);
        }
        let Some(&o) = usize::try_from(self.order_index).ok().and_then(|i| self.order.get(i)) else { return };
        if o < 0 {
            return;
        }
        if self.forms[o as usize].stat & F_PLAYER_SIDE == 0 {
            if seq != COMM {
                tea(self);
            }
            return;
        }
        match seq {
            COMM => self.shot.change = SHOT_COMMAND,
            BAD => {
                self.shot.state = SHOT_COMMAND;
                self.shot.change = SHOT_COMMAND_BAD;
            }
            TARSEL => self.shot(SHOT_TARGETS),
            _ => tea(self),
        }
    }

    /// Units with held motions go back to their waiting motion.
    fn restart_motions(&mut self, ev: &mut Vec<Event>) {
        let waiting: Vec<Event> = (0..self.forms.len()).map(|i| self.wait(i)).collect();
        for (i, f) in self.forms.iter_mut().enumerate() {
            if f.stat & (F_USED | F_MODEL) == F_USED | F_MODEL && f.resizes {
                f.resizes = false;
                f.visual = Some(FLY_FIGURE);
                ev.push(Event::Resized(i));
            }
            if f.stat & (F_USED | F_MODEL) == F_USED | F_MODEL && f.stat & F_STAY != 0 {
                f.stat &= !F_STAY;
                ev.push(waiting[i].clone());
            }
        }
    }

    /// Every unit (or those of one side) back where it was placed.
    fn pop_positions(&mut self, side: Option<u32>) {
        for f in &mut self.forms {
            if f.stat & (F_USED | F_MODEL) == F_USED | F_MODEL && side.is_none_or(|s| f.stat & s != 0) {
                f.pos = f.home;
            }
        }
    }

    /// Whether more enemies come after the last ones fell. (On the easiest difficulty only the certain ones do.)
    fn chains(&self, rng: &mut Rng) -> bool {
        self.chain.is_some_and(|c| match c.chance {
            None => true,
            Some(chance) => self.setup.difficulty != 0 && rng.below(100) < chance,
        })
    }

    /// The next enemies are to come: the battle's turns begin anew, with the party as it stands and what was won so far.
    fn next_wave(&mut self, ev: &mut Vec<Event>) {
        let Some(chain) = self.chain.take() else { return };
        let side = u8::from(self.state & ENEMY_TURN != 0);
        self.banner.show(Label::Message(SAYS_MORE + side, About::Nothing));
        self.state &= !(ENEMY_TURN | BACK_ATTACK | FIRST_STRIKE);
        for p in &mut self.places[PLAYER] {
            // What they did last is kept, but not at whom of the enemies.
            if p.unit.last.target.is_some_and(|t| t.0 == AIMED_AT_ENEMIES) {
                p.unit.last.target = None;
            }
        }
        for i in ENEMY {
            (self.forms[i], self.places[i]) = (Form::default(), Place::default());
        }
        self.enemies = 0;
        self.setup.encounter = chain.encounter;
        self.calls = most_calls(chain.encounter);
        (self.order, self.order_index) = ([-1; ORDER], -1);
        (self.turn, self.escapes, self.end) = (0, 0, 0);
        (self.press.full, self.press.total) = (0, 0);
        self.phase = 2;
        ev.push(Event::Chains(chain));
    }

    /// The next enemies stand: the turns begin.
    pub fn wave_stands(&mut self) {
        self.camera = PressCamera { through: true, ..PressCamera::default() };
        self.enter(3);
    }

    /// The banner: the unit aimed at while one target is chosen.
    fn banner_tick(&mut self) {
        let aimed = self.targets.as_ref().filter(|t| t.one()).map_or(0, Targets::chosen);
        if aimed != 0 {
            let i = aimed.trailing_zeros() as usize;
            let u = &self.places[i].unit;
            // An empty place (a demon is called to it) has no name.
            if u.flag & HERO == 0 && self.forms[i].stat & F_USED != 0 {
                self.banner.show(Label::Demon(u.id));
            }
        }
        self.banner.tick();
    }

    /// The banner is to say `n` of action `k`, in the wording of the side whose turn it is.
    fn say(&mut self, k: usize, n: u8, about: About) {
        self.actions[k].message = Some((n + u8::from(self.state & ENEMY_TURN != 0), about));
    }

    /// What a skill says once used on its targets, at tick `at` of the action.
    fn say_skill(&mut self, k: usize, skill: usize, at: i32, hit: bool, pierced: bool) {
        let (actor, id, select) = (self.actions[k].actor, self.actions[k].id, self.actions[k].select);
        let says = SKILL_SAYS.iter().find(|s| s.0 == skill).filter(|_| match skill {
            PIERCING => hit && pierced,
            CLEARING => hit,
            _ => true,
        });
        if let Some(&(_, n)) = says {
            let about = if skill == 0xE0 { self.speaks_of(actor) } else { About::Nothing };
            self.say(k, n, about);
        }
        let on: Vec<_> =
            (0..PLACES).filter(|i| select & 1 << i != 0).map(|i| &self.places[i].counters).collect();
        if battle_rules::at_limit(skill, &on) {
            self.say(k, SAYS_LIMIT, About::Nothing);
        }
        let Some((mut n, about)) = self.actions[k].message.take() else { return };
        // A unit out of its mind helps the other side.
        if self.actions[k].raves {
            n ^= 1;
        }
        let mut at = at;
        if REVIVALS.contains(&skill) {
            at += REVIVED_SAID_AT;
            tl_set(&mut self.actions[k].times[actor], at, REVIVED_TICKS, REVIVED_TICKS);
        }
        let p = self.add(at, 0, K_MESSAGE, id, actor, n.into(), 0);
        self.packets[p].about = about;
    }

    fn speaks_of(&self, i: usize) -> About {
        About::Unit(self.places[i].unit.id)
    }

    /// What an action under way is called.
    fn name_action(&mut self, k: usize) {
        let a = &self.actions[k];
        let named = NAMES.iter().find(|n| n.0 == a.command);
        let all = self.places[a.actor].skills_owned.contains(&ATTACK_ALL);
        let charmed = self.places[a.actor].unit.bad_status & STATUS == CHARM;
        let panics = self.places[a.actor].unit.bad_status & STATUS == PANIC;
        if a.stock.is_some() {
            self.banner.show(Label::Command(NAME_SUMMON));
        } else if a.command == C_LEAVE && a.actor < PLAYER.end && !panics {
            self.banner.show(Label::Command(NAME_DISMISS));
        } else if a.command == C_ATTACK && all && !charmed {
            self.banner.show(Label::Skill(ATTACK_ALL as u16));
        } else if let Some(&(_, n)) = named {
            self.banner.show(Label::Command(n));
        } else if a.command == C_TALK {
            if a.why == Why::Asked {
                self.banner.show(Label::Skill(a.index as u16));
            }
        } else if let Some(n) = a.item {
            self.banner.show(Label::Item(n));
        } else if a.command == C_SKILL && a.index != NAMELESS {
            self.banner.show(Label::Skill(a.index as u16));
        }
    }

    /// One tick of the units turning toward a direction: a fifth of the angle left, at most a twentieth of a half
    /// turn, until they face it.
    fn turns_tick(&mut self) {
        for f in &mut self.forms {
            let Some((v, ratio)) = f.turn else { continue };
            let dir = forward(f.rot);
            let dot = dir[0] * v[0] + dir[2] * v[2];
            if dot >= TURN_DONE {
                f.turn = None;
                continue;
            }
            let side = dir[2] * v[0] - dir[0] * v[2];
            let most = if f.light { f32::MAX } else { TURN_MOST };
            let a = (dot.clamp(-1.0, 1.0).acos() * ratio).clamp(-most, most);
            let a = if side < 0.0 { -a } else { a };
            f.rot = crate::scene::quat_mul(crate::scene::quat_y(a), f.rot);
        }
    }

    // ---- Phases.

    fn main_tick(&mut self, rng: &mut Rng, ev: &mut Vec<Event>) {
        let mut next = None;
        match self.phase {
            3 if self.scene.is_some()
                || self.split.is_some()
                || self.merging.is_some()
                || self.changing.is_some()
                || self.calling.is_some()
                || self.parts.is_some() => {}
            3 => next = Some(if matches!(self.end, WON | 8) { 11 } else { 5 }),
            5 if self.camera.frame >= PRESS_CAMERA_ON => next = Some(4),
            4 if !self.camera.run => next = Some(6),
            6 => next = (!self.loading).then_some(7),
            7 if self.end == SCENE_NEXT => {
                if !self.packets.iter().any(|p| p.kind == K_SCENE) {
                    if self.places[0].unit.hp == 0 {
                        self.end = 0;
                    } else {
                        next = Some(3);
                    }
                }
            }
            7 => {
                if self.actions.last().is_some_and(|a| a.seq >= CHECK3) {
                    next = Some(8);
                }
            }
            8 => next = Some(9),
            9 if self.phasetime >= END_WAIT => {
                next = if !self.stack_valid() && self.end != 0 {
                    Some(if self.end == CHAIN { 15 } else { 11 })
                } else {
                    Some(10)
                };
            }
            11 => {
                // The ending's process runs one tick and is gone the tick after.
                match self.after {
                    Some(n) if n > 1 => {
                        self.ending_tick(self.ending_length() - n, ev);
                        self.after = Some(n - 1);
                    }
                    Some(_) => self.after = None,
                    None if self.actions.is_empty() => {
                        self.fall_waited += 1;
                        if self.fall_waited > FALL_WAITED_MOST || !self.fall_plays {
                            next = Some(12);
                        }
                    }
                    None => {}
                }
            }
            12 => next = (!self.counting).then_some(13),
            13 => self.done = true,
            15 if self.actions.is_empty() => self.next_wave(ev),
            _ => {}
        }
        self.phasetime = self.phasetime.saturating_add(1);
        let mut n = next;
        while let Some(p) = n {
            n = self.enter_with(p, rng, ev);
        }
    }

    /// As a scene starts, units leaving leave now; of the rest only sounds and the screen's fades go on.
    fn clear_packets(&mut self, ev: &mut Vec<Event>) {
        let kept = |p: &Packet| matches!(p.kind, K_SE | K_VOICE | K_FADE_OUT | K_FADE_IN);
        let (keep, gone): (Vec<_>, Vec<_>) = self.packets.drain(..).partition(kept);
        self.packets = keep;
        for p in gone.iter().filter(|p| p.kind == K_RETURN) {
            self.unit_returns(p.place, p.a != 0, ev);
        }
    }

    fn enter(&mut self, p: u8) {
        let mut ev = Vec::new();
        let mut rng = Rng::default();
        let _ = self.enter_with(p, &mut rng, &mut ev);
    }

    /// Enter phase `p` (its setter); a phase that decides the next one at once returns it.
    fn enter_with(&mut self, p: u8, rng: &mut Rng, ev: &mut Vec<Event>) -> Option<u8> {
        self.phasetime = 0;
        self.phase = p;
        log::debug!("battle: phase {p}");
        match p {
            3 => {
                let asked = std::mem::take(&mut self.asked_scene);
                if asked == merging::SCENE {
                    self.end = 0;
                    self.clear_packets(ev);
                    self.merging = Some(merging::Merging::new());
                }
                if let Some(what) = changing::scene(asked) {
                    self.end = 0;
                    self.clear_packets(ev);
                    self.changing = Some(changing::Changing::new(what));
                }
                if asked == calling::SCENE {
                    self.end = 0;
                    self.clear_packets(ev);
                    self.calling = Some(calling::Calling::new());
                }
                if matches!(asked, parts::COMES_APART | parts::COMES_BACK) {
                    self.end = 0;
                    self.clear_packets(ev);
                    self.parts = Some(parts::Parts::new(asked));
                }
                if asked == copies::SCENE {
                    log::debug!("battle: the boss splits");
                    self.end = 0;
                    self.clear_packets(ev);
                    self.split = Some(copies::Split::new());
                }
                if let Some(s) = self.coming.take() {
                    log::debug!("battle: scene {}", s.number);
                    self.panels = false;
                    self.shot(SHOT_SCENE);
                    self.end = 0;
                    self.scene = Some((s, 0));
                    self.clear_packets(ev);
                }
            }
            5 => {
                self.press_turns();
                self.camera = if self.camera.through {
                    PressCamera { run: false, frame: 100, through: false }
                } else {
                    PressCamera { run: true, frame: 0, through: false }
                };
            }
            6 => {
                if !self.stack_valid() {
                    let from = usize::try_from(self.order_index)
                        .ok()
                        .and_then(|i| self.order.get(i))
                        .map_or(0, |&o| o.max(0) as usize);
                    self.stack.push(Waiting { kind: 0, from, to: 0, data: 0 });
                }
            }
            7 => {
                let w = self.pop();
                self.last_id += 1;
                self.actions.push(Action {
                    id: self.last_id,
                    kind: w.kind,
                    actor: w.from,
                    script: w.data as u16,
                    target: w.to,
                    ..Action::default()
                });
                if self.actions.len() > 4 {
                    self.actions.remove(0);
                }
            }
            9 => {
                self.end_checks();
                if self.end == WON && !self.stack_valid() && self.chains(rng) {
                    self.end = CHAIN;
                }
            }
            10 => return Some(self.turn_checks(rng)),
            11 => {
                log::debug!("battle: over ({})", self.end);
                // The ending's own process runs one tick, or as long as a defeat takes.
                self.ills_end_with_battle();
                self.after = Some(self.ending_length());
                if matches!(self.end, HERO_FELL | ALL_UNABLE) {
                    self.panels = false;
                    ev.push(Event::MusicFade);
                }
            }
            12 => {
                self.panels = false;
                if matches!(self.end, WON | 9) {
                    self.rewards.encounter_item(self.setup.encounter, self.setup.boss_rush);
                }
                if matches!(self.end, WON | 4 | 9) {
                    self.counting = true;
                    ev.push(Event::Results);
                } else {
                    ev.push(Event::MusicFade);
                }
            }
            13 => {
                ev.push(Event::EncounterReset);
            }
            _ => {}
        }
        None
    }

    /// How many ticks the ending's process takes.
    fn ending_length(&self) -> u32 {
        1 + match self.end {
            HERO_FELL => HERO_ENDS_AT,
            ALL_UNABLE => STONE_ENDS_AT,
            _ => 1,
        }
    }

    /// Tick `t` of a defeat: the hero alone sinks down, or the party stands in stone, and the screen goes white.
    fn ending_tick(&mut self, t: u32, ev: &mut Vec<Event>) {
        match (self.end, t) {
            (HERO_FELL, 1) => {
                let f = &mut self.forms[0];
                let own = Fade { base: OWN_COLOUR as u8, target: OWN_COLOUR as u8, ..Fade::default() };
                (f.rgb, f.a, f.tinted) = (own, own, true);
                ev.push(Event::Motion { place: 0, motion: HERO_FALLS, mode: 2, speed: 1.0 });
                self.shot(SHOT_MOVE_IN);
                ev.push(Event::MoveIn(0));
                ev.push(Event::ShowOnly(0));
            }
            (ALL_UNABLE, STONE_VIEW_AT) => self.shot(battle_shots::PLAYER_SIDE),
            (ALL_UNABLE, STONE_MESSAGE_AT) => {
                self.banner.show(Label::Message(SAYS_STONE, self.speaks_of(0)));
            }
            (HERO_FELL, HERO_WHITE_AT) | (ALL_UNABLE, STONE_WHITE_AT) => ev.push(Event::WhiteOut(END_WHITE)),
            _ => {}
        }
    }

    fn side(&self) -> std::ops::Range<usize> {
        if self.state & ENEMY_TURN != 0 { ENEMY } else { PLAYER }
    }

    /// The side's icons, its counters cleared and its order.
    fn press_turns(&mut self) {
        let side = self.side();
        let units: Vec<bool> = side
            .clone()
            .filter(|&i| self.alive(i))
            .map(|i| {
                let u = &self.places[i].unit;
                u.flag & HERO == 0 && DEMON_RULES.get(usize::from(u.id)).is_some_and(|d| d.0 & TWICE != 0)
            })
            .collect();
        self.press = Press::new(&units, self.setup.extra_icon && self.state & ENEMY_TURN == 0);
        for i in side {
            self.places[i].counters[REPEL_PHYSICAL] = 0;
            self.places[i].counters[REPEL_MAGIC] = 0;
        }
        self.end = 0;
        self.set_order();
        log::debug!(
            "battle: {} side, icons {}",
            if self.state & ENEMY_TURN != 0 { "enemy" } else { "player" },
            self.press.total
        );
    }

    fn set_order(&mut self) {
        self.order = [-1; ORDER];
        let units: Vec<(usize, i32)> = self
            .side()
            .filter(|&i| self.alive(i))
            .map(|i| (i, party::stat(&self.places[i].unit, 4)))
            .collect();
        for (k, i) in order(&units).into_iter().enumerate() {
            self.order[k] = i as i8;
        }
        self.order_index = if units.is_empty() { -1 } else { 0 };
    }

    fn entry_valid(&self, w: &Waiting) -> bool {
        let able =
            w.kind != KIND_COUNTER || !NO_COUNTER.contains(&(self.places[w.from].unit.bad_status & STATUS));
        able && self.alive(w.to) && !(self.end != 0 && w.kind != KIND_FALL)
    }

    fn stack_valid(&self) -> bool {
        self.stack.iter().any(|w| self.entry_valid(w))
    }

    fn pop(&mut self) -> Waiting {
        while let Some(w) = self.stack.pop() {
            if self.entry_valid(&w) {
                return w;
            }
        }
        Waiting::default()
    }

    fn end_checks(&mut self) {
        if self.end != 0 {
            return;
        }
        if self.enemies == 0 || !ENEMY.clone().any(|i| self.alive(i)) {
            self.end = WON;
        }
        let unable = PLAYER
            .clone()
            .all(|i| self.places[i].flag & IN == 0 || self.places[i].unit.bad_status & STATUS == 0x400);
        if unable {
            self.end = ALL_UNABLE;
        }
        if self.places[0].unit.hp == 0 || !self.alive(0) {
            self.end = HERO_FELL;
        }
    }

    fn turn_checks(&mut self, rng: &mut Rng) -> u8 {
        if self.stack_valid() {
            return 6;
        }
        self.stack.clear();
        if self.asked_scene != 0 {
            return 3;
        }
        if self.press.left() {
            if self.state & KEEP_ORDER == 0 {
                if self.order_index < 0 {
                    self.set_order();
                } else {
                    self.order_index += 1;
                    while (self.order_index as usize) < ORDER && self.order[self.order_index as usize] < 0 {
                        self.order_index += 1;
                    }
                    if self.order_index as usize >= ORDER {
                        self.set_order();
                    }
                }
            }
            return 6;
        }
        self.wear_off(rng);
        for p in &mut self.places {
            p.counters[PRESS_ACTIONS] = 0;
        }
        if self.state & ENEMY_TURN != 0 {
            self.state &= !(ENEMY_TURN | BACK_ATTACK | FIRST_STRIKE);
            self.turn = (self.turn + 1).min(99);
        } else {
            self.state = self.state & !(BACK_ATTACK | FIRST_STRIKE) | ENEMY_TURN;
        }
        3
    }

    /// At a side's end: the statuses that end by themselves (sleep, panic, bind and charm only on the side that acted).
    fn wear_off(&mut self, rng: &mut Rng) {
        for i in 0..PLACES {
            let p = &self.places[i];
            if p.flag & IN == 0 || !battle_rules::status_wears_off(&p.unit, rng) {
                continue;
            }
            let own_side = (self.state & ENEMY_TURN != 0) == (p.unit.flag & 0x20 != 0);
            let rolled = !matches!(p.unit.bad_status & STATUS, SHOCK | FREEZE);
            if (rolled && !own_side) || p.flag & 0x20 != 0 {
                continue;
            }
            let at = rng.below(WEAR_OFF_WITHIN) as i32;
            self.add_ill_end(at, 0, i);
        }
    }

    /// A unit's status ends at tick `start`.
    fn add_ill_end(&mut self, start: i32, id: u32, d: usize) {
        self.add(start, 0, K_ILL, id, d, 0, 0);
        self.add(start, 0, K_ILL_END_MOTION, id, d, 0, 0);
    }

    /// The motion a place's unit waits in.
    fn waiting(&self, d: usize) -> (i32, f32) {
        let v = self.forms[d].visual.unwrap_or(crate::unit_visuals::HERO);
        let ill = self.forms[d].fallen_wait || self.places[d].unit.bad_status & STATUS & ILL_WAIT != 0;
        let (motion, speed) = if ill { (v.ill_motion, v.ill_speed) } else { (v.wait_motion, v.wait_speed) };
        (motion.into(), speed)
    }

    /// The place's unit goes into the motion it waits in.
    fn wait(&self, place: usize) -> Event {
        let (motion, speed) = self.waiting(place);
        Event::Motion { place, motion, mode: 1, speed }
    }

    // ---- Actions.

    fn actions_tick(&mut self, rng: &mut Rng, ev: &mut Vec<Event>) {
        for k in 0..self.actions.len() {
            if self.held {
                return;
            }
            let a = &self.actions[k];
            if a.over != 0 {
                continue;
            }
            let cur = if a.passed { a.next } else { a.seq };
            if cur == READY && self.actions[..k].iter().any(|b| b.seq <= READY_AFTER) {
                continue;
            }
            if !self.actions[k].passed {
                let ok = self.check(k, rng, ev);
                let a = &mut self.actions[k];
                if ok {
                    a.passed = true;
                }
                a.seqtime = a.seqtime.saturating_add(1).min(0xFFFF);
            } else if self.actions[k].seq == END {
                self.actions[k].over = 1;
            } else {
                let a = &mut self.actions[k];
                (a.seq, a.seqtime, a.seqcnt, a.passed) = (a.next, 0, 0, false);
                a.next = 0;
                self.set(k, rng, ev);
            }
        }
    }

    /// Auto battle is turned on and off while the interface shows it; cancel turns it off as well.
    fn auto_tick(&mut self, pad: Pad, ev: &mut Vec<Event>) {
        if !self.panels || self.talk.is_some() {
            return;
        }
        let trig = |b, context| pad(b, context, crate::input::Check::Trigger);
        let button = trig(PAD_AUTO.0, PAD_AUTO.1);
        if !self.auto && button {
            self.auto = true;
            ev.push(Event::SeNamed("COMSE_SE0E"));
        } else if self.auto && (button || trig(PAD_CANCEL, 0)) {
            self.auto = false;
            ev.push(Event::SeNamed("COMSE_SE0B"));
        } else {
            return;
        }
        log::debug!("battle: auto {}", if self.auto { "on" } else { "off" });
    }

    /// What auto battle would do is not ported: the player chooses.
    fn auto_gives_up(&mut self, k: usize) {
        if self.actions[k].auto {
            (self.auto, self.actions[k].auto) = (false, false);
        }
    }

    /// The menu goes to what the acting unit did last, if that is remembered.
    fn recall(&mut self, k: usize) {
        let a = &self.actions[k];
        let last = self.places[a.actor].unit.last;
        let last = if self.setup.remembers[usize::from(a.auto)] { last } else { LastCommand::default() };
        if let Some(m) = &mut self.menu {
            m.recall(last.command, last.index);
        }
    }

    /// What the acting unit did is remembered (or forgotten: talks, items, calls and the like).
    fn remember(&mut self, a: &Action) {
        let u = &mut self.places[a.actor].unit;
        let plain = a.item.is_none() && a.stock.is_none();
        u.last = match a.command {
            C_ATTACK | C_PASS => LastCommand { command: a.command, index: 0, target: a.aimed },
            C_SKILL if plain && UNREMEMBERED.contains(&a.index) => return,
            C_SKILL if plain && !FORGOTTEN.contains(&a.index) => {
                LastCommand { command: C_SKILL, index: a.index, target: a.aimed }
            }
            _ => LastCommand::default(),
        };
    }

    fn go(&mut self, k: usize, next: u8) -> bool {
        self.actions[k].next = next;
        true
    }

    /// A step's check: whether it is done (its next step set).
    fn check(&mut self, k: usize, rng: &mut Rng, ev: &mut Vec<Event>) -> bool {
        let a = self.actions[k].clone();
        match a.seq {
            NON => {
                self.chance_skill = CHANCE_SKILLS[rng.below(6) as usize];
                let p = &mut self.places[a.actor];
                p.flag &= !battle_ai::CERTAIN_CRITICAL;
                if a.kind == KIND_FALL {
                    return self.go(k, FALL_SCRIPT);
                }
                if a.kind == KIND_COUNTER {
                    if p.flag & RETURNED != 0 {
                        return self.go(k, CHECK1);
                    }
                    let c = Choice {
                        command: C_SKILL,
                        index: a.script.into(),
                        select: 1 << a.target,
                        ..Choice::default()
                    };
                    if let Err(why) = self.skill_ported(a.actor, &c) {
                        self.hold(&format!("a blow struck back ({why})"));
                        return false;
                    }
                    let b = &mut self.actions[k];
                    (b.command, b.index, b.select, b.minded) = (c.command, c.index, c.select, true);
                    return self.go(k, READY);
                }
                if a.kind == KIND_FAILED_ESCAPE {
                    let b = &mut self.actions[k];
                    (b.command, b.index, b.select) = (C_TALK, battle_talk::TALK, 1 << a.target);
                    b.why = Why::FailedEscape;
                    return self.go(k, READY);
                }
                if matches!(a.kind, KIND_BEG | KIND_JOIN_IN) {
                    let b = &mut self.actions[k];
                    (b.command, b.select) = (C_TALK, 1 << a.target);
                    (b.index, b.why) = if a.kind == KIND_BEG {
                        (battle_talk::TALK, Why::Begging)
                    } else {
                        (a.script.into(), Why::JoiningIn)
                    };
                    return self.go(k, READY);
                }
                for c in [ALL_ACTIONS, PRESS_ACTIONS] {
                    p.counters[c] = (p.counters[c] + 1).min(COUNT_MOST);
                }
                if a.kind != 0 {
                    self.hold(&format!("a forced action (kind {})", a.kind));
                    return false;
                }
                if NO_ACTION.contains(&(p.unit.bad_status & STATUS)) {
                    return self.go(k, BAD);
                }
                let (flag, id) = (p.flag, p.unit.id);
                if flag & ENEMY_SIDE == 0 {
                    return self.go(k, if flag & UNCOUNTED == 0 { COMM } else { ATO });
                }
                if self.strikes_up(a.actor, rng) {
                    let b = &mut self.actions[k];
                    (b.command, b.index, b.select) = (C_TALK, battle_talk::TALK, 1);
                    b.why = Why::StrikingUp;
                    return self.go(k, READY);
                }
                let ai = DEVIL_AI.get(usize::from(id));
                self.go(k, if ai.is_none_or(|ai| ai.script == 0) { AI } else { AISCR })
            }
            BAD if a.minded || matches!(self.places[a.actor].unit.bad_status & STATUS, PANIC | CHARM) => {
                self.whim(k, rng) && self.go(k, OUT_OF_MIND)
            }
            BAD => self.lose_turn(k),
            OUT_OF_MIND => {
                if let Some((n, about)) = a.message.filter(|_| a.seqtime == RAVES_SAID_AT) {
                    self.banner.show(Label::Message(n, about));
                }
                let ticks = if matches!(a.command, C_DAZED | C_HURT) { DAZED_TICKS } else { WHIM_TICKS };
                if a.seqtime < ticks {
                    return false;
                }
                self.actions[k].message = None;
                self.go(k, READY)
            }
            COMM => {
                if self.auto && !a.auto {
                    self.actions[k].auto = true;
                    self.recall(k);
                }
                let auto = self.actions[k].auto;
                let Some(m) = &mut self.menu else { return false };
                m.auto = auto;
                if m.stat != battle_menu::CHOSEN {
                    return false;
                }
                let (mut command, mut index) = m.command();
                let mut stock = None;
                if command == C_SUMMON {
                    // So does calling a demon.
                    stock = usize::try_from(index).ok();
                    (command, index) = (C_SKILL, CALL_A_DEMON);
                }
                let quiet = m.wait_se != 0;
                let item = (command == C_ITEM).then_some(index as u16);
                if item.is_some() {
                    // An item works as a skill.
                    let skill = ITEMS.get(index as usize).map_or(0, |i| i.skill);
                    let skill = if index == CHANCE_ITEM { self.chance_skill } else { skill };
                    (command, index) = (C_SKILL, i32::from(skill));
                }
                {
                    let a = &mut self.actions[k];
                    (a.command, a.index, a.item, a.stock) = (command, index, item, stock);
                }
                match command {
                    C_TALK if !battle_talk::begins(index) => {
                        log::warn!("talking with skill {index:#x} is not ported: it is refused");
                        ev.push(Event::Se(battle_menu::SE_REFUSED));
                        if let Some(m) = &mut self.menu {
                            m.stat = battle_menu::CHOOSING;
                        }
                        false
                    }
                    C_SKILL
                        if stock.is_none()
                            && let Err(why) = self.choosable(a.actor, index, item.is_some()) =>
                    {
                        log::warn!("skill {index:#x} ({why}) is not ported: it is refused");
                        ev.push(Event::Se(battle_menu::SE_REFUSED));
                        self.auto_gives_up(k);
                        if let Some(m) = &mut self.menu {
                            m.stat = battle_menu::CHOOSING;
                        }
                        false
                    }
                    C_ATTACK | C_SKILL | C_TALK => {
                        if !auto {
                            ev.push(Event::Se(battle_menu::SE_CHOSEN));
                        }
                        self.go(k, TARSEL)
                    }
                    C_ESCAPE | C_PASS | C_LEAVE => {
                        if !quiet && !auto {
                            ev.push(Event::Se(battle_menu::SE_CHOSEN));
                        }
                        if let Some(m) = &mut self.menu {
                            m.close();
                        }
                        self.go(k, READY)
                    }
                    _ => {
                        log::warn!("battle command {command} (value {index:#x}) is not ported");
                        if let Some(m) = &mut self.menu {
                            m.stat = battle_menu::CHOOSING;
                        }
                        false
                    }
                }
            }
            AISCR if a.gives_up => {
                self.actions[k].times = self.fresh_times();
                self.go(k, GIVE_UP)
            }
            GIVE_UP => self.go(k, CHECK1),
            AISCR if a.command == C_SCENE => {
                self.actions[k].times = self.fresh_times();
                self.go(k, CHECK1)
            }
            AI | AISCR => self.running.is_none() && self.go(k, READY),
            TARSEL if self.auto && !a.auto => {
                // Turned on over the targets: the menu chooses again.
                self.targets = None;
                self.actions[k].auto = true;
                if let Some(m) = &mut self.menu {
                    m.stat = battle_menu::CHOOSING;
                }
                self.recall(k);
                self.actions[k].seq = COMM;
                false
            }
            TARSEL => {
                let Some(t) = &self.targets else { return false };
                match t.stat {
                    battle_menu::TARGET_BACK => {
                        self.targets = None;
                        if let Some(m) = &mut self.menu {
                            m.stat = battle_menu::CHOOSING;
                        }
                        self.actions[k].seq = COMM;
                        false
                    }
                    battle_menu::TARGET_CHOSEN => {
                        let select = t.chosen();
                        if a.command == C_SKILL && a.stock.is_none() && !self.worth(&a, select) {
                            ev.push(Event::Se(battle_menu::SE_REFUSED));
                            self.auto_gives_up(k);
                            if let Some(t) = &mut self.targets {
                                t.stat = battle_menu::TARGET_CHOOSING;
                            }
                            return false;
                        }
                        self.actions[k].aimed = t.at();
                        self.targets = None;
                        self.actions[k].select = select;
                        if !a.auto {
                            ev.push(Event::Se(battle_menu::SE_CHOSEN));
                        }
                        if let Some(m) = &mut self.menu {
                            m.close();
                        }
                        self.menu = None;
                        self.go(k, READY)
                    }
                    _ => false,
                }
            }
            READY => {
                // Its unit is heard; a skill's sounds and effect are readied a step a tick.
                if a.seqcnt == 0
                    && let Some(n) = a.sound
                {
                    self.add(0, 0, K_SE, a.id, a.actor, n, 0);
                }
                if a.seqcnt < 5 {
                    let look =
                        (a.command == C_SKILL).then(|| SKILL_LOOKS[a.index as usize]).filter(|l| l.effect);
                    self.actions[k].seqcnt = match (a.seqcnt, look) {
                        (0, Some(l)) => {
                            if l.sound.is_some() {
                                1
                            } else {
                                3
                            }
                        }
                        (1, _) => 2,
                        (2, _) => 3,
                        _ => 5,
                    };
                    return false;
                }
                if a.timer != 0 && a.seqtime < a.timer {
                    return false;
                }
                let next = match a.command {
                    C_ATTACK | C_SKILL => SKILL,
                    C_ESCAPE => ESCAPE,
                    C_LEAVE => LEAVE,
                    C_TALK => TALKING,
                    _ => WAIT,
                };
                if let Some((n, about)) = self.actions[k].message.take() {
                    self.banner.show(Label::Message(n, about));
                }
                self.go(k, next)
            }
            SKILL | WAIT | LEAVE => self.go(k, CHECK1),
            TALKING => a.talk_result != 0 && self.go(k, NEGO_RESULT),
            ESCAPE => match (a.seqtime / ESCAPE_STEP, a.escaped) {
                (1, false) => {
                    self.actions[k].packettime = 0;
                    self.go(k, CHECK1)
                }
                (2, true) => {
                    self.actions[k].packettime = 0x1E;
                    ev.push(Event::WhiteOut(ESCAPE_FADE));
                    self.add(0, 0, K_SE, a.id, a.actor, SE_FALL, 0);
                    tl_set(&mut self.actions[k].times[a.actor], 0, ESCAPE_TICKS, ESCAPE_TICKS);
                    self.go(k, CHECK1)
                }
                _ => false,
            },
            FALL_SCRIPT => {
                if self.running.is_some() {
                    return false;
                }
                self.add(0, 0, K_COLOUR, a.id, a.actor, SCRIPTED_FADE, 0);
                self.add(SCRIPTED_FADE, 0, K_ALPHA, a.id, a.actor, SCRIPTED_FADE, 0);
                self.add(SCRIPTED_GONE_AT, 0, K_RETURN, a.id, a.actor, 1, 0);
                tl_set(&mut self.actions[k].times[a.actor], 0, FALL_TICKS, FALL_TICKS);
                self.go(k, CHECK1)
            }
            CHECK1 if a.analyzing => {
                if self.pressed {
                    let b = &mut self.actions[k];
                    (b.analyzing, b.packettime) = (false, ANALYZE_AFTER);
                    self.analyzed = None;
                }
                false
            }
            CHECK1 => {
                if a.packettime > PACKET_WAIT {
                    self.actions[k].packettime -= 1;
                    return false;
                }
                for i in 0..ORDER {
                    let o = self.order[i];
                    if o >= 0 && !self.alive(o as usize) {
                        self.order[i] = -1;
                    }
                }
                self.asks_to_talk(&a, rng);
                self.remember(&a);
                let actor_dead =
                    a.times[a.actor].hp == 0 && battle_rules::can_fall(0, &self.places[a.actor].unit);
                if !actor_dead && self.forms[a.actor].motion_end == 3 {
                    self.forms[a.actor].stat |= F_STAY;
                }
                if a.kind != KIND_FALL {
                    for i in ENEMY {
                        let falls = self.forms[i].stat & F_USED != 0
                            && a.times[i].hp == 0
                            && battle_rules::can_fall(0, &self.places[i].unit);
                        let script = self.fall_script(i);
                        if falls && script != 0 {
                            let data = i32::from(script);
                            self.stack.push(Waiting { kind: KIND_FALL, from: i, to: 0, data });
                        }
                    }
                }
                self.go(k, CHECK3)
            }
            CHECK3 => {
                if self.packets.iter().any(|p| p.id == a.id) {
                    return false;
                }
                self.go(k, ATO)
            }
            ATO => self.go(k, END),
            END => true,
            s => {
                log::warn!("battle action step {s} is not ported");
                self.go(k, CHECK1)
            }
        }
    }

    /// A step's start.
    fn set(&mut self, k: usize, rng: &mut Rng, ev: &mut Vec<Event>) {
        let seq = self.actions[k].seq;
        let actor = self.actions[k].actor;
        if matches!(seq, COMM | READY | BAD) {
            self.panels = true;
        }
        match seq {
            COMM => {
                let p = &self.places[actor];
                let can = self.state & NO_LEAVE == 0
                    && usize::try_from(self.setup.encounter)
                        .ok()
                        .and_then(|i| ENCOUNTERS.get(i))
                        .is_none_or(|e| e.escape != 1);
                self.menu_new = true;
                self.menu = Some(Menu::new(
                    p.unit.flag & HERO != 0,
                    self.listed_skills(actor, can),
                    listed_talks(&p.unit),
                    self.listed_items(can),
                    self.listed_stock(),
                    can,
                    mute(&p.unit),
                ));
                self.actions[k].auto = self.auto;
                self.recall(k);
            }
            TARSEL => {
                self.actions[k].select = 0;
                let (command, index) = (self.actions[k].command, self.actions[k].index);
                let (kind, valid) = if self.actions[k].stock.is_some() {
                    (0, self.call_places(actor))
                } else if command == C_TALK {
                    (0, battle_ai::valid_targets(&self.places, actor, 0, 2, 0))
                } else {
                    let (kind, area, rule) =
                        battle_ai::target_kind(&self.places, actor, command, index, false);
                    (kind, battle_ai::valid_targets(&self.places, actor, kind, area, rule))
                };
                let (own, others): (Vec<_>, Vec<_>) = valid.into_iter().partition(|&i| i < 4);
                let others = others.into_iter().map(|i| (i, self.forms[i].home[0])).collect();
                self.targets_new = true;
                let mut targets = Targets::new(kind, own, others);
                let auto = self.actions[k].auto;
                if auto || self.setup.remembers[0] {
                    targets.recall(self.places[actor].unit.last.target);
                }
                targets.auto = auto;
                self.targets = Some(targets);
            }
            AI | AISCR => {
                if let Some(c) = self.enemy_choice(actor, rng) {
                    self.take_choice(k, c);
                }
            }
            READY => self.ready(k, rng, ev),
            TALKING => self.talk_start(k, ev),
            NEGO_RESULT if !self.actions[k].gives_up => self.talk_result(k, rng, ev),
            GIVE_UP => {
                let id = self.actions[k].id;
                log::debug!("battle: place {actor} ends its side's turn");
                self.add(0, 0, K_OLD_PRESS, id, actor, 0, 0);
                // Every icon goes, as when an action is sent back.
                self.add_press(id, actor, Outcome::Repel);
                ev.push(self.wait(actor));
            }
            FALL_SCRIPT => {
                self.actions[k].times = self.fresh_times();
                let n = self.actions[k].script;
                match &self.scripts {
                    Some(file) => {
                        log::debug!("battle: place {actor} fell: its script {n}");
                        self.running = Some(Running::at_fall(file, n, self.situation(actor)));
                    }
                    None => self.hold(&format!("fall script {n}, whose file is missing,")),
                }
            }
            OUT_OF_MIND => {
                self.shot(if self.state & ENEMY_TURN != 0 { SHOT_ENEMY_BAD } else { SHOT_COMMAND_BAD });
                self.shot.state = 0;
            }
            SKILL => {
                self.attack(k, rng);
                let change = std::mem::take(&mut self.macca_change);
                if change != 0 {
                    ev.push(Event::Macca(change));
                }
            }
            LEAVE => {
                let id = self.actions[k].id;
                if self.state & ENEMY_TURN != 0 {
                    self.shot(SHOT_ENEMY_SIDE);
                }
                self.places[actor].flag |= LEAVING;
                self.add(0, 0, K_COLOUR, id, actor, LEAVE_FADE, 0);
                self.add(LEAVE_CLEAR_AT, 0, K_ALPHA, id, actor, LEAVE_FADE, 0);
                self.add(LEAVE_GONE_AT, 0, K_RETURN, id, actor, 0, 0);
                tl_set(&mut self.actions[k].times[actor], 0, LEAVE_TICKS, LEAVE_TICKS);
                self.add(LEAVE_PRESS_AT, 0, K_OLD_PRESS, id, actor, 0, 0);
                self.add_press_at(LEAVE_PRESS_AT, id, actor, Outcome::Return);
            }
            WAIT if self.actions[k].command == C_HURT => self.curse_hurts(k, rng),
            WAIT => {
                let id = self.actions[k].id;
                self.add(0, 0, K_OLD_PRESS, id, actor, 0, 0);
                let dazed = self.actions[k].command == C_DAZED;
                self.add_press(id, actor, if dazed { Outcome::Normal } else { Outcome::Pass });
                tl_set(&mut self.actions[k].times[actor], 0, PASS_TICKS, PASS_TICKS);
            }
            ESCAPE => {
                self.escapes = (self.escapes + 1).min(0xFF);
                let id = self.actions[k].id;
                self.add(0, 0, K_OLD_PRESS, id, actor, 0, 0);
                self.add_press(id, actor, Outcome::Escape);
                if can_escape(self, rng) {
                    self.end = ESCAPED;
                    self.actions[k].escaped = true;
                    log::debug!("battle: escaped");
                } else if self.places[actor].flag & (ENEMY_SIDE | UNCOUNTED) == 0 && actor < 4 {
                    let times = self.actions[k].times;
                    let cand: Vec<usize> = ENEMY
                        .filter(|&i| {
                            self.alive(i)
                                && !(times[i].hp == 0 && battle_rules::can_fall(0, &self.places[i].unit))
                        })
                        .filter(|&i| !NO_ESCAPE.contains(&(self.places[i].unit.bad_status & STATUS)))
                        .collect();
                    if !cand.is_empty() {
                        let n = rng.below(cand.len() as u32) as usize;
                        self.stack.push(Waiting { kind: 3, from: cand[n], to: actor, data: 0 });
                    }
                    log::debug!("battle: escape failed");
                }
            }
            CHECK1 => self.check1(k, rng),
            _ => {}
        }
    }

    /// Whether the battle can be left as far as the encounter goes.
    fn can_leave(&self) -> bool {
        self.state & NO_LEAVE == 0
            && usize::try_from(self.setup.encounter)
                .ok()
                .and_then(|i| ENCOUNTERS.get(i))
                .is_none_or(|e| e.escape != 1)
    }

    /// The enemy at `me` chooses by its table, or the flee script before it. A script of its own is started and
    /// chooses later (`script_tick`).
    /// The skills in place `i`'s command menu, each with the reason it is refused (0: none).
    fn listed_skills(&self, i: usize, can_leave: bool) -> Vec<(u16, u8)> {
        let u = &self.places[i].unit;
        let code = |s: usize, r: &battle_rules::SkillRule| match battle_rules::can_use(u, s) {
            _ if s == TRAFURI && !can_leave => 1,
            battle_rules::Usable::Sealed => 5,
            battle_rules::Usable::Yes if r.flag & 2 != 0 && self.state & 4 != 0 => 2,
            battle_rules::Usable::Yes => u8::from(r.flag & 1 != 0 && self.state & NO_LEAVE != 0),
            _ => 3,
        };
        let own = u.skills.iter().filter_map(|&s| usize::try_from(s).ok()).filter(|&s| s != 0);
        own.filter_map(|s| {
            let r = battle_rules::rule(s).filter(|r| r.listed != 0)?;
            Some((s as u16, code(s, r)))
        })
        .collect()
    }

    /// The items in the hero's command menu, each with the reason it is refused (0: none).
    fn listed_items(&self, can_leave: bool) -> Vec<(u16, u8)> {
        let there = |i: &(usize, &crate::item_tables::Item)| {
            i.1.used & 2 != 0 && self.items.get(i.0).is_some_and(|&n| n != 0)
        };
        ITEMS
            .iter()
            .enumerate()
            .filter(there)
            .map(|(n, i)| {
                let code = if i.skill as usize == TRAFURI && !can_leave {
                    1
                } else if i.flag & 8 != 0 && self.state & 4 != 0 {
                    2
                } else {
                    u8::from(i.flag & 1 != 0 && self.state & NO_LEAVE != 0)
                };
                (n as u16, code)
            })
            .collect()
    }

    /// The units of the stock for the menu; those that fell are refused.
    fn listed_stock(&self) -> Vec<(u16, u8)> {
        let fell = |u: &Unit| u.hp == 0 || u.bad_status == DEAD;
        self.stock.iter().map(|(k, u)| (*k as u16, if fell(u) { 4 } else { 0 })).collect()
    }

    /// Where a unit of the stock may be called to: the first empty place after the first unit, which is then set out
    /// beside the one before it; with none empty, another's place.
    fn call_places(&mut self, actor: usize) -> Vec<usize> {
        if self.players > 3 {
            return battle_ai::valid_targets(&self.places, actor, 0, 1, 2);
        }
        let Some(i) = (1..PLAYER.end).find(|&i| self.forms[i].stat & F_USED == 0) else { return Vec::new() };
        let last = self.forms[i - 1].clone();
        let mut at = last.home;
        at[0] += last.visual.map_or(crate::unit_visuals::HERO.size, |v| v.size) + CALL_ASIDE;
        let f = &mut self.forms[i];
        (f.home, f.pos, f.rot, f.home_rot) = (at, at, last.home_rot, last.home_rot);
        vec![i]
    }

    /// The skills of the items at hand.
    fn item_skills(&self) -> Vec<usize> {
        let mut v: Vec<usize> = CHANCE_SKILLS.iter().map(|&s| s.into()).collect();
        v.push(CALL_A_DEMON as usize);
        v.extend(self.listed_items(true).iter().map(|i| usize::from(ITEMS[usize::from(i.0)].skill)));
        v
    }

    /// Whether skill `skill` may be chosen by the player: its targets and what it does are ported.
    fn choosable(&self, actor: usize, skill: i32, item: bool) -> Result<(), &'static str> {
        let paid = |s| battle_rules::can_use(&self.places[actor].unit, s) == battle_rules::Usable::Yes;
        if !item && !usize::try_from(skill).is_ok_and(paid) {
            return Err("its user cannot pay or is sealed");
        }
        let (kind, area, rule) = battle_ai::target_kind(&self.places, actor, C_SKILL, skill, false);
        let stock = battle_rules::rule(skill as usize).is_some_and(|r| r.target_area & 0xF == 1);
        if stock || rule & 0xC != 0 {
            return Err("its targets out of the battle");
        }
        let valid = battle_ai::valid_targets(&self.places, actor, kind, area, rule);
        let all = valid.iter().fold(0, |m, &i| m | 1 << i);
        // The way to a single target is looked at once it is chosen.
        let any =
            |select| self.skill_ported(actor, &Choice { command: C_SKILL, index: skill, select, summon: 0 });
        if kind != 0 {
            return any(all);
        }
        valid.iter().map(|&i| any(1 << i)).find(Result::is_ok).unwrap_or_else(|| any(all))
    }

    /// Whether the chosen skill does something for its chosen targets (and is ported for them).
    fn worth(&self, a: &Action, select: u16) -> bool {
        let c = Choice { command: C_SKILL, index: a.index, select, summon: 0 };
        if let Err(why) = self.skill_ported(a.actor, &c) {
            log::warn!("skill {:#x} on places {select:#x} ({why}) is not ported: it is refused", a.index);
            return false;
        }
        let on: Vec<_> = (0..PLACES)
            .filter(|i| select & 1 << i != 0)
            .map(|i| (&self.places[i].unit, &self.places[i].counters))
            .collect();
        battle_rules::pointless(a.index as usize, &on) == 0
    }

    /// What an enemy's choice or script goes by.
    fn situation(&self, me: usize) -> Situation {
        Situation {
            me,
            turn: self.turn,
            state: self.state,
            players: self.players,
            enemies: self.enemies,
            hero_level: i32::from(self.places[0].unit.level),
            difficulty: self.setup.difficulty,
            open: self.open_places(),
            ..Situation::default()
        }
    }

    /// The script the enemy at place `i` runs as it falls (0: none).
    fn fall_script(&self, i: usize) -> u16 {
        let p = &self.places[i];
        if p.flag & ENEMY_SIDE == 0 {
            return 0;
        }
        DEVIL_AI.get(usize::from(p.unit.id)).map_or(0, |ai| ai.dead_script)
    }

    /// The ported scene the fall of the enemy at place `i` leads to.
    fn fall_scene(&self, i: usize) -> Option<&'static FallScene> {
        let p = &self.places[i];
        if p.flag & ENEMY_SIDE == 0 {
            return None;
        }
        battle_events::scene(DEVIL_AI.get(usize::from(p.unit.id))?.dead_event)
    }

    /// One tick of the scene a fall led to.
    fn scene_tick(&mut self, ev: &mut Vec<Event>) {
        let Some((s, at)) = self.scene else { return };
        self.scene = Some((s, at + 1));
        let t = at - SCENE_START;
        if t == -1 {
            for i in ENEMY {
                if self.forms[i].stat & F_USED != 0 && self.places[i].unit.bad_status & STATUS != 0 {
                    self.add_ill_end(0, 0, i);
                }
            }
            if let Some((pack, _)) = s.pack {
                ev.push(Event::PackLoads(pack));
            }
            ev.push(Event::SeNamed(s.sound));
        }
        if t < 0 {
            return;
        }
        let there = |i: usize| self.forms[i].stat & F_USED != 0;
        let Some(place) = s.place().filter(|&i| there(i)).or_else(|| ENEMY.clone().find(|&i| there(i)))
        else {
            (self.scene, self.end) = (None, s.end);
            return;
        };
        if t >= s.length {
            log::debug!("battle: scene {} is over", s.number);
            ev.push(Event::ModelCamera(None));
            (self.scene, self.end) = (None, s.end);
            return;
        }
        if t == 0 && (s.alone || s.enemies) {
            self.pop_positions(None);
            self.turn_home();
            ev.push(if s.enemies { Event::ShowEnemies } else { Event::ShowOnly(place) });
            ev.push(Event::Motion { place, motion: APART_MOTION, mode: 2, speed: 1.0 });
            for &item in s.pack.map_or(&[][..], |p| p.1) {
                let what = Effect::Pack { event: s.pack.map_or(0, |p| p.0), item };
                ev.push(Event::Effect {
                    what,
                    place,
                    ticks: 0,
                    user: place,
                    on_enemies: true,
                    target: place,
                });
            }
            if let Some((white, ticks)) = s.white {
                self.add(white, 0, K_FADE_OUT, 0, place, ticks, 0);
            }
        }
        if s.gone_at == Some(t) {
            ev.push(Event::ShowOnly(PLACES));
        }
        if let Some(&(_, model, points)) = s.cameras.iter().find(|c| c.0 == t) {
            let event = s.pack.map_or(0, |p| p.0);
            ev.push(Event::ModelCamera(Some((event, model, points))));
        }
        if let Some((_, ticks, range)) = s.shake.filter(|k| k.0 == t) {
            ev.push(Event::Shake { ticks, range });
        }
        if let Some((target, direction)) = battle_events::view(s.number, t) {
            ev.push(Event::Look { target, direction });
        }
    }

    fn enemy_choice(&mut self, me: usize, rng: &mut Rng) -> Option<Choice> {
        let Some(ai) = DEVIL_AI.get(usize::from(self.places[me].unit.id)) else {
            self.hold(&format!("the AI of demon {}", self.places[me].unit.id));
            return None;
        };
        let s = self.situation(me);
        let choice = match (ai.script, &self.scripts) {
            (0, _) => battle_ai::run(ai, &mut self.places, &s, rng),
            (FLEE_SCRIPT, _) => {
                let can = self.can_leave();
                battle_ai::flee_or_table(ai, &mut self.places, &s, can, rng)
            }
            (n, None) => {
                self.hold(&format!("enemy AI script {n}, whose file is missing,"));
                return None;
            }
            (n, Some(file)) => {
                self.running = Some(Running::new(file, n, s));
                return None;
            }
        };
        self.accept(&s, Some(choice))
    }

    /// A choice, unless it needed something not ported: then the battle holds.
    fn accept(&mut self, s: &Situation, choice: Option<Choice>) -> Option<Choice> {
        if let Some(what) = s.missing.take() {
            let id = self.places[s.me].unit.id;
            self.hold(&format!("the choice of demon {id}: {what}"));
            return None;
        }
        choice
    }

    /// Give action `k` what its enemy chose, or hold when that is not ported.
    fn take_choice(&mut self, k: usize, c: Choice) {
        if c.command == C_SKILL {
            if let Err(why) = self.skill_ported(self.actions[k].actor, &c) {
                return self.hold(&format!("enemy skill {:#x} ({why})", c.index));
            }
        } else if !matches!(c.command, C_ATTACK | C_PASS | C_LEAVE | battle_ai::NOTHING) {
            return self.hold(&format!("enemy command {}", c.command));
        }
        let a = &mut self.actions[k];
        (a.command, a.index, a.select, a.summon) = (c.command, c.index, c.select, c.summon);
    }

    /// One tick of the script an enemy is choosing by, if one runs. Its action goes on once it has ended.
    pub fn script_tick(&mut self, stage: &mut dyn battle_script::Stage, rng: &mut Rng) {
        let Some(mut run) = self.running.take() else { return };
        let me = run.s.me;
        let Some(ai) = DEVIL_AI.get(usize::from(self.places[me].unit.id)) else { return };
        let mut keep_order = self.state & KEEP_ORDER != 0;
        let mut numbers_end = false;
        let mut around = battle_script::Around {
            encounter: self.setup.encounter,
            can_leave: self.can_leave(),
            moon_age: self.setup.moon_age,
            keep_order: &mut keep_order,
            step: &mut self.script_step,
            panels: &mut self.panels,
            numbers_end: &mut numbers_end,
        };
        let now = run.tick(ai, &mut self.places, &mut around, stage, rng);
        if numbers_end {
            self.packets.retain(|p| !matches!(p.kind, K_NUMBER | K_WORD));
        }
        self.state = self.state & !KEEP_ORDER | if keep_order { KEEP_ORDER } else { 0 };
        if let Some(view) = now.looked {
            self.pop_positions(None);
            self.turn_home();
            self.shot(match view {
                battle_script::View::Fixed => SHOT_SCRIPT,
                battle_script::View::One => SHOT_CLOSE_UP,
                battle_script::View::Side => SHOT_SIDE,
            });
        }
        match now.ended {
            None => self.running = Some(run),
            Some(choice) => {
                let k = self.actions.iter().position(|a| a.actor == me && a.seq == AISCR);
                // (A fall's script has no action to give.)
                let choice = self.accept(&run.s, choice);
                if let (scene @ 1.., false, Some(k)) = (now.scene, self.held, k) {
                    if matches!(
                        scene,
                        copies::SCENE
                            | merging::SCENE
                            | calling::SCENE
                            | parts::COMES_APART
                            | parts::COMES_BACK
                    ) || changing::scene(scene).is_some()
                    {
                        self.asked_scene = scene;
                        self.actions[k].command = C_SCENE;
                    } else {
                        self.hold(&format!("scene {scene} of a battle"));
                    }
                } else if let (true, false, Some(k)) = (now.gave_up, self.held, k) {
                    self.actions[k].gives_up = true;
                } else if let (Some(c), Some(k)) = (choice, k) {
                    self.take_choice(k, c);
                }
            }
        }
    }

    // ---- Talks.

    /// Where the enemies struck first, one may talk to the hero instead of acting: once in a battle.
    fn strikes_up(&mut self, i: usize, rng: &mut Rng) -> bool {
        let (u, hero) = (&self.places[i].unit, &self.places[0].unit);
        if SILENT_AREAS.contains(&self.setup.area)
            || self.state & (NO_LEAVE | FIRST_STRIKE | BACK_ATTACK | STRUCK_UP) != FIRST_STRIKE
            || self.setup.moon_age == FULL_MOON
            || !crate::talk_tables::TALKERS[usize::from(u.id).min(383)].strikes_up
            || SILENT.contains(&u.id)
            || !battle_talk::talks(u)
            || !battle_talk::talks(hero)
        {
            return false;
        }
        let comes = rng.below(100) < STRIKE_UP_CHANCE / self.enemies.max(1) as u32;
        if comes {
            self.state |= STRUCK_UP;
        }
        comes
    }

    /// After the player's unit acted: the last enemy, badly hurt by it, may beg for its life; others may want what a
    /// talk that brought something gave.
    fn asks_to_talk(&mut self, a: &Action, rng: &mut Rng) {
        let actor = a.actor;
        let kept = SILENT_AREAS.contains(&self.setup.area)
            || self.state & NO_LEAVE != 0
            || self.setup.moon_age == FULL_MOON;
        if kept || actor >= PLAYER.end || !self.alive(actor) || self.places[actor].flag & UNCOUNTED != 0 {
            return;
        }
        let user = &self.places[actor].unit;
        let talks = |u: &Unit| battle_talk::talks(u);
        if !talks(user) {
            return;
        }
        let shown = |i: usize| {
            self.forms[i].stat & (F_USED | F_SHOWN) == F_USED | F_SHOWN
                && self.places[i].flag & (IN | LEAVING) == IN
                && !(a.times[i].hp <= 0 && battle_rules::can_fall(0, &self.places[i].unit))
        };
        let other = |u: &Unit| user.flag & HERO != 0 || user.id != u.id;
        let row = |u: &Unit| &crate::talk_tables::TALKERS[usize::from(u.id).min(383)];
        if matches!(a.command, C_ATTACK | C_SKILL | C_ITEM) && self.enemies == 1 {
            for i in ENEMY.filter(|&i| a.select & 1 << i != 0 && shown(i)) {
                let u = &self.places[i].unit;
                if !row(u).begs || SILENT.contains(&u.id) {
                    continue;
                }
                if a.times[i].hp * 100 / i32::from(u.max_hp).max(1) > BEG_LIFE {
                    break;
                }
                if !other(u) || !talks(u) {
                    continue;
                }
                if self.places[0].unit.level < u.level {
                    break;
                }
                if rng.below(100) < BEG_CHANCE {
                    self.stack.push(Waiting { kind: KIND_BEG, from: i, to: actor, data: 0 });
                    return;
                }
            }
        }
        if a.command != C_TALK || !a.talk_paid {
            return;
        }
        for i in ENEMY.filter(|&i| a.select & 1 << i == 0 && shown(i)) {
            let u = &self.places[i].unit;
            let held =
                PLAYER.clone().any(|p| self.places[p].flag & IN != 0 && self.places[p].unit.id == u.id)
                    || self.stock.iter().any(|s| s.1.id == u.id);
            if self.places[i].flag & HAS_ASKED != 0 || !row(u).joins_in || !other(u) || held || !talks(u) {
                continue;
            }
            if rng.below(100) < JOIN_IN_CHANCE {
                self.places[i].flag |= HAS_ASKED;
                self.stack.push(Waiting { kind: KIND_JOIN_IN, from: i, to: actor, data: a.index });
                return;
            }
        }
    }

    /// Where one stands before the one at `t`, straight in front of it (and further back, by twice its size).
    fn in_front(&self, i: usize, t: usize, behind: bool, helper: bool) -> ([f32; 3], [f32; 3]) {
        let (fi, ft) = (&self.forms[i], &self.forms[t]);
        let visual = |f: &Form| f.visual.unwrap_or(crate::unit_visuals::HERO);
        let (vi, vt) = (visual(fi), visual(ft));
        // (A helper's reach is that of its waiting motion, scaled.)
        let reach = if helper { TALK_REACH * vi.scale } else { TALK_REACH / vi.scale };
        let aside = if behind { 2.0 * vi.scale * vi.size } else { 0.0 };
        let dist = vt.scale * vt.size + aside + TALK_REACH + self.talk_room(i, t, reach);
        let d = forward(ft.rot).map(|v| -v);
        ([ft.pos[0] + d[0] * dist, fi.home[1], ft.pos[2] + d[2] * dist], d.map(|v| -v))
    }

    /// The room a talker keeps for itself: more the more it differs in height.
    fn talk_room(&self, i: usize, t: usize, reach: f32) -> f32 {
        let (fi, ft) = (&self.forms[i], &self.forms[t]);
        let visual = |f: &Form| f.visual.unwrap_or(crate::unit_visuals::HERO);
        let (vi, vt) = (visual(fi), visual(ft));
        let (ci, ct) = (centre(fi), centre(ft));
        let (yi, yt) = (ci[1] - vi.scale * vi.height * 0.25, ct[1] - vt.scale * vt.height * 0.25);
        let slope = battle_shots::atan2((yi - yt).abs(), 100.0);
        let p = if yi > yt { (slope * 50.0).min(50.0) } else { (slope * 100.0).min(100.0) };
        ((vi.size - reach) * vi.scale).max(vi.scale * vi.center[2] + p + 100.0)
    }

    /// Whoever is talked to turns to the talker.
    fn listen(&mut self, id: u32, actor: usize, select: u16) {
        for i in (0..PLACES).filter(|&i| select & 1 << i != 0 && i != actor) {
            let v = flat_dir(centre(&self.forms[actor]), centre(&self.forms[i]));
            let p = self.add(0, 0, K_TURN, id, i, TALK_TURN, 0);
            self.packets[p].v = v;
            if (i < PLAYER.end) != (actor < PLAYER.end) {
                let c = &mut self.places[i].counters[AIMED_AT];
                *c = (*c + 1).min(COUNT_MOST);
            }
        }
    }

    /// The demon whose sounds a unit has (0: the hero).
    fn sounds_of(&self, i: usize) -> u16 {
        let u = &self.places[i].unit;
        if u.bad_status & STATUS == CHANGED {
            CHANGED_SOUNDS
        } else if u.flag & HERO != 0 {
            0
        } else {
            u.id
        }
    }

    fn talk_motion(&self, i: usize, which: usize) -> i32 {
        let own = if self.hero(i) {
            crate::talk_tables::HERO_MOTIONS
        } else {
            crate::talk_tables::TALKERS[usize::from(self.places[i].unit.id)].motions
        };
        own[which].into()
    }

    fn talk_start(&mut self, k: usize, ev: &mut Vec<Event>) {
        let a = &self.actions[k];
        let (actor, other) = (a.actor, a.select.trailing_zeros() as usize);
        if other >= PLACES {
            self.actions[k].talk_result = battle_talk::NOTHING;
            return;
        }
        let (talker, demon) = if actor < PLAYER.end { (actor, other) } else { (other, actor) };
        log::debug!("battle: place {talker} and place {demon} talk");
        self.talk = Some(Talk::new(a.why, talker, demon, a.index));
        self.talk_view = (talker, 1 << demon);
        self.panels = false;
        self.talk_rows = false;
        self.menu = None;
        ev.push(Event::MusicQuiet(true));
        if !TALK_STILL.contains(&(self.places[demon].unit.bad_status & STATUS)) {
            ev.push(Event::Motion { place: demon, motion: self.talk_motion(demon, 0), mode: 1, speed: 1.0 });
        }
    }

    /// Whether no talk is under way.
    pub fn talk_over(&self) -> bool {
        self.talk.is_none()
    }

    /// One tick of the talk under way.
    pub fn talk_tick(
        &mut self,
        g: &mut crate::global::GlobalWork,
        area: i32,
        voice: &mut battle_talk::Voice,
        rng: &mut Rng,
        ev: &mut Vec<Event>,
    ) {
        let Some(mut t) = self.talk.take() else { return };
        let Some(k) = self.actions.iter().position(|a| a.seq == TALKING && a.over == 0) else { return };
        let mut asks = Vec::new();
        let result = t.tick(
            &mut battle_talk::World {
                places: &self.places,
                enemies: self.enemies,
                boss: self.state & NO_LEAVE != 0,
                area,
                moon: self.setup.moon_age,
                g,
                rng,
                asks: &mut asks,
                busy: self.packets.iter().any(|p| p.id == 0),
            },
            voice,
        );
        let (talker, demon) = (t.talker, t.demon);
        for ask in asks {
            self.talk_ask(k, talker, demon, ask, rng, ev);
        }
        if let Some(r) = result {
            let r = if self.places[0].unit.hp == 0 { battle_talk::HERO_FELL } else { r };
            log::debug!("battle: the talk ends ({r})");
            self.actions[k].talk_result = r;
            self.actions[k].talk_paid = t.paid;
            self.panels = true;
            ev.push(Event::MusicQuiet(false));
        } else {
            self.talk = Some(t);
        }
    }

    fn talk_ask(
        &mut self,
        k: usize,
        talker: usize,
        demon: usize,
        ask: Ask,
        rng: &mut Rng,
        ev: &mut Vec<Event>,
    ) {
        match ask {
            Ask::Motion { place, yes, voice } => {
                self.add(0, 0, K_TALK_MOTION, 0, place, self.talk_motion(place, if yes { 1 } else { 2 }), 0);
                if voice {
                    self.add(0, 0, K_SE, 0, place, unit_sounds::answer(self.sounds_of(place), yes), 0);
                }
            }
            Ask::Forward { place, to } => {
                for f in PLAYER {
                    let f = &mut self.forms[f];
                    (f.pos, f.rot, f.turn, f.mv) = (f.home, f.home_rot, None, None);
                }
                let (dest, facing) = self.before_the_other(place, to);
                let p = self.add(0, 0, K_MOVE, 0, place, 0, 0);
                (self.packets[p].v, self.packets[p].f) = (dest, MOVE_SPEED);
                let p = self.add(0, 0, K_TURN, 0, place, TURN_SPEED, 0);
                self.packets[p].v = facing;
            }
            Ask::Back { place, to } => {
                let v = self.forms[place].visual.unwrap_or(crate::unit_visuals::HERO);
                let (d, by) = (forward(self.forms[to].rot), v.scale * v.size);
                let at = self.forms[place].pos;
                self.steps(place, [at[0] - d[0] * by, at[1], at[2] - d[2] * by], SWAP_SPEED);
                self.add(0, 0, K_COLOUR, 0, place, SWAP_FADE, 0);
                self.add(SWAP_FADE_AT, 0, K_ALPHA, 0, place, SWAP_FADE, 0);
            }
            Ask::Behind { place, to } => {
                let (at, facing) = self.in_front(place, to, true, place != talker);
                self.steps(place, at, 1.0);
                let p = self.add(0, 0, K_TURN, 0, place, 100, 0);
                self.packets[p].v = facing;
                self.add(0, 0, K_COLOUR, 0, place, 0, 0);
                self.add(0, 0, K_ALPHA, 0, place, 0, 0);
            }
            Ask::StepUp { place, to } => {
                let (at, _) = self.in_front(place, to, false, place != talker);
                self.steps(place, at, SWAP_SPEED);
                self.add(0, 0, K_COLOUR, 0, place, 0, 0);
                self.add(0, 0, K_ALPHA, 0, place, SWAP_FADE, FULL_ALPHA);
                self.add(SWAP_FADE_AT, 0, K_COLOUR, 0, place, SWAP_FADE, OWN_COLOUR);
            }
            Ask::Restore(i) => {
                self.add(1, 0, K_COLOUR, 0, i, 0, 0);
                self.add(1, 0, K_ALPHA, 0, i, 1, FULL_ALPHA);
                self.add(2, 0, K_COLOUR, 0, i, 1, OWN_COLOUR);
            }
            Ask::Home(i) => {
                let f = &mut self.forms[i];
                (f.pos, f.mv) = (f.home, None);
                f.stat &= !F_MOVED;
            }
            Ask::Seen(i, shown) => {
                self.forms[i].shown = Some(shown);
                ev.push(Event::Show { place: i, shown });
            }
            Ask::Name(skill) => self.banner.show(Label::Skill(skill as u16)),
            Ask::Helper(i) => {
                self.talk_view = (i, 1 << talker | 1 << demon);
                self.shot(battle_shots::TALK_HELP);
            }
            Ask::Both(i) => {
                self.talk_view = (i, 1 << demon);
                self.shot(battle_shots::TALK_BOTH);
            }
            Ask::One(_) => {
                self.talk_view.1 = 1 << demon;
                self.shot(battle_shots::TALK_ONE);
            }
            Ask::Butt(i) => {
                self.shot(SHOT_BUTT_IN);
                ev.push(Event::MoveIn(i));
            }
            Ask::Word(i) => {
                let id = if self.actions[k].why == Why::FailedEscape { self.actions[k].id } else { 0 };
                let p = self.add(0, TALK_WORD_AT, K_WORD, id, i, WORD_TALK, 0);
                self.packets[p].copy = 0;
            }
            Ask::Heal(i) => {
                self.talk_rows = true;
                let most = self.places[i].unit.max_hp.into();
                self.gains(0, 0, i, most, 0);
                self.talk_effect(0, i);
                self.actions[k].times[i].hp = most;
            }
            Ask::Party(on) => self.talk_rows = on,
            Ask::Macca(true) => self.macca_shown = Some(None),
            Ask::Macca(false) => self.macca_shown = self.macca_shown.map(|_| Some(MACCA_STAYS)),
            Ask::Drain(n) => self.talk_drain(k, talker, demon, n, rng),
            Ask::Curse => {
                let u = &self.places[demon].unit;
                let b = battle_rules::Battle {
                    difficulty: self.setup.difficulty,
                    moon_age: self.setup.moon_age,
                    hardest_event: false,
                    state: 0,
                    encounter: self.setup.encounter,
                    enemies: self.enemies,
                    own_attribute: 0,
                };
                let f = fighter(demon, u, u.hp.into(), &self.places[demon], None, self.setup.difficulty);
                let v = battle_rules::affinity(&b, 0, &f, battle_rules::DARK);
                if v & (battle_rules::REPEL | battle_rules::DRAIN) != 0 {
                    log::debug!("battle: the curse does nothing to place {demon}");
                } else if v & 0x11_0000 != 0 {
                    self.add_word(4, 0, demon, WORD_BLOCK);
                } else {
                    self.add(0, 0, K_ILL_HURT, 0, demon, 0x400, 0);
                    self.add(0, 0, K_ILL, 0, demon, 0x400, 0);
                    self.talk_effect(2, demon);
                }
            }
        }
    }

    fn steps(&mut self, place: usize, to: [f32; 3], speed: f32) {
        let p = self.add(0, 0, K_MOVE, 0, place, 0, 0);
        (self.packets[p].v, self.packets[p].f) = (to, speed);
    }

    fn talk_effect(&mut self, n: usize, place: usize) {
        let (kind, ticks) = TALK_EFFECTS[n];
        self.add(0, ticks, K_HIT_EFFECT, 0, place, kind, 0);
    }

    /// Life `n` goes from the talker to the demon. One who holds out keeps 1; another may fall.
    fn talk_drain(&mut self, k: usize, talker: usize, demon: usize, n: i32, rng: &mut Rng) {
        let u = &self.places[demon].unit;
        let gained = n.min(i32::from(u.max_hp) - i32::from(u.hp));
        self.actions[k].times[demon].hp += gained;
        self.gains(0, 0, demon, n, 0);
        self.talk_effect(1, demon);
        let hp = i32::from(self.places[talker].unit.hp);
        let mut taken = n;
        let holds = self.places[talker].flag & battle_rules::HELD_OUT_NOW << 1 == 0
            && battle_rules::ENDURE.iter().any(|&s| party::has_skill(&self.places[talker].unit, s));
        if n > 0 && hp <= n && holds {
            taken = hp - 1;
            self.add(TALK_DRAIN_AT, 0, K_NAME, 0, talker, battle_rules::ENDURE[0], 0);
            self.places[talker].flag |= battle_rules::HELD_OUT_NOW * 3;
        }
        log::debug!("battle: place {demon} drinks {taken} life of place {talker}");
        self.actions[k].times[talker].hp = (hp - taken).max(0);
        self.add_number(TALK_DRAIN_AT + 1, 0, talker, battle_panel::LIFE_LOST, [taken, 0]);
        self.add(TALK_DRAIN_AT, 0, K_HP, 0, talker, -taken, 0);
        if hp > taken {
            self.add(TALK_DRAIN_AT, 0, K_HURT, 0, talker, 0, 0);
            return;
        }
        tl_set(&mut self.actions[k].times[talker], TALK_FALL_AT, FALL_TICKS, FALL_TICKS);
        self.fall_visual(TALK_FALL_AT, 0, talker, false);
        self.fall(k, talker, rng);
    }

    /// Where the unit at `i` stands to talk to the one at `t`, and the way it then faces: nearer the more alike in
    /// height they are.
    fn before_the_other(&self, i: usize, t: usize) -> ([f32; 3], [f32; 3]) {
        let (fi, ft) = (&self.forms[i], &self.forms[t]);
        let (vi, vt) =
            (fi.visual.unwrap_or(crate::unit_visuals::HERO), ft.visual.unwrap_or(crate::unit_visuals::HERO));
        let (ci, ct) = (centre(fi), centre(ft));
        let room = self.talk_room(i, t, TALK_REACH / vi.scale);
        let dist = TALK_REACH + vt.size * vt.scale + room;
        let d = flat_dir(ci, ct);
        let dest = [ct[0] + d[0] * dist, fi.home[1], ct[2] + d[2] * dist];
        (dest, flat_dir(ct, dest))
    }

    /// The unit at `i` leaves, from tick `start` on; its place is held for `ticks`.
    fn sends_away(&mut self, k: usize, start: i32, i: usize, ticks: i32) {
        let id = self.actions[k].id;
        self.places[i].flag |= LEAVING;
        self.add(start, 0, K_COLOUR, id, i, LEAVE_FADE, 0);
        self.add(start + LEAVE_CLEAR_AT, 0, K_ALPHA, id, i, LEAVE_FADE, 0);
        self.add(start + LEAVE_GONE_AT, 0, K_RETURN, id, i, 0, 0);
        tl_set(&mut self.actions[k].times[i], start, ticks, ticks);
    }

    /// What a talk's end does.
    fn talk_result(&mut self, k: usize, rng: &mut Rng, ev: &mut Vec<Event>) {
        let a = self.actions[k].clone();
        let demon = if a.actor < PLAYER.end { a.select.trailing_zeros() as usize } else { a.actor };
        let press = match a.talk_result {
            battle_talk::NOTHING => Some(Outcome::Normal),
            battle_talk::LEAVES => {
                self.sends_away(k, 0, demon, LEAVE_TICKS);
                Some(Outcome::Normal)
            }
            battle_talk::SPARED => {
                ev.push(Event::Joins(self.places[demon].unit.id));
                self.sends_away(k, 0, demon, LEAVE_TICKS);
                None
            }
            battle_talk::ANGER => Some(Outcome::Repel),
            battle_talk::JOINS => {
                ev.push(Event::Joins(self.places[demon].unit.id));
                for i in ENEMY {
                    if self.places[i].flag & (IN | ENEMY_SIDE | LEAVING) == IN | ENEMY_SIDE {
                        let start = rng.below(ALL_LEAVE_WITHIN) as i32;
                        if self.places[i].flag & RETURNED == 0 {
                            self.sends_away(k, start, i, LEAVE_TICKS);
                        }
                    }
                }
                None
            }
            _ => None,
        };
        // One that began to talk itself costs icons only when it gets angry (or leaves instead of striking).
        let costs = match a.why {
            Why::Begging | Why::JoiningIn => a.talk_result == battle_talk::ANGER,
            Why::StrikingUp => matches!(a.talk_result, battle_talk::LEAVES | battle_talk::ANGER),
            _ => true,
        };
        if let Some(o) = press.filter(|_| costs) {
            self.add(0, 0, K_OLD_PRESS, a.id, a.actor, 0, 0);
            self.add_press(a.id, a.actor, o);
        }
        if matches!(a.talk_result, battle_talk::NOTHING | battle_talk::ANGER | battle_talk::NOT_SPARED)
            && self.alive(demon)
        {
            ev.push(self.wait(demon));
        }
        if !ENEMY.clone().any(|i| self.places[i].flag & (IN | LEAVING) == IN) {
            self.end = TALKED_AWAY;
        }
    }

    /// Every unit faces as it was placed.
    fn turn_home(&mut self) {
        for f in &mut self.forms {
            if f.stat & (F_USED | F_MODEL) == F_USED | F_MODEL {
                f.rot = f.home_rot;
            }
        }
    }

    /// An empty time list with everyone's life.
    fn fresh_times(&self) -> [Times; PLACES] {
        let mut times = [Times::default(); PLACES];
        for (i, t) in times.iter_mut().enumerate() {
            if self.forms[i].stat & F_USED != 0 && self.forms[i].stat & F_SHOWN != 0 {
                t.hp = i32::from(self.places[i].unit.hp);
            }
        }
        times
    }

    fn ready(&mut self, k: usize, rng: &mut Rng, ev: &mut Vec<Event>) {
        if !std::mem::replace(&mut self.actions[k].minded, true) && self.out_of_mind(k, rng) {
            let a = &mut self.actions[k];
            (a.seq, a.seqtime, a.seqcnt, a.next) = (BAD, 0, 0, 0);
            return;
        }
        let (actor, id, command, select) = {
            let a = &self.actions[k];
            (a.actor, a.id, a.command, a.select)
        };
        self.actions[k].times = self.fresh_times();
        self.actions[k].timer = 0;
        if command == battle_ai::NOTHING {
            let a = &mut self.actions[k];
            (a.seq, a.seqtime, a.seqcnt, a.next) = (CHECK1, 0, 0, 0);
            return self.set(k, rng, ev);
        }
        self.name_action(k);
        let skill = if command == C_SKILL { self.actions[k].index as usize } else { 0 };
        if !matches!(command, C_ATTACK | C_SKILL) {
            let what = match command {
                C_TALK => "talks",
                C_PASS => "passes",
                C_DAZED => "does nothing",
                C_HURT => "is hurt by its curse",
                C_LEAVE => "leaves",
                _ => "retreats",
            };
            log::debug!("battle: place {actor} {what}");
            if command == C_PASS {
                self.shot(SHOT_COMMAND_BAD);
                if self.state & ENEMY_TURN != 0 {
                    self.shot(SHOT_ENEMY_BAD);
                }
            }
            if command == C_TALK {
                let why = self.actions[k].why;
                if matches!(why, Why::Begging | Why::JoiningIn | Why::StrikingUp) {
                    self.actions[k].timer = TALK_ASKED_TICKS;
                    self.shot(if why == Why::StrikingUp { SHOT_ENEMY_SIDE } else { SHOT_COMMAND_BAD });
                    let p = self.add(0, TALK_WORD_AT, K_WORD, id, actor, WORD_TALK, 0);
                    self.packets[p].copy = 0;
                }
                self.listen(id, actor, select);
            }
            if command == C_LEAVE {
                let raves = self.actions[k].raves;
                let says = match (self.places[actor].flag & ENEMY_SIDE != 0, raves) {
                    (true, false) => Some(SAYS_FLED),
                    (true, true) => Some(SAYS_WANDERED),
                    (false, true) => Some(SAYS_RETURNED),
                    (false, false) => None,
                };
                if let Some(n) = says {
                    self.say(k, n, self.speaks_of(actor));
                }
                self.add(0, LEAVE_EFFECT_TICKS, K_HIT_EFFECT, id, actor, LEAVE_EFFECT, 0);
                self.add_se(0, id, actor, SE_FALL);
            }
            return;
        }
        // What fails moves toward its targets, but does nothing to them.
        let toward = select;
        let mut select = select;
        if select == 0 {
            log::debug!("battle: place {actor} attacks with no target");
            self.say(k, SAYS_NOTHING, About::Nothing);
        } else if command == C_SKILL && self.actions[k].item.is_none() {
            let says = match battle_rules::can_use(&self.places[actor].unit, skill) {
                battle_rules::Usable::Yes => None,
                battle_rules::Usable::Sealed => Some(SAYS_SEALED),
                battle_rules::Usable::NotEnoughHp => Some(SAYS_NO_HP),
                battle_rules::Usable::NotEnoughMp => Some(SAYS_NO_MP),
            };
            if let Some(n) = says {
                log::debug!("battle: place {actor} cannot use skill {skill:#x}");
                self.say(k, n, About::Nothing);
                select = 0;
                self.actions[k].select = 0;
            }
        }
        let own = match &self.actions[k] {
            a if a.stock.is_some() => Some(HERO_SUMMON_MOTION),
            a if a.item.is_some() => Some(HERO_ITEM_MOTION),
            _ => self.skill_motion(actor, skill),
        };
        let Some(m) = own else { return self.hold("a skill's motion") };
        self.add(0, 0, K_FORM_BITS, id, actor, 0, F_HIT as i32);
        self.forms[actor].stat &= !F_STAY;
        self.forms[actor].motion_end = m.end_kind;
        self.forms[actor].reach = m.reach * self.forms[actor].visual.map_or(1.0, |v| v.scale);
        let p = self.add(0, 0, K_MOTION, id, actor, i32::from(m.no), i32::from(m.end_kind));
        // In auto battle attacks play faster (but for one demon's motion).
        let fast = self.actions[k].auto && command == C_ATTACK;
        self.actions[k].fast = fast;
        // (Fast attacks go without.)
        let of = self.sounds_of(actor);
        self.actions[k].sound = unit_sounds::strike(of, skill, m.sound, self.setup.edition).filter(|_| !fast);
        let speed =
            if fast && self.places[actor].unit.id != UNHURRIED { m.speed * FAST_MOTION } else { m.speed };
        self.packets[p].f = speed;
        self.actions[k].timer = (f32::from(m.act_frame) / speed) as u32;
        if m.end_kind == FADES
            && let Some(at) = self.fades_at(actor, skill)
        {
            let start = (at / speed) as i32;
            self.add(start, 0, K_COLOUR, id, actor, FADE_DARK, 0);
            self.add(start + FADE_DARK, 0, K_ALPHA, id, actor, FADE_CLEAR, 0);
            self.actions[k].faded = Some(at / speed - (f32::from(m.act_frame) / speed).trunc());
        }
        log::debug!(
            "battle: place {actor} uses skill {skill:#x}, blow after {} ticks",
            self.actions[k].timer
        );
        if let Some(n) = self.actions[k].item
            && ITEMS.get(usize::from(n)).is_some_and(|i| i.flag & USED_UP != 0)
        {
            ev.push(Event::ItemUsed(n.into()));
        }
        // An action that finds nobody fails: it costs nothing.
        if skill != 0 && select != 0 && self.actions[k].item.is_none() {
            let (mut hp, mp) = battle_rules::skill_cost(&self.places[actor].unit, skill);
            if battle_rules::rule(skill).is_some_and(|r| r.cost_kind == 1 && r.flag & GIVES_LIFE != 0) {
                hp = 0;
                let at = LIFE_AT[usize::from(!matches!(skill, SACRIFICE | KAMIKAZE))];
                self.add(self.actions[k].timer as i32 + at, 0, K_HP, id, actor, -ALL_LIFE, 0);
                self.actions[k].times[actor].hp = 0;
            }
            if hp != 0 {
                self.add(1, 0, K_HP, id, actor, -hp, 0);
                let t = &mut self.actions[k].times[actor];
                t.hp = (t.hp - hp).max(0);
            }
            if mp != 0 {
                self.add(1, 0, K_MP, id, actor, -mp, 0);
            }
        }
        // Whoever stands where a demon is called goes first.
        if self.actions[k].stock.is_some() {
            for i in PLAYER {
                if select & 1 << i == 0 || !self.alive(i) {
                    continue;
                }
                self.places[i].flag |= LEAVING;
                self.add(0, 0, K_COLOUR, id, i, LEAVE_FADE, 0);
                self.add(LEAVE_CLEAR_AT, 0, K_ALPHA, id, i, LEAVE_FADE, 0);
                self.add(LEAVE_GONE_AT, 0, K_RETURN, id, i, 0, 0);
                self.add(0, LEAVE_EFFECT_TICKS, K_HIT_EFFECT, id, i, LEAVE_EFFECT, 0);
                self.add_se(0, id, i, SE_FALL);
            }
        }
        // The skill's shot: the last one ends, the attack's starts.
        self.shot(SHOT_SKILL_END);
        self.shot(if skill == 0 { SHOT_ATTACK } else { SHOT_SKILL_START });
        ev.extend([Event::SkillEnd, Event::SkillStart(skill)]);
        match move_kind(skill, m.move_kind) {
            1 => self.aim(id, actor, toward),
            2 if toward.count_ones() > 1
                || skill != 0 && battle_rules::rule(skill).is_some_and(|r| r.target_kind != 0) =>
            {
                self.move_before_side(id, actor, toward);
            }
            n => self.move_to(id, actor, toward, n, m.reach),
        }
        if fast {
            for p in self.packets.iter_mut().filter(|p| p.id == id && p.kind == K_MOVE) {
                p.f *= FAST_MOVE;
            }
        }
        let other = if actor < 4 { ENEMY } else { PLAYER };
        for i in other {
            if select & 1 << i != 0 && self.alive(i) {
                let c = &mut self.places[i].counters[AIMED_AT];
                *c = (*c + 1).min(COUNT_MOST);
            }
        }
    }

    /// The move toward the one target, for a unit whose attack takes it there.
    fn move_to(&mut self, id: u32, actor: usize, select: u16, kind: i16, reach: f32) {
        let n = select.count_ones();
        if !matches!(kind, 2 | 3) || n == 0 {
            return;
        }
        let t = 15 - select.leading_zeros() as usize;
        if n != 1 || t == actor {
            log::warn!("moves to several targets or on the spot are not ported");
            return;
        }
        let friend = battle_rules::friends(actor, t);
        if kind == 3 && !friend {
            log::warn!("move kind 3 (its extra distance) is not ported");
        }
        let (fa, ft) = (&self.forms[actor], &self.forms[t]);
        let (va, vt) =
            (fa.visual.unwrap_or(crate::unit_visuals::HERO), ft.visual.unwrap_or(crate::unit_visuals::HERO));
        let (ca, ct) = (centre(fa), centre(ft));
        let d = flat_dir(ca, ct);
        let cr = reach * va.scale;
        let dist = cr * va.scale + vt.size * vt.scale;
        let mut dest = [ct[0] + d[0] * dist, ct[1] + d[1] * dist, ct[2] + d[2] * dist];
        dest[1] = fa.home[1];
        let facing = flat_dir(ct, dest);
        let p = self.add(1, 0, K_MOVE, id, actor, 0, 0);
        (self.packets[p].v, self.packets[p].f) = (dest, MOVE_SPEED);
        let p = self.add(1, 0, K_TURN, id, actor, if friend { FRIEND_TURN } else { TURN_SPEED }, 0);
        self.packets[p].v = facing;
    }

    /// The attack: every target struck in turn, with its effects timed; press icons at the last target's frame.
    fn attack(&mut self, k: usize, rng: &mut Rng) {
        let (actor, id, select, kind) = {
            let a = &self.actions[k];
            (a.actor, a.id, a.select, a.kind)
        };
        // Some demons strike with an element: whatever strikes with their own attack has it.
        let own_attribute = match ENEMY_FORMATS.get(usize::from(self.places[actor].unit.id)) {
            Some(f) if !self.hero(actor) => i32::from(f.attack_attr),
            _ => 0,
        };
        let rules = battle_rules::Battle {
            difficulty: self.setup.difficulty,
            moon_age: self.setup.moon_age,
            hardest_event: false,
            state: self.state & copies::STAGED,
            encounter: self.setup.encounter,
            enemies: self.enemies,
            own_attribute,
        };
        let skill = if self.actions[k].command == C_SKILL { self.actions[k].index as usize } else { 0 };
        let look = SKILL_LOOKS[skill];
        let cut = if look.effect && select != 0 { self.cuts.get(&skill).copied() } else { None };
        // The base frame: the end of the effect on the user.
        let mut base = cut.map_or(0, |c| c.length[0]);
        let fast = self.actions[k].fast;
        let hurried = |n: i32| if fast { (n as f32 / FAST_MOTION) as i32 } else { n };
        let own = cut.map_or(hurried(ATTACKER_TICKS), |c| c.length[0]);
        tl_set(&mut self.actions[k].times[actor], 0, own, own);
        // One that fades out is busy until it is gone.
        if let Some(left) = self.actions[k].faded {
            let gone = (left + ATTACKER_TICKS as f32) as i32;
            let t = &mut self.actions[k].times[actor];
            (t.lock, t.end) = (gone, gone);
        }
        let hero = self.hero(actor);
        let fmt = ENEMY_FORMATS.get(usize::from(self.places[actor].unit.id)).copied();
        // A blow struck back is as many hits, so far apart, as the user's own attack.
        let own_attack = skill == 0 || BY_ATTACK.contains(&skill);
        let count = if !own_attack {
            let r = battle_rules::rule(skill).expect("a ported skill");
            let (least, most) = (u32::from(r.hits_min), u32::from(r.hits_max));
            least + if most > least { rng.below(most - least + 1) } else { 0 }
        } else if hero {
            1
        } else {
            fmt.map_or(1, |f| u32::from(f.attack_hits))
        };
        let gap = if !own_attack {
            SKILL_GAP
        } else if hero {
            HERO_GAP
        } else {
            fmt.map_or(0, |f| i32::from(f.attack_gap))
        };
        let mut list: Vec<usize> = (0..PLACES)
            .filter(|&i| select & 1 << i != 0)
            .filter(|&i| {
                // An empty place (another is called to it) stays.
                if self.forms[i].stat & F_USED == 0 {
                    return true;
                }
                let t = self.actions[k].times[i];
                self.places[i].flag & 0x20 == 0
                    && !(t.hp == 0 && battle_rules::can_fall(0, &self.places[i].unit))
            })
            .collect();
        // Fog Breath reaches its targets the other way round from the enemies' side.
        let order = match if own_attack { 0 } else { look.order } {
            o @ 4..=7 if skill == FOG_BREATH && self.state & ENEMY_TURN != 0 => o + 4,
            o @ 8..=11 if skill == FOG_BREATH && self.state & ENEMY_TURN != 0 => o - 4,
            o => o,
        };
        match order {
            _ if look.random => {}
            8..=11 => list.reverse(),
            12..=15 if list.len() > 1 => {
                for _ in 0..SHUFFLES {
                    let n = list.len() as u32;
                    let (a, b) = (rng.below(n) as usize, rng.below(n) as usize);
                    list.swap(a, b);
                }
            }
            _ => {}
        }
        let list: Vec<(usize, u32)> = if MELODIES.contains(&skill) {
            weakest(&list, &self.places, rng).map(|d| (d, 1)).into_iter().collect()
        } else if look.random {
            random_targets(&list, count, rng)
        } else {
            list.into_iter().map(|d| (d, count)).collect()
        };
        let magatama = (self.setup.magatama != 0).then_some(usize::from(self.setup.magatama));
        let mut outcome = Outcome::Normal;
        let mut kept = 1.0;
        let mut last = 0;
        let mut on_user = false;
        let mut returned = false;
        let mut more_icons = 0;
        let (mut hit, mut pierced) = (false, false);
        for &(d, count) in &list {
            let start = base.max(self.actions[k].times[d].lock);
            let (su, du) = (self.places[actor].unit.clone(), self.places[d].unit.clone());
            let times = self.actions[k].times;
            let dif = self.setup.difficulty;
            let s = fighter(actor, &su, times[actor].hp, &self.places[actor], magatama, dif);
            let mut t = fighter(d, &du, times[d].hp, &self.places[d], magatama, dif);
            t.copy = self.is_copy(d);
            let r = battle_rules::strike_target(&rules, skill, &s, &t, count, kept, rng);
            // The effect on the target: it reacts part of the way through (not when it sends the skill back or drains it).
            let shown = cut.filter(|_| !matches!(r.hit, Hit::Repel | Hit::Drain));
            let mut frame = start;
            if let Some(c) = shown {
                tl_set(&mut self.actions[k].times[d], start, 0, c.length[1] + 1);
                frame += c.react[1];
            }
            last = frame;
            // (Repelled and nulled skills do not count.)
            hit |= matches!(r.hit, Hit::Hit | Hit::Drain | Hit::Null);
            pierced |= r.hit == Hit::Hit && battle_rules::pierced(&rules, skill, &s, &t);
            base += ORDER_GAPS[usize::from(look.order)];
            on_user |= !matches!(r.hit, Hit::Repel | Hit::Drain);
            returned |= matches!(r.hit, Hit::Repel | Hit::Drain);
            self.add(frame, 0, K_FORM_BITS, id, d, 0, F_HIT as i32);
            let about = battle_rules::rule(skill).expect("a ported skill");
            let nothing = r.damage.is_empty()
                && r.status == 0
                && r.mended == 0
                && r.mp_lost < 0
                && r.mp_gained <= 0
                && r.cured == 0
                && about.support == 0
                && !r.blocked
                && matches!(r.hit, Hit::Hit | Hit::Repel);
            if let Some((_, o)) = r.press {
                // A status that fails counts as a plain hit.
                let o = if nothing && r.hit == Hit::Hit { Outcome::Normal } else { o };
                battle_rules::raise_outcome(&mut outcome, o);
            }
            kept = battle_rules::next_target_rate(kept, battle_rules::rule(skill).expect("a ported skill"));
            if let Some(c) = shown {
                self.add(start, c.length[1], K_TARGET_EFFECT, id, d, skill as i32, 0);
                self.add_skill_se(start, id, d, skill, true);
            }
            if r.charge_used {
                self.places[actor].counters[battle_rules::CHARGE] = 0;
            }
            if let Some(g) = r.clears_guard {
                self.places[d].counters[g] = 0;
            }
            if r.hit == Hit::Special(MORE_ICONS) {
                more_icons = i32::from(about.support_steps);
                continue;
            }
            if r.hit == Hit::Special(R_ANALYZE) {
                self.add(frame + ANALYZE_AT, 0, K_ANALYZE, id, d, 0, 0);
                self.actions[k].analyzing = true;
                continue;
            }
            if r.hit == Hit::Special(R_RETREAT) {
                self.sends_away(k, frame, d, RETREAT_TICKS);
                continue;
            }
            if r.hit == Hit::Special(AURORA) {
                let c = &mut self.places[d].counters[battle_rules::ROW_OVERRIDE];
                *c = next_aurora(*c);
                self.say(k, SAYS_AURORA, self.speaks_of(d));
                continue;
            }
            if r.hit == Hit::Special(PHASE_SHIFT) {
                self.add(frame, 0, K_MOON, id, d, 0, 0);
                continue;
            }
            if r.hit == Hit::Special(R_CALL) {
                self.call(k, d, frame);
                continue;
            }
            if r.hit == Hit::Special(battle_rules::COPY_STRUCK) {
                self.copy_breaks(k, d, frame);
                battle_rules::raise_outcome(&mut outcome, Outcome::Repel);
                continue;
            }
            if r.hit == Hit::Special(R_SCATTER) {
                self.scatter(k, frame, rng);
                continue;
            }
            if matches!(r.hit, Hit::Evaded | Hit::Missed) {
                if r.hit == Hit::Evaded {
                    self.add(frame, 0, K_EVADE, id, d, 0, 0);
                    self.add_se(frame, id, d, SE_EVADE);
                    if battle_rules::rule(skill).is_some_and(|r| r.target_kind == 0) {
                        let enemy = self.places[d].flag & ENEMY_SIDE != 0;
                        self.say(k, if enemy { SAYS_DODGED_BY_ENEMY } else { SAYS_DODGED }, About::Nothing);
                    }
                } else {
                    self.add_word(frame, id, d, WORD_MISS);
                }
                tl_set(&mut self.actions[k].times[d], frame, MISS_LOCK, MISS_END);
                continue;
            }
            let taker = if r.taker == Taker::User { actor } else { d };
            if r.endured {
                log::debug!("battle: place {taker} holds out");
                self.add(frame, 0, K_NAME, id, taker, battle_rules::ENDURE[0], 0);
                self.places[taker].flag |= battle_rules::HELD_OUT_NOW * 3;
            }
            let critical = r.strike.strike == Strike::Critical;
            let anime = if r.hit == Hit::Repel { 2 } else { 0 };
            if r.hit == Hit::Drain {
                self.add(frame, 0, K_HP, id, taker, r.healed, 0);
                if r.mp_gained > 0 {
                    self.add(frame, 0, K_MP, id, taker, r.mp_gained, 0);
                }
                log::debug!("battle: place {d} drains {}", r.healed);
            }
            if r.blocked {
                self.add_word(frame, id, taker, WORD_BLOCK);
            }
            if nothing && self.places[taker].flag & 0x20 == 0 {
                self.add_word(frame, id, taker, WORD_MISS);
            }
            let mut f = frame;
            // A status or lost magic alone is a hit without damage.
            let blows = if r.damage.is_empty() && (r.status != 0 || r.mp_lost >= 0) {
                vec![-1]
            } else {
                r.damage.clone()
            };
            for (n, &dmg) in blows.iter().enumerate() {
                let kills = r.status == DEAD;
                let tt = &mut self.actions[k].times[taker];
                let shattered = r.shatters && n + 1 == blows.len();
                tt.hp = if kills || shattered { 0 } else { (tt.hp - dmg.max(0)).max(0) };
                let dead = battle_rules::can_fall(tt.hp, &self.places[taker].unit);
                let status = if dead || kills || n + 1 < blows.len() { 0 } else { r.status };
                if dead {
                    self.fall_visual(f, id, taker, r.shatters);
                } else if status == CHANGED {
                    self.add(f, 0, K_FLY, id, taker, 0, 0);
                } else if status != 0 {
                    self.add(f, 0, K_ILL_HURT, id, taker, i32::from(status), 0);
                    self.add(f, 0, K_ILL, id, taker, i32::from(status), 0);
                } else {
                    self.add(f, 0, K_HURT, id, taker, 0, 0);
                }
                if !look.effect {
                    self.add(
                        f,
                        HIT_EFFECT_TICKS,
                        K_HIT_EFFECT,
                        id,
                        taker,
                        if critical { CRITICAL_EFFECT } else { 0 },
                        0,
                    );
                }
                let magic = if n + 1 == blows.len() { r.mp_lost } else { -1 };
                let (kind, values) = match (dmg >= 0, magic >= 0) {
                    (true, true) => (battle_panel::BOTH_LOST, [dmg, magic]),
                    (false, _) => (battle_panel::MAGIC_LOST, [magic, 0]),
                    _ => (battle_panel::LIFE_LOST, [dmg, 0]),
                };
                if dmg >= 0 || magic >= 0 {
                    self.add_number(f + anime + 1, id, taker, kind, values);
                }
                if dmg >= 0 {
                    self.add(f, 0, K_HP, id, taker, -dmg, 0);
                }
                if magic >= 0 {
                    self.add(f, 0, K_MP, id, taker, -r.mp_lost, 0);
                    log::debug!("battle: place {taker} loses {} magic", r.mp_lost);
                }
                match r.strike.strike {
                    Strike::Normal => {}
                    Strike::Critical => self.add_word(f + anime + 1, id, taker, WORD_CRITICAL),
                    Strike::Weak => self.add_word(f + anime + 1, id, taker, WORD_WEAK),
                }
                let se = if critical && r.hit == Hit::Hit { SE_CRITICAL } else { SE_HIT };
                if r.hit == Hit::Repel || (!look.effect && r.hit != Hit::Drain) {
                    self.add_se(f, id, taker, se);
                }
                let l = if dead { FALL_TICKS } else { HIT_LEAST.max(hurried(gap)) };
                tl_set(&mut self.actions[k].times[taker], f, l, l);
                if dead {
                    self.actions[k].times[taker].hp = 0;
                    self.fall(k, taker, rng);
                    break;
                }
                f += l;
                // A blow wakes a sleeper.
                if status == 0 && self.places[taker].unit.bad_status & STATUS == SLEEP {
                    self.add_ill_end(f, id, taker);
                }
            }
            let after = f;
            if self.actions[k].times[taker].hp > 0 && self.places[taker].flag & 0x20 == 0 {
                let mp_gained = if r.hit == Hit::Drain { 0 } else { r.mp_gained };
                if r.mended > 0 || mp_gained > 0 || r.cured != 0 {
                    if r.mended > 0 || mp_gained > 0 {
                        self.gains(f, id, taker, r.mended, mp_gained);
                    }
                    if r.cured != 0 {
                        self.add_ill_end(f + 1, id, taker);
                        self.places[taker].unit.bad_status &= !r.cured;
                        log::debug!("battle: place {taker} is cured of {:#x}", r.cured);
                    }
                    self.actions[k].times[taker].hp += r.mended;
                    tl_set(&mut self.actions[k].times[taker], f, HEAL_LOCK, HEAL_END);
                    log::debug!("battle: place {taker} regains {}", r.mended);
                    f += HEAL_LOCK;
                }
                if about.support != 0 {
                    self.add(
                        f,
                        0,
                        K_SUPPORT,
                        id,
                        taker,
                        about.support as i32,
                        i32::from(about.support_steps),
                    );
                    tl_set(&mut self.actions[k].times[taker], f, SUPPORT_LOCK, SUPPORT_END);
                }
            }
            if kind == 0 && about.kind == 0 && r.hit == Hit::Hit && !r.damage.is_empty() {
                self.strike_back(k, d, rng);
            }
            if REVIVALS.contains(&skill) {
                self.say(k, SAYS_REVIVED, self.speaks_of(taker));
            }
            if self.state & copies::STAGED != 0
                && r.hit == Hit::Hit
                && ENEMY.contains(&d)
                && battle_rules::attribute(&rules, skill) != battle_rules::SUPPORT
            {
                self.copies_fade(k, d, frame);
            }
            let (hp, mp) = r.drained;
            if hp > 0 || mp > 0 {
                self.gains(after + DRAIN_AT, id, actor, hp, mp);
                self.actions[k].times[actor].hp += hp;
                tl_set(&mut self.actions[k].times[actor], after + DRAIN_TIME_AT, HEAL_LOCK, HEAL_END);
                log::debug!("battle: place {actor} drains {hp} life and {mp} magic");
            }
        }
        if list.is_empty() || kind == 0 {
            let o = if list.is_empty() { Outcome::Normal } else { outcome };
            self.add(last, 0, K_OLD_PRESS, id, actor, 0, 0);
            self.add_press_at(last, id, actor, o);
        }
        if more_icons > 0 {
            let (dp, dt) = self.press.gain(more_icons);
            self.add(last + MORE_ICONS_AFTER, 0, K_PRESS, id, actor, dp, dt);
        }
        self.returned = returned;
        self.say_skill(k, skill, last, hit, pierced);
        // The skill's colour ends (and with it its shot) when every effect has; the attacker stays locked for most
        // of that.
        let e = self.actions[k].times.iter().map(|t| t.end).max().unwrap_or(0);
        let t = &mut self.actions[k].times[actor];
        let lock = (e as f32 * ATTACKER_LOCK_SHARE) as i32;
        if t.lock < lock {
            t.lock = lock;
        }
        self.add(e, 0, K_SKILL_COLOUR_OFF, id, actor, 0, 0);
        // A user that gave its life falls.
        if self.places[actor].flag & 0x20 == 0
            && battle_rules::can_fall(self.actions[k].times[actor].hp, &self.places[actor].unit)
        {
            let at = if list.is_empty() { base } else { last };
            self.fall_visual(at, id, actor, false);
            tl_set(&mut self.actions[k].times[actor], at, FALL_TICKS, FALL_TICKS);
            self.fall(k, actor, rng);
        }
        if cut.is_some() {
            if on_user {
                self.add(0, e, K_SKILL_EFFECT, id, actor, skill as i32, 0);
                self.add_skill_se(0, id, actor, skill, false);
            } else {
                self.shot(SHOT_USER_CUT);
            }
        }
        if self.forms[actor].motion_end == 1 {
            self.add(e * LET_GO_PERCENT / 100, 0, K_LET_GO, id, actor, 0, 0);
        }
    }

    /// The unit at `d`, struck but still standing, may strike back at the attacker: a chance for each skill it has for
    /// that, the strongest first.
    fn strike_back(&mut self, k: usize, d: usize, rng: &mut Rng) {
        let actor = self.actions[k].actor;
        let unit = &self.places[d].unit;
        if self.places[d].flag & 0x20 != 0
            || self.actions[k].times[actor].hp == 0 && battle_rules::can_fall(0, &self.places[actor].unit)
            || NO_COUNTER.contains(&(unit.bad_status & STATUS))
        {
            return;
        }
        for (skill, blow) in COUNTERS {
            let share = SPECIAL_VALUES[skill as usize - SPECIAL_SKILLS] as u32;
            if party::has_skill(unit, skill) && rng.below(100) < 100 / share {
                log::debug!("battle: place {d} strikes back at place {actor}");
                self.stack.push(Waiting { kind: KIND_COUNTER, from: d, to: actor, data: blow as i32 });
                return;
            }
        }
    }

    /// Life and magic a unit gains at tick `f` (0: none), and their number.
    fn gains(&mut self, f: i32, id: u32, d: usize, hp: i32, mp: i32) {
        let (kind, values) = match (hp > 0, mp > 0) {
            (true, true) => (battle_panel::BOTH_GAINED, [hp, mp]),
            (false, _) => (battle_panel::MAGIC_GAINED, [mp, 0]),
            _ => (battle_panel::LIFE_GAINED, [hp, 0]),
        };
        self.add_number(f + 1, id, d, kind, values);
        if hp > 0 {
            self.add(f, 0, K_HP, id, d, hp, 0);
        }
        if mp > 0 {
            self.add(f, 0, K_MP, id, d, mp, 0);
        }
    }

    fn add_skill_se(&mut self, start: i32, id: u32, place: usize, skill: usize, target: bool) {
        let which = i32::from(target);
        let dup = self.packets.iter().any(|p| {
            p.kind == K_SKILL_SE
                && p.start > start - SE_WINDOW
                && p.start <= start
                && (p.a, p.b) == (skill as i32, which)
        });
        let look = SKILL_LOOKS[skill];
        if !dup && (if target { look.target_sound } else { look.sound }).is_some() {
            self.add(start, 0, K_SKILL_SE, id, place, skill as i32, which);
        }
    }

    /// The motion place `actor`'s unit makes for a skill (0: its attack).
    fn skill_motion(&self, actor: usize, skill: usize) -> Option<crate::unit_visuals::Motion> {
        if skill == 0 {
            return Some(self.forms[actor].visual.unwrap_or(crate::unit_visuals::HERO).attack);
        }
        let kind = MOTION_KINDS.iter().position(|&k| k == SKILL_LOOKS[skill].motion)?;
        if self.places[actor].unit.bad_status & STATUS == CHANGED {
            return Some(SKILL_MOTIONS[usize::from(FLY_DEMON)][kind]);
        }
        if self.hero(actor) {
            return Some(HERO_SKILL_MOTIONS[kind]);
        }
        SKILL_MOTIONS.get(usize::from(self.places[actor].unit.id)).map(|m| m[kind])
    }

    /// The skills that may be used without the player's choice, for their effect timings (those not known yet).
    pub fn enemy_skills(&self) -> Vec<usize> {
        let mut v: Vec<usize> = ENEMY
            .filter(|&i| self.alive(i))
            .filter_map(|i| DEVIL_AI.get(usize::from(self.places[i].unit.id)))
            .flat_map(|ai| {
                let own = self.scripts.iter().flat_map(|f| battle_script::skills(f, usize::from(ai.script)));
                let table = ai.rows.iter().flatten().filter(|r| r.0 != 0);
                let table = table.map(|r| battle_ai::command_of(r.1)).filter(|c| c.command == C_SKILL);
                let table = table.map(|c| c.index as usize);
                table.chain(own).collect::<Vec<_>>()
            })
            .chain([SCATTER])
            .chain(self.item_skills())
            .chain(PLAYER.filter(|&i| self.alive(i)).flat_map(|i| {
                let own = self.places[i].skills_owned.iter();
                let listed = |s: &i32| battle_rules::rule(*s as usize).is_some_and(|r| r.listed != 0);
                own.filter(move |s| **s > 0 && (HEALS.contains(s) || RAISES.contains(s) || listed(s)))
                    .map(|&s| s as usize)
            }))
            .filter(|&s| SKILL_LOOKS.get(s).is_some_and(|l| l.effect) && !self.cuts.contains_key(&s))
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    pub fn has_scripts(&self) -> bool {
        self.scripts.is_some()
    }

    /// The file of the enemies' scripts (before `enemy_skills`).
    pub fn set_scripts(&mut self, file: Rc<Script>) {
        self.scripts = Some(file);
    }

    /// Whether an enemy chooses by a script of its own.
    pub fn scripted(&self) -> bool {
        ENEMY
            .filter(|&i| self.alive(i))
            .filter_map(|i| DEVIL_AI.get(usize::from(self.places[i].unit.id)))
            .any(|ai| !matches!(ai.script, 0 | FLEE_SCRIPT) || ai.dead_script != 0)
    }

    pub fn set_cut(&mut self, skill: usize, times: CutTimes) {
        self.cuts.insert(skill, times);
    }

    /// Whether an enemy's choice of a skill is ported: skills that only do damage, with a known effect, motion and move.
    fn skill_ported(&self, actor: usize, c: &Choice) -> Result<(), &'static str> {
        let s = usize::try_from(c.index).unwrap_or(usize::MAX);
        let (Some(r), Some(look)) = (battle_rules::rule(s), SKILL_LOOKS.get(s)) else {
            return Err("unknown");
        };
        let ails = matches!(r.ailment_kind, 1 | 3);
        let cures = r.ailment_kind == 2 && r.ailment_level == 0xFF;
        let bare = r.hp_kind == 0
            && (ails || cures || r.support != 0 || r.mp_kind != 0 || NO_BLOW.contains(&r.program))
            && r.hits_max <= 1;
        let healing = matches!(r.hp_kind, 2 | 5 | 11 | 15) && r.kind == 1;
        let calls = battle_ai::SUMMONS.contains(&c.index);
        // Another is called, or macca scattered: nobody is struck.
        let plain = calls || s == SCATTER || r.program == ANALYZE;
        if plain && SKILL_LOOKS[s].effect && !self.cuts.contains_key(&s) {
            return Err("no effect timing");
        }
        if plain {
            let there = calls || c.select != 0;
            let calm = self.skill_motion(actor, s).is_some_and(|m| m.end_kind != FADES && m.move_kind != 3);
            return if there && calm { Ok(()) } else { Err("its motion") };
        }
        if r.kind > 1 || !(matches!(r.hp_kind, 1 | 3 | 6 | 8 | 0xC | 0xE) || healing || bare) {
            return Err("its kind of damage");
        }
        if r.support & !SUPPORT_PORTED != 0 {
            return Err("its support");
        }
        if ails && s != battle_rules::ROOT_OF_EVIL && r.ailments & 0x7FFF & !ILL_PORTED != 0 {
            return Err("its status");
        }
        if !ails && !cures && r.ailment_kind != 0 || !PROGRAMS.contains(&r.program) {
            return Err("more than damage");
        }
        if usize::from(look.order) >= ORDER_GAPS.len() {
            return Err("its own choice of targets");
        }
        if r.mp_kind != 0 && (!matches!(r.mp_kind, 5 | 0xB | 0xC) || r.kind != 1 || r.hits_max > 1) {
            return Err("its kind of magic change");
        }
        if look.effect && !self.cuts.contains_key(&s) {
            return Err("no effect timing");
        }
        if c.select == 0 {
            return Err("no target");
        }
        let Some(m) = self.skill_motion(actor, s) else { return Err("its motion") };
        let one = c.select.count_ones() == 1;
        let t = c.select.trailing_zeros() as usize;
        match move_kind(s, m.move_kind) {
            0 => Ok(()),
            1 => Ok(()),
            2 if r.target_kind != 0 => Ok(()),
            2 if one && t != actor => Ok(()),
            _ => Err("its move"),
        }
    }

    /// The way from place `actor` to place `t`, and how much of it lies ahead of the unit as it was placed.
    fn aim_dir(&self, actor: usize, t: usize) -> ([f32; 3], f32) {
        let v = flat_dir(centre(&self.forms[t]), centre(&self.forms[actor]));
        let f = forward(self.forms[actor].home_rot);
        (v, f[0] * v[0] + f[2] * v[2])
    }

    /// When (frames of its motion) a unit's leap fades it out.
    fn fades_at(&self, actor: usize, skill: usize) -> Option<f32> {
        let demon = self.places[actor].unit.id;
        FADES_AT.iter().find(|f| f.0 == demon).map(|f| f.1[usize::from(skill != 0)])
    }

    /// Turn toward a single target from the spot.
    fn aim(&mut self, id: u32, actor: usize, select: u16) {
        let t = select.trailing_zeros() as usize;
        if select.count_ones() == 1 && t != actor {
            let (mut v, ahead) = self.aim_dir(actor, t);
            if ahead < AIM_WIDE {
                // Degrees over radians (both of the original's versions do so): it turns well past the target. The
                // angle to one behind counts from straight back, turned over.
                let angle = ahead.abs().min(1.0).acos().copysign(ahead);
                let share = if angle == 0.0 { 1.0 } else { AIM_DEGREES / angle };
                v = crate::scene::between(forward(self.forms[actor].home_rot), v, share);
            }
            let p = self.add(1, 0, K_TURN, id, actor, AIM_SPEED, 0);
            self.packets[p].v = v;
        }
    }

    /// Step in front of the other side, facing the middle of the targets.
    fn move_before_side(&mut self, id: u32, actor: usize, select: u16) {
        let z = SWEEP - SIDES * 0.5;
        let dest = [0.0, 0.0, if self.forms[actor].stat & F_ENEMY_SIDE != 0 { z } else { -z }];
        let at: Vec<[f32; 3]> = (0..PLACES)
            .filter(|&i| select & 1 << i != 0 && self.forms[i].stat & F_USED != 0)
            .map(|i| self.forms[i].home)
            .collect();
        let n = at.len().max(1) as f32;
        let middle: [f32; 3] = std::array::from_fn(|i| at.iter().map(|p| p[i]).sum::<f32>() / n);
        let p = self.add(1, 0, K_MOVE, id, actor, 0, 0);
        (self.packets[p].v, self.packets[p].f) = (dest, MOVE_SPEED);
        let p = self.add(1, 0, K_TURN, id, actor, TURN_SPEED, 0);
        self.packets[p].v = flat_dir(middle, dest);
    }

    /// A falling unit's look: hurt, then dark, then clear; its voice and sound. An enemy with a script to run stays;
    /// one of stone that a blow brings down shatters.
    fn fall_visual(&mut self, f: i32, id: u32, d: usize, shatters: bool) {
        let changed = self.places[d].unit.bad_status & STATUS == CHANGED;
        let voice = i32::from(if changed { CHANGED_SOUNDS } else { self.places[d].unit.id });
        if self.fall_script(d) != 0 {
            self.add_ill_end(f, id, d);
            self.add(f, 0, K_SCRIPTED_FALL, id, d, 0, 0);
            self.add(f + FALL_DARK_AT, 0, K_VOICE, id, d, voice, 0);
            return;
        }
        if let Some(s) = self.fall_scene(d) {
            self.add_ill_end(f, id, d);
            self.add(f, 0, K_APART, id, d, 0, 0);
            let [wait, out, stay, back] = s.fades;
            self.add(f + wait, 0, K_FADE_OUT, id, d, out, 0);
            if back > 0 {
                self.add(f + 2 + out + stay + wait, 0, K_FADE_IN, id, d, back, 0);
            }
            self.add(f - 3 + out + stay + wait, 0, K_SCENE, id, d, 0, 0);
            self.add(f + FALL_DARK_AT, 0, K_VOICE, id, d, voice, 0);
            self.stack.clear();
            (self.coming, self.end) = (Some(*s), SCENE_NEXT);
            return;
        }
        if shatters {
            if !self.hero(d) {
                self.add(f, 0, K_COLOUR, id, d, SHATTER_FADE, 0);
                self.add(f + SHATTER_FADE, 0, K_ALPHA, id, d, SHATTER_FADE, 0);
            }
            self.add(f + 1, SHATTER_EFFECT_TICKS, K_HIT_EFFECT, id, d, SHATTER_EFFECT, 0);
            self.add(f + FALL_DARK_AT, 0, K_VOICE, id, d, voice, 0);
            self.add_se(f + FALL_DARK_AT, id, d, SE_SHATTER);
            return;
        }
        self.add(f, 0, K_FALL, id, d, 0, 0);
        if !self.hero(d) {
            self.add(f + FALL_DARK_AT, 0, K_COLOUR, id, d, FALL_FADE, 0);
            self.add(f + FALL_CLEAR_AT, 0, K_ALPHA, id, d, FALL_FADE, 0);
        }
        self.add(f + FALL_DARK_AT, 0, K_VOICE, id, d, voice, 0);
        self.add_se(f + FALL_DARK_AT, id, d, SE_FALL);
    }

    /// A unit falls: counted at once; it leaves the battle when its time list ends.
    fn fall(&mut self, k: usize, d: usize, rng: &mut Rng) {
        if self.places[d].flag & 0x20 != 0 {
            return;
        }
        if self.places[d].flag & ENEMY_SIDE != 0 {
            let terms = Terms {
                hero_level: self.places[0].unit.level.into(),
                difficulty: self.setup.difficulty,
                boss_rush: self.setup.boss_rush,
                special_flag: self.special_flags.get(d).copied().unwrap_or(false),
            };
            let u = &self.places[d].unit;
            self.rewards.fallen(u.id, u.level, &terms, rng);
            log::debug!("battle: rewards so far {:?}", self.rewards);
        }
        if self.forms[d].stat & F_USED == 0 || self.forms[d].stat & F_SHOWN == 0 {
            return;
        }
        self.places[d].flag |= FALLING;
        if self.places[d].flag & ENEMY_SIDE != 0 {
            let event = DEVIL_AI.get(usize::from(self.places[d].unit.id)).map_or(0, |ai| ai.dead_event);
            if event != 0 && self.fall_scene(d).is_none() {
                return self.hold(&format!("the event at a fall ({event})"));
            }
        }
        // An enemy with a script leaves once it has run; one with a scene falls apart in it.
        if !self.hero(d) && self.fall_script(d) == 0 && self.fall_scene(d).is_none() {
            let (end, id) = (self.actions[k].times[d].end, self.actions[k].id);
            self.add(end, 0, K_RETURN, id, d, 1, 0);
        }
    }

    /// The empty places an enemy may call another to.
    fn open_places(&self) -> u16 {
        let most = encounter(self.setup.encounter).map_or(0, |e| usize::from(e.max_party));
        if self.calls == 0 {
            return 0;
        }
        let empty = |i: &usize| self.forms[*i].stat & F_USED == 0;
        ENEMY.take(most).filter(empty).fold(0, |m, i| m | 1 << i)
    }

    /// An enemy calls another, or the hero a demon of the stock, to place `d` at tick `frame` of the action.
    fn call(&mut self, k: usize, d: usize, frame: i32) {
        let (actor, id, stock, mut demon) = {
            let a = &self.actions[k];
            (a.actor, a.id, a.stock, a.summon)
        };
        let mut hp = ENEMY_FORMATS.get(usize::from(demon)).map_or(0, |f| i32::from(f.hp));
        if let Some(k) = stock {
            let Some((_, u)) = self.stock.iter().find(|s| s.0 == k) else { return };
            (demon, hp) = (u.id, u.hp.into());
        } else if self.calls > 0 {
            self.calls -= 1;
        }
        self.add(frame, 0, K_CALL, id, d, i32::from(demon), stock.map_or(-1, |k| k as i32));
        self.add(frame + 1, 0, K_COLOUR, id, d, 0, 0);
        self.add(frame + 1, 0, K_ALPHA, id, d, CALL_ALPHA, FULL_ALPHA);
        self.add(frame + CALL_COLOUR_AT, 0, K_COLOUR, id, d, CALL_COLOUR, OWN_COLOUR);
        tl_set(&mut self.actions[k].times[actor], frame, CALL_LOCK, CALL_END);
        self.actions[k].times[d].hp = hp;
        let enemy = self.places[actor].flag & ENEMY_SIDE != 0;
        self.say(k, if enemy { SAYS_CALLED_BY_ENEMY } else { SAYS_CALLED }, About::Unit(demon));
        log::debug!("battle: place {actor} calls demon {demon} to place {d}");
    }

    /// An enemy is at `place`, not seen yet, the others where they are.
    pub fn appears(&mut self, place: usize, unit: Unit, form: Form) {
        let at = (form.pos, form.home);
        self.join(place, unit, form, &[]);
        (self.forms[place].pos, self.forms[place].home) = at;
    }

    /// Units stand at new spots.
    pub fn stand_at(&mut self, spots: &[(usize, [f32; 3])]) {
        for &(i, at) in spots {
            (self.forms[i].home, self.forms[i].pos) = (at, at);
        }
    }

    /// The unit called to `place` is there: its side at its new spots, and its turn to come if it is that side's.
    pub fn join(&mut self, place: usize, unit: Unit, form: Form, spots: &[(usize, [f32; 3])]) {
        let enemy = ENEMY.contains(&place);
        let flag = IN | if enemy { ENEMY_SIDE } else { 0 };
        self.places[place] = Place { flag, skills_owned: unit.skills.clone(), unit, ..Place::default() };
        let stat = F_USED | F_MODEL | F_SHOWN | if enemy { F_ENEMY_SIDE } else { 0 };
        self.forms[place] = Form { stat, colour: 0, alpha: 0, tinted: true, ..form };
        for &(i, at) in spots {
            (self.forms[i].home, self.forms[i].pos) = (at, at);
        }
        if enemy {
            self.enemies += 1;
        } else {
            self.players += 1;
        }
        self.loading = true;
        for i in 0..ORDER {
            if usize::try_from(self.order[i]).is_ok_and(|o| !self.alive(o)) {
                self.order[i] = -1;
            }
        }
        if (self.state & ENEMY_TURN != 0) != enemy {
            return;
        }
        let from = (self.order_index + 1).max(0) as usize;
        let Some(slot) = (from..ORDER).find(|&i| self.order[i] < 0) else { return };
        self.order[slot] = place as i8;
        // The rest of the order by speed, empty entries where they are.
        let at: Vec<usize> = (from..ORDER).filter(|&i| self.order[i] >= 0).collect();
        let units: Vec<(usize, i32)> = at
            .iter()
            .map(|&i| self.order[i] as usize)
            .map(|o| (o, party::stat(&self.places[o].unit, AGILITY)))
            .collect();
        for (&i, o) in at.iter().zip(order(&units)) {
            self.order[i] = o as i8;
        }
    }

    /// Macca scattered in panic: the party loses some of its own, or gets some of what an enemy carries.
    fn scatter(&mut self, k: usize, frame: i32, rng: &mut Rng) {
        let actor = self.actions[k].actor;
        let luck = |u: &Unit| party::stat(u, LUCK) as f32 / (f32::from(u.level) / 5.0 + 4.0);
        let unit = &self.places[actor].unit;
        let enemy = self.places[actor].flag & ENEMY_SIDE != 0;
        let base = if enemy {
            let carried = ENEMY_FORMATS.get(usize::from(unit.id)).map_or(0, |f| f.macca);
            (f32::from(carried) * luck(&self.places[0].unit)) as i32
        } else {
            let l = luck(unit);
            if l.abs() < 0.001 { 0 } else { (self.macca as f32 / 20.0 / l) as i32 }
        };
        let r = rng.next_f32() - 0.5;
        let mut n = ((r + r) * 0.1 * base as f32 + base as f32) as i32;
        if !enemy && matches!(self.setup.difficulty, 0 | 1) {
            n /= 10;
        }
        n = n.max(1);
        if !enemy {
            n = -n.min(self.macca);
        }
        self.macca_change += n;
        tl_set(&mut self.actions[k].times[actor], frame, SCATTER_TICKS, SCATTER_TICKS);
        self.say(k, SAYS_SCATTERED, About::Number(n.abs()));
        log::debug!("battle: place {actor} scatters macca ({n})");
    }

    /// Whether a panic or a curse takes a unit over as it gets ready.
    fn out_of_mind(&mut self, k: usize, rng: &mut Rng) -> bool {
        let actor = self.actions[k].actor;
        let u = &self.places[actor].unit;
        if u.bad_status & STATUS == PANIC && self.actions[k].kind != 3 {
            let enemy = u.flag & (HERO | 0x20) == 0x20;
            if rng.below(100) >= if enemy { WILL_ENEMY } else { WILL_PLAYER } {
                return true;
            }
        }
        u.bad_status & CURSED != 0 && rng.below(CURSE_TAKES) == 0
    }

    /// A panicking or charmed unit picks something to do. False: the battle holds.
    fn whim(&mut self, k: usize, rng: &mut Rng) -> bool {
        let actor = self.actions[k].actor;
        let u = &self.places[actor].unit;
        let mut list = if u.bad_status & STATUS == CHARM {
            CHARMED.to_vec()
        } else if u.bad_status & STATUS != PANIC {
            CURSED_WHIMS.to_vec()
        } else if u.flag & HERO != 0 {
            HERO_PANICS.to_vec()
        } else if u.flag & 0x20 != 0 {
            ENEMY_PANICS.to_vec()
        } else {
            DEMON_PANICS.to_vec()
        };
        if self.state & NO_LEAVE != 0 {
            list.retain(|w| w.0 != Whim::Talk);
        }
        let mut c = Choice { command: C_DAZED, ..Choice::default() };
        for _ in 0..WHIMS {
            let sum: u32 = list.iter().map(|w| w.1).sum();
            if sum == 0 {
                break;
            }
            let r = rng.below(sum);
            let mut acc = 0;
            let n = list.iter().position(|w| {
                acc += w.1;
                r < acc
            });
            let Some(n) = n else { break };
            if let Some(found) = self.act_out(actor, list[n].0, rng) {
                c = found;
                break;
            }
            list[n].1 = 0;
        }
        log::debug!("battle: place {actor} is out of its mind: command {} ({:#x})", c.command, c.index);
        if c.command == C_SKILL
            && let Err(why) = self.skill_ported(actor, &c)
        {
            self.hold(&format!("skill {:#x} of a unit out of its mind ({why})", c.index));
            return false;
        }
        let a = &mut self.actions[k];
        (a.command, a.index, a.select, a.summon) = (c.command, c.index, c.select, 0);
        (a.item, a.stock) = (None, None);
        a.why = if c.command == C_TALK { Why::Panicking } else { Why::Asked };
        a.raves = true;
        let status = self.places[actor].unit.bad_status;
        let says = match (status & STATUS, c.command) {
            (_, C_HURT) => SAYS_CURSE_HURTS,
            (CHARM, C_DAZED) => SAYS_STRANGE,
            (_, C_DAZED) => SAYS_DUMBFOUNDED,
            // (An attack tells of the curse first.)
            (_, C_ATTACK) if status & CURSED != 0 => SAYS_CURSED,
            (CHARM, _) => SAYS_TURNED,
            _ => SAYS_CONFUSED,
        };
        self.say(k, says, self.speaks_of(actor));
        true
    }

    /// The action of a whim, unless it can't be done.
    fn act_out(&mut self, me: usize, whim: Whim, rng: &mut Rng) -> Option<Choice> {
        let (command, index, turned) = match whim {
            Whim::Attack => (C_ATTACK, 0, true),
            Whim::Heal => (C_SKILL, self.own_skill(me, HEALS, rng)?, true),
            Whim::Raise => (C_SKILL, self.own_skill(me, RAISES, rng)?, true),
            Whim::Macca => {
                if me < 4 && self.macca == 0 {
                    return None;
                }
                let p = &mut self.places[me];
                if p.unit.flag & 0x20 != 0 && p.flag & SCATTERED != 0 {
                    return None;
                }
                p.flag |= SCATTERED;
                (C_SKILL, SCATTER as i32, false)
            }
            Whim::Leave => {
                let u = &self.places[me].unit;
                let can = u.flag & HERO == 0 && u.id < LEAVES_BELOW;
                return can.then(|| Choice { command: C_LEAVE, ..Choice::default() });
            }
            Whim::Talk => {
                let valid = battle_ai::valid_targets(&self.places, me, 0, 2, 0);
                if me >= PLAYER.end || valid.is_empty() {
                    return None;
                }
                let select = 1 << valid[rng.below(valid.len() as u32) as usize];
                return Some(Choice { command: C_TALK, index: battle_talk::TALK, select, summon: 0 });
            }
            Whim::Nothing => return Some(Choice { command: C_DAZED, ..Choice::default() }),
            Whim::Hurt => return Some(Choice { command: C_HURT, ..Choice::default() }),
        };
        let (kind, area, rule) = battle_ai::target_kind(&self.places, me, command, index, turned);
        let mut valid = battle_ai::valid_targets(&self.places, me, kind, area, rule);
        if valid.is_empty() {
            return None;
        }
        if kind == 0 {
            valid = vec![valid[rng.below(valid.len() as u32) as usize]];
        }
        let select = valid.iter().fold(0, |m, &i| m | 1 << i);
        Some(Choice { command, index, select, summon: 0 })
    }

    /// One of the unit's own skills among `among`, by chance.
    fn own_skill(&self, me: usize, among: std::ops::RangeInclusive<i32>, rng: &mut Rng) -> Option<i32> {
        let own: Vec<i32> = if me < 4 {
            self.places[me].unit.skills.iter().copied().filter(|s| among.contains(s)).collect()
        } else {
            let ai = DEVIL_AI.get(usize::from(self.places[me].unit.id))?;
            ai.rows.iter().flatten().map(|r| i32::from(r.1)).filter(|s| among.contains(s)).collect()
        };
        (!own.is_empty()).then(|| own[rng.below(own.len() as u32) as usize])
    }

    /// The unit at place `d` is a fly from now on: every stat but its agility is 1, and its most life and magic go by
    /// them (not an enemy's).
    fn turns_to_fly(&mut self, d: usize, ev: &mut Vec<Event>) {
        let u = &mut self.places[d].unit;
        battle_rules::set_status(u, CHANGED);
        if u.flag & 0x20 == 0 {
            (u.max_hp, u.max_mp) = party::max_hp_mp(u);
            (u.hp, u.mp) = (u.hp.min(u.max_hp), u.mp.min(u.max_mp));
        }
        log::debug!("battle: place {d} turns into a fly (life {}/{})", u.hp, u.max_hp);
        let f = &mut self.forms[d];
        let was = f.visual.unwrap_or(crate::unit_visuals::HERO);
        // Its motions are a fly's at once, its size once the camera changes.
        f.visual = Some(Visual {
            center: was.center,
            size: was.size,
            height: was.height,
            scale: was.scale,
            one_shot: was.one_shot,
            ..FLY_FIGURE
        });
        (f.resizes, f.light, f.shake, f.shake_x) = (true, true, None, 0.0);
        if d < PLAYER.end {
            f.rot = [0.0, 1.0, 0.0, 0.0];
        }
        ev.push(Event::TurnsToFly(d));
    }

    /// The battle is over: what does not last beyond it ends (shock, freeze, sleep, panic, bind, charm, being a fly,
    /// stone).
    fn ills_end_with_battle(&mut self) {
        for p in &mut self.places {
            let u = &mut p.unit;
            let st = u.bad_status & STATUS;
            if u.flag & 1 == 0
                || !matches!(st, SHOCK | FREEZE | SLEEP | PANIC | BIND | CHARM | CHANGED | 0x400)
            {
                continue;
            }
            u.bad_status &= !STATUS;
            if st == CHANGED {
                (u.max_hp, u.max_mp) = party::max_hp_mp(u);
            }
        }
    }

    /// A turn lost to a status.
    fn lose_turn(&mut self, k: usize) -> bool {
        let (actor, id) = (self.actions[k].actor, self.actions[k].id);
        let st = self.places[actor].unit.bad_status & STATUS;
        if !matches!(st, SHOCK | FREEZE | SLEEP | BIND | 0x400) {
            self.hold(&format!("acting under status {st:#x}"));
            return false;
        }
        log::debug!("battle: place {actor} loses its turn (status {st:#x})");
        self.actions[k].times = self.fresh_times();
        self.add(0, 0, K_OLD_PRESS, id, actor, 0, 0);
        self.add_press(id, actor, Outcome::Normal);
        if matches!(st, SHOCK | FREEZE) {
            self.add_ill_end(ILL_END_AT, id, actor);
        } else if st == SLEEP {
            let u = &self.places[actor].unit;
            let (hp, mp) = (i32::from(u.max_hp / REST_SHARE), i32::from(u.max_mp / REST_SHARE));
            self.add(REST_AT, 0, K_HP, id, actor, hp, 0);
            self.add(REST_AT, 0, K_MP, id, actor, mp, 0);
        }
        if self.state & ENEMY_TURN != 0 {
            self.shot(SHOT_ENEMY_BAD);
        }
        tl_set(&mut self.actions[k].times[actor], 0, ILL_TICKS, ILL_TICKS);
        self.go(k, CHECK1)
    }

    /// The curse takes life from its unit instead of a turn's action.
    fn curse_hurts(&mut self, k: usize, rng: &mut Rng) {
        let (actor, id) = (self.actions[k].actor, self.actions[k].id);
        let mut dmg = i32::from(self.places[actor].unit.max_hp) * CURSE_HURTS / 100;
        let left = self.actions[k].times[actor].hp;
        let p = &self.places[actor];
        let once = p.flag & (battle_rules::HELD_OUT_NOW << 1) == 0;
        let holds = battle_rules::ENDURE.into_iter().find(|&s| once && party::has_skill(&p.unit, s));
        if let Some(skill) = holds.filter(|_| dmg > 0 && left <= dmg) {
            dmg = left - 1;
            self.add(0, 0, K_NAME, id, actor, skill, 0);
            self.places[actor].flag |= battle_rules::HELD_OUT_NOW * 3;
        }
        log::debug!("battle: the curse takes {dmg} from place {actor}");
        self.actions[k].times[actor].hp = (left - dmg).max(0);
        let dead = battle_rules::can_fall(self.actions[k].times[actor].hp, &self.places[actor].unit);
        if dead {
            self.fall_visual(0, id, actor, false);
        } else {
            self.add(0, 0, K_HURT, id, actor, 0, 0);
        }
        self.add_se(0, id, actor, SE_HIT);
        self.add_number(1, id, actor, battle_panel::LIFE_LOST, [dmg, 0]);
        self.add(0, 0, K_HP, id, actor, -dmg, 0);
        tl_set(&mut self.actions[k].times[actor], 0, FALL_TICKS, FALL_TICKS);
        if dead {
            self.fall(k, actor, rng);
        }
        self.add(0, 0, K_OLD_PRESS, id, actor, 0, 0);
        self.add_press(id, actor, Outcome::Normal);
    }

    /// Poison hurts a unit once it has acted, while any opponent stands.
    fn poison(&mut self, k: usize, rng: &mut Rng) {
        let (actor, id) = (self.actions[k].actor, self.actions[k].id);
        let p = &self.places[actor];
        let falls = |f: &Self, i: usize| {
            f.actions[k].times[i].hp == 0 && battle_rules::can_fall(0, &f.places[i].unit)
        };
        let foes = if actor < 4 { ENEMY } else { PLAYER };
        if p.unit.bad_status & STATUS != POISON
            || falls(self, actor)
            || self.end != 0
            || p.flag & 0x20 != 0
            || !foes.clone().any(|i| self.forms[i].stat & F_USED != 0 && !falls(self, i))
        {
            return;
        }
        let at = self.actions[k].times.iter().map(|t| t.lock).max().unwrap_or(0);
        let dmg = i32::from(p.unit.max_hp / POISON_SHARE);
        log::debug!("battle: poison takes {dmg} from place {actor}");
        let t = &mut self.actions[k].times[actor];
        t.hp = (t.hp - dmg).max(0);
        let dead = falls(self, actor);
        if dead {
            self.fall_visual(at, id, actor, false);
        } else {
            self.add(at, 0, K_SHAKE, id, actor, 0, 0);
            self.add_se(at, id, actor, SE_HIT);
        }
        self.add_number(at + 1, id, actor, battle_panel::LIFE_LOST, [dmg, 0]);
        self.add(at, 0, K_HP, id, actor, -dmg, 0);
        if dead {
            tl_set(&mut self.actions[k].times[actor], at, FALL_TICKS, FALL_TICKS);
            self.fall(k, actor, rng);
            tl_set(&mut self.actions[k].times[actor], at, FALL_AFTER, FALL_AFTER);
        } else {
            tl_set(&mut self.actions[k].times[actor], at, ILL_TICKS, ILL_TICKS);
        }
    }

    fn check1(&mut self, k: usize, rng: &mut Rng) {
        let (actor, id) = (self.actions[k].actor, self.actions[k].id);
        self.poison(k, rng);
        let lock = self.actions[k].times.iter().map(|t| t.lock).max().unwrap_or(0);
        for f in 0..PLACES {
            let t = self.actions[k].times[f];
            let shown = self.forms[f].stat & F_USED != 0 && self.forms[f].stat & F_SHOWN != 0;
            if shown
                && t.hp == 0
                && self.places[f].flag & IN != 0
                && self.places[f].flag & 0x20 == 0
                && battle_rules::can_fall(0, &self.places[f].unit)
            {
                self.fall_visual(lock, id, f, false);
                tl_set(&mut self.actions[k].times[f], lock, FALL_TICKS, FALL_TICKS);
                self.fall(k, f, rng);
                tl_set(&mut self.actions[k].times[f], lock, FALL_AFTER, FALL_AFTER);
            }
        }
        let at = self.actions[k].times[actor];
        if !(at.hp == 0 && battle_rules::can_fall(0, &self.places[actor].unit))
            && self.forms[actor].stat & F_MOVED != 0
        {
            let e = self.actions[k].times.iter().map(|t| t.end).max().unwrap_or(0);
            let back = match self.actions[k] {
                Action { faded: Some(_), .. } => FADED_BACK,
                Action { fast: true, .. } => 1,
                _ => BACK_TICKS,
            };
            tl_set(&mut self.actions[k].times[actor], e, back, back);
            if self.actions[k].faded.is_some() {
                self.add(e, 0, K_COLOUR, id, actor, 0, 0);
                self.add(e, 0, K_ALPHA, id, actor, FADE_CLEAR, FULL_ALPHA);
                self.add(e + FADE_DARK, 0, K_COLOUR, id, actor, FADE_CLEAR, OWN_COLOUR);
                self.add(e, 0, K_LET_GO, id, actor, 0, 0);
            }
        }
        let pt = self.actions[k].times.iter().map(|t| t.end).max().unwrap_or(0).max(0) as u32;
        self.actions[k].packettime = pt;
        self.add((pt * EFFECT_END_PERCENT / 100) as i32, 0, K_EFFECT_END, id, actor, 0, 0);
    }

    // ---- Timed effects.

    #[allow(clippy::too_many_arguments)]
    fn add(&mut self, start: i32, len: i32, kind: u8, id: u32, place: usize, a: i32, b: i32) -> usize {
        self.packets.push(Packet { start, len, kind, id, place, a, b, ..Packet::default() });
        self.packets.len() - 1
    }

    /// A number over place `d`: the same action's one before it goes, and other actions' keep their copies.
    fn add_number(&mut self, start: i32, id: u32, d: usize, kind: i32, values: [i32; 2]) {
        let mut used = Vec::new();
        for q in self.packets.iter_mut().filter(|q| q.kind == K_NUMBER && q.place == d) {
            if q.id != id {
                used.push(q.copy);
            } else if start < q.start + q.len {
                q.len = (start - q.start).max(0);
            }
        }
        let p = self.add(start, NUMBER_TICKS, K_NUMBER, id, d, kind, values[0]);
        self.packets[p].c = values[1];
        self.packets[p].copy = (0..).find(|n| !used.contains(n)).unwrap_or(0);
    }

    /// A word over place `d`, with the action's number.
    fn add_word(&mut self, start: i32, id: u32, d: usize, word: i32) {
        let mut copy = 0;
        for q in self.packets.iter_mut().filter(|q| q.id == id) {
            if q.kind == K_NUMBER {
                copy = q.copy;
            } else if q.kind == K_WORD && q.place == d && start < q.start + q.len {
                q.len = (start - q.start).max(0);
            }
        }
        if word == WORD_BLOCK {
            self.add_se(start, id, d, SE_BLOCK);
        }
        let p = self.add(start, NUMBER_TICKS, K_WORD, id, d, word, 0);
        self.packets[p].copy = copy;
    }

    /// The numbers and words rising now, in the order they were set off.
    pub fn rising(&self) -> Vec<Rising> {
        let there = |p: &&Packet| matches!(p.kind, K_NUMBER | K_WORD) && p.start <= 0 && p.time > 0;
        self.packets
            .iter()
            .filter(there)
            .map(|p| Rising {
                place: p.place,
                copy: p.copy,
                word: p.kind == K_WORD,
                kind: p.a,
                values: [p.b, p.c],
                time: p.time - 1,
                left: p.len + 1,
            })
            .collect()
    }

    fn add_se(&mut self, start: i32, id: u32, place: usize, se: i32) {
        let dup = self
            .packets
            .iter()
            .any(|p| p.kind == K_SE && p.start > start - SE_WINDOW && p.start <= start && p.a == se);
        if !dup {
            self.add(start, 0, K_SE, id, place, se, 0);
        }
    }

    fn add_press(&mut self, id: u32, place: usize, o: Outcome) {
        self.add_press_at(0, id, place, o);
    }

    fn add_press_at(&mut self, start: i32, id: u32, place: usize, o: Outcome) {
        self.icons_lost = matches!(o, Outcome::Miss | Outcome::Null | Outcome::Repel | Outcome::Drain);
        let (dp, dt) = self.press.change(o);
        self.add(start, 0, K_PRESS, id, place, dp, dt);
    }

    fn packets_tick(&mut self, ev: &mut Vec<Event>) {
        let mut i = 0;
        while i < self.packets.len() {
            let p = self.packets[i];
            // The skill's colour stays while Analyze's panel is read.
            if p.kind == K_SKILL_COLOUR_OFF && self.actions.iter().any(|a| a.id == p.id && a.analyzing) {
                i += 1;
                continue;
            }
            if p.start > 0 {
                self.packets[i].start -= 1;
                i += 1;
                continue;
            }
            if p.len < 0 {
                self.packets.remove(i);
                continue;
            }
            self.run_packet(&p, ev);
            let q = &mut self.packets[i];
            q.len -= 1;
            q.time += 1;
            i += 1;
        }
    }

    fn run_packet(&mut self, p: &Packet, ev: &mut Vec<Event>) {
        let d = p.place;
        match p.kind {
            K_HP => battle_rules::add_hp(&mut self.places[d].unit, p.a),
            K_MOON => {
                self.setup.moon_age = (self.setup.moon_age + MOON_STEP) % MOON_AGES;
                log::debug!("battle: the moon moves on to {}", self.setup.moon_age);
                ev.push(Event::Moon(self.setup.moon_age));
            }
            K_ANALYZE => {
                // (Not if it was closed before it came.)
                if self.actions.iter().any(|a| a.id == p.id && a.analyzing) {
                    self.analyzed = Some(d);
                }
                self.panels = false;
            }
            K_PRESS => {
                if self.state & KEEP_ICONS == 0 {
                    let before = self.press.total;
                    self.press.full = (self.press.full + p.a).max(0);
                    self.press.total = (self.press.total + p.b).max(0);
                    if self.state & ENEMY_TURN == 0 {
                        self.icons_used += before - self.press.total;
                    }
                    log::debug!("battle: icons {} ({} full)", self.press.total, self.press.full);
                }
            }
            K_SE => ev.push(Event::Se(p.a)),
            K_MP => {
                let u = &mut self.places[d].unit;
                u.mp = (i32::from(u.mp) + p.a).clamp(0, i32::from(u.max_mp)) as u16;
            }
            K_SKILL_SE => {
                let look = SKILL_LOOKS[p.a as usize];
                ev.extend((if p.b != 0 { look.target_sound } else { look.sound }).map(Event::SkillSe));
            }
            K_COPY_FADES => self.copy_fades(d, p.time),
            K_MESSAGE => self.banner.show(Label::Message(p.a as u8, p.about)),
            K_NAME => self.banner.show(Label::Skill(p.a as u16)),
            K_LET_GO => ev.push(Event::Release(d)),
            K_SKILL_EFFECT if p.time == 0 => {
                self.shot(SHOT_USER_CUT);
                ev.push(self.effect(p, Effect::Skill { skill: p.a as usize, on_target: false }));
            }
            K_TARGET_EFFECT if p.time == 0 => {
                self.shot(SHOT_TARGET_CUT);
                ev.push(self.effect(p, Effect::Skill { skill: p.a as usize, on_target: true }));
            }
            K_WORD if p.time == 0 && matches!(p.a, WORD_MISS | WORD_BLOCK) => {
                log::debug!("battle: place {d} {}", if p.a == WORD_MISS { "is missed" } else { "blocks" });
            }
            K_EVADE => {
                log::debug!("battle: place {d} evades");
                self.forms[d].aside = Some(Aside::new(self.forms[d].visual.map_or(0.0, |v| v.size)));
            }
            K_HURT => self.hurt(d, false, ev),
            K_SHAKE => {
                self.forms[d].shake =
                    Some(Shake { falling: false, time: 0, until: HURT_TICKS, range: POISON_SHAKE });
            }
            K_ILL_HURT => {
                self.hurt(d, ILL_STILL.contains(&(p.a as u16)), ev);
            }
            K_ILL => {
                let u = &mut self.places[d].unit;
                if p.a != 0 {
                    battle_rules::set_status(u, p.a as u16);
                } else {
                    u.bad_status &= !STATUS;
                }
                log::debug!("battle: place {d} status {:#x} (its effect is not drawn yet)", u.bad_status);
            }
            K_FLY => self.turns_to_fly(d, ev),
            K_SUPPORT => {
                let c = &mut self.places[d].counters;
                battle_rules::add_support(c, p.a as u32, p.b as u8);
                log::debug!("battle: place {d} support {:#x}, counters {:?} (not drawn yet)", p.a, &c[4..16]);
            }
            K_ILL_END_MOTION => {
                self.forms[d].shake = None;
                self.forms[d].shake_x = 0.0;
                ev.push(self.wait(d));
            }
            K_FALL => {
                let hero = self.hero(d);
                self.hurt(d, !hero, ev);
            }
            K_TALK_MOTION => ev.push(Event::Motion { place: d, motion: p.a, mode: 0, speed: 1.0 }),
            K_APART => ev.push(Event::Motion { place: d, motion: APART_MOTION, mode: 2, speed: 1.0 }),
            K_FADE_OUT => ev.push(Event::WhiteOut(p.a as u16)),
            K_FADE_IN => ev.push(Event::FadeIn(p.a as u16)),
            K_SCRIPTED_FALL => {
                let v = self.forms[d].visual.unwrap_or(crate::unit_visuals::HERO);
                self.forms[d].fallen_wait = true;
                self.forms[d].shake =
                    Some(Shake { falling: false, time: 0, until: HURT_TICKS, range: SCRIPTED_SHAKE });
                ev.push(Event::Motion {
                    place: d,
                    motion: i32::from(v.ill_motion),
                    mode: 0,
                    speed: v.ill_speed,
                });
            }
            K_COLOUR => {
                let f = &mut self.forms[d];
                if f.stat & F_USED != 0 {
                    f.rgb = Fade { base: f.colour, target: p.b as u8, frame: 0, max: p.a, on: p.a != 0 };
                    if p.a == 0 {
                        f.colour = p.b as u8;
                    }
                    f.tinted = true;
                }
            }
            K_ALPHA => {
                let f = &mut self.forms[d];
                if f.stat & F_USED != 0 {
                    f.a = Fade { base: f.alpha, target: (p.b >> 24) as u8, frame: 0, max: p.a, on: p.a != 0 };
                    if p.a == 0 {
                        f.alpha = (p.b >> 24) as u8;
                    }
                    f.tinted = true;
                }
            }
            K_CALL => ev.push(Event::Call { place: d, demon: p.a as u16, stock: usize::try_from(p.b).ok() }),
            K_RETURN => self.unit_returns(d, p.a != 0, ev),
            K_FORM_BITS => {
                let f = &mut self.forms[d];
                if f.stat & F_USED != 0 {
                    if p.a != 0 {
                        f.stat |= p.b as u32;
                    } else {
                        f.stat &= !(p.b as u32);
                    }
                }
            }
            K_MOVE => {
                let f = &mut self.forms[d];
                if self.places[d].flag & IN != 0 && self.places[d].flag & RETURNED == 0 {
                    f.stat |= F_MOVED;
                    f.mv = Some(Move { from: f.pos, to: p.v, add: p.f, t: 0.0 });
                }
            }
            K_TURN => {
                if (1..=100).contains(&p.a) {
                    self.forms[d].turn = Some((p.v, p.a as f32 / 100.0));
                }
            }
            K_SKILL_COLOUR_OFF => {
                self.shot(SHOT_SKILL_END);
                ev.push(Event::SkillEnd);
            }
            K_MOTION => {
                let mode = if p.b == 0 { 0 } else { 3 };
                ev.push(Event::Motion { place: d, motion: p.a, mode, speed: p.f });
            }
            K_NUMBER if p.time == 0 => {
                let what = match p.a {
                    battle_panel::LIFE_LOST | battle_panel::BOTH_LOST => "damage",
                    battle_panel::MAGIC_LOST => "magic damage",
                    _ => "recovery",
                };
                log::debug!("battle: {} {what} to place {d}", p.b)
            }
            K_HIT_EFFECT if p.time == 0 => ev.push(self.effect(p, Effect::Own(p.a))),
            K_VOICE if p.time == 0 => ev.push(Event::Fall(p.a as u16)),
            _ => {}
        }
    }

    fn effect(&self, p: &Packet, what: Effect) -> Event {
        let a = self.actions.iter().find(|a| a.id == p.id && a.over < 2);
        let user = a.map_or(p.place, |a| a.actor);
        let select = a.map_or(0, |a| a.select);
        let on_enemies = if select == 0 { p.place >= PLAYER.end } else { select & 0xF == 0 };
        let target = if select == 0 { user } else { select.trailing_zeros() as usize };
        Event::Effect { what, place: p.place, ticks: p.len, user, on_enemies, target }
    }

    fn hurt(&mut self, d: usize, falling: bool, ev: &mut Vec<Event>) {
        let v = self.forms[d].visual.unwrap_or(crate::unit_visuals::HERO);
        let until = if falling { u32::from(v.bad_frame) } else { HURT_TICKS };
        self.forms[d].shake = Some(Shake { falling, time: 0, until, range: SHAKE });
        if self.forms[d].stat & F_SHOWN != 0 {
            ev.push(Event::Motion {
                place: d,
                motion: i32::from(v.hurt_motion),
                mode: 0,
                speed: v.hurt_speed,
            });
        }
    }

    /// A unit leaves: hidden, out of the battle; a fallen one with its life 0 and dead.
    fn unit_returns(&mut self, d: usize, fallen: bool, ev: &mut Vec<Event>) {
        let p = &mut self.places[d];
        if p.flag & IN == 0 || p.flag & RETURNED != 0 {
            return;
        }
        ev.push(Event::Hide(d));
        let enemy = p.flag & ENEMY_SIDE != 0;
        let u = &mut p.unit;
        if enemy {
            u.flag = 0;
        } else if u.flag & HERO == 0 {
            u.flag &= !2;
        }
        if fallen {
            (u.hp, u.bad_status) = (0, DEAD);
        } else if !enemy && LEFT_BEHIND.contains(&(u.bad_status & STATUS)) {
            u.bad_status &= !STATUS;
        }
        p.flag |= RETURNED;
        if let Some(stock) = self.forms[d].stock {
            ev.push(Event::Stored { stock, unit: p.unit.clone() });
        }
        self.forms[d] = Form::default();
        if enemy {
            self.enemies -= 1;
        } else {
            self.players -= 1;
        }
        log::debug!("battle: place {d} leaves the battle");
    }

    // ---- Units.

    fn units_tick(&mut self, rng: &mut Rng, ev: &mut Vec<Event>) {
        let waiting: Vec<Event> = (0..self.forms.len()).map(|i| self.wait(i)).collect();
        for (i, f) in self.forms.iter_mut().enumerate() {
            if let Some(m) = &mut f.mv {
                let step = (1.0 - m.t) * m.add;
                m.add += MOVE_GROWS;
                m.t = (m.t + step.max(MOVE_LEAST)).min(1.0);
                f.pos = std::array::from_fn(|k| m.from[k] * (1.0 - m.t) + m.to[k] * m.t);
                if m.t >= 1.0 {
                    f.mv = None;
                }
            }
            if let Some(a) = &mut f.aside {
                match a.tick() {
                    Some(x) => f.aside_x = x,
                    None => (f.aside, f.aside_x) = (None, 0.0),
                }
            }
            if let Some(s) = &mut f.shake {
                if s.time >= s.until {
                    f.shake_x = 0.0;
                    if !s.falling {
                        ev.push(waiting[i].clone());
                    } else if ILL_STILL.contains(&(self.places[i].unit.bad_status & STATUS)) {
                        ev.push(Event::Stop(i));
                    }
                    f.shake = None;
                    continue;
                }
                let r = rng.next_f32() * s.range;
                f.shake_x = if s.time % 2 == 1 { -r } else { r };
                s.range = (s.range - SHAKE_LESS).max(0.0);
                s.time += 1;
            }
        }
    }

    fn colours_tick(&mut self) {
        for f in &mut self.forms {
            if f.rgb.on {
                f.colour = f.rgb.now();
                if f.rgb.frame < f.rgb.max {
                    f.rgb.frame += 1;
                } else {
                    f.rgb.on = false;
                }
            }
            if f.a.on {
                f.alpha = f.a.now();
                if f.a.frame < f.a.max {
                    f.a.frame += 1;
                } else {
                    f.a.on = false;
                }
            }
        }
    }

    /// What the interface shows, but for the texts and the cursors' places. None while it is put away.
    pub fn panel(&self) -> Option<Panel<'_>> {
        if self.talk.is_some() {
            // Numbers and words still rise; the party's rows come back while life is taken or given.
            let rows = PLAYER.map(|i| {
                let there = self.talk_rows && self.forms[i].stat & F_USED != 0;
                (there.then_some(&self.places[i].unit), if there { 0 } else { 4 }, None)
            });
            return Some(Panel {
                menu: None,
                members: rows.collect(),
                icons: None,
                aimed: Vec::new(),
                auto: self.auto,
            });
        }
        if !self.panels {
            return None;
        }
        // (Auto battle shows neither the menu nor the marks on its targets.)
        let aimed = self.targets.as_ref().filter(|t| !t.auto).map_or(0, Targets::chosen);
        let players = self.state & ENEMY_TURN == 0;
        let at = usize::try_from(self.order_index).unwrap_or(0);
        let members = PLAYER.map(|i| {
            let stat = self.forms[i].stat;
            if stat & F_USED == 0 || stat & F_SHOWN == 0 || self.order_index < 0 {
                return (None, 4, None);
            }
            let turn = (0..ORDER).filter(|n| self.order[(at + n) % ORDER] >= 0);
            let order = turn.enumerate().find(|(_, n)| self.order[(at + n) % ORDER] == i as i8).map(|p| p.0);
            let order = order.filter(|_| players);
            let acting = order == Some(0);
            let window = match (aimed & 0xF != 0, aimed & 1 << i != 0, acting) {
                (false, _, true) => 2,
                (false, _, false) => 0,
                (true, true, true) => 3,
                (true, true, false) => 1,
                (true, false, true) => 6,
                (true, false, false) => 5,
            };
            (Some(&self.places[i].unit), window, order)
        });
        let actor = self.actions.last().map_or(0, |a| a.actor);
        let open = |m: &&Menu| {
            !m.auto && self.targets.is_none() && (m.stat != battle_menu::CLOSING || self.menu_stays > 0)
        };
        Some(Panel {
            auto: self.auto,
            menu: self.menu.as_ref().filter(open).map(|m| (m, &self.places[actor].unit)),
            members: members.collect(),
            icons: Some(Icons {
                enemy: !players,
                total: self.press.total,
                full: self.press.full,
                lost: self.icons_lost,
            }),
            aimed: ENEMY.filter(|i| aimed & 1 << i != 0).collect(),
        })
    }

    /// Whether the player's side lost.
    pub fn defeat(&self) -> bool {
        matches!(self.end, HERO_FELL | ALL_UNABLE)
    }

    /// The units of the player's side as they leave the battle (by their party unit).
    pub fn party_units(&self) -> Vec<(usize, Unit)> {
        PLAYER.filter_map(|i| self.forms[i].stock.map(|k| (k, self.places[i].unit.clone()))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_aside_goes_out_and_comes_back() {
        assert_eq!(Aside::new(200.0).range, 100.0);
        let mut a = Aside::new(50.0);
        let path: Vec<f32> = std::iter::from_fn(|| a.tick()).collect();
        let far = path.iter().copied().fold(0.0, f32::max);
        assert!(path[0] == 0.0 && far > 40.0 && far <= 45.0, "{path:?}");
        assert!(path.len() < 40 && path[path.len() - 1] < 3.0, "{path:?}");
    }

    fn unit(flag: u32, id: u16, hp: u16, level: u16, stats: [i8; 6]) -> Unit {
        Unit { flag, id, hp, max_hp: hp, level, stats, ..Unit::default() }
    }

    fn fight(hero_hp: u16, enemy_hp: u16) -> Fight {
        let mut units = vec![None; PLACES];
        units[0] = Some(unit(7, 0, hero_hp, 30, [30, 0, 5, 5, 20, 5]));
        units[4] = Some(unit(0x23, 61, enemy_hp, 2, [3, 0, 6, 4, 2, 7]));
        let mut forms = vec![Form::default(); PLACES];
        // As the formation places them: the party on the near side facing the enemies.
        forms[0] =
            Form::new(Some(crate::unit_visuals::HERO), [0.0, 0.0, -400.0], [0.0, 1.0, 0.0, 0.0], true, None);
        let enemy = crate::unit_visuals::VISUALS.get(61).copied();
        forms[4] = Form::new(enemy, [0.0, 0.0, 400.0], [0.0, 0.0, 0.0, 1.0], false, None);
        Fight::new(Setup { encounter: 1, difficulty: 1, ..Setup::default() }, units, forms)
    }

    fn keys(at: &[(u32, u32)], tick: u32) -> impl Fn(u32, i32, Check) -> bool + '_ {
        move |b, c, _| c == 0 && at.iter().any(|&(t, k)| t == tick && k == b)
    }

    use crate::input::Check;

    #[test]
    fn units_turn_a_fifth_of_the_angle_at_most_a_twentieth_turn() {
        let mut f = fight(100, 40);
        f.forms[4].rot = [0.0, 0.0, 0.0, 1.0];
        f.forms[4].turn = Some(([1.0, 0.0, 0.0], 0.2));
        f.turns_tick();
        let d = forward(f.forms[4].rot);
        // A quarter turn left: a fifth of it is more than the most, so the most is taken.
        assert!((d[0].atan2(-d[2]) - TURN_MOST).abs() < 1e-5, "{d:?}");
        for _ in 0..200 {
            f.turns_tick();
        }
        assert!(f.forms[4].turn.is_none() && forward(f.forms[4].rot)[0] > TURN_DONE);
    }

    #[test]
    fn a_new_shot_brings_units_back_and_ends_held_motions() {
        let mut f = fight(100, 40);
        f.forms[0].pos = [5.0, 0.0, 5.0];
        f.forms[0].rot = [0.0, 0.0, 0.0, 1.0];
        f.forms[0].stat |= F_STAY;
        let mut ev = Vec::new();
        f.shot(SHOT_COMMAND);
        f.shots_tick(&mut Rng::seeded(1), &mut ev);
        // Back in its row, where the command shot has it.
        assert_eq!((f.forms[0].pos[0], f.forms[0].pos[1]), (f.forms[0].home[0], f.forms[0].home[1]));
        assert!(f.view.is_some() && ev.contains(&Event::Show { place: 0, shown: true }));
        assert!(f.forms[0].stat & F_STAY == 0 && matches!(ev[0], Event::Motion { place: 0, mode: 1, .. }));
        // The skill's end shot moves nobody.
        f.forms[0].pos = [5.0, 0.0, 5.0];
        f.shot(SHOT_SKILL_END);
        f.shots_tick(&mut Rng::seeded(1), &mut ev);
        assert_eq!(f.forms[0].pos, [5.0, 0.0, 5.0]);
    }

    #[test]
    fn time_list_waits_for_its_lock() {
        let mut t = Times::default();
        tl_set(&mut t, 0, 10, 10);
        tl_set(&mut t, 0, 5, 5);
        assert_eq!((t.lock, t.end), (15, 15));
    }

    #[test]
    fn first_turn_skips_the_press_camera() {
        let mut f = fight(100, 40);
        let mut rng = Rng::seeded(1);
        let mut ev = Vec::new();
        let none = |_: u32, _: i32, _: Check| false;
        // 3 -> 5 (the setter, camera skipped), 4, 6, 7, then the action starts.
        let mut phases = Vec::new();
        for _ in 0..6 {
            f.tick(&none, &mut rng, &mut ev);
            phases.push(f.phase);
        }
        assert_eq!(phases, vec![5, 4, 6, 7, 7, 7]);
        assert_eq!(f.press, Press { full: 1, total: 1 });
        // The menu is open (it opens on the third tick of the action).
        assert!(f.menu.is_some());
    }

    /// The hero calls a unit of the stock (menu, tab, unit, place); returns the battle and what it asked for.
    fn call_from_stock(mut f: Fight) -> (Fight, Vec<Event>) {
        f.stock = vec![(3, unit(1, 61, 55, 9, [3, 0, 6, 4, 2, 7]))];
        let (mut rng, mut ev) = (Rng::seeded(2), Vec::new());
        let script = [(8, 5), (9, 5), (11, battle_menu::PAD_CONFIRM), (16, battle_menu::PAD_CONFIRM)];
        for tick in 0..400 {
            f.tick(&keys(&script, tick), &mut rng, &mut ev);
            if ev.iter().any(|e| matches!(e, Event::Call { .. })) {
                break;
            }
        }
        (f, ev)
    }

    #[test]
    fn the_hero_calls_a_demon_to_the_first_empty_place() {
        let (mut f, ev) = call_from_stock(fight(100, 40));
        assert!(ev.contains(&Event::Call { place: 1, demon: 61, stock: Some(3) }), "{ev:?}");
        // Set out beside the hero while its place was chosen.
        assert_eq!(f.forms[1].home[0], crate::unit_visuals::HERO.size + CALL_ASIDE);
        let form = Form::new(None, [50.0, 0.0, -400.0], [0.0, 1.0, 0.0, 0.0], true, Some(3));
        f.join(1, f.stock[0].1.clone(), form, &[(0, [-50.0, 0.0, -400.0]), (1, [50.0, 0.0, -400.0])]);
        assert_eq!((f.players, f.enemies), (2, 1));
        assert!(f.alive(1) && f.places[1].flag & ENEMY_SIDE == 0);
        // It acts after the hero.
        assert_eq!(f.order[f.order_index as usize + 1], 1);
        assert_eq!(f.party_units(), vec![(3, f.places[1].unit.clone())]);
    }

    #[test]
    fn a_unit_turned_into_a_fly_until_the_battle_ends() {
        let mut f = fight(100, 40);
        f.places[1] = Place { flag: IN, unit: unit(3, 61, 90, 20, [9; 6]), ..Place::default() };
        let u = &mut f.places[1].unit;
        (u.max_hp, u.max_mp) = party::max_hp_mp(u);
        u.hp = u.max_hp;
        let before = f.places[1].unit.clone();
        let mut ev = Vec::new();
        f.turns_to_fly(1, &mut ev);
        assert_eq!(ev, [Event::TurnsToFly(1)]);
        let now = &f.places[1].unit;
        assert_eq!((now.bad_status, party::stat(now, 0), party::stat(now, AGILITY)), (CHANGED, 1, 9));
        assert!(now.max_hp < before.max_hp && now.hp == now.max_hp);
        f.ills_end_with_battle();
        assert_eq!((f.places[1].unit.bad_status, f.places[1].unit.max_hp), (0, before.max_hp));
    }

    #[test]
    fn with_the_side_full_another_goes_first() {
        let mut f = fight(100, 40);
        for i in 1..4 {
            f.places[i] = Place { flag: IN, unit: unit(3, 61, 40, 9, [1; 6]), ..Place::default() };
            f.forms[i] = Form { stat: f.forms[0].stat, stock: Some(9 + i), ..f.forms[0].clone() };
        }
        f.players = 4;
        let (f, ev) = call_from_stock(f);
        assert!(ev.contains(&Event::Call { place: 1, demon: 61, stock: Some(3) }), "{ev:?}");
        let gone = ev.iter().find_map(|e| match e {
            Event::Stored { stock: 10, unit } => Some(unit),
            _ => None,
        });
        assert_eq!(gone.map(|u| (u.flag, u.hp)), Some((1, 40)));
        assert_eq!(f.players, 3);
    }

    #[test]
    fn a_struck_unit_that_stands_strikes_back() {
        let script = [(8, battle_menu::PAD_CONFIRM), (12, battle_menu::PAD_CONFIRM)];
        let run = |life: u16, skill: i32, seed: u32| {
            let mut f = fight(100, life);
            f.places[4].unit.flag &= !0x20;
            f.places[4].unit.skills = vec![skill];
            let (mut rng, mut ev) = (Rng::seeded(seed), Vec::new());
            for tick in 0..400 {
                f.tick(&keys(&script, tick), &mut rng, &mut ev);
                if f.actions.iter().any(|a| a.kind == KIND_COUNTER && a.seq >= CHECK3) {
                    return Some((f.actions.last().unwrap().index, 100 - f.places[0].unit.hp, f.press));
                }
                if f.done || f.held || f.turn > 0 {
                    break;
                }
            }
            None
        };
        let back: Vec<_> = (1..40).filter_map(|s| run(900, 0x131, s)).collect();
        // About half of the blows are answered, by the skill's own blow, which costs no icon of anyone.
        assert!((8..32).contains(&back.len()), "{}", back.len());
        assert!(back.iter().all(|b| b.0 == 0xA4) && back.iter().any(|b| b.1 > 0));
        // One that falls answers nothing, and neither does one without the skill.
        assert!((1..40).all(|s| run(1, 0x131, s).is_none() && run(900, 0x121, s).is_none()));
    }

    #[test]
    fn a_defeat_whitens_the_screen_and_ends() {
        for (end, white, ends) in
            [(HERO_FELL, HERO_WHITE_AT, HERO_ENDS_AT), (ALL_UNABLE, STONE_WHITE_AT, STONE_ENDS_AT)]
        {
            let mut f = fight(100, 40);
            f.end = end;
            f.enter(11);
            let (mut rng, mut at) = (Rng::seeded(1), None);
            let mut t = 0;
            while !f.done && t < 400 {
                let mut ev = Vec::new();
                f.tick(&|_, _, _| false, &mut rng, &mut ev);
                if ev.contains(&Event::WhiteOut(END_WHITE)) {
                    at = Some(t);
                }
                t += 1;
            }
            assert!(f.done && f.defeat());
            assert_eq!(at, Some(white), "end {end}");
            assert!((ends..ends + 8).contains(&t), "{t}");
        }
    }

    #[test]
    fn hero_attack_kills_and_the_battle_is_won() {
        let mut f = fight(100, 1);
        let mut rng = Rng::seeded(2);
        let mut ev = Vec::new();
        // Confirm Attack, then the target.
        let mut tick = 0;
        let script = [(8, battle_menu::PAD_CONFIRM), (12, battle_menu::PAD_CONFIRM)];
        let mut phases = Vec::new();
        while !f.done && tick < 400 {
            f.tick(&keys(&script, tick), &mut rng, &mut ev);
            if phases.last() != Some(&f.phase) {
                phases.push(f.phase);
            }
            if ev.contains(&Event::Results) {
                assert!(f.phase == 12 || !f.counting);
                f.counting = false;
            }
            tick += 1;
        }
        assert!(f.done, "phases {phases:?}");
        assert_eq!(f.end, WON);
        assert_eq!(f.places[4].unit.hp, 0);
        assert!(f.rewards.exp > 0 && f.rewards.macca > 0 && ev.contains(&Event::Results));
        assert!(ev.contains(&Event::Hide(4)) && ev.contains(&Event::EncounterReset));
        assert!(ev.contains(&Event::Se(SE_HIT)) || ev.contains(&Event::Se(SE_CRITICAL)));
    }

    #[test]
    fn a_critical_hit_shows_its_effect_and_the_battle_goes_on() {
        let script = [(8, battle_menu::PAD_CONFIRM), (12, battle_menu::PAD_CONFIRM)];
        // The first of these draws whose attack is a critical hit.
        let found = (0..500).any(|seed| {
            let mut f = fight(100, 1);
            let mut rng = Rng::seeded(seed);
            let mut ev = Vec::new();
            let mut seen = None;
            for tick in 0..400 {
                f.tick(&keys(&script, tick), &mut rng, &mut ev);
                f.counting = false;
                seen = seen.or(f
                    .packets
                    .iter()
                    .find(|p| p.kind == K_HIT_EFFECT && p.a == CRITICAL_EFFECT && p.place == 4)
                    .map(|p| p.len));
            }
            if let Some(len) = seen {
                // Seen after its first tick.
                assert_eq!(len, HIT_EFFECT_TICKS - 1);
                assert!(f.done && !f.held && f.end == WON, "seed {seed}");
            }
            seen.is_some()
        });
        assert!(found);
    }

    #[test]
    fn a_status_costs_the_turn_and_ends_as_it_should() {
        let none = |_: u32, _: i32, _: Check| false;
        let run = |st: u16| {
            let mut f = fight(100, 40);
            f.places[0].unit.bad_status = st;
            f.places[0].unit.hp = 50;
            let (mut rng, mut ev) = (Rng::seeded(1), Vec::new());
            for _ in 0..400 {
                f.tick(&none, &mut rng, &mut ev);
                if f.state & ENEMY_TURN != 0 || f.held {
                    break;
                }
            }
            assert!(!f.held && f.state & ENEMY_TURN != 0, "status {st:#x}");
            f
        };
        // Freeze ends during the lost turn; a sleeper regains an eighth of its life.
        assert_eq!(run(FREEZE).places[0].unit.bad_status, 0);
        assert_eq!(run(SLEEP).places[0].unit.hp, 62);
    }

    #[test]
    fn a_curse_hurts_or_turns_its_unit() {
        let mut hurt = 0;
        for seed in 0..40u32 {
            let mut f = fight(100, 40);
            f.places[0].unit.bad_status = CURSED;
            let mut a = Action { id: 1, actor: 0, seq: BAD, minded: true, ..Action::default() };
            a.times[0].hp = 100;
            f.actions = vec![a];
            let mut rng = Rng::seeded(seed.wrapping_mul(0x9E37_79B1));
            assert!(f.whim(0, &mut rng) && !f.held);
            let said = f.actions[0].message.map(|m| m.0 & !1);
            if f.actions[0].command == C_HURT {
                hurt += 1;
                assert_eq!(said, Some(SAYS_CURSE_HURTS));
                f.curse_hurts(0, &mut rng);
                assert_eq!(f.actions[0].times[0].hp, 85);
            } else if f.actions[0].command == C_ATTACK {
                // Its own side is struck.
                assert_eq!((said, f.actions[0].select & 0xFFF0), (Some(SAYS_CURSED), 0));
            }
        }
        assert!(hurt > 8, "{hurt}");
    }

    #[test]
    fn poison_takes_an_eighth_after_acting() {
        let mut f = fight(100, 40);
        f.places[0].unit.bad_status = POISON;
        let mut ev = Vec::new();
        f.actions.push(Action::default());
        f.actions[0].times[0].hp = 100;
        f.actions[0].times[4].hp = 40;
        f.poison(0, &mut Rng::default());
        assert_eq!(f.actions[0].times[0].hp, 88);
        f.packets_tick(&mut ev);
        assert_eq!(f.places[0].unit.hp, 88);
    }

    #[test]
    fn an_enemy_that_leaves_is_gone_and_the_last_one_ends_the_battle() {
        let mut f = fight(100, 40);
        let (mut rng, mut ev) = (Rng::seeded(1), Vec::new());
        let none = |_: u32, _: i32, _: Check| false;
        f.phase = 7;
        f.press = Press { full: 1, total: 1 };
        f.state |= ENEMY_TURN;
        f.actions.push(Action {
            id: 1,
            actor: 4,
            seq: READY,
            next: LEAVE,
            passed: true,
            ..Action::default()
        });
        (f.actions[0].times[0].hp, f.actions[0].times[4].hp) = (100, 40);
        let mut gone = None;
        for tick in 0..200 {
            f.tick(&none, &mut rng, &mut ev);
            if gone.is_none() && ev.contains(&Event::Hide(4)) {
                gone = Some(tick);
                assert_eq!(f.press.total, 0);
            }
            f.counting = false;
            if f.done {
                break;
            }
        }
        assert!(gone.is_some() && f.done && !f.held, "{gone:?}");
        assert_eq!((f.end, f.places[4].unit.hp), (WON, 40));
    }

    #[test]
    fn pass_uses_half_a_turn() {
        let mut f = fight(100, 40);
        f.press = Press { full: 2, total: 2 };
        f.add_press(1, 0, Outcome::Pass);
        let mut ev = Vec::new();
        f.packets_tick(&mut ev);
        assert_eq!(f.press, Press { full: 1, total: 2 });
    }

    #[test]
    fn escape_rules() {
        let mut f = fight(100, 40);
        f.escapes = 1;
        // The easiest difficulty always escapes, without a draw; the third never does.
        for (d, want) in [(0, true), (2, false)] {
            f.setup.difficulty = d;
            let mut rng = Rng::seeded(4);
            let before = rng;
            assert_eq!(can_escape(&f, &mut rng), want);
            assert_eq!(rng, before);
        }
        // Normal: rate = 20 - trunc((P / E) x -20), doubled; escaped when the draw is at most the rate.
        f.setup.difficulty = 1;
        let (p, e) = (20 + 5, 2 + 7);
        let rate = (20 - (p as f32 / e as f32 * -20.0) as i32) * 2;
        let mut rng = Rng::seeded(4);
        let mut check = rng;
        let r = check.below(100) as i32;
        assert_eq!(can_escape(&f, &mut rng), r <= rate);
    }

    /// A fight of a hero against one demon that knows `skill`, with its effect's timings.
    fn against(demon: u16, skill: usize) -> Fight {
        let mut f = fight(200, 200);
        f.places[4].unit.id = demon;
        (f.places[4].unit.mp, f.places[4].unit.max_mp) = (50, 50);
        f.set_cut(skill, CutTimes { length: [0, 55], react: [0, 12] });
        f
    }

    #[test]
    fn enemy_skill_lands_when_its_effect_says() {
        // Agi (skill 1): the target reacts 12 ticks into a 55 tick effect.
        let mut f = against(61, 1);
        let c = Choice { command: C_SKILL, index: 1, select: 1, summon: 0 };
        assert_eq!(f.skill_ported(4, &c), Ok(()));
        f.actions =
            vec![Action { id: 1, actor: 4, command: C_SKILL, index: 1, select: 1, ..Action::default() }];
        for (i, t) in f.actions[0].times.iter_mut().enumerate() {
            t.hp = i32::from(f.places[i].unit.hp);
        }
        let mut rng = Rng::seeded(1);
        // Until it is not evaded.
        for _ in 0..20 {
            f.packets.clear();
            f.attack(0, &mut rng);
            if f.packets.iter().any(|p| p.kind == K_HP) {
                break;
            }
        }
        let hp = f.packets.iter().find(|p| p.kind == K_HP).expect("a hit");
        let shown = f.packets.iter().find(|p| p.kind == K_TARGET_EFFECT).expect("its effect");
        assert_eq!((shown.len, hp.start - shown.start), (55, 12));
        assert!(!f.packets.iter().any(|p| p.kind == K_HIT_EFFECT), "no plain hit effect");
        assert!(f.packets.iter().any(|p| p.kind == K_SKILL_SE && p.b == 1));
        assert!(!f.held);
    }

    #[test]
    fn random_strikes_spread_over_the_targets() {
        for seed in 0..200 {
            let l = random_targets(&[0, 1, 3], 5, &mut Rng::seeded(seed));
            // Five picks, none twice in a row: at least two targets, at most three hits on one.
            assert!(
                l.len() >= 2 && l.iter().map(|t| t.1).sum::<u32>() == 5 && l.iter().all(|t| t.1 <= 3),
                "{l:?}"
            );
            // A lone target takes one hit or two, whatever the skill's count.
            let l = random_targets(&[2], 5, &mut Rng::seeded(seed));
            assert!(l.len() == 1 && l[0].0 == 2 && (1..=2).contains(&l[0].1), "{l:?}");
        }
    }

    #[test]
    fn more_icons_come_after_the_skill_uses_its_own() {
        // Beast Eye gives two, Dragon Eye four.
        for (skill, n) in [(0xDB, 2), (0xDC, 4)] {
            let mut f = against(61, skill);
            let c = Choice { command: C_SKILL, index: skill as i32, select: 1 << 4, summon: 0 };
            assert_eq!(f.skill_ported(4, &c), Ok(()));
            f.press = Press { full: 1, total: 1 };
            f.actions = vec![Action {
                id: 1,
                actor: 4,
                command: C_SKILL,
                index: skill as i32,
                select: 1 << 4,
                ..Action::default()
            }];
            for (i, t) in f.actions[0].times.iter_mut().enumerate() {
                t.hp = i32::from(f.places[i].unit.hp);
            }
            let (mut rng, before) = (Rng::seeded(1), Rng::seeded(1));
            f.attack(0, &mut rng);
            // Nothing is rolled, and no guard is set.
            assert_eq!(rng, before);
            assert!(!f.packets.iter().any(|p| p.kind == K_SUPPORT));
            let starts: Vec<i32> = f.packets.iter().filter(|p| p.kind == K_PRESS).map(|p| p.start).collect();
            assert_eq!(starts.len(), 2);
            assert_eq!(starts[1] - starts[0], MORE_ICONS_AFTER);
            let mut ev = Vec::new();
            for _ in 0..=starts[0] {
                f.packets_tick(&mut ev);
            }
            assert_eq!(f.press, Press { full: 0, total: 0 });
            for _ in 0..MORE_ICONS_AFTER {
                f.packets_tick(&mut ev);
            }
            assert_eq!(f.press, Press { full: 0, total: n });
        }
    }

    #[test]
    fn an_enemy_heals_itself() {
        let mut f = against(61, 0x24);
        f.places[4].unit.hp = 1;
        f.places[4].unit.max_hp = 500;
        let c = Choice { command: C_SKILL, index: 0x24, select: 1 << 4, summon: 0 };
        assert_eq!(f.skill_ported(4, &c), Ok(()));
        f.actions = vec![Action {
            id: 1,
            actor: 4,
            command: C_SKILL,
            index: 0x24,
            select: 1 << 4,
            ..Action::default()
        }];
        f.actions[0].times[4].hp = 1;
        f.attack(0, &mut Rng::seeded(1));
        let given = f.packets.iter().find(|p| p.kind == K_HP).expect("life").a;
        assert!(given > 0 && f.actions[0].times[4].hp == 1 + given);
        assert!(!f.packets.iter().any(|p| p.kind == K_HURT || p.kind == K_WORD));
        let mut ev = Vec::new();
        for _ in 0..200 {
            f.packets_tick(&mut ev);
        }
        assert_eq!(i32::from(f.places[4].unit.hp), 1 + given);
    }

    #[test]
    fn a_skill_nobody_can_pay_for_fails() {
        // Agi without magic to pay for it: said, but nothing comes of it.
        let mut f = against(61, 1);
        f.places[4].unit.mp = 0;
        assert_eq!(f.skill_ported(4, &Choice { command: C_SKILL, index: 1, select: 1, summon: 0 }), Ok(()));
        f.actions =
            vec![Action { id: 1, actor: 4, command: C_SKILL, index: 1, select: 1, ..Action::default() }];
        f.ready(0, &mut Rng::seeded(1), &mut Vec::new());
        assert_eq!(f.actions[0].message.map(|m| m.0 & !1), Some(SAYS_NO_MP));
        assert_eq!(f.actions[0].select, 0);
        assert!(!f.packets.iter().any(|p| matches!(p.kind, K_MP | K_HP | K_NUMBER)));
    }

    #[test]
    fn eternal_rest_is_for_sleepers() {
        let f = against(61, 0xD4);
        assert_eq!(
            f.skill_ported(4, &Choice { command: C_SKILL, index: 0xD4, select: 1, summon: 0 }),
            Ok(())
        );
    }

    #[test]
    fn moves_that_do_no_damage_have_their_say() {
        let use_on = |skill: usize| {
            let mut f = against(61, skill);
            let c = Choice { command: C_SKILL, index: skill as i32, select: 1 << 4, summon: 0 };
            assert_eq!(f.skill_ported(4, &c), Ok(()), "{skill:#x}");
            f.actions = vec![Action {
                id: 1,
                actor: 4,
                command: C_SKILL,
                index: skill as i32,
                select: 1 << 4,
                ..Action::default()
            }];
            for (i, t) in f.actions[0].times.iter_mut().enumerate() {
                t.hp = i32::from(f.places[i].unit.hp);
            }
            f.attack(0, &mut Rng::seeded(1));
            f
        };
        let f = use_on(0xE1);
        assert!(f.places[4].flag & LEAVING != 0 && f.packets.iter().any(|p| p.kind == K_RETURN));
        let f = use_on(0xEA);
        assert_eq!(f.places[4].counters[battle_rules::ROW_OVERRIDE], 0xF8);
        assert_eq!([0xF8, 0xF9, 0xFA, 0xFB].map(next_aurora), [0xF9, 0xFA, 0xFB, 0xF8]);
        let mut f = use_on(0xFE);
        assert!(f.packets.iter().any(|p| p.kind == K_MOON));
        f.setup.moon_age = 15;
        let p = f.packets.iter().position(|p| p.kind == K_MOON).unwrap();
        let mut ev = Vec::new();
        f.packets.swap(0, p);
        f.packets.truncate(1);
        f.packets[0].start = 0;
        for _ in 0..60 {
            f.packets_tick(&mut ev);
        }
        assert!(f.setup.moon_age == 1 && ev.iter().filter(|e| matches!(e, Event::Moon(1))).count() == 1);
    }

    #[test]
    fn a_melody_is_for_the_weakest() {
        let mut places = vec![Place::default(); 4];
        for (p, hp) in places.iter_mut().zip([0, 50, 20, 20]) {
            (p.unit.hp, p.unit.max_hp) = (hp, 100);
        }
        let mut rng = Rng::seeded(1);
        let got: std::collections::BTreeSet<_> =
            (0..50).map(|_| weakest(&[0, 1, 2, 3], &places, &mut rng).unwrap()).collect();
        assert_eq!(got.into_iter().collect::<Vec<_>>(), [2, 3]);
        assert_eq!(weakest(&[0], &places, &mut Rng::seeded(1)), None);
    }

    #[test]
    fn some_leaps_fade_their_unit_out() {
        assert!(
            FADES_AT
                .iter()
                .all(|&(d, _)| crate::unit_visuals::VISUALS[usize::from(d)].attack.end_kind == FADES)
        );
        let f = against(78, 0);
        assert_eq!((f.fades_at(4, 0), f.fades_at(4, 0x60)), (Some(37.0), Some(37.0)));
        assert_eq!(against(61, 0).fades_at(4, 0), None);
    }

    #[test]
    fn a_skill_readies_its_motion_and_takes_its_cost() {
        let mut f = against(61, 1);
        f.actions =
            vec![Action { id: 1, actor: 4, command: C_SKILL, index: 1, select: 1, ..Action::default() }];
        f.ready(0, &mut Rng::seeded(1), &mut Vec::new());
        assert!(!f.held);
        let mp = f.packets.iter().find(|p| p.kind == K_MP).expect("its cost");
        assert_eq!((mp.start, mp.a), (1, -3));
        assert_eq!(f.shot.change, SHOT_SKILL_START);
        assert!(f.packets.iter().any(|p| p.kind == K_MOTION));
    }

    #[test]
    fn a_charmed_unit_strikes_its_own_side() {
        let mut f = fight(100, 40);
        f.places[4].unit.bad_status = CHARM;
        let mut rng = Rng::seeded(3);
        let c = f.act_out(4, Whim::Attack, &mut rng);
        // Alone on its side there is nobody else to strike.
        assert_eq!(c, None);
        f.places[5] = f.places[4].clone();
        f.places[5].unit.bad_status = 0;
        let c = f.act_out(4, Whim::Attack, &mut rng).unwrap();
        assert_eq!((c.command, c.select), (C_ATTACK, 1 << 5));
    }

    #[test]
    fn an_enemy_scatters_macca_once() {
        let mut f = fight(100, 40);
        f.places[4].unit.bad_status = PANIC;
        let mut rng = Rng::seeded(3);
        let c = f.act_out(4, Whim::Macca, &mut rng).unwrap();
        assert_eq!((c.index, c.select), (SCATTER as i32, 1 << 4));
        assert_eq!(f.act_out(4, Whim::Macca, &mut rng), None);
        // The hero without macca has none to scatter; with some, a tenth of the share goes on the easier settings.
        assert_eq!(f.act_out(0, Whim::Macca, &mut rng), None);
        f.macca = 10_000;
        f.actions.push(Action { actor: 0, ..Action::default() });
        f.scatter(0, 0, &mut rng);
        // 10000 / 20 over luck 5 / (30 / 5 + 4), a tenth of it, give or take a tenth.
        assert!((-110..=-90).contains(&f.macca_change), "{}", f.macca_change);
    }

    #[test]
    fn panic_takes_a_unit_over_by_its_side() {
        let mut f = fight(100, 40);
        let mut rng = Rng::seeded(9);
        f.places[0].unit.bad_status = PANIC;
        f.places[4].unit.bad_status = PANIC;
        f.actions.push(Action::default());
        let mut taken = |f: &mut Fight, actor| {
            f.actions[0].actor = actor;
            (0..2000).filter(|_| f.out_of_mind(0, &mut rng)).count()
        };
        assert!((1300..1500).contains(&taken(&mut f, 0)));
        assert!((1750..1850).contains(&taken(&mut f, 4)));
    }

    #[test]
    fn a_called_enemy_joins_the_order_by_speed() {
        let mut f = fight(100, 40);
        f.setup.encounter = 145;
        f.calls = 4;
        // Four places at most, the first taken.
        assert_eq!(f.open_places(), 0b1110 << 4);
        f.state |= ENEMY_TURN;
        f.order = [-1; ORDER];
        (f.order[0], f.order[1], f.order_index) = (4, 6, 0);
        f.places[6] = f.places[4].clone();
        f.forms[6].stat = F_USED | F_SHOWN | F_ENEMY_SIDE;
        f.places[6].unit.stats[4] = 3;
        let fast = unit(0x23, 52, 30, 5, [3, 0, 3, 3, 9, 3]);
        f.join(5, fast, Form::default(), &[(4, [1.0, 0.0, 400.0])]);
        assert_eq!(f.order[..4], [4, 5, 6, -1]);
        assert!(f.loading && f.enemies == 2 && f.forms[4].home[0] == 1.0);
        f.calls = 0;
        assert_eq!(f.open_places(), 0);
    }

    #[test]
    fn a_skill_may_cost_its_users_life() {
        // Kamikaze.
        let mut f = against(61, KAMIKAZE);
        let c = Choice { command: C_SKILL, index: KAMIKAZE as i32, select: 1, summon: 0 };
        let mut a = Action { id: 1, actor: 4, seq: READY, minded: true, ..Action::default() };
        (a.command, a.index, a.select) = (c.command, c.index, c.select);
        f.actions = vec![a];
        let (mut rng, mut ev) = (Rng::seeded(3), Vec::new());
        f.ready(0, &mut rng, &mut ev);
        let at = f.actions[0].timer as i32 + LIFE_AT[0];
        assert!(f.packets.iter().any(|p| p.kind == K_HP && (p.place, p.a, p.start) == (4, -ALL_LIFE, at)));
        f.attack(0, &mut rng);
        assert_ne!(f.places[4].flag & FALLING, 0);
        assert!(f.packets.iter().any(|p| p.kind == K_RETURN && p.place == 4));
    }

    #[test]
    fn an_enemy_with_a_fall_script_waits_for_it() {
        // Demon 266 runs script 34.
        let mut f = against(266, 1);
        f.actions = vec![Action { id: 1, actor: 0, seq: CHECK1, ..Action::default() }];
        f.actions[0].times = f.fresh_times();
        f.actions[0].times[4].hp = 0;
        f.fall_visual(0, 1, 4, false);
        f.fall(0, 4, &mut Rng::default());
        assert!(!f.alive(4) && !f.packets.iter().any(|p| p.kind == K_RETURN));
        let (mut rng, mut ev) = (Rng::seeded(3), Vec::new());
        assert!(f.check(0, &mut rng, &mut ev));
        let w = f.stack[0];
        assert_eq!((w.kind, w.from, w.to, w.data), (KIND_FALL, 4, 0, 34));
        // It is still to run once the battle is won.
        f.end_checks();
        assert_eq!(f.end, WON);
        assert!(f.stack_valid());
        // Its file is missing here: the battle holds.
        f.actions = vec![Action { id: 2, actor: 4, kind: KIND_FALL, script: 34, ..Action::default() }];
        assert!(f.check(0, &mut rng, &mut ev));
        assert_eq!(f.actions[0].next, FALL_SCRIPT);
        f.actions[0].seq = FALL_SCRIPT;
        f.set(0, &mut rng, &mut ev);
        assert!(f.held);
        // Once the script is over it fades and leaves.
        f.held = false;
        f.packets.clear();
        assert!(f.check(0, &mut rng, &mut ev));
        assert!(f.packets.iter().any(|p| p.kind == K_RETURN && p.start == SCRIPTED_GONE_AT));
    }

    #[test]
    fn a_fall_leads_to_its_scene_and_the_battle_ends_with_it() {
        // Forneus.
        let mut f = against(256, 1);
        f.actions = vec![Action { id: 1, actor: 0, seq: CHECK3, ..Action::default() }];
        f.fall_visual(0, 1, 4, false);
        f.fall(0, 4, &mut Rng::default());
        assert!(f.end == SCENE_NEXT && !f.held && !f.packets.iter().any(|p| p.kind == K_RETURN));
        f.phase = 7;
        let (mut rng, mut ev) = (Rng::seeded(3), Vec::new());
        let pad = |_: u32, _: i32, _| false;
        let mut whites = Vec::new();
        for t in 0i32..400 {
            f.tick(&pad, &mut rng, &mut ev);
            for e in ev.drain(..) {
                if e == Event::WhiteOut(40) {
                    whites.push(t);
                }
            }
            if f.phase == 11 {
                assert_eq!((f.end, whites.len()), (WON, 1));
                assert!((t - whites[0] - (211 - 145)).abs() <= 1, "{t} {whites:?}");
                return;
            }
        }
        panic!("the scene never ended");
    }

    #[test]
    fn an_enemy_may_end_its_sides_turn() {
        let mut f = against(61, 1);
        f.state |= ENEMY_TURN;
        f.press = Press { full: 4, total: 4 };
        f.actions = vec![Action { id: 1, actor: 4, seq: AISCR, gives_up: true, ..Action::default() }];
        let (mut rng, mut ev) = (Rng::seeded(3), Vec::new());
        assert!(f.check(0, &mut rng, &mut ev));
        assert_eq!(f.actions[0].next, GIVE_UP);
        f.actions[0].seq = GIVE_UP;
        f.set(0, &mut rng, &mut ev);
        f.packets_tick(&mut ev);
        assert_eq!((f.press.full, f.press.total), (0, 0));
        assert!(f.check(0, &mut rng, &mut ev));
        assert_eq!(f.actions[0].next, CHECK1);
    }

    #[test]
    fn items_work_as_skills_and_are_used_up() {
        let mut f = fight(90, 200);
        f.places[0].unit.max_hp = 200;
        f.items = vec![0; 160];
        // Two Medicines (skill 0x5E) and a Chakra Elixir (which stays).
        (f.items[2], f.items[12]) = (2, 1);
        assert_eq!(f.listed_items(true), vec![(2, 0), (12, 0)]);
        f.set_cut(0x5E, CutTimes { length: [0, 55], react: [0, 12] });
        assert!(f.choosable(0, 0x5E, true).is_ok());
        let act = |f: &mut Fight, item: u16, skill: i32| {
            let a =
                Action { id: 1, actor: 0, seq: READY, minded: true, item: Some(item), ..Action::default() };
            f.actions = vec![Action { command: C_SKILL, index: skill, select: 1, ..a }];
            let mut ev = Vec::new();
            f.ready(0, &mut Rng::seeded(3), &mut ev);
            ev
        };
        assert!(act(&mut f, 2, 0x5E).contains(&Event::ItemUsed(2)));
        assert_eq!(f.banner.shown, Some(Label::Item(2)));
        f.attack(0, &mut Rng::seeded(3));
        let power = i32::from(battle_rules::rule(0x5E).unwrap().power);
        assert!(f.packets.iter().any(|p| p.kind == K_HP && (p.place, p.a) == (0, power)));
        assert!(!act(&mut f, 12, 0x5D).iter().any(|e| matches!(e, Event::ItemUsed(_))));
    }

    /// Play until `until`, with every line of a talk heard and every choice answered with yes.
    fn play(
        f: &mut Fight,
        g: &mut crate::global::GlobalWork,
        seed: u32,
        until: impl Fn(&Fight) -> bool,
    ) -> Vec<Event> {
        let (mut rng, mut all) = (Rng::seeded(seed), Vec::new());
        let mut lines = 0;
        for _ in 0..6000 {
            let mut ev = Vec::new();
            f.tick(&|_, _, _| false, &mut rng, &mut ev);
            let mut voice = battle_talk::Voice { said: Some(0), ..battle_talk::Voice::default() };
            f.talk_tick(g, 1, &mut voice, &mut rng, &mut ev);
            lines += usize::from(voice.say.is_some());
            all.extend(ev);
            if until(f) {
                assert!(lines > 0);
                return all;
            }
        }
        panic!("the talk never ends (phase {}, held {})", f.phase, f.held);
    }

    #[test]
    fn more_enemies_may_follow() {
        let mut f = fight(100, 100);
        let next = Chain { encounter: 329, entry: 1, chance: Some(100) };
        assert!(!f.chains(&mut Rng::default()));
        f.chain = Some(next);
        f.setup.difficulty = 0;
        assert!(!f.chains(&mut Rng::default()));
        f.setup.difficulty = 1;
        assert!(f.chains(&mut Rng::default()));
        f.setup.difficulty = 0;
        f.chain = Some(Chain { chance: None, ..next });
        assert!(f.chains(&mut Rng::default()));

        (f.end, f.turn, f.state) = (CHAIN, 7, ENEMY_TURN | BACK_ATTACK);
        f.places[0].unit.last.target = Some((1, 4));
        let (hero, mut ev) = (f.places[0].unit.id, Vec::new());
        f.next_wave(&mut ev);
        assert_eq!(f.banner.shown, Some(Label::Message(SAYS_MORE + 1, About::Nothing)));
        assert_eq!((f.end, f.turn, f.state, f.enemies, f.setup.encounter), (0, 0, 0, 0, 329));
        assert!(f.places[0].alive() && f.places[0].unit.id == hero && !f.places[4].alive());
        assert_eq!(f.places[0].unit.last.target, None);
        assert!(matches!(ev[..], [Event::Chains(c)] if c.encounter == 329));
    }

    #[test]
    fn a_party_of_stone_is_told_of() {
        let mut f = fight(100, 100);
        f.end = ALL_UNABLE;
        f.ending_tick(STONE_MESSAGE_AT - 1, &mut Vec::new());
        assert_eq!(f.banner.shown, None);
        f.ending_tick(STONE_MESSAGE_AT, &mut Vec::new());
        assert_eq!(f.banner.shown, Some(Label::Message(SAYS_STONE, About::Unit(f.places[0].unit.id))));
    }

    #[test]
    fn messages_name_what_happened() {
        let mut f = fight(100, 100);
        let a = Action { id: 3, actor: 0, select: 1 << 4, ..Action::default() };
        f.actions.push(a);
        f.state &= !ENEMY_TURN;
        let said = |f: &Fight| f.packets.iter().rev().find(|p| p.kind == K_MESSAGE).map(|p| p.a);
        // A skill that lowers the enemies' defence, then once more at the limit.
        f.say_skill(0, 0x36, 5, true, false);
        assert_eq!(said(&f), Some(0x12));
        let c = &mut f.places[4].counters;
        battle_rules::add_support(c, battle_rules::rule(0x36).unwrap().support, 4);
        f.say_skill(0, 0x36, 5, true, false);
        assert_eq!(said(&f), Some(0x44));
        // The enemies' turn has the other wording; a raving unit's act turns it round.
        f.state |= ENEMY_TURN;
        f.say_skill(0, 0x40, 5, true, false);
        assert_eq!(said(&f), Some(0x19));
        f.actions[0].raves = true;
        f.say_skill(0, 0x40, 5, true, false);
        assert_eq!(said(&f), Some(0x18));
        // A piercing skill tells only when it pierced.
        let n = f.packets.len();
        f.say_skill(0, PIERCING, 5, true, false);
        assert_eq!(f.packets.len(), n);
    }

    #[test]
    fn a_failed_escape_costs_all_icons() {
        let mut f = fight(100, 40);
        f.press = Press { full: 3, total: 3 };
        f.enter(6);
        f.stack = vec![Waiting { kind: KIND_FAILED_ESCAPE, from: 4, to: 0, data: 0 }];
        f.phase = 6;
        let ev = play(&mut f, &mut crate::global::GlobalWork::default(), 5, |f| f.press.total == 0);
        assert!(!f.held && ev.contains(&Event::MoveIn(4)));
    }

    #[test]
    fn a_demon_that_joins_ends_the_battle() {
        let mut g = crate::global::GlobalWork { macca: 99_999, max_stock: 8, ..Default::default() };
        let joined = (1..60).any(|seed| {
            let mut f = fight(100, 40);
            f.setup.moon_age = 3;
            f.press = Press { full: 1, total: 1 };
            f.panels = true;
            let a = Action { id: 9, actor: 0, seq: READY, minded: true, ..Action::default() };
            f.actions = vec![Action {
                command: C_TALK,
                index: battle_talk::TALK,
                select: 1 << 4,
                next: READY,
                passed: true,
                ..a
            }];
            (f.phase, f.order_index) = (7, 0);
            f.order[0] = 0;
            let ev = play(&mut f, &mut g, seed, |f| f.done || f.actions.is_empty() && f.phase != 7);
            if !ev.contains(&Event::Joins(61)) {
                return false;
            }
            assert_eq!(f.end, TALKED_AWAY);
            assert!(f.panels && !f.alive(4));
            true
        });
        assert!(joined);
    }

    #[test]
    fn a_panicking_unit_may_talk() {
        let mut f = fight(100, 40);
        let c = f.act_out(0, Whim::Talk, &mut Rng::seeded(1)).unwrap();
        assert_eq!((c.command, c.select), (C_TALK, 1 << 4));
        assert!(f.act_out(4, Whim::Talk, &mut Rng::seeded(1)).is_none());
    }

    /// Runs a battle in auto from its start, for some ticks.
    fn auto(f: &mut Fight, ticks: u32) -> Vec<Event> {
        let (mut rng, mut ev) = (Rng::seeded(2), Vec::new());
        let button = |tick| move |b: u32, c: i32, _: Check| tick == 8 && (b, c) == PAD_AUTO;
        for tick in 0..ticks {
            f.tick(&button(tick), &mut rng, &mut ev);
        }
        ev
    }

    #[test]
    fn auto_battle_attacks_faster_without_a_choice() {
        let mut f = fight(100, 40);
        let ev = auto(&mut f, 60);
        assert!(f.auto && ev.contains(&Event::SeNamed("COMSE_SE0E")));
        let m = crate::unit_visuals::HERO.attack;
        let fast = ev.iter().any(|e| {
            matches!(e, Event::Motion { place: 0, motion, speed, .. }
                if *motion == i32::from(m.no) && (speed - m.speed * FAST_MOTION).abs() < 1e-4)
        });
        assert!(fast, "{ev:?}");
        assert!(!ev.contains(&Event::Se(battle_menu::SE_CHOSEN)));
        assert_eq!(f.places[0].unit.last, LastCommand { command: C_ATTACK, index: 0, target: Some((1, 4)) });
    }

    #[test]
    fn auto_battle_repeats_the_last_command_if_it_remembers() {
        for (remembers, passes) in [([false, true], true), ([true, false], false)] {
            let mut f = fight(100, 40);
            f.setup.remembers = remembers;
            f.places[0].unit.last = LastCommand { command: C_PASS, index: 0, target: None };
            let ev = auto(&mut f, 60);
            let struck = f.places[4].unit.hp < 40;
            assert_eq!(struck, !passes, "{ev:?}");
        }
    }

    #[test]
    fn analyze_waits_until_its_panel_is_closed() {
        let mut f = fight(100, 40);
        f.places[0].unit.skills = vec![0x47];
        f.set_cut(0x47, CutTimes { length: [87, 86], react: [0, 12] });
        f.places[0].unit.mp = 50;
        f.places[0].unit.max_mp = 50;
        let (mut rng, mut ev) = (Rng::seeded(2), Vec::new());
        let script =
            [(8, battle_menu::PAD_DOWN), (10, battle_menu::PAD_CONFIRM), (15, battle_menu::PAD_CONFIRM)];
        for tick in 0..400 {
            f.tick(&keys(&script, tick), &mut rng, &mut ev);
        }
        // Still up long after it came.
        assert_eq!(f.analyzed, Some(4));
        assert!(f.panel().is_none());
        assert_eq!(f.places[4].unit.hp, 40);
        f.tick(&keys(&[(0, PAD_CANCEL)], 0), &mut rng, &mut ev);
        assert_eq!(f.analyzed, None);
        for _ in 0..200 {
            f.tick(&keys(&[], 0), &mut rng, &mut ev);
        }
        assert!(f.actions.iter().all(|a| !a.analyzing) && f.places[0].unit.last.index == 0x47);
    }

    /// The hero's blow at the last enemy, now over.
    fn struck(f: &mut Fight, enemy_hp: i32, rng: &mut Rng) {
        let mut a = Action { id: 1, actor: 0, command: C_ATTACK, select: 1 << 4, ..Action::default() };
        a.times = f.fresh_times();
        a.times[4].hp = enemy_hp;
        f.asks_to_talk(&a, rng);
    }

    #[test]
    fn the_last_enemy_begs_when_badly_hurt() {
        let mut rng = Rng::seeded(3);
        let mut f = fight(100, 40);
        (0..2000).for_each(|_| struck(&mut f, 9, &mut rng));
        // Six in a hundred.
        assert!((70..180).contains(&f.stack.len()), "{}", f.stack.len());
        assert!(f.stack.iter().all(|w| (w.kind, w.from, w.to) == (KIND_BEG, 4, 0)));
        for (hp, moon) in [(11, 0), (0, 0), (9, FULL_MOON)] {
            let mut f = fight(100, 40);
            f.setup.moon_age = moon;
            (0..500).for_each(|_| struck(&mut f, hp, &mut rng));
            assert!(f.stack.is_empty(), "{hp} {moon}");
        }
    }

    #[test]
    fn a_begging_demon_may_join_and_costs_nothing() {
        let mut g = crate::global::GlobalWork { max_stock: 8, ..Default::default() };
        let joined = (1..60).any(|seed| {
            let mut f = fight(100, 40);
            f.press = Press { full: 3, total: 3 };
            f.enter(6);
            f.stack = vec![Waiting { kind: KIND_BEG, from: 4, to: 0, data: 0 }];
            f.phase = 6;
            let ev = play(&mut f, &mut g, seed, |f| f.done || f.actions.is_empty() && f.phase != 7);
            assert!(!f.held);
            if !ev.contains(&Event::Joins(61)) {
                return false;
            }
            assert_eq!((f.end, f.press.total), (TALKED_AWAY, 3));
            true
        });
        assert!(joined);
    }

    #[test]
    fn another_wants_what_a_talk_gave() {
        let mut units = vec![None; PLACES];
        units[0] = Some(unit(7, 0, 100, 30, [30, 0, 5, 5, 20, 5]));
        units[4] = Some(unit(0x23, 61, 40, 2, [3, 0, 6, 4, 2, 7]));
        units[5] = units[4].clone();
        let mut f = Fight::new(Setup::default(), units, vec![Form::default(); PLACES]);
        let mut a = Action { actor: 0, command: C_TALK, index: 0x18D, select: 1 << 4, ..Action::default() };
        a.times = f.fresh_times();
        let mut rng = Rng::seeded(3);
        (0..500).for_each(|_| f.asks_to_talk(&a, &mut rng));
        assert!(f.stack.is_empty());
        a.talk_paid = true;
        (0..2000).for_each(|_| f.asks_to_talk(&a, &mut rng));
        // Once.
        assert_eq!(f.stack.len(), 1);
        let w = f.stack[0];
        assert_eq!((w.kind, w.from, w.to, w.data), (KIND_JOIN_IN, 5, 0, 0x18D));
    }

    #[test]
    fn enemies_that_strike_first_may_talk_once() {
        let mut f = fight(100, 40);
        let mut rng = Rng::seeded(3);
        assert!(!(0..500).any(|_| f.strikes_up(4, &mut rng)));
        f.state |= FIRST_STRIKE;
        assert!((0..500).any(|_| f.strikes_up(4, &mut rng)));
        assert!(!(0..500).any(|_| f.strikes_up(4, &mut rng)));
    }
}
