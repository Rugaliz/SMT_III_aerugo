//! The game's flow scripts: the compiled script file format and the stack machine that runs it.
//!
//! A script file holds procedures and labels (named code addresses), 32-bit code words, message data and a
//! string pool. Each code word has an opcode in its low half and a signed operand in its high half; a few
//! opcodes take the following word as their operand. The machine keeps a 28-entry typed stack whose last entry
//! doubles as the return-value register, and calls the game's commands by number.

use std::rc::Rc;

/// File magic.
const MAGIC: &[u8; 4] = b"FLW0";
/// Header and section-entry sizes.
const HEADER_SIZE: usize = 0x20;
const SECTION_SIZE: usize = 0x10;
/// Procedure and label entries: a 24-byte name, then the code address and a reserved word.
const NAME_SIZE: usize = 24;
/// Section kinds.
const SECTION_PROCEDURES: i32 = 0;
const SECTION_LABELS: i32 = 1;
const SECTION_CODE: i32 = 2;
const SECTION_MESSAGES: i32 = 3;
const SECTION_STRINGS: i32 = 4;
/// Stack depth; the last entry holds the value commands return.
pub const STACK_SIZE: usize = 28;
const REGISTER: usize = STACK_SIZE - 1;
/// Global script variables (ints and floats), kept by the game.
pub const GLOBAL_VARIABLES: usize = 256;
/// Seconds per tick added to the timers (the game runs scripts at 30 frames per second).
const TICK_SECONDS: f32 = 1.0 / 30.0;

/// Stack entry kinds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Int = 0,
    Float = 1,
    /// Index of a global int variable.
    GlobalInt = 2,
    /// Index of a global float variable.
    GlobalFloat = 3,
    /// Return code address of a call.
    Return = 4,
    /// Offset into the string pool.
    Str = 5,
}

/// Opcodes, by number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    PushInt,
    PushFloat,
    PushGlobalInt,
    PushGlobalFloat,
    PushRegister,
    PopGlobalInt,
    PopGlobalFloat,
    Procedure,
    Command,
    End,
    Jump,
    Call,
    Run,
    Goto,
    Add,
    Sub,
    Mul,
    Div,
    Minus,
    Not,
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    If,
    PushShort,
    PushLocalInt,
    PushLocalFloat,
    PopLocalInt,
    PopLocalFloat,
    PushStr,
}

const OPS: [Op; 35] = [
    Op::PushInt,
    Op::PushFloat,
    Op::PushGlobalInt,
    Op::PushGlobalFloat,
    Op::PushRegister,
    Op::PopGlobalInt,
    Op::PopGlobalFloat,
    Op::Procedure,
    Op::Command,
    Op::End,
    Op::Jump,
    Op::Call,
    Op::Run,
    Op::Goto,
    Op::Add,
    Op::Sub,
    Op::Mul,
    Op::Div,
    Op::Minus,
    Op::Not,
    Op::Or,
    Op::And,
    Op::Eq,
    Op::Ne,
    Op::Lt,
    Op::Gt,
    Op::Le,
    Op::Ge,
    Op::If,
    Op::PushShort,
    Op::PushLocalInt,
    Op::PushLocalFloat,
    Op::PopLocalInt,
    Op::PopLocalFloat,
    Op::PushStr,
];

impl Op {
    pub fn from_code(word: u32) -> Option<Op> {
        OPS.get((word & 0xFFFF) as i16 as usize).copied()
    }

    /// The operand word follows the opcode word.
    pub fn has_word_operand(self) -> bool {
        matches!(self, Op::PushInt | Op::PushFloat)
    }
}

/// The signed operand in a code word's high half.
pub fn operand(word: u32) -> i16 {
    (word >> 16) as i16
}

/// A named code address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub address: i32,
}

/// A parsed script file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Script {
    pub local_ints: u16,
    pub local_floats: u16,
    pub procedures: Vec<Entry>,
    pub labels: Vec<Entry>,
    pub code: Vec<u32>,
    pub messages: Vec<u8>,
    pub strings: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ParseError {
    Truncated,
    BadMagic,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseError::Truncated => f.write_str("script file is truncated"),
            ParseError::BadMagic => f.write_str("not a script file"),
        }
    }
}

impl std::error::Error for ParseError {}

fn read_i32(d: &[u8], at: usize) -> Result<i32, ParseError> {
    d.get(at..at + 4).map(|b| i32::from_le_bytes(b.try_into().unwrap())).ok_or(ParseError::Truncated)
}

fn read_u16(d: &[u8], at: usize) -> Result<u16, ParseError> {
    d.get(at..at + 2).map(|b| u16::from_le_bytes(b.try_into().unwrap())).ok_or(ParseError::Truncated)
}

impl Script {
    pub fn parse(d: &[u8]) -> Result<Script, ParseError> {
        if d.len() < HEADER_SIZE {
            return Err(ParseError::Truncated);
        }
        if &d[8..12] != MAGIC {
            return Err(ParseError::BadMagic);
        }
        let sections = read_i32(d, 0x10)?.max(0) as usize;
        let mut s =
            Script { local_ints: read_u16(d, 0x14)?, local_floats: read_u16(d, 0x16)?, ..Default::default() };
        let mut table = Vec::with_capacity(sections);
        for i in 0..sections {
            let at = HEADER_SIZE + i * SECTION_SIZE;
            table.push((
                read_i32(d, at)?,
                read_i32(d, at + 8)?.max(0) as usize,
                read_i32(d, at + 12)?.max(0) as usize,
            ));
        }
        let entries = |count: usize, at: usize| -> Result<Vec<Entry>, ParseError> {
            (0..count)
                .map(|i| {
                    let o = at + i * (NAME_SIZE + 8);
                    let raw = d.get(o..o + NAME_SIZE).ok_or(ParseError::Truncated)?;
                    let end = raw.iter().position(|&b| b == 0).unwrap_or(NAME_SIZE);
                    Ok(Entry {
                        name: String::from_utf8_lossy(&raw[..end]).into_owned(),
                        address: read_i32(d, o + NAME_SIZE)?,
                    })
                })
                .collect()
        };
        for (i, &(kind, count, at)) in table.iter().enumerate() {
            match kind {
                SECTION_PROCEDURES => s.procedures = entries(count, at)?,
                SECTION_LABELS => s.labels = entries(count, at)?,
                SECTION_CODE => {
                    s.code = (0..count)
                        .map(|k| read_i32(d, at + k * 4).map(|w| w as u32))
                        .collect::<Result<_, _>>()?
                }
                SECTION_MESSAGES if count > 0 => {
                    s.messages = d.get(at..at + count).ok_or(ParseError::Truncated)?.to_vec()
                }
                // The string pool runs to the next section, or to the end of the file.
                SECTION_STRINGS => {
                    let end = table.get(i + 1).map_or(d.len(), |n| n.2);
                    s.strings = d.get(at..end).ok_or(ParseError::Truncated)?.to_vec();
                }
                _ => {}
            }
        }
        Ok(s)
    }

    /// The zero-terminated string at `offset` in the string pool.
    pub fn string(&self, offset: usize) -> &[u8] {
        let rest = self.strings.get(offset..).unwrap_or(&[]);
        &rest[..rest.iter().position(|&b| b == 0).unwrap_or(rest.len())]
    }
}

/// One running script: its code pointer, stack, locals and timers.
#[derive(Clone, Debug)]
pub struct ScriptWork {
    pub script: Rc<Script>,
    /// Code pointer (word index).
    pub cp: usize,
    sp: usize,
    kinds: [Kind; STACK_SIZE],
    values: [u32; STACK_SIZE],
    pub start_procedure: usize,
    /// Message handle used by message commands (-1: none).
    pub message_handle: i32,
    /// Ticks (and seconds) the script has run, and the current command has been running.
    pub script_timer: i32,
    pub command_timer: i32,
    pub script_seconds: f32,
    pub command_seconds: f32,
    pub local_ints: Vec<u32>,
    pub local_floats: Vec<f32>,
}

/// What the game supplies to scripts: global variables and commands.
pub trait ScriptHost {
    fn global_ints(&mut self) -> &mut [i32; GLOBAL_VARIABLES];
    fn global_floats(&mut self) -> &mut [f32; GLOBAL_VARIABLES];
    /// Run command `index`; false: not finished, run it again next tick.
    fn command(&mut self, index: u16, work: &mut ScriptWork) -> bool;
    /// The command's argument count (removed from the stack once it finishes).
    fn command_arguments(&self, index: u16) -> usize;
}

/// Result of one tick of a script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trace {
    /// Waiting for the next tick.
    Running,
    Ended,
}

/// Result of one instruction.
enum Step {
    Next,
    Wait,
    End,
}

impl ScriptWork {
    /// Start `script` at procedure `start`.
    pub fn new(script: Rc<Script>, start: usize) -> Self {
        let cp = script.procedures.get(start).map_or(0, |p| p.address.max(0) as usize);
        Self {
            // Locals exist only within the original's limits (fewer than 256 ints, 128 floats).
            local_ints: vec![0; if script.local_ints < 0x100 { script.local_ints as usize } else { 0 }],
            local_floats: vec![
                0.0;
                if script.local_floats < 0x80 { script.local_floats as usize } else { 0 }
            ],
            script,
            cp,
            sp: 0,
            kinds: [Kind::Int; STACK_SIZE],
            values: [0; STACK_SIZE],
            start_procedure: start,
            message_handle: -1,
            script_timer: 0,
            command_timer: 0,
            script_seconds: 0.0,
            command_seconds: 0.0,
        }
    }

    fn push(&mut self, kind: Kind, bits: u32) {
        if self.sp < STACK_SIZE {
            self.kinds[self.sp] = kind;
            self.values[self.sp] = bits;
            self.sp += 1;
        }
    }

    /// The value of a stack entry as an int (floats truncate; variable references are read).
    fn as_int(&self, host: &mut dyn ScriptHost, i: usize) -> i32 {
        let v = self.values[i];
        match self.kinds[i] {
            Kind::Int | Kind::Return => v as i32,
            Kind::Float => f32::from_bits(v) as i32,
            Kind::GlobalInt => host.global_ints().get(v as usize).copied().unwrap_or(0),
            Kind::GlobalFloat => host.global_floats().get(v as usize).map_or(0, |&f| f as i32),
            Kind::Str => {
                log::warn!("script: a string used as a number");
                0
            }
        }
    }

    fn as_float(&self, host: &mut dyn ScriptHost, i: usize) -> f32 {
        let v = self.values[i];
        match self.kinds[i] {
            Kind::Int => v as i32 as f32,
            Kind::Float => f32::from_bits(v),
            Kind::GlobalInt => host.global_ints().get(v as usize).map_or(0.0, |&n| n as f32),
            Kind::GlobalFloat => host.global_floats().get(v as usize).copied().unwrap_or(0.0),
            Kind::Return | Kind::Str => {
                log::warn!("script: a non-number used as a float");
                0.0
            }
        }
    }

    fn pop_int(&mut self, host: &mut dyn ScriptHost) -> i32 {
        self.sp = self.sp.saturating_sub(1);
        self.as_int(host, self.sp)
    }

    fn pop_float(&mut self, host: &mut dyn ScriptHost) -> f32 {
        self.sp = self.sp.saturating_sub(1);
        self.as_float(host, self.sp)
    }

    /// Command argument `n` (0: the last pushed) as an int.
    pub fn int_arg(&self, host: &mut dyn ScriptHost, n: usize) -> i32 {
        self.sp.checked_sub(n + 1).map_or(0, |i| self.as_int(host, i))
    }

    pub fn float_arg(&self, host: &mut dyn ScriptHost, n: usize) -> f32 {
        self.sp.checked_sub(n + 1).map_or(0.0, |i| self.as_float(host, i))
    }

    /// Command argument `n` as a string from the pool.
    pub fn str_arg(&self, n: usize) -> &[u8] {
        match self.sp.checked_sub(n + 1) {
            Some(i) if self.kinds[i] == Kind::Str => self.script.string(self.values[i] as usize),
            _ => &[],
        }
    }

    /// Set the value a command returns (read back with the register push).
    pub fn set_return(&mut self, v: i32) {
        self.kinds[REGISTER] = Kind::Int;
        self.values[REGISTER] = v as u32;
    }

    /// Code address of label `index`.
    pub fn label_address(&self, index: usize) -> Option<usize> {
        self.script.labels.get(index).map(|l| l.address.max(0) as usize)
    }

    fn word(&self, at: usize) -> u32 {
        self.script.code.get(at).copied().unwrap_or(0)
    }

    fn binary(&mut self, host: &mut dyn ScriptHost, op: Op) {
        let top = self.sp.saturating_sub(1);
        let below = self.sp.saturating_sub(2);
        let int_kind = |k: Kind| matches!(k, Kind::Int | Kind::GlobalInt);
        if int_kind(self.kinds[top]) && int_kind(self.kinds[below]) {
            // The first operand is the one pushed last.
            let a = self.pop_int(host);
            let b = self.pop_int(host);
            let r = match op {
                Op::Add => a.wrapping_add(b),
                Op::Sub => a.wrapping_sub(b),
                Op::Mul => a.wrapping_mul(b),
                Op::Div => {
                    if b == 0 {
                        log::warn!("script: division by zero");
                        0
                    } else {
                        a.wrapping_div(b)
                    }
                }
                Op::Or => i32::from(a != 0 || b != 0),
                Op::And => i32::from(a != 0 && b != 0),
                Op::Eq => i32::from(a == b),
                Op::Ne => i32::from(a != b),
                Op::Lt => i32::from(a < b),
                Op::Gt => i32::from(a > b),
                Op::Le => i32::from(a <= b),
                _ => i32::from(a >= b),
            };
            self.push(Kind::Int, r as u32);
        } else {
            let a = self.pop_float(host);
            let b = self.pop_float(host);
            let arith = |r: f32| (Kind::Float, r.to_bits());
            let test = |t: bool| (Kind::Int, u32::from(t));
            let (kind, bits) = match op {
                Op::Add => arith(a + b),
                Op::Sub => arith(a - b),
                Op::Mul => arith(a * b),
                Op::Div => arith(a / b),
                Op::Or => test(a != 0.0 || b != 0.0),
                Op::And => test(a != 0.0 && b != 0.0),
                Op::Eq => test(a == b),
                Op::Ne => test(a != b),
                Op::Lt => test(a < b),
                Op::Gt => test(a > b),
                Op::Le => test(a <= b),
                _ => test(a >= b),
            };
            self.push(kind, bits);
        }
    }

    fn step(&mut self, host: &mut dyn ScriptHost) -> Step {
        let word = self.word(self.cp);
        let Some(op) = Op::from_code(word) else {
            log::warn!("script: unknown opcode {:#x} at {}", word & 0xFFFF, self.cp);
            return Step::End;
        };
        let arg = operand(word);
        let index = arg as u16 as usize;
        match op {
            Op::PushInt | Op::PushFloat => {
                let kind = if op == Op::PushInt { Kind::Int } else { Kind::Float };
                self.push(kind, self.word(self.cp + 1));
                self.cp += 2;
            }
            Op::PushShort => {
                self.push(Kind::Int, i32::from(arg) as u32);
                self.cp += 1;
            }
            Op::PushGlobalInt => {
                let v = host.global_ints().get(index).copied().unwrap_or(0);
                self.push(Kind::Int, v as u32);
                self.cp += 1;
            }
            Op::PushGlobalFloat => {
                let v = host.global_floats().get(index).copied().unwrap_or(0.0);
                self.push(Kind::Float, v.to_bits());
                self.cp += 1;
            }
            Op::PushLocalInt => {
                let v = self.local_ints.get(index).copied().unwrap_or(0);
                self.push(Kind::Int, v);
                self.cp += 1;
            }
            Op::PushLocalFloat => {
                let v = self.local_floats.get(index).copied().unwrap_or(0.0);
                self.push(Kind::Float, v.to_bits());
                self.cp += 1;
            }
            Op::PushRegister => {
                self.push(self.kinds[REGISTER], self.values[REGISTER]);
                self.cp += 1;
            }
            Op::PushStr => {
                self.push(Kind::Str, index as u32);
                self.cp += 1;
            }
            Op::PopGlobalInt => {
                let v = self.pop_int(host);
                if let Some(g) = host.global_ints().get_mut(index) {
                    *g = v;
                }
                self.cp += 1;
            }
            Op::PopGlobalFloat => {
                let v = self.pop_float(host);
                if let Some(g) = host.global_floats().get_mut(index) {
                    *g = v;
                }
                self.cp += 1;
            }
            Op::PopLocalInt => {
                let v = self.pop_int(host);
                if let Some(l) = self.local_ints.get_mut(index) {
                    *l = v as u32;
                }
                self.cp += 1;
            }
            Op::PopLocalFloat => {
                let v = self.pop_float(host);
                if let Some(l) = self.local_floats.get_mut(index) {
                    *l = v;
                }
                self.cp += 1;
            }
            Op::Procedure | Op::Run => self.cp += 1,
            Op::Command => {
                let start = self.cp;
                if !host.command(index as u16, self) {
                    return Step::Wait;
                }
                self.sp = self.sp.saturating_sub(host.command_arguments(index as u16));
                if self.cp == start {
                    self.cp = start + 1;
                }
            }
            Op::End => {
                if self.sp == 0 {
                    return Step::End;
                }
                self.cp = self.pop_int(host) as usize + 1;
            }
            Op::Jump | Op::Call => {
                if op == Op::Call {
                    self.push(Kind::Return, self.cp as u32);
                }
                self.cp =
                    self.script.procedures.get(index).map_or(self.cp + 1, |p| p.address.max(0) as usize);
            }
            Op::Goto => {
                self.cp = self.label_address(index).unwrap_or(self.cp + 1);
            }
            Op::Add
            | Op::Sub
            | Op::Mul
            | Op::Div
            | Op::Or
            | Op::And
            | Op::Eq
            | Op::Ne
            | Op::Lt
            | Op::Gt
            | Op::Le
            | Op::Ge => {
                self.binary(host, op);
                self.cp += 1;
            }
            Op::Minus | Op::Not | Op::If => return self.unary(host, op, index),
        }
        Step::Next
    }

    /// Negation (in place on the top entry), logical not, and the conditional jump to a label when false.
    fn unary(&mut self, host: &mut dyn ScriptHost, op: Op, label: usize) -> Step {
        let top = self.sp.saturating_sub(1);
        let kind = self.kinds[top];
        match op {
            Op::Minus => {
                let v = self.values[top];
                match kind {
                    Kind::Int => self.values[top] = (v as i32).wrapping_neg() as u32,
                    Kind::Float => self.values[top] = (-f32::from_bits(v)).to_bits(),
                    Kind::GlobalInt => {
                        if let Some(g) = host.global_ints().get_mut(v as usize) {
                            *g = g.wrapping_neg();
                        }
                    }
                    Kind::GlobalFloat => {
                        if let Some(g) = host.global_floats().get_mut(v as usize) {
                            *g = -*g;
                        }
                    }
                    Kind::Return | Kind::Str => {}
                }
                self.cp += 1;
            }
            Op::Not => {
                match kind {
                    Kind::Int | Kind::GlobalInt => {
                        let v = self.pop_int(host);
                        self.push(Kind::Int, u32::from(v == 0));
                    }
                    Kind::Float | Kind::GlobalFloat => {
                        let v = self.pop_float(host);
                        self.push(Kind::Int, u32::from(v == 0.0));
                    }
                    Kind::Return | Kind::Str => {}
                }
                self.cp += 1;
            }
            _ => {
                let truth = match kind {
                    Kind::Int | Kind::GlobalInt => self.pop_int(host) != 0,
                    Kind::Float | Kind::GlobalFloat => self.pop_float(host) != 0.0,
                    Kind::Return | Kind::Str => false,
                };
                self.cp = if truth { self.cp + 1 } else { self.label_address(label).unwrap_or(self.cp + 1) };
            }
        }
        Step::Next
    }

    /// Run until the script waits for the next tick or ends.
    pub fn trace(&mut self, host: &mut dyn ScriptHost) -> Trace {
        loop {
            match self.step(host) {
                Step::Next => {
                    self.command_timer = 0;
                    self.command_seconds = 0.0;
                }
                Step::Wait => {
                    self.command_seconds += TICK_SECONDS;
                    self.command_timer += 1;
                    self.script_seconds += TICK_SECONDS;
                    self.script_timer += 1;
                    return Trace::Running;
                }
                Step::End => {
                    self.command_timer = 0;
                    self.command_seconds = 0.0;
                    return Trace::Ended;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Assemble a script file: procedures and labels (name, address), code words, strings.
    fn file(procs: &[(&str, i32)], labels: &[(&str, i32)], code: &[u32], strings: &[u8]) -> Vec<u8> {
        let sections = 5;
        let mut d = vec![0u8; HEADER_SIZE + sections * SECTION_SIZE];
        d[8..12].copy_from_slice(MAGIC);
        d[0x10..0x14].copy_from_slice(&(sections as i32).to_le_bytes());
        let add = |d: &mut Vec<u8>, i: usize, kind: i32, size: i32, count: usize, body: Vec<u8>| {
            let at = d.len();
            let e = HEADER_SIZE + i * SECTION_SIZE;
            for (k, v) in [kind, size, count as i32, at as i32].into_iter().enumerate() {
                d[e + k * 4..e + k * 4 + 4].copy_from_slice(&v.to_le_bytes());
            }
            d.extend(body);
        };
        let entries = |list: &[(&str, i32)]| {
            let mut b = Vec::new();
            for (n, a) in list {
                let mut name = [0u8; NAME_SIZE];
                name[..n.len()].copy_from_slice(n.as_bytes());
                b.extend(name);
                b.extend(a.to_le_bytes());
                b.extend(0i32.to_le_bytes());
            }
            b
        };
        add(&mut d, 0, SECTION_PROCEDURES, 32, procs.len(), entries(procs));
        add(&mut d, 1, SECTION_LABELS, 32, labels.len(), entries(labels));
        add(&mut d, 2, SECTION_CODE, 4, code.len(), code.iter().flat_map(|w| w.to_le_bytes()).collect());
        add(&mut d, 3, SECTION_MESSAGES, 1, 0, Vec::new());
        add(&mut d, 4, SECTION_STRINGS, 1, strings.len(), strings.to_vec());
        d
    }

    fn w(op: Op, arg: i16) -> u32 {
        (OPS.iter().position(|&o| o == op).unwrap() as u32) | ((arg as u16 as u32) << 16)
    }

    struct Host {
        ints: [i32; GLOBAL_VARIABLES],
        floats: [f32; GLOBAL_VARIABLES],
        log: Vec<(u16, i32)>,
        waits: u32,
    }

    impl Default for Host {
        fn default() -> Self {
            Self { ints: [0; GLOBAL_VARIABLES], floats: [0.0; GLOBAL_VARIABLES], log: Vec::new(), waits: 0 }
        }
    }

    impl ScriptHost for Host {
        fn global_ints(&mut self) -> &mut [i32; GLOBAL_VARIABLES] {
            &mut self.ints
        }
        fn global_floats(&mut self) -> &mut [f32; GLOBAL_VARIABLES] {
            &mut self.floats
        }
        fn command(&mut self, index: u16, work: &mut ScriptWork) -> bool {
            // Command 1 records its argument; command 2 waits twice, then returns 7.
            if index == 2 && self.waits < 2 {
                self.waits += 1;
                return false;
            }
            let a = if self.command_arguments(index) > 0 { work.int_arg(self, 0) } else { 0 };
            self.log.push((index, a));
            work.set_return(7);
            true
        }
        fn command_arguments(&self, index: u16) -> usize {
            if index == 2 { 0 } else { 1 }
        }
    }

    #[test]
    fn runs_arithmetic_calls_and_commands() {
        // main: g0 = 10 - 3 (pushed right operand first); call sub; if g0 > 5 then command 1(g0); end.
        // sub: command 2 (waits two ticks); push its return into g1; end (return).
        let code = [
            w(Op::Procedure, 0),
            w(Op::PushShort, 3),
            w(Op::PushShort, 10),
            w(Op::Sub, 0),
            w(Op::PopGlobalInt, 0),
            w(Op::Call, 1),
            w(Op::PushShort, 5),
            w(Op::PushGlobalInt, 0),
            w(Op::Gt, 0),
            w(Op::If, 0),
            w(Op::PushGlobalInt, 0),
            w(Op::Command, 1),
            w(Op::End, 0),
            // sub (13)
            w(Op::Procedure, 0),
            w(Op::Command, 2),
            w(Op::PushRegister, 0),
            w(Op::PopGlobalInt, 1),
            w(Op::End, 0),
        ];
        let s =
            Rc::new(Script::parse(&file(&[("main", 0), ("sub", 13)], &[("skip", 12)], &code, b"")).unwrap());
        let mut host = Host::default();
        let mut work = ScriptWork::new(s, 0);
        assert_eq!(work.trace(&mut host), Trace::Running);
        assert_eq!(work.trace(&mut host), Trace::Running);
        assert_eq!(work.command_timer, 2);
        assert_eq!(work.trace(&mut host), Trace::Ended);
        assert_eq!(host.ints[0], 7);
        assert_eq!(host.ints[1], 7);
        assert_eq!(host.log, vec![(2, 0), (1, 7)]);
    }

    #[test]
    fn float_operations_and_strings() {
        // g.f0 = 1.5 * 2 (float and int mix: float path); -g.f0 pushed and compared; a string argument.
        let code = [
            w(Op::PushShort, 2),
            w(Op::PushFloat, 0),
            1.5f32.to_bits(),
            w(Op::Mul, 0),
            w(Op::PopGlobalFloat, 0),
            w(Op::PushStr, 4),
            w(Op::Command, 0),
            w(Op::End, 0),
        ];
        let s = Rc::new(Script::parse(&file(&[("main", 0)], &[], &code, b"abc\0hi\0")).unwrap());
        let mut host = Host::default();
        let mut work = ScriptWork::new(s, 0);
        assert_eq!(work.trace(&mut host), Trace::Ended);
        assert_eq!(host.floats[0], 3.0);
        assert_eq!(work.script.string(4), b"hi");
    }
}
