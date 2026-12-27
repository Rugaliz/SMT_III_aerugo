//! The block puzzle as it is played: the board, blocks and player seen from a camera that follows the player and can
//! be turned or raised, with the messages, the menu and the way back to the event that called it.
//!
//! Not ported: looking round the board, the help's pages, the mouse, and the shake as a block falls.

use crate::effects::EffectMesh;
use crate::event::EventHost;
use crate::facility::{Keeper, SAID, Se, se, se_named};
use crate::field;
use crate::guide::GuideOp;
use crate::input::Check;
use crate::level_up;
use crate::particles::Picture;
use crate::process::{ProcessFn, ProcessId, Scheduler};
use crate::puzzle::{Board, Cell, Outcome, SIDE, SOLVED_FLAG, STAGES, Way};
use crate::scene;
use crate::sequence::{CallData, SequenceHooks};
use crate::terminal::Facility;

pub const SEQUENCE: i32 = 0x27;
const PROCESS: &str = "puzzle";
const PRIORITY: u32 = 0x3EE;

const BUNDLE: &str = "pazzleboy";
const SCRIPT: &str = "dds3data/pb/pbmsg.bf.bytes";
const TEXTS: [&str; 2] = ["PBMESSAGE", "PUZZLEBOY"];
const MUSIC: &str = "JYAKYO02_BGM00";
/// Files of the later stages are in another folder.
const SECOND_FOLDER: u8 = 30;
/// Its scene is no area of a field.
const NOWHERE: (i32, i32) = (-1, 1);
const GUIDE: &str = "PZL01";

/// Procedures of its script: a message (its number in the first value), and asking whether to give up.
const MESSAGE: usize = 0;
const GIVING_UP: usize = 1;
const NUMBER: usize = 0;
const ALL_SOLVED: i32 = 6;

const SE_WALK: &str = "JYAKYO02_SE00";
const SE_PUSH: &str = "JYAKYO02_SE01";
const SE_TURN: &str = "JYAKYO02_SE02";
const SE_FALL: &str = "JYAKYO02_SE03";
const SE_MENU: &str = "JYAKYO02_SE04";
const SE_BACK: &str = "JYAKYO02_SE05";
const SE_CURSOR: &str = "JYAKYO02_SE06";
const SE_VIEW: &str = "JYAKYO02_SE08";
const SE_CLEAR: &str = "JYAKYO02_SE09";

/// Buttons, and the context those that are not directions are looked up in.
const UP: u32 = 6;
const RIGHT: u32 = 5;
const DOWN: u32 = 7;
const LEFT: u32 = 4;
const OPEN_MENU: u32 = 0;
const RAISE: u32 = 3;
const TURN_BACK: u32 = 8;
const TURN_ON: u32 = 10;
const OWN: i32 = 4;
const CHOOSE: u32 = 1;

/// Ticks a step, a push, a quarter turn and a fall take, and those the game waits before it begins.
const STEP_TICKS: i32 = 4;
const STEP: f32 = 10.0;
const TURN_STEP: f32 = std::f32::consts::FRAC_PI_8;
const BEGIN_TICKS: i32 = 2;
/// Ticks without a step before the player stands.
const STANDS_AFTER: i32 = 10;
const CLEAR_TICKS: i32 = 30;
const FADE_IN: u16 = 30;
const FADE_OUT: u16 = 1;

/// A cell's side, and where the middle of the first is.
const CELL: f32 = 40.0;
const FIRST: f32 = -380.0;

/// The player: its model, size, how far below the floor's top it stands, and its motions.
const PLAYER: i32 = 0x150;
const PLAYER_SIZE: f32 = 0.4;
const PLAYER_SINKS: f32 = -10.0;
const STANDS: i32 = 0;
const WALKS: i32 = 1;
const PUSHES: i32 = 2;

/// The camera: how far above and behind the player (slanted), above it (from above), its slopes, how fast these
/// change, and the turning's ticks and steps.
const SLANTED: [f32; 2] = [400.0, 240.0];
const ABOVE: f32 = 450.0;
const SLOPES: [f32; 2] = [60.0, 90.0];
const RAISE_TICKS: i32 = 3;
const SLANTED_TURN: (i32, f32) = (9, 10.0);
const ABOVE_TURN: (i32, f32) = (11, 90.0 / 11.0);
const FOVY: f32 = std::f32::consts::FRAC_PI_3;

/// The picture behind: its half sides, how far below its own middle it lies, where that is from the player at first,
/// and its slopes.
const BACK: [f32; 2] = [1280.0, 720.0];
const BACK_DOWN: f32 = -80.0;
const BACK_AT: [f32; 2] = [-200.0, 100.0];
const BACK_SLOPES: [f32; 2] = [150.0, 180.0];

/// Materials: an image over all behind it, one laid over, and plain colours added.
const SOLID: u16 = 4;
const GLASS: u16 = 5;
const GLOW: u16 = 2;
const LINES: u16 = 1;
/// Parts of the blocks' image: left, bottom, right, top.
const FLOOR: [f32; 4] = [0.0, 0.5, 0.25, 1.0];
const PUSHED: [f32; 4] = [0.0, 0.0, 0.25, 0.5];
const ARM: [f32; 4] = [0.25, 0.25, 0.5, 0.5];
const PIVOT_TOP: [f32; 4] = [0.5, 0.5, 0.75, 1.0];
const WALL: [f32; 4] = [0.75, 0.0, 1.0, 1.0];
const GLASS_ALPHA: f32 = 0.2;
const WALL_HEIGHT: f32 = 50.0;
const WALL_HALF: f32 = 19.5;
/// Outlines: how wide, how high over a block's middle, and the walls' colour.
const LINE: f32 = 1.2;
const LINE_HEIGHT: f32 = 40.3;
const GREY: f32 = 128.0 / 255.0;
/// The exit: half its side, its height, colour, and turn a tick (degrees).
const EXIT_HALF: f32 = 10.0;
const EXIT_HEIGHT: f32 = 20.0;
const EXIT_COLOR: [f32; 4] = [0.0, 1.0, 1.0, 0.3];
const EXIT_TURN: f32 = 1.0;

/// The menu: take a move back, begin the stage again, help, give up.
pub const ENTRIES: [&str; 4] = ["PBHELP_L0046", "PBHELP_L0047", "PBHELP_L0048", "PBHELP_L0049"];

/// What the interface shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PuzzleScreen {
    /// The stage's number, from 1.
    pub stage: usize,
    /// The menu: the chosen entry, and the entries.
    pub menu: Option<(usize, [String; 4])>,
    pub clear: bool,
}

/// What a script asks for: the level, and the field to go on in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Call {
    pub level: i32,
}

type V3 = [f32; 3];

/// What moves after a step.
#[derive(Clone, Debug)]
struct Moving {
    /// The board as it was, drawn until all has come to its place.
    before: Board,
    /// The block that moves: its number, the way it goes, how it turns (1, -1 or 0) and whether it falls.
    block: Option<(u16, Cell, f32, bool)>,
    player: (Cell, i32),
    time: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Step {
    #[default]
    Load,
    /// A message or a question is up.
    Says,
    Begin(i32),
    Play,
    Menu(usize),
    Clear(i32),
    Leave,
}

#[derive(Clone, Debug, Default)]
struct Puzzle {
    keeper: Keeper,
    stage: usize,
    board: Option<Board>,
    step: Step,
    /// All stages are solved: it ends after the last words.
    over: bool,
    way: usize,
    still: i32,
    motion: i32,
    moving: Option<Moving>,
    unit: Option<i32>,
    camera: Option<i32>,
    view: i32,
    /// The turn under way: the way and the ticks done.
    turning: Option<(i32, i32)>,
    above: bool,
    /// Ticks of the change of height still to go.
    raising: i32,
    back: [f32; 2],
    exit_turn: f32,
}

pub fn hooks<C: EventHost>() -> SequenceHooks<C> {
    SequenceHooks { start: Some(start::<C>), end: Some(end::<C>), check: Some(check::<C>) }
}

fn start<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, _back: bool, data: Option<CallData>) -> i32 {
    let level = data.as_ref().and_then(|d| d.downcast_ref::<Call>()).map_or(1, |c| c.level);
    if level != 1 {
        // (The other levels hold nothing but the mark of an unused stage.)
        log::warn!("puzzle level {level} is empty in the original");
    }
    log::info!("block puzzle, level {level}");
    ctx.field().facility = Facility::default();
    ctx.fade().fade_out(0, 0, 0, 0);
    let appendix = ctx.language_appendix();
    ctx.load_event_bundle(BUNDLE);
    ctx.load_event_bundle(&format!("{BUNDLE}{appendix}"));
    s.start(PROCESS, PRIORITY, 1, 1, Some(ProcessFn(run::<C>)), None, Some(Box::new(Puzzle::default())));
    1
}

fn check<C: EventHost>(_: &mut C, s: &mut Scheduler<C>) -> i32 {
    i32::from(s.find_by_name(PROCESS).is_none())
}

fn end<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>) -> i32 {
    s.kill_by_name(ctx, PROCESS, 1);
    ctx.field_view().show_puzzle(None);
    ctx.guide(GuideOp::Off);
    let (sounds, backend) = ctx.sounds();
    let n = sounds.music_number(MUSIC);
    sounds.fade_out_music_number(backend, n);
    ctx.scene().begin(0);
    ctx.scene().blank = true;
    field::after_event(ctx, s)
}

fn run<C: EventHost>(ctx: &mut C, s: &mut Scheduler<C>, id: ProcessId) -> Option<ProcessFn<C>> {
    let mut p = s.data_mut(id)?.downcast_mut::<Puzzle>()?.clone();
    p.tick(ctx, s);
    if p.step == Step::Leave {
        p.keeper.say(ctx, s, None);
        s.request_end(id);
        return None;
    }
    if p.step != Step::Load {
        p.show(ctx);
    }
    *s.data_mut(id)?.downcast_mut::<Puzzle>()? = p;
    None
}

/// Where the middle of a cell is.
fn middle(c: Cell) -> [f32; 2] {
    [FIRST + CELL * c.0 as f32, FIRST + CELL * c.1 as f32]
}

/// Turn a place about the vertical by degrees, as seen from above clockwise.
fn about([x, z]: [f32; 2], degrees: f32) -> [f32; 2] {
    let (s, c) = degrees.to_radians().sin_cos();
    [x * c + z * s, z * c - x * s]
}

/// The rotation by a slope (about x), then a way (about y), in degrees.
fn turned(slope: f32, way: f32) -> [f32; 4] {
    let (sx, cx) = (slope.to_radians() * 0.5).sin_cos();
    let (sy, cy) = (way.to_radians() * 0.5).sin_cos();
    [cy * sx, sy * cx, -sy * sx, cy * cx]
}

/// The original's scenes have their second axis down.
fn down([x, y, z]: V3) -> V3 {
    [x, -y, z]
}

impl Puzzle {
    fn tick<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>) {
        self.exit_turn = (self.exit_turn + EXIT_TURN) % 360.0;
        self.move_view();
        match self.step {
            Step::Load => {
                if ctx.event_bundle_loaded(BUNDLE) {
                    self.set_up(ctx);
                    self.begin_stage(ctx, s);
                }
            }
            Step::Says => {
                if !self.keeper.speaks(s) {
                    let gives_up = ctx.field().facility.signals[SAID];
                    self.step = if gives_up || self.over { Step::Leave } else { Step::Play };
                    if self.step == Step::Leave {
                        ctx.fade().fade_out(0, 0, 0, FADE_OUT);
                    }
                }
            }
            Step::Begin(n) if n > 0 => self.step = Step::Begin(n - 1),
            Step::Begin(_) => {
                self.step = Step::Play;
                if let (_, Some(n)) = STAGES[self.stage] {
                    self.message(ctx, s, i32::from(n));
                }
            }
            Step::Play => self.play(ctx),
            Step::Menu(at) => self.menu(ctx, s, at),
            Step::Clear(n) if n > 0 => self.step = Step::Clear(n - 1),
            Step::Clear(_) => {
                self.stage += 1;
                if self.stage < STAGES.len() {
                    self.begin_stage(ctx, s);
                } else {
                    self.stage -= 1;
                    self.over = true;
                    ctx.global().set_flag(SOLVED_FLAG);
                    self.message(ctx, s, ALL_SOLVED);
                }
            }
            Step::Leave => {}
        }
        if let Some(m) = &mut self.moving {
            m.time += 1;
        }
    }

    fn message<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>, n: i32) {
        ctx.field().facility.values[NUMBER] = n;
        self.keeper.say(ctx, s, Some(MESSAGE));
        self.step = Step::Says;
    }

    fn set_up<C: EventHost>(&mut self, ctx: &mut C) {
        for t in TEXTS {
            ctx.load_more_text(BUNDLE, t);
        }
        self.keeper = Keeper::new(ctx, BUNDLE, SCRIPT);
        ctx.scene_view().1.hide_field();
        ctx.scene().begin_area(NOWHERE);
        self.unit = scene::add_model_unit(ctx, 1, PLAYER);
        let scene = ctx.scene();
        // The light of models shown on their own; here it follows the camera.
        scene.set_light_color(0, level_up::LIGHT);
        scene.set_ambient(0, level_up::AMBIENT);
        scene.set_soften(0, level_up::SOFTEN.0, level_up::SOFTEN.1);
        let camera = scene.create_camera();
        scene.select_camera_fovy(camera, FOVY);
        self.camera = Some(camera);
        let (sounds, backend) = ctx.sounds();
        sounds.load_effects(BUNDLE);
        sounds.play_music_named(backend, MUSIC);
        if let Some(u) = self.unit {
            ctx.scene_view().1.play_motion(u, STANDS, 0.0);
        }
    }

    /// Read the stage and put all where it begins.
    fn begin_stage<C: EventHost>(&mut self, ctx: &mut C, _: &mut Scheduler<C>) {
        let n = STAGES[self.stage].0;
        let folder = if n < SECOND_FOLDER { "pb1" } else { "pb2" };
        let path = format!("dds3data/pb/mapdata/data/{folder}/pbMap{n:02}.map.bytes");
        let board = ctx.event_file(BUNDLE, &path).map(|d| Board::parse(&d));
        let Some(Ok(board)) = board else {
            log::error!("{path} cannot be read");
            self.step = Step::Leave;
            return;
        };
        let [x, z] = middle(board.player());
        self.back = [x, z + BACK_AT[1]];
        (self.board, self.moving, self.still) = (Some(board), None, 0);
        (self.view, self.turning, self.above, self.raising) = (0, None, false, 0);
        self.step = Step::Begin(BEGIN_TICKS);
        ctx.fade().fade_in(0, 0, 0, FADE_IN);
        ctx.guide(GuideOp::Show { name: GUIDE, context: OWN });
    }

    /// Where the player is now.
    fn player(&self) -> [f32; 2] {
        let Some(b) = &self.board else { return [0.0; 2] };
        let [x, z] = middle(b.player());
        let Some(m) = &self.moving else { return [x, z] };
        let ((dx, dz), steps) = m.player;
        let left = (STEP_TICKS * steps - m.time).max(0) as f32 * STEP;
        [x - dx as f32 * left, z - dz as f32 * left]
    }

    /// The camera's way (degrees about the vertical).
    fn yaw(&self) -> f32 {
        let at = -90.0 * self.view as f32;
        self.turning.map_or(at, |(way, n)| {
            let step = if self.above { ABOVE_TURN.1 } else { SLANTED_TURN.1 };
            at - way as f32 * step * n as f32
        })
    }

    fn move_view(&mut self) {
        self.raising = (self.raising - 1).max(0);
        let Some((way, n)) = self.turning else { return };
        let (ticks, step) = if self.above { ABOVE_TURN } else { SLANTED_TURN };
        if !self.above {
            // The picture behind goes round with the camera.
            let p = self.player();
            let r = about([self.back[0] - p[0], self.back[1] - p[1]], -(way as f32) * step);
            self.back = [p[0] + r[0], p[1] + r[1]];
        }
        self.turning = Some((way, n + 1));
        if n + 1 >= ticks {
            (self.view, self.turning) = ((self.view + way).rem_euclid(4), None);
        }
    }

    fn play<C: EventHost>(&mut self, ctx: &mut C) {
        if self.moving.is_some() && !self.arrive(ctx) {
            return;
        }
        let Some(board) = &self.board else { return };
        if board.solved() {
            se_named(ctx, SE_CLEAR);
            self.step = Step::Clear(CLEAR_TICKS);
            return;
        }
        if self.turning.is_none() && self.raising == 0 {
            for (button, way) in [(TURN_BACK, -1), (TURN_ON, 1)] {
                if ctx.name_pad(button, OWN, Check::Trigger) {
                    se_named(ctx, SE_VIEW);
                    self.turning = Some((way, 0));
                    return;
                }
            }
            if ctx.name_pad(RAISE, OWN, Check::Trigger) {
                se_named(ctx, SE_VIEW);
                (self.above, self.raising) = (!self.above, RAISE_TICKS);
                return;
            }
        }
        if ctx.name_pad(OPEN_MENU, OWN, Check::Trigger) {
            se_named(ctx, SE_MENU);
            self.step = Step::Menu(0);
            return;
        }
        let pressed = [UP, RIGHT, DOWN, LEFT].iter().position(|&b| ctx.name_pad(b, 0, Check::Press));
        let Some(pressed) = pressed.filter(|_| self.turning.is_none()) else {
            self.still += 1;
            if self.still > STANDS_AFTER {
                self.play_motion(ctx, STANDS);
            }
            return;
        };
        self.go(ctx, pressed);
    }

    /// Go the way of a direction (up, right, down, left as the camera sees them).
    fn go<C: EventHost>(&mut self, ctx: &mut C, pressed: usize) {
        self.still = 0;
        self.way = (pressed + 4 - self.view as usize) % 4;
        let way = Way::ALL[self.way];
        let Some(board) = &mut self.board else { return };
        let before = board.clone();
        let (block, sound, motion, steps) = match board.go(way) {
            Outcome::Walk => (None, Some(SE_WALK), WALKS, 1),
            Outcome::Push { block, falls } => {
                (Some((block, way.step(), 0.0, falls)), Some(SE_PUSH), PUSHES, 1)
            }
            Outcome::Turn { block, clockwise, steps } => {
                let turn = if clockwise { 1.0 } else { -1.0 };
                (Some((block, (0, 0), turn, false)), Some(SE_TURN), PUSHES, steps)
            }
            Outcome::Blocked => (None, None, WALKS, 0),
            Outcome::Stuck => (None, None, PUSHES, 0),
            Outcome::Over => return,
        };
        if let Some(n) = sound {
            se_named(ctx, n);
            self.moving = Some(Moving { before, block, player: (way.step(), steps), time: 0 });
        }
        self.play_motion(ctx, motion);
    }

    /// Whether all that moved has come to its place.
    fn arrive<C: EventHost>(&mut self, ctx: &mut C) -> bool {
        let Some(m) = &self.moving else { return true };
        let falls = m.block.is_some_and(|b| b.3);
        if falls && m.time == STEP_TICKS {
            se_named(ctx, SE_FALL);
        }
        let block = if falls { 2 * STEP_TICKS } else { STEP_TICKS };
        if m.time < block.max(STEP_TICKS * m.player.1) {
            return false;
        }
        self.moving = None;
        true
    }

    fn play_motion<C: EventHost>(&mut self, ctx: &mut C, motion: i32) {
        if self.motion != motion
            && let Some(u) = self.unit
        {
            self.motion = motion;
            ctx.scene_view().1.play_motion(u, motion, 0.0);
        }
    }

    fn menu<C: EventHost>(&mut self, ctx: &mut C, s: &mut Scheduler<C>, at: usize) {
        if ctx.name_pad(RAISE, 0, Check::Trigger) || ctx.name_pad(OPEN_MENU, OWN, Check::Trigger) {
            se_named(ctx, SE_BACK);
            self.step = Step::Play;
        } else if ctx.name_pad(UP, 0, Check::Repeat) {
            se_named(ctx, SE_CURSOR);
            self.step = Step::Menu((at + ENTRIES.len() - 1) % ENTRIES.len());
        } else if ctx.name_pad(DOWN, 0, Check::Repeat) {
            se_named(ctx, SE_CURSOR);
            self.step = Step::Menu((at + 1) % ENTRIES.len());
        } else if ctx.name_pad(CHOOSE, 0, Check::Trigger) {
            match at {
                0 => {
                    if self.board.as_mut().is_some_and(Board::undo) {
                        se_named(ctx, SE_MENU);
                        self.step = Step::Play;
                    } else {
                        se(ctx, Se::Refused);
                    }
                }
                1 => {
                    se_named(ctx, SE_MENU);
                    self.begin_stage(ctx, s);
                }
                2 => {
                    se(ctx, Se::Refused);
                    log::warn!("the puzzle's help is not ported");
                }
                _ => {
                    se_named(ctx, SE_MENU);
                    self.keeper.say(ctx, s, Some(GIVING_UP));
                    self.step = Step::Says;
                }
            }
        }
    }
}

// ---- What is seen.

/// Boxes of one material.
#[derive(Default)]
struct Boxes(EffectMesh);

/// The corners of a box's faces (from its middle, in halves): front and back, right and left, bottom and top.
const FACES: [[V3; 4]; 6] = {
    const fn face(axis: usize, side: f32) -> [V3; 4] {
        match axis {
            0 => [[side, -1.0, 1.0], [side, 1.0, 1.0], [side, -1.0, -1.0], [side, 1.0, -1.0]],
            1 => [[-1.0, side, 1.0], [1.0, side, 1.0], [-1.0, side, -1.0], [1.0, side, -1.0]],
            _ => [[-1.0, -1.0, side], [1.0, -1.0, side], [-1.0, 1.0, side], [1.0, 1.0, side]],
        }
    }
    [face(2, 1.0), face(2, -1.0), face(0, 1.0), face(0, -1.0), face(1, -1.0), face(1, 1.0)]
};
const SIDES: std::ops::Range<usize> = 0..4;
const ALL: std::ops::Range<usize> = 0..6;
const TOP: usize = 5;

impl Boxes {
    fn new(material: u16, picture: bool) -> Self {
        let picture =
            picture.then(|| Picture::File { bundle: BUNDLE.into(), path: "dds3data/pb/sample1".into() });
        Self(EffectMesh { material, picture, ..EffectMesh::default() })
    }

    fn quad(&mut self, corners: [V3; 4], [l, b, r, t]: [f32; 4], color: [f32; 4]) {
        let m = &mut self.0;
        let n = m.positions.len() as u32;
        m.positions.extend(corners.map(down));
        m.uvs.extend([[l, b], [r, b], [l, t], [r, t]]);
        m.colors.extend([color; 4]);
        m.indices.extend([0, 1, 2, 1, 3, 2].map(|i| n + i));
    }

    /// Faces of a box around `at`, turned about the vertical through `at` by `turn` (its cosine and sine).
    fn faces(
        &mut self,
        which: std::ops::Range<usize>,
        at: V3,
        half: V3,
        turn: [f32; 2],
        image: impl Fn(usize) -> [f32; 4],
        color: [f32; 4],
    ) {
        for f in which {
            let corners = FACES[f].map(|c| {
                let [x, y, z] = std::array::from_fn(|i| c[i] * half[i]);
                [at[0] + x * turn[0] - z * turn[1], at[1] + y, at[2] + x * turn[1] + z * turn[0]]
            });
            self.quad(corners, image(f), color);
        }
    }

    /// A line as a band that faces the camera at `eye`.
    fn line(&mut self, a: V3, b: V3, eye: V3, color: [f32; 4]) {
        let sub = |a: V3, b: V3| -> V3 { std::array::from_fn(|i| a[i] - b[i]) };
        let (d, e) = (sub(b, a), sub(eye, a));
        let side = [d[1] * e[2] - d[2] * e[1], d[2] * e[0] - d[0] * e[2], d[0] * e[1] - d[1] * e[0]];
        let long = side.iter().map(|v| v * v).sum::<f32>().sqrt();
        if long > 0.0 {
            let w = side.map(|v| v / long * LINE * 0.5);
            let off = |p: V3, k: f32| -> V3 { std::array::from_fn(|i| p[i] + w[i] * k) };
            self.quad([off(a, -1.0), off(b, -1.0), off(a, 1.0), off(b, 1.0)], [0.0; 4], color);
        }
    }
}

const WHITE: [f32; 4] = [1.0; 4];
const STILL: [f32; 2] = [1.0, 0.0];
/// The neighbours of a cell, and the ends of the edge toward each (from the cell's middle, in halves).
const EDGES: [(Cell, [[f32; 2]; 2]); 4] = [
    ((0, -1), [[1.0, -1.0], [-1.0, -1.0]]),
    ((-1, 0), [[-1.0, -1.0], [-1.0, 1.0]]),
    ((0, 1), [[-1.0, 1.0], [1.0, 1.0]]),
    ((1, 0), [[1.0, 1.0], [1.0, -1.0]]),
];

/// The meshes of a board. `moving`: a block that is not where it stands, with how far it is and its turn; `eye`: the
/// camera's place.
fn meshes(b: &Board, moving: Option<(u16, V3, f32)>, eye: V3) -> Vec<EffectMesh> {
    let mut solid = Boxes::new(SOLID, true);
    let mut glass = Boxes::new(GLASS, true);
    let mut lines = Boxes::new(LINES, false);
    let side = SIDE as i32;
    for c in (0..side).flat_map(|y| (0..side).map(move |x| (x, y))) {
        let [x, z] = middle(c);
        let open = EDGES.map(|((dx, dz), _)| !b.is_wall((c.0 + dx, c.1 + dz)));
        if b.is_wall(c) {
            if !open.contains(&true) {
                continue;
            }
            let faint = [1.0, 1.0, 1.0, GLASS_ALPHA];
            solid.faces(SIDES, [x, -20.0, z], [20.0; 3], STILL, |_| FLOOR, faint);
            let half = [WALL_HALF, WALL_HEIGHT * 0.5, WALL_HALF];
            glass.faces(SIDES, [x, half[1], z], half, STILL, |_| WALL, faint);
            for (_, (_, ends)) in open.iter().zip(EDGES).filter(|(open, _)| **open) {
                let grey = [GREY, GREY, GREY, 1.0];
                let [p, q] = ends.map(|[u, v]| [x + u * WALL_HALF, z + v * WALL_HALF]);
                let up = |[x, z]: [f32; 2], y: f32| [x, y, z];
                lines.line(up(p, WALL_HEIGHT), up(p, 0.0), eye, grey);
                lines.line(up(p, 0.0), up(q, 0.0), eye, grey);
                lines.line(up(q, 0.0), up(q, WALL_HEIGHT), eye, grey);
            }
            continue;
        }
        if !b.is_pit(c) {
            solid.faces(ALL, [x, -20.0, z], [20.0; 3], STILL, |_| FLOOR, WHITE);
        }
        let Some((n, turns)) = b.block_at(c) else { continue };
        let (mut at, mut turn) = ([x, 20.0, z], STILL);
        if let Some((_, by, angle)) = moving.filter(|m| m.0 == n) {
            if let Some(p) = b.pivot(n) {
                let [px, pz] = middle(p);
                turn = [angle.cos(), angle.sin()];
                let (u, v) = (x - px, z - pz);
                (at[0], at[2]) = (px + u * turn[0] - v * turn[1], pz + u * turn[1] + v * turn[0]);
            }
            at = std::array::from_fn(|i| at[i] + by[i]);
        }
        let image = match (turns, b.pivot(n) == Some(c)) {
            (false, _) => (PUSHED, PUSHED),
            (true, false) => (ARM, ARM),
            (true, true) => (ARM, PIVOT_TOP),
        };
        solid.faces(ALL, at, [20.0; 3], turn, |f| if f == TOP { image.1 } else { image.0 }, WHITE);
        for ((dx, dz), ends) in EDGES {
            if b.block_at((c.0 + dx, c.1 + dz)).is_some_and(|o| o.0 == n) {
                continue;
            }
            let [p, q] = ends.map(|[u, v]| {
                let (u, v) = (u * WALL_HALF, v * WALL_HALF);
                let y = at[1] - 20.0 + LINE_HEIGHT;
                [at[0] + u * turn[0] - v * turn[1], y, at[2] + u * turn[1] + v * turn[0]]
            });
            lines.line(p, q, eye, WHITE);
        }
    }
    [solid, glass, lines].into_iter().map(|b| b.0).filter(|m| !m.positions.is_empty()).collect()
}

impl Puzzle {
    /// Where the camera is and how it slopes.
    fn eye(&self) -> (V3, f32) {
        let [x, z] = self.player();
        let raised = self.raising as f32 / RAISE_TICKS as f32;
        let share = if self.above { 1.0 - raised } else { raised };
        let mix = |a: f32, b: f32| a + (b - a) * share;
        let [bx, bz] = about([0.0, -mix(SLANTED[1], 0.0)], self.yaw());
        let up = PLAYER_SINKS + mix(SLANTED[0], ABOVE);
        ([x + bx, up, z + bz], mix(SLOPES[0], SLOPES[1]))
    }

    fn show<C: EventHost>(&mut self, ctx: &mut C) {
        let Some(board) = &self.board else { return };
        let (eye, slope) = self.eye();
        let yaw = self.yaw();
        let [x, z] = self.player();
        let shown = match &self.moving {
            None => meshes(board, None, eye),
            Some(m) => {
                let moving = m.block.map(|(n, (dx, dz), turn, falls)| {
                    let t = m.time.min(STEP_TICKS) as f32;
                    let drop =
                        if falls { (m.time - STEP_TICKS).clamp(0, STEP_TICKS) as f32 * STEP } else { 0.0 };
                    (n, [dx as f32 * t * STEP, -drop, dz as f32 * t * STEP], turn * t * TURN_STEP)
                });
                meshes(&m.before, moving, eye)
            }
        };
        let back = self.backdrop(yaw);
        let mut exit = Boxes::new(GLOW, false);
        let [ex, ez] = middle(board.exit());
        let turn = self.exit_turn.to_radians();
        let half = [EXIT_HALF; 3];
        exit.faces(ALL, [ex, EXIT_HEIGHT, ez], half, [turn.cos(), -turn.sin()], |_| [0.0; 4], EXIT_COLOR);

        // The models' and cameras' rotations turn the other way about the vertical.
        let flip = |[x, y, z, w]: [f32; 4]| [x, -y, z, w];
        let (unit, camera) = (self.unit, self.camera);
        let scene = ctx.scene();
        scene.board = [back, exit.0].into_iter().chain(shown).collect();
        let way = yaw.to_radians();
        scene.set_light_dir(0, [-way.sin(), 1.0, -way.cos()]);
        if let Some(c) = camera {
            scene.set_camera_pos(c, down(eye));
            scene.set_camera_rot(c, flip(turned(slope, yaw)));
        }
        if let Some(u) = unit {
            let faces = turned(0.0, 90.0 * self.way as f32 - 180.0);
            scene.place_unit_at(u, down([x, PLAYER_SINKS, z]), flip(faces));
            if let Some(u) = scene.unit_mut(u) {
                u.place.scale = [PLAYER_SIZE; 3];
            }
            scene.show_unit(u, true);
        }
        let menu =
            if let Step::Menu(at) = self.step { Some((at, ENTRIES.map(|e| ctx.name_text(e)))) } else { None };
        let screen = PuzzleScreen { stage: self.stage + 1, menu, clear: matches!(self.step, Step::Clear(_)) };
        ctx.field_view().show_puzzle(Some(&screen));
    }

    /// The picture behind the board.
    fn backdrop(&self, yaw: f32) -> EffectMesh {
        let raised = self.raising as f32 / RAISE_TICKS as f32;
        let share = if self.above { 1.0 - raised } else { raised };
        let slope = BACK_SLOPES[0] + (BACK_SLOPES[1] - BACK_SLOPES[0]) * share;
        let (s, c) = slope.to_radians().sin_cos();
        let mut b = Boxes::new(SOLID, false);
        b.0.picture = Some(Picture::File { bundle: "common".into(), path: "dds3data/UI/tex/BG_pzl".into() });
        let corners = [[-1.0, 1.0], [1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]].map(|[u, v]: [f32; 2]| {
            let (x, y, z) = (u * BACK[0], BACK_DOWN, v * BACK[1]);
            let (y, z) = (y * c - z * s, y * s + z * c);
            let [x, z] = about([x, z], yaw);
            [self.back[0] + x, BACK_AT[0] + y, self.back[1] + z]
        });
        b.quad(corners, [0.0, 0.0, 1.0, 1.0], WHITE);
        b.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: &[f32], b: &[f32]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.02)
    }

    #[test]
    fn the_camera_goes_round_the_player() {
        let mut p = Puzzle::default();
        // (Without a board the player is at the middle.)
        let places = [[0.0, -240.0], [240.0, 0.0], [0.0, 240.0], [-240.0, 0.0]];
        for (view, [x, z]) in places.into_iter().enumerate() {
            p.view = view as i32;
            assert!(near(&p.eye().0, &[x, 390.0, z]), "{view} {:?}", p.eye());
        }
        p.view = 0;
        p.turning = Some((1, 0));
        for _ in 0..9 {
            p.move_view();
        }
        assert_eq!((p.view, p.turning), (1, None));
        (p.above, p.raising) = (true, RAISE_TICKS);
        p.move_view();
        assert!((p.eye().1 - 70.0).abs() < 1e-3);
        p.move_view();
        p.move_view();
        assert!(near(&p.eye().0, &[0.0, 440.0, 0.0]) && p.eye().1 == 90.0);
    }

    #[test]
    fn boxes_have_their_faces() {
        let mut b = Boxes::new(SOLID, true);
        b.faces(ALL, [0.0; 3], [20.0; 3], STILL, |_| FLOOR, WHITE);
        assert_eq!((b.0.positions.len(), b.0.indices.len()), (24, 36));
        assert_eq!(b.0.positions[..2], [[-20.0, 20.0, 20.0], [20.0, 20.0, 20.0]]);
        assert_eq!(b.0.uvs[..4], [[0.0, 0.5], [0.25, 0.5], [0.0, 1.0], [0.25, 1.0]]);
    }
}
