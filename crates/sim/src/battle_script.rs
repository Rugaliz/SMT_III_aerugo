//! The scripts some enemies choose their actions by: the game's own script file, run with the commands that ask about
//! the battle and set the action. A command that is not ported stops the script and is named.

use std::rc::Rc;

use crate::battle_ai::{self, Choice, Place, Situation};
use crate::devil_ai_tables::DevilAi;
use crate::global::GlobalWork;
use crate::rng::Rng;
use crate::script::{GLOBAL_VARIABLES, Op, Script, ScriptHost, ScriptWork, Trace, operand};
use crate::script_commands::COMMAND_ARGUMENTS;

/// Commands: flags, the draw, the actions, the targets, the table, values and the turn order.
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
const TURN: u16 = 224;
const CERTAIN_CRITICAL: u16 = 246;
const PRESS_ACTIONS: u16 = 332;
const ALL_ACTIONS: u16 = 333;
const MY_LEVEL: u16 = 334;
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

/// What the scripts read and change besides the places: the event flags, the state bit that keeps the turn order,
/// and the step some scripts count.
#[derive(Debug)]
pub struct Around<'a> {
    pub global: &'a mut GlobalWork,
    pub can_leave: bool,
    pub moon_age: i32,
    pub keep_order: &'a mut bool,
    pub step: &'a mut i32,
}

struct Host<'a, 'b> {
    ai: &'a DevilAi,
    places: &'a mut [Place],
    s: &'a Situation,
    around: &'a mut Around<'b>,
    rng: &'a mut Rng,
    /// The action set so far, and the units the last condition found.
    choice: Option<Choice>,
    found: u32,
}

impl Host<'_, '_> {
    fn act(&mut self, command: i32, index: i32) {
        // Targets stay as they were until a command sets them.
        let select = self.choice.map_or(0, |c| c.select);
        self.choice = Some(Choice { command, index, select });
    }
}

impl ScriptHost for Host<'_, '_> {
    fn global_ints(&mut self) -> &mut [i32; GLOBAL_VARIABLES] {
        &mut self.around.global.ints
    }

    fn global_floats(&mut self) -> &mut [f32; GLOBAL_VARIABLES] {
        &mut self.around.global.floats
    }

    fn command_arguments(&self, index: u16) -> usize {
        COMMAND_ARGUMENTS.get(usize::from(index)).map_or(0, |&n| usize::from(n))
    }

    fn command(&mut self, index: u16, work: &mut ScriptWork) -> bool {
        let v = if self.command_arguments(index) > 0 { work.int_arg(self, 0) } else { 0 };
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
        match index {
            FLAG_CHECK => work.set_return(i32::from(self.around.global.flag(v))),
            FLAG_SET => self.around.global.set_flag(v),
            FLAG_CLEAR => self.around.global.clear_flag(v),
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
            TURN => work.set_return(self.s.turn),
            CERTAIN_CRITICAL => self.places[me].flag |= battle_ai::CERTAIN_CRITICAL,
            PRESS_ACTIONS => work.set_return(i32::from(self.places[me].counters[PRESS_COUNTER])),
            ALL_ACTIONS => work.set_return(i32::from(self.places[me].counters[ALL_COUNTER])),
            MY_LEVEL => work.set_return(i32::from(self.places[me].unit.level)),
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

/// Run procedure `ai.script` of `file` for the enemy `s.me`. None: it stopped on something not ported (see
/// `Situation::missing`) or set no action.
pub fn run(
    file: &Rc<Script>,
    ai: &DevilAi,
    places: &mut [Place],
    s: &Situation,
    around: &mut Around,
    rng: &mut Rng,
) -> Option<Choice> {
    let mut work = ScriptWork::new(file.clone(), usize::from(ai.script));
    let mut host = Host { ai, places, s, around, rng, choice: None, found: 0 };
    let end = work.trace(&mut host);
    let choice = host.choice;
    if end != Trace::Ended {
        s.miss("a script that waits");
    } else if choice.is_none() {
        s.miss("a script that sets no action");
    }
    if s.stopped() { None } else { choice }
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
                && operand(w[1]) == SKILL as i16
        })
        .filter_map(|w| usize::try_from(operand(w[0])).ok())
        .collect()
}
