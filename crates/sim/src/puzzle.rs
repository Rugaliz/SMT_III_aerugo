//! The block puzzle: its stages and its rules. A board of 20 by 20 cells with walls and pits; the player walks, pushes
//! blocks, turns the ones that sit on a pivot, and has to reach the exit. A block that lies over pits alone falls in and
//! fills them.

use std::collections::VecDeque;

use anyhow::{Result, ensure};

/// Cells across and down.
pub const SIDE: usize = 20;
/// The stages in the order they are played, by the number of their file, with the message each begins with.
pub const STAGES: [(u8, Option<u8>); 20] = [
    (2, Some(0)),
    (4, None),
    (32, None),
    (8, None),
    (38, None),
    (36, Some(1)),
    (37, None),
    (48, None),
    (42, None),
    (49, None),
    (40, Some(2)),
    (20, None),
    (22, None),
    (13, None),
    (21, None),
    (24, Some(3)),
    (14, None),
    (10, None),
    (25, None),
    (26, Some(4)),
];
/// The flag set once all are solved.
pub const SOLVED_FLAG: i32 = 0x5C5;

/// Places in a stage's file.
const PLAYER_AT: usize = 8;
const EXIT_AT: usize = 24;
const CELLS_AT: usize = 28;
const STAGE_BYTES: usize = CELLS_AT + 2 * SIDE * SIDE;

/// A cell: its kind in the top bits, whether it is a pit, and the number of its block.
const KIND_SHIFT: u32 = 13;
const PIT: u16 = 0x800;
const NUMBER: u16 = 0x7FF;
const WALL_CELL: u16 = 1 << KIND_SHIFT;
const WALL: u16 = 1;
const PUSHED: [u16; 2] = [2, 3];
const PIVOT: u16 = 4;
const TURNED: u16 = 5;

/// How many steps can be taken back.
const STEPS_BACK: usize = 30;

/// A cell across (x) and down (y).
pub type Cell = (i32, i32);

/// The ways to go: down, right, up, left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Down,
    Right,
    Up,
    Left,
}

impl Way {
    pub const ALL: [Way; 4] = [Way::Down, Way::Right, Way::Up, Way::Left];

    pub fn step(self) -> Cell {
        match self {
            Way::Down => (0, 1),
            Way::Right => (1, 0),
            Way::Up => (0, -1),
            Way::Left => (-1, 0),
        }
    }
}

/// What comes of going some way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing: the exit was reached.
    Over,
    Walk,
    /// Against a wall, a pit or the edge; or against a block that does not move.
    Blocked,
    Stuck,
    /// Block `block` is pushed; `falls`: into the pits under it.
    Push {
        block: u16,
        falls: bool,
    },
    /// Block `block` turns by a quarter (`clockwise` as seen from above), and the player goes `steps` cells.
    Turn {
        block: u16,
        clockwise: bool,
        steps: i32,
    },
}

/// What a step back returns to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Position {
    cells: Vec<u16>,
    player: Cell,
}

#[derive(Clone, Debug)]
pub struct Board {
    now: Position,
    exit: Cell,
    before: VecDeque<Position>,
}

fn kind(v: u16) -> u16 {
    v >> KIND_SHIFT
}

impl Board {
    /// Read a stage's file.
    pub fn parse(d: &[u8]) -> Result<Self> {
        ensure!(d.len() >= STAGE_BYTES, "a puzzle stage is too short");
        let half = |at: usize| u16::from_le_bytes([d[at], d[at + 1]]);
        let cell = |at: usize| (i32::from(half(at)), i32::from(half(at + 2)));
        let cells = (0..SIDE * SIDE).map(|i| half(CELLS_AT + 2 * i)).collect();
        // (Files have room for four players; the stages played have one.)
        let now = Position { cells, player: cell(PLAYER_AT) };
        Ok(Self { now, exit: cell(EXIT_AT), before: VecDeque::new() })
    }

    pub fn player(&self) -> Cell {
        self.now.player
    }

    pub fn exit(&self) -> Cell {
        self.exit
    }

    pub fn solved(&self) -> bool {
        self.now.player == self.exit
    }

    fn index((x, y): Cell) -> Option<usize> {
        let on = |v: i32| usize::try_from(v).ok().filter(|&v| v < SIDE);
        Some(on(y)? * SIDE + on(x)?)
    }

    /// The cell; off the board a wall.
    fn at(&self, c: Cell) -> u16 {
        Self::index(c).map_or(WALL_CELL, |i| self.now.cells[i])
    }

    pub fn is_wall(&self, c: Cell) -> bool {
        kind(self.at(c)) == WALL
    }

    pub fn is_pit(&self, c: Cell) -> bool {
        self.at(c) & PIT != 0
    }

    /// The number of the block on a cell, and whether it turns.
    pub fn block_at(&self, c: Cell) -> Option<(u16, bool)> {
        let v = self.at(c);
        (kind(v) > WALL).then_some((v & NUMBER, kind(v) >= PIVOT))
    }

    /// The cells of block `n`.
    pub fn block(&self, n: u16) -> Vec<Cell> {
        self.cells_where(|v| kind(v) > WALL && v & NUMBER == n)
    }

    /// The pivot of block `n`, if it turns.
    pub fn pivot(&self, n: u16) -> Option<Cell> {
        self.cells_where(|v| kind(v) == PIVOT && v & NUMBER == n).first().copied()
    }

    fn cells_where(&self, f: impl Fn(u16) -> bool) -> Vec<Cell> {
        let cells = self.now.cells.iter().enumerate().filter(|(_, v)| f(**v));
        cells.map(|(i, _)| ((i % SIDE) as i32, (i / SIDE) as i32)).collect()
    }

    /// Nothing but block `n` itself stands on the cell.
    fn free_for(&self, c: Cell, n: u16) -> bool {
        !self.is_wall(c) && self.block_at(c).is_none_or(|(b, _)| b == n)
    }

    /// What going `way` would do.
    pub fn look(&self, way: Way) -> Outcome {
        if self.solved() {
            return Outcome::Over;
        }
        let ((x, y), (dx, dy)) = (self.now.player, way.step());
        let to = (x + dx, y + dy);
        let v = self.at(to);
        if v & PIT != 0 || kind(v) == WALL {
            return Outcome::Blocked;
        }
        let n = v & NUMBER;
        match kind(v) {
            0 => Outcome::Walk,
            k if PUSHED.contains(&k) => self.look_push(n, (dx, dy)),
            PIVOT => Outcome::Stuck,
            TURNED => self.look_turn(n, way),
            _ => Outcome::Blocked,
        }
    }

    fn look_push(&self, block: u16, (dx, dy): Cell) -> Outcome {
        let to: Vec<Cell> = self.block(block).iter().map(|c| (c.0 + dx, c.1 + dy)).collect();
        if !to.iter().all(|&c| self.free_for(c, block)) {
            return Outcome::Stuck;
        }
        Outcome::Push { block, falls: to.iter().all(|&c| self.is_pit(c)) }
    }

    fn look_turn(&self, block: u16, way: Way) -> Outcome {
        let ((x, y), (dx, dy)) = (self.now.player, way.step());
        let Some((px, py)) = self.pivot(block) else { return Outcome::Stuck };
        if x == px || y == py {
            return Outcome::Stuck;
        }
        let clockwise = match way {
            Way::Down => x > px,
            Way::Right => y < py,
            Way::Up => x < px,
            Way::Left => y > py,
        };
        // An arm beside the player comes round behind and takes along one cell more.
        let beside = [(dy, dx), (-dy, -dx)]
            .iter()
            .any(|&(sx, sy)| self.block_at((x + sx, y + sy)).is_some_and(|(b, _)| b == block));
        let steps = if beside { 2 } else { 1 };
        if (0..=steps).any(|k| {
            let v = self.at((x + dx * k, y + dy * k));
            v & PIT != 0 || v == WALL_CELL
        }) {
            return Outcome::Blocked;
        }
        // Both where an arm comes to and the corner it sweeps over have to be free.
        let free = self.block(block).iter().all(|&(ax, ay)| {
            let (ox, oy) = (ax - px, ay - py);
            let (nx, ny) = turned((ox, oy), clockwise);
            [(px + nx, py + ny), (px + ox + nx, py + oy + ny)].iter().all(|&c| self.free_for(c, block))
        });
        if free { Outcome::Turn { block, clockwise, steps } } else { Outcome::Stuck }
    }

    /// Go `way`: do what [`Board::look`] tells. Moves of blocks can be taken back.
    pub fn go(&mut self, way: Way) -> Outcome {
        let outcome = self.look(way);
        let (dx, dy) = way.step();
        let steps = match outcome {
            Outcome::Walk => 1,
            Outcome::Push { block, falls } => {
                self.remember();
                self.shift(block, |(x, y)| (x + dx, y + dy));
                if falls {
                    for c in self.block(block) {
                        self.put(c, 0, 0);
                    }
                }
                1
            }
            Outcome::Turn { block, clockwise, steps } => {
                self.remember();
                let (px, py) = self.pivot(block).unwrap_or_default();
                self.shift(block, |(x, y)| {
                    let (nx, ny) = turned((x - px, y - py), clockwise);
                    (px + nx, py + ny)
                });
                steps
            }
            _ => 0,
        };
        self.now.player.0 += dx * steps;
        self.now.player.1 += dy * steps;
        outcome
    }

    /// Set a cell's block, keeping `keep` of what was there.
    fn put(&mut self, c: Cell, keep: u16, block: u16) {
        if let Some(i) = Self::index(c) {
            self.now.cells[i] = self.now.cells[i] & keep | block;
        }
    }

    /// Move a block's cells; the pits under them stay.
    fn shift(&mut self, block: u16, to: impl Fn(Cell) -> Cell) {
        let from: Vec<(Cell, u16)> = self.block(block).into_iter().map(|c| (c, self.at(c) & !PIT)).collect();
        for &(c, _) in &from {
            self.put(c, PIT, 0);
        }
        for (c, v) in from {
            self.put(to(c), PIT, v);
        }
    }

    fn remember(&mut self) {
        if self.before.len() == STEPS_BACK {
            self.before.pop_front();
        }
        self.before.push_back(self.now.clone());
    }

    /// Whether a move can be taken back.
    pub fn can_undo(&self) -> bool {
        !self.before.is_empty()
    }

    /// Take the last move of a block back, with the player where it was made from.
    pub fn undo(&mut self) -> bool {
        let Some(p) = self.before.pop_back() else { return false };
        self.now = p;
        true
    }
}

/// A cell of an arm, from the pivot, after a quarter turn.
fn turned((x, y): Cell, clockwise: bool) -> Cell {
    if clockwise { (-y, x) } else { (y, -x) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A board from a drawing in its corner: `#` wall, `o` pit, `@` player, `x` exit, `a`-`c` blocks, `P` a pivot with
    /// arms `t`.
    fn board(rows: &[&str]) -> Board {
        let mut d = vec![0u8; STAGE_BYTES];
        let mut put = |at: usize, v: u16| d[at..at + 2].copy_from_slice(&v.to_le_bytes());
        for i in 0..SIDE * SIDE {
            put(CELLS_AT + 2 * i, WALL_CELL);
        }
        // Without an exit drawn: off the board.
        put(EXIT_AT, u16::MAX);
        for (y, row) in rows.iter().enumerate() {
            for (x, c) in row.chars().enumerate() {
                let v = match c {
                    '#' => WALL_CELL,
                    'o' => PIT,
                    'a'..='c' => 3 << KIND_SHIFT | (c as u16 - 'a' as u16 + 1),
                    'P' => PIVOT << KIND_SHIFT | 9,
                    't' => TURNED << KIND_SHIFT | 9,
                    _ => 0,
                };
                put(CELLS_AT + 2 * (y * SIDE + x), v);
                let at = match c {
                    '@' => PLAYER_AT,
                    'x' => EXIT_AT,
                    _ => continue,
                };
                put(at, x as u16);
                put(at + 2, y as u16);
            }
        }
        Board::parse(&d).unwrap()
    }

    #[test]
    fn blocks_are_pushed_and_fill_pits() {
        let mut b = board(&["@aa.oo#x", "#######"]);
        assert_eq!(b.look(Way::Down), Outcome::Blocked);
        assert_eq!(b.go(Way::Right), Outcome::Push { block: 1, falls: false });
        // Half over the pits it stays up.
        assert_eq!(b.go(Way::Right), Outcome::Push { block: 1, falls: false });
        assert!(b.is_pit((4, 0)));
        assert_eq!(b.go(Way::Right), Outcome::Push { block: 1, falls: true });
        assert!(!b.is_pit((4, 0)) && b.block_at((4, 0)).is_none());
        assert_eq!(b.player(), (3, 0));
        assert_eq!(b.go(Way::Right), Outcome::Walk);
        // Walking is not taken back by itself: the player returns to where the block was pushed from.
        assert!(b.undo());
        assert_eq!((b.player(), b.is_pit((5, 0))), ((2, 0), true));
        assert_eq!(b.block(1), [(3, 0), (4, 0)]);
        assert!(b.undo() && b.undo() && !b.can_undo() && !b.undo());
        assert_eq!(b.player(), (0, 0));
    }

    #[test]
    fn blocks_do_not_push_blocks() {
        let mut b = board(&["@ab.."]);
        assert_eq!(b.go(Way::Right), Outcome::Stuck);
        assert_eq!(b.player(), (0, 0));
    }

    #[test]
    fn blocks_turn_round_their_pivot() {
        // Pushing the arm above the pivot from the left turns it clockwise.
        let mut b = board(&[".@t..", "..P..", "....."]);
        assert_eq!(b.go(Way::Right), Outcome::Turn { block: 9, clockwise: true, steps: 1 });
        assert_eq!(b.block(9), [(2, 1), (3, 1)]);
        assert_eq!(b.player(), (2, 0));
        // An arm beside the player takes along one cell more.
        let mut b = board(&[".@t..", ".tP..", "....."]);
        assert_eq!(b.go(Way::Right), Outcome::Turn { block: 9, clockwise: true, steps: 2 });
        assert_eq!((b.player(), b.block(9)), ((3, 0), vec![(2, 0), (2, 1), (3, 1)]));
        // The corner swept over has to be free too.
        let b = board(&[".@t#.", "..P..", "....."]);
        assert_eq!(b.look(Way::Right), Outcome::Stuck);
        // The pivot itself does not move.
        assert_eq!(board(&["@Pt"]).look(Way::Right), Outcome::Stuck);
    }

    #[test]
    fn only_so_many_moves_are_remembered() {
        let mut b = board(&["@a..", "...."]);
        for _ in 0..STEPS_BACK {
            b.remember();
        }
        b.go(Way::Right);
        assert_eq!(b.before.len(), STEPS_BACK);
    }

    #[test]
    fn the_exit_ends_a_stage() {
        let mut b = board(&["@x."]);
        b.go(Way::Right);
        assert!(b.solved());
        assert_eq!(b.look(Way::Right), Outcome::Over);
    }
}
