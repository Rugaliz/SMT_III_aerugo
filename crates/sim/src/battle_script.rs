//! The scripts some enemies choose their actions by: the game's own script file, run with the commands that ask about
//! the battle and set the action. A command that is not ported stops the script and is named.

use std::rc::Rc;

use crate::battle_ai::{self, Choice, Place, Situation};
use crate::devil_ai_tables::DevilAi;
use crate::global::GlobalWork;
use crate::rng::Rng;
use crate::script::{GLOBAL_VARIABLES, Op, Script, ScriptHost, ScriptWork, Trace, operand};
use crate::script_commands::COMMAND_ARGUMENTS;

/// Commands: speaking, waiting, the panels, the camera and who is shown.
const MESSAGE: u16 = 0;
const OPEN_WINDOW: u16 = 1;
const CLOSE_WINDOW: u16 = 2;
const WAIT: u16 = 14;
const PANELS_OFF: u16 = 62;
const PANELS_ON: u16 = 63;
const LOOK_FROM: u16 = 244;
const LOOK_BACK: u16 = 245;
/// A close-up of the unit itself, or of its side moving in on it.
const LOOK_AT_ME: u16 = 250;
const LOOK_AT_SIDE: u16 = 252;
const SHOW_ALL: u16 = 339;
const SHOW_ENEMIES: u16 = 341;
/// Places: the player's side, and all.
const PLAYER_PLACES: usize = 4;
const PLACES: usize = 16;
/// The encounter in which hiding the panels also ends some effects.
const PANELS_OFF_ENDS_NUMBERS: i32 = 0x5D;

/// Commands: flags, the draw, the actions, the targets, the table, values and the turn order.
/// Pictures, as events show them. (Their size is always their own.)
const LOAD_PICTURE: u16 = 42;
const SHOW_PICTURE: u16 = 43;
const HIDE_PICTURE: u16 = 44;
const REMOVE_PICTURE: u16 = 45;
const PICTURE_SIZE: u16 = 482;
const PICTURE_POS: u16 = 483;
const PICTURE_ALPHA: u16 = 484;
const NEXT_TICK: u16 = 13;
/// A flag, or whether the difficulty is one of the two easier ones.
const FLAG_CHECK_2: u16 = 410;
const EASIER_FLAG: i32 = 0xAF2;
const HARDER: i32 = 2;
const FLAG_CHECK: u16 = 7;
const FLAG_SET: u16 = 8;
const FLAG_CLEAR: u16 = 9;
const RANDOM: u16 = 10;
const RUN_ROW: u16 = 47;
const ATTACK: u16 = 48;
const LEAVE: u16 = 49;
const PASS: u16 = 50;
const SKILL: u16 = 51;
const RUN_TABLE: u16 = 61;
const CALL: u16 = 226;
const TURN: u16 = 224;
const GIVE_UP: u16 = 230;
const SCENE: u16 = 56;
const CERTAIN_CRITICAL: u16 = 246;
const PRESS_ACTIONS: u16 = 332;
const ALL_ACTIONS: u16 = 333;
const MY_LEVEL: u16 = 334;
const MY_AFFINITY: u16 = 342;
const HALF_MOON_AGE: u16 = 349;
const CAN_LEAVE: u16 = 361;
const STEP_CLEAR: u16 = 376;
const STEP_NEXT: u16 = 377;
const STEP: u16 = 378;
const ORDER_KEPT: u16 = 381;
const ORDER_MOVES: u16 = 382;

/// The counters of a place's actions: in this turn of its side, and in the battle.
const PRESS_COUNTER: usize = 0x12;
const ALL_COUNTER: usize = 0x11;

/// The target rule a command asks for.
fn target_rule(command: u16) -> Option<u32> {
    Some(match command {
        52 => 0,
        53 => 1,
        54 => 2,
        55 => 3,
        57 => 4,
        58 => 5,
        59 => 6,
        384 => 7,
        60 => 8,
        345 => 9,
        347 => 10,
        _ => return None,
    })
}

/// The condition a command asks about.
fn condition(command: u16) -> Option<u32> {
    Some(match command {
        123..=125 => u32::from(command) - 122,
        126..=138 => u32::from(command) - 121,
        140 => 18,
        222 => 19,
        223 => 20,
        331 => 24,
        379 => 25,
        380 => 26,
        383 => 27,
        385 => 28,
        _ => return None,
    })
}

/// What the scripts read and change of the battle besides the places: whether it can be left, the state bit that keeps
/// the turn order, and the step some scripts count.
#[derive(Debug)]
pub struct Around<'a> {
    pub encounter: i32,
    pub can_leave: bool,
    pub moon_age: i32,
    pub keep_order: &'a mut bool,
    pub step: &'a mut i32,
    /// Whether the battle's panels are shown.
    pub panels: &'a mut bool,
    /// Set when the numbers and words still rising are to go.
    pub numbers_end: &'a mut bool,
}

/// What the scripts reach outside the turns: the global work, the messages, the camera and the units shown.
pub trait Stage {
    fn global(&mut self) -> &mut GlobalWork;
    /// Set up the script's messages, spoken by `demon`. Returns their handle.
    fn start_messages(&mut self, data: Vec<u8>, demon: u16) -> i32;
    fn end_messages(&mut self, handle: i32);
    /// Show message `n`: whether it is over.
    fn message(&mut self, handle: i32, n: i32) -> bool;
    fn open_window(&mut self, handle: i32);
    /// Close the window: whether it is closed.
    fn close_window(&mut self, handle: i32) -> bool;
    /// The camera stands at `pos`, turned by `rot`.
    fn look_from(&mut self, pos: [f32; 3], rot: [f32; 4]);
    /// Look at the unit at `place` alone, or at its whole `side` first. False: the point to look at is not known.
    fn close_up(&mut self, place: usize, side: bool) -> bool;
    /// Show or hide the unit at `place`, if there is one.
    fn show(&mut self, place: usize, shown: bool);
    /// Load a picture. Returns its number.
    fn load_picture(&mut self, path: &str) -> i32;
    fn picture(&mut self, number: i32, change: PictureChange);
}

/// What a script does with a picture. Moving and fading: from, to and the ticks they take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureChange {
    Show(bool),
    Remove,
    Move([i32; 2], [i32; 2], i32),
    Fade(i32, i32, i32),
}

/// A view a script asked for: a fixed one, or a close-up of its unit alone or from its side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Fixed,
    One,
    Side,
}

struct Host<'a, 'b> {
    stage: &'a mut dyn Stage,
    /// The camera was placed.
    looked: Option<View>,
    ai: &'a DevilAi,
    places: &'a mut [Place],
    s: &'a Situation,
    around: &'a mut Around<'b>,
    rng: &'a mut Rng,
    /// The action set so far, and the units the last condition found.
    choice: Option<Choice>,
    found: u32,
    /// Its side's turn is to end instead of an action.
    gives_up: bool,
    /// A scene is to come instead of an action.
    scene: u16,
}

impl Host<'_, '_> {
    fn act(&mut self, command: i32, index: i32) {
        // Targets stay as they were until a command sets them.
        let select = self.choice.map_or(0, |c| c.select);
        self.choice = Some(Choice { command, index, select, summon: 0 });
    }
}

impl ScriptHost for Host<'_, '_> {
    fn global_ints(&mut self) -> &mut [i32; GLOBAL_VARIABLES] {
        &mut self.stage.global().ints
    }

    fn global_floats(&mut self) -> &mut [f32; GLOBAL_VARIABLES] {
        &mut self.stage.global().floats
    }

    fn command_arguments(&self, index: u16) -> usize {
        COMMAND_ARGUMENTS.get(usize::from(index)).map_or(0, |&n| usize::from(n))
    }

    fn command(&mut self, index: u16, work: &mut ScriptWork) -> bool {
        let v = if index != LOAD_PICTURE && self.command_arguments(index) > 0 {
            work.int_arg(self, 0)
        } else {
            0
        };
        let me = self.s.me;
        if let Some(code) = condition(index) {
            let met = battle_ai::ask(self.places, self.s, code << 16 | v as u32, &mut self.found);
            work.set_return(i32::from(met));
            return !self.s.stopped();
        }
        if let Some(code) = target_rule(index) {
            let Some(c) = &mut self.choice else {
                self.s.miss("a target before an action");
                return false;
            };
            // A rule that finds nobody is tried again as the table's plain rule.
            let aim = |code, v, rng: &mut Rng| {
                battle_ai::aim(self.ai, self.places, self.s, self.found, c, code, v, rng)
            };
            if let Some(select) = aim(code, v as u32, self.rng).or_else(|| aim(0, 0, self.rng)) {
                c.select = select;
            }
            return !self.s.stopped();
        }
        let handle = work.message_handle;
        match index {
            MESSAGE => return handle < 0 || self.stage.message(handle, v),
            OPEN_WINDOW if handle >= 0 => self.stage.open_window(handle),
            CLOSE_WINDOW => return handle < 0 || self.stage.close_window(handle),
            WAIT => return v < 1 || work.command_timer >= v,
            LOAD_PICTURE => {
                let path = String::from_utf8_lossy(work.str_arg(0)).trim_end_matches('\0').to_string();
                work.set_return(self.stage.load_picture(&path));
            }
            SHOW_PICTURE | HIDE_PICTURE => {
                self.stage.picture(v, PictureChange::Show(index == SHOW_PICTURE));
            }
            REMOVE_PICTURE => self.stage.picture(v, PictureChange::Remove),
            PICTURE_SIZE => {}
            PICTURE_POS => {
                let a = [1, 2, 3, 4, 5].map(|n| work.int_arg(self, n));
                self.stage.picture(v, PictureChange::Move([a[0], a[1]], [a[2], a[3]], a[4]));
            }
            PICTURE_ALPHA => {
                let a = [1, 2, 3].map(|n| work.int_arg(self, n));
                self.stage.picture(v, PictureChange::Fade(a[0], a[1], a[2]));
            }
            NEXT_TICK => return work.command_timer != 0,
            PANELS_OFF => {
                *self.around.panels = false;
                *self.around.numbers_end |= self.around.encounter == PANELS_OFF_ENDS_NUMBERS;
            }
            PANELS_ON => *self.around.panels = true,
            // The camera goes back by its next shot.
            OPEN_WINDOW | LOOK_BACK => {}
            LOOK_FROM => {
                let a: [f32; 7] = std::array::from_fn(|i| work.float_arg(self, i));
                self.stage.look_from([a[0], a[1], a[2]], [a[3], a[4], a[5], a[6]]);
                self.looked = Some(View::Fixed);
            }
            LOOK_AT_ME | LOOK_AT_SIDE => {
                if self.stage.close_up(me, index == LOOK_AT_SIDE) {
                    self.looked = Some(if index == LOOK_AT_SIDE { View::Side } else { View::One });
                } else {
                    self.s.miss("the point a close-up looks at");
                }
            }
            SHOW_ALL | SHOW_ENEMIES => {
                for i in 0..PLACES {
                    self.stage.show(i, index == SHOW_ALL || i >= PLAYER_PLACES);
                }
            }
            FLAG_CHECK => work.set_return(i32::from(self.stage.global().flag(v))),
            FLAG_CHECK_2 if v == EASIER_FLAG => {
                work.set_return(i32::from(self.s.difficulty < HARDER));
            }
            FLAG_CHECK_2 => work.set_return(i32::from(self.stage.global().flag(v))),
            FLAG_SET => self.stage.global().set_flag(v),
            FLAG_CLEAR => self.stage.global().clear_flag(v),
            RANDOM => work.set_return(self.rng.below(v as u32) as i32 + 1),
            RUN_ROW => {
                let row = usize::try_from(v).unwrap_or(usize::MAX);
                self.choice =
                    Some(battle_ai::run_row(self.ai, self.places, self.s, self.found, row, self.rng));
            }
            RUN_TABLE => self.choice = Some(battle_ai::run(self.ai, self.places, self.s, self.rng)),
            ATTACK => self.act(battle_ai::ATTACK, 0),
            LEAVE => self.act(battle_ai::LEAVE, 0),
            PASS => self.act(battle_ai::PASS, 0),
            SKILL => self.act(battle_ai::SKILL, v),
            CALL => {
                self.act(battle_ai::SKILL, v);
                let demon = work.int_arg(self, 1);
                if let Some(c) = &mut self.choice {
                    c.summon = demon as u16;
                }
            }
            GIVE_UP => self.gives_up = true,
            SCENE => self.scene = v as u16,
            TURN => work.set_return(self.s.turn),
            CERTAIN_CRITICAL => self.places[me].flag |= battle_ai::CERTAIN_CRITICAL,
            PRESS_ACTIONS => work.set_return(i32::from(self.places[me].counters[PRESS_COUNTER])),
            ALL_ACTIONS => work.set_return(i32::from(self.places[me].counters[ALL_COUNTER])),
            MY_LEVEL => work.set_return(i32::from(self.places[me].unit.level)),
            MY_AFFINITY => {
                let p = &self.places[me];
                work.set_return(crate::battle_rules::affinity_in_force(&p.unit, &p.counters));
            }
            HALF_MOON_AGE => work.set_return(self.around.moon_age / 2),
            CAN_LEAVE => work.set_return(i32::from(self.around.can_leave)),
            STEP_CLEAR => *self.around.step = 0,
            STEP_NEXT if v != 0 => *self.around.step = (*self.around.step + 1) % v,
            STEP => work.set_return(*self.around.step),
            ORDER_KEPT => *self.around.keep_order = true,
            ORDER_MOVES => *self.around.keep_order = false,
            _ => self.s.miss(&format!("script command {index}")),
        }
        !self.s.stopped()
    }
}

/// A script an enemy is choosing by. It may take many ticks (speaking).
#[derive(Clone, Debug)]
pub struct Running {
    pub s: Situation,
    work: ScriptWork,
    choice: Option<Choice>,
    found: u32,
    started: bool,
    /// It has an action to choose (a script run at a fall has none).
    acts: bool,
    gives_up: bool,
    scene: u16,
}

/// How a script is doing after a tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    /// It ended; the action it set (None: it stopped on something not ported, see `Situation::missing`).
    pub ended: Option<Option<Choice>>,
    /// It placed the camera this tick.
    pub looked: Option<View>,
    /// It ended its side's turn instead of acting.
    pub gave_up: bool,
    /// It asked for this scene instead (0: none).
    pub scene: u16,
}

impl Running {
    /// Procedure `script` of `file` for the enemy `s.me`.
    pub fn new(file: &Rc<Script>, script: u16, s: Situation) -> Self {
        let work = ScriptWork::new(file.clone(), usize::from(script));
        Self { s, work, choice: None, found: 0, started: false, acts: true, gives_up: false, scene: 0 }
    }

    /// A script run as `s.me` falls: it chooses nothing.
    pub fn at_fall(file: &Rc<Script>, script: u16, s: Situation) -> Self {
        Self { acts: false, ..Self::new(file, script, s) }
    }

    /// One tick.
    pub fn tick(
        &mut self,
        ai: &DevilAi,
        places: &mut [Place],
        around: &mut Around,
        stage: &mut dyn Stage,
        rng: &mut Rng,
    ) -> Progress {
        if !std::mem::replace(&mut self.started, true) && !self.work.script.messages.is_empty() {
            let demon = places[self.s.me].unit.id;
            self.work.message_handle = stage.start_messages(self.work.script.messages.clone(), demon);
        }
        let (choice, found) = (self.choice, self.found);
        let mut host = Host {
            stage,
            looked: None,
            ai,
            places,
            s: &self.s,
            around,
            rng,
            choice,
            found,
            gives_up: false,
            scene: self.scene,
        };
        let ended = self.work.trace(&mut host) == Trace::Ended;
        let looked = host.looked;
        (self.choice, self.found) = (host.choice, host.found);
        self.gives_up |= host.gives_up;
        self.scene = host.scene;
        if ended && self.acts && !self.gives_up && self.scene == 0 && self.choice.is_none() {
            // It only spoke: its turn goes by, and costs no icon.
            self.choice = Some(Choice { command: battle_ai::NOTHING, ..Choice::default() });
        }
        let stopped = self.s.stopped();
        if !ended && !stopped {
            return Progress { looked, ..Progress::default() };
        }
        if self.work.message_handle >= 0 {
            stage.end_messages(self.work.message_handle);
        }
        Progress {
            ended: Some(self.choice.filter(|_| !stopped)),
            looked,
            gave_up: self.gives_up,
            scene: self.scene,
        }
    }
}

/// The skills procedure `script` of `file` may choose by itself.
pub fn skills(file: &Script, script: usize) -> Vec<usize> {
    let Some(from) = file.procedures.get(script).map(|p| p.address) else { return Vec::new() };
    let to = file.procedures.iter().map(|p| p.address).filter(|&a| a > from).min();
    let to = to.map_or(file.code.len(), |a| a as usize);
    let code = file.code.get(from.max(0) as usize..to).unwrap_or(&[]);
    code.windows(2)
        .filter(|w| {
            Op::from_code(w[0]) == Some(Op::PushShort)
                && Op::from_code(w[1]) == Some(Op::Command)
                && [SKILL as i16, CALL as i16].contains(&operand(w[1]))
        })
        .filter_map(|w| usize::try_from(operand(w[0])).ok())
        .collect()
}
