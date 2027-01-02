//! Particle effects: clouds of textured sprites (smoke rising and swaying, gas spiralling around a centre, sparks),
//! read from particle files, some trailing a ribbon behind each particle. Positions are in the original's units (y
//! down).

use std::collections::VecDeque;

use anyhow::{Context, Result, bail, ensure};

use crate::effect_files::{PICTURES, block_number};
use crate::effects::{EffectMesh, color_multiply, cos, cross, normalized_xyz, sin, turn_about};
use crate::rng::Rng;

/// The particle files' header, and the kinds of effect ported: plain particles (sprites of the effect's size) and
/// particles drawn as sprites of their own (growing and turning).
const HEADER: usize = 16;
const PLAIN: u32 = 0;
const PARTICLES: u32 = 1;
const OWN_SPRITES: u32 = 3;
/// The Exp header's sprite kinds drawn with a picture of the file's own (its index in the place's picture list): plain
/// sprites, and sprites cut from the picture frame by frame.
const PICTURE_SPRITES: u32 = 0;
const FRAME_SPRITES: u32 = 1;
/// Frame-animated sprites: a header (where the picture block is, how many animations), animations of 20 bytes (where
/// their frames are, a colour table, flags, the frame count, the mode word) and frames of 24 bytes.
const ANIMATION: usize = 20;
const ANIMATION_FRAME: usize = 24;
/// Animation flags: the first animation's flags pick what is drawn (none: it alone; else both when 0x40, the second
/// when 0x80, else the first); the mode word's flags: several animations at once, a colour table, stopping at the end.
const ANIMATION_PAIR: u32 = 0xC0;
const ANIMATION_BOTH: u32 = 0x40;
const ANIMATION_SECOND: u32 = 0x80;
const MODE_SEVERAL: u32 = 0x1000_0000;
const MODE_COLORS: u32 = 1;
const MODE_STOP: u32 = 0x10;
/// Where the particle block starts (plain particles have no sprite header), and offsets in it.
const SPRITE_HEADER: usize = 16;
const COLOR_ANIM: usize = 72;
/// What each particle leaves behind: its type (2: a ribbon) and the ribbon's length, width and colour.
const EFFECT: usize = 48;
const AFTER_IMAGES: u16 = 1;
const WIDE_RIBBON: u16 = 3;
const RIBBON: u16 = 2;
const RIBBON_LENGTH: usize = 52;
const RIBBON_WIDTH: usize = 56;
const RIBBON_COLOR: usize = 60;
/// A ribbon's colours fade by their alpha.
const ALPHA: u32 = 0xFF00_0000;
/// The colour of a ribbon's list once reset, and the grey its particle's colour is drawn at.
const LIST_RESET: u32 = 0x8080_8080;
const LIST_GREY: u32 = 0x0080_8080;
const LIST_KEEP: u32 = 0xFF80_8080;
/// A ribbon quad between two pairs of points.
const RIBBON_FACE: [u32; 6] = [0, 1, 3, 0, 3, 2];
const EXPANSION: usize = 140;
const ROT_TYPE: usize = 156;
const STRUCT_SIZE: usize = 160;
const D_FRAME: usize = 164;
const ROT: usize = 176;
/// Particle kinds ported.
const SMOKE: u32 = 1;
const SPARK: u32 = 2;
const SPHERE_SPIRAL: u32 = 4;
/// Smoke, and a sphere's spiral, that go with the effect's place as it moves.
const SMOKE_OFFSET: u32 = 11;
const SPHERE_SPIRAL2: u32 = 12;
const SPIRAL: u32 = 0;
const SPHERE_SMOKE: u32 = 5;
const SPARK2: u32 = 7;
const NOP: u32 = 9;
const SPHERE_ATOM: u32 = 8;
const SPARK_OFFSET: u32 = 10;
/// Sphere-atom particles of type 0 leave the effect's point evenly around an upright circle; of type 1, from random
/// spots inside the sphere, random ways.
const ATOM_CIRCLE: u8 = 0;
/// Spark particles of type 0 fly out from a circle; of type 1, at random, every way from the effect's point; of type 2,
/// at random, back to it from where their flight would end (type 1 in fixed ways and type 3 are not ported).
const SPARK_CIRCLE: u8 = 0;
const SPARK_EVERY_WAY_IN: u8 = 1;
const SPARK_BACK: u8 = 2;
/// Offset sparks of this type, at random, fly out every way from the effect's point and follow it (the others are not
/// ported; no file uses them).
const SPARK_EVERY_WAY: u8 = 1;
/// A particle waiting to start (again).
const WAITING: i32 = -0xFFF_FFFF;
pub(crate) const DEGREE: f32 = 0.017_453_292;
const TURN: f32 = 6.283_185_5;
const SPRITE_COLOR: u32 = 0x8080_8080;

pub(crate) fn u32_at(d: &[u8], o: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(d.get(o..o + 4).context("particle file too short")?.try_into()?))
}

pub(crate) fn f32_at(d: &[u8], o: usize) -> Result<f32> {
    Ok(f32::from_bits(u32_at(d, o)?))
}

pub(crate) fn byte_at(d: &[u8], o: usize) -> Result<u8> {
    d.get(o).copied().context("particle file too short")
}

pub(crate) type M4 = [[f32; 4]; 4];

pub(crate) const IDENTITY: M4 =
    [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

pub(crate) fn mul(a: &M4, b: &M4) -> M4 {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|k| a[r][k] * b[k][c]).sum()))
}

/// The original applies its matrices transposed.
pub(crate) fn apply(m: &M4, v: [f32; 4]) -> [f32; 4] {
    std::array::from_fn(|i| (0..4).map(|j| m[j][i] * v[j]).sum())
}

fn apply_xyz(m: &M4, v: [f32; 3]) -> [f32; 3] {
    let r = apply(m, [v[0], v[1], v[2], 0.0]);
    [r[0], r[1], r[2]]
}

/// The rotation matrix of a quaternion.
pub(crate) fn rotation(q: [f32; 4]) -> M4 {
    let [x, y, z, w] = q;
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w), 0.0],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w), 0.0],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y), 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn length(v: [f32; 3]) -> f32 {
    v.iter().map(|x| x * x).sum::<f32>().sqrt()
}

fn plus_minus(rng: &mut Rng) -> f32 {
    let f = rng.next_f32();
    (f - 0.5) + (f - 0.5)
}

/// A random factor between 1 - r and 1.
pub(crate) fn spread(rng: &mut Rng, r: f32) -> f32 {
    rng.next_f32() * r + (1.0 - r)
}

/// Colours multiplied channel by channel (128 is 1).
fn multiply(a: u32, b: u32) -> u32 {
    (0..4).fold(0, |out, i| {
        let (x, y) = ((a >> (8 * i) & 0xFF) as f32 / 128.0, (b >> (8 * i) & 0xFF) as f32 / 128.0);
        out | (((x * y * 128.0) as i32 as u32) & 0xFF) << (8 * i)
    })
}

/// How a particle's colour and alpha change over its life.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct ColorAnim {
    kind: u32,
    colors: [u32; 3],
    alpha: u32,
    alpha_s: i32,
    alpha_e: i32,
    frame_end: i32,
    frame_h: i32,
    add: [[f32; 3]; 2],
    alpha_s_add: u32,
    alpha_e_sub: u32,
}

impl ColorAnim {
    fn parse(d: &[u8], o: usize) -> Result<Self> {
        let w = |k: usize| u32_at(d, o + 4 * k);
        let f = |k: usize| f32_at(d, o + 4 * k);
        Ok(Self {
            kind: w(0)?,
            colors: [w(1)?, w(2)?, w(3)?],
            alpha: w(4)?,
            alpha_s: w(5)? as i32,
            alpha_e: w(6)? as i32,
            frame_end: w(7)? as i32,
            frame_h: w(8)? as i32,
            add: [[f(9)?, f(11)?, f(13)?], [f(10)?, f(12)?, f(14)?]],
            alpha_s_add: w(15)?,
            alpha_e_sub: w(16)?,
        })
    }

    /// Steps per frame from the colours and the particles' life.
    fn set_table(&mut self, frame: i32) {
        for c in &mut self.colors {
            *c &= 0xFF_FFFF;
        }
        self.alpha_s_add = self.alpha << 24;
        if self.alpha_s > 0 {
            self.alpha_s_add /= self.alpha_s as u32;
        }
        self.alpha_e_sub = self.alpha << 24;
        if self.alpha_e > 0 {
            self.alpha_e_sub /= self.alpha_e as u32;
        }
        self.frame_end = frame;
        if self.kind == 1 {
            return;
        }
        self.frame_h = if self.kind == 2 { frame } else { frame >> 1 };
        let h = if self.frame_h == 0 { 1.0 } else { self.frame_h as f32 };
        let step =
            |a: u32, b: u32, i: usize| ((b >> (8 * i) & 0xFF) as f32 - (a >> (8 * i) & 0xFF) as f32) / h;
        self.add[0] = std::array::from_fn(|i| step(self.colors[0], self.colors[1], i));
        if self.kind == 2 {
            return;
        }
        self.add[1] = std::array::from_fn(|i| step(self.colors[1], self.colors[2], i));
    }

    fn at(&self, frame: i32) -> u32 {
        let end = self.frame_end;
        let alpha = if frame < end - self.alpha_e {
            if frame <= self.alpha_s {
                self.alpha_s_add.wrapping_mul(frame as u32) & 0xFF00_0000
            } else {
                self.alpha << 24
            }
        } else if end < frame {
            return 0;
        } else {
            ((end - frame) as u32).wrapping_mul(self.alpha_e_sub) & 0xFF00_0000
        };
        if self.kind == 1 {
            return self.colors[0] | alpha;
        }
        let (i, f) =
            if frame < self.frame_h { (0, frame as f32) } else { (1, (frame - self.frame_h) as f32) };
        let [r, g, b] = self.add[i].map(|a| (a * f) as i32);
        let rgb = (((b << 8) + g) << 8) + r + self.colors[i] as i32;
        rgb as u32 & 0xFF_FFFF | alpha
    }
}

/// The settings of a kind of particle.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Smoke {
        repeat: bool,
        timing: u32,
        radius: f32,
        up: f32,
        angle: f32,
        amplitude: f32,
        amplitude_s: f32,
        accele: f32,
        up_r: f32,
        amplitude_r: f32,
        /// Sphere smoke: starting anywhere inside a sphere of `radius`, each axis spread by this (else on a flat disc).
        sphere_r: Option<f32>,
    },
    /// Sparks: from a circle of `radius` (evenly, or at random spots), flying out by `spread` and up at `speed`,
    /// speeding up by `accele` percent a frame and falling by `gravity` hundredths; or (types 1 and 2) every way.
    Spark {
        kind: u8,
        /// The arc circle sparks spread over (a full turn; Spark2: its angle).
        arc: f32,
        repeat: bool,
        timing: u32,
        random: bool,
        radius: f32,
        spread: f32,
        gravity: f32,
        speed: f32,
        accele: f32,
        speed_r: f32,
    },
    /// Particles turning about the effect's point on a circle of `simulations` spots, their radius easing from
    /// `radius` (spread by `radius_r`) toward `radius_e` (spread by `radius_e_r`) over the life, rising by `up` (growing
    /// by `accele` percent a frame).
    Spiral {
        repeat: bool,
        radius: f32,
        simulations: u32,
        up: f32,
        roll: f32,
        radius_e: f32,
        accele: f32,
        radius_r: f32,
        radius_e_r: f32,
    },
    /// One sprite held at the effect's point in the first colour (set up again every frame).
    Nop,
    /// Sparks flying out every way from the effect's point (kept as an offset from it, so they follow it when it moves)
    /// at `speed`, speeding up by `accele` percent a frame and falling by `gravity` hundredths.
    SparkOffset {
        /// From a circle this wide, spread so far (else every way from the point).
        circle: Option<[f32; 2]>,
        repeat: bool,
        timing: u32,
        gravity: f32,
        speed: f32,
        accele: f32,
        speed_r: f32,
    },
    /// Particles bouncing inside a sphere around the effect's point at `speed` (growing by `accele` percent a frame);
    /// the sphere's radius goes from `radius` to `radius_e` over the life once (kept in the first particle).
    SphereAtom { kind: u8, repeat: bool, timing: u32, radius: f32, radius_e: f32, speed: f32, accele: f32 },
    SphereSpiral {
        axis_random: bool,
        repeat: bool,
        timing: u32,
        radius: f32,
        roll: f32,
        radius_e: f32,
        radius_r: f32,
        radius_e_r: f32,
    },
}

impl Kind {
    fn repeats(&self) -> bool {
        match *self {
            Self::Nop => true,
            Self::Smoke { repeat, .. }
            | Self::Spark { repeat, .. }
            | Self::SparkOffset { repeat, .. }
            | Self::SphereAtom { repeat, .. }
            | Self::Spiral { repeat, .. }
            | Self::SphereSpiral { repeat, .. } => repeat,
        }
    }
}

/// One particle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Particle {
    pos: [f32; 3],
    dir: [f32; 3],
    frame: i32,
    color: u32,
    scale: f32,
    rot: f32,
    val: [f32; 4],
}

/// The picture sprites are drawn with: a general one (by number), one of the place's own pictures (by index in its
/// list, until resolved to a file), or a picture file.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Picture {
    General(u32),
    Own(u32),
    File { bundle: String, path: String },
}

/// The index of the first picture block from `from` (16-byte blocks; none: 0).
fn picture_index(d: &[u8], from: usize) -> u32 {
    block_number(d, from, PICTURES)
}

/// A sprite to draw: position (original units), size, turn and colour.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sprite {
    pub pos: [f32; 3],
    pub size: f32,
    pub rot: f32,
    pub color: u32,
    /// Its frame of the batch's (when it has frames).
    pub frame: usize,
}

/// A frame cut from a sprite picture: its half size and how far its centre stands from the sprite's point (both per
/// unit of the sprite's size), and its corners in the picture (sixteenths of a pixel, from the top left; none: the
/// whole picture).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpriteFrame {
    pub half: [f32; 2],
    pub offset: [f32; 2],
    pub corners: Option<[[f32; 2]; 2]>,
    /// Added to the sprite's turn.
    pub turn: f32,
}

/// The frames of an animation drawn on the sprites.
#[derive(Clone, Debug, PartialEq)]
struct Animation {
    frames: Vec<SpriteFrame>,
    /// How long each frame is held (by copies of one sprite), and whether the end of the animation ends all sprites.
    waits: Vec<i32>,
    stops: bool,
    /// Each frame's colour over the sprite's own (none: as it is).
    colors: Vec<u32>,
}

impl Animation {
    /// What a sprite shows at particle age `age`: the original sets the key to the age, then steps it once.
    fn at_age(&self, age: i32) -> Shown {
        self.step(Shown { key: age as usize % self.frames.len(), ..Shown::default() })
    }

    /// The next thing shown.
    fn step(&self, s: Shown) -> Shown {
        if s.wait > 0 {
            return Shown { wait: s.wait - 1, ..s };
        }
        let last = self.frames.len() - 1;
        let (key, over) = match s.key {
            k if k < last => (k + 1, false),
            _ if self.stops => (last, true),
            _ => (0, false),
        };
        Shown { key, wait: self.waits[key], over }
    }
}

/// Where the frames of a set of sprites are: the frame, how long it is still held, and whether the set shows no more.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Shown {
    key: usize,
    wait: i32,
    over: bool,
}

/// The animations of frame-animated sprites at `at` (their data's start), and the blend mode they draw with for the
/// particles' mode.
/// One animation of frame-animated sprites as the file holds it: its frames, how long each is held, the picture each is
/// cut from (by number), its colours (when it has a table), its flags and its mode word.
#[derive(Clone, Debug, PartialEq)]
struct AnimationData {
    frames: Vec<SpriteFrame>,
    waits: Vec<i32>,
    textures: Vec<u32>,
    colors: Option<Vec<u32>>,
    attr: u32,
    flags: u32,
}

/// The animations of frame-animated sprites whose data starts at `at`.
fn read_animations(d: &[u8], at: usize) -> Result<Vec<AnimationData>> {
    let count = u32_at(d, at + 4)? as usize;
    ensure!(count > 0, "frame-animated sprites without animations");
    (0..count)
        .map(|i| {
            let o = at + 8 + ANIMATION * i;
            let [frames_at, colors_at, attr, times, flags] =
                [u32_at(d, o)?, u32_at(d, o + 4)?, u32_at(d, o + 8)?, u32_at(d, o + 12)?, u32_at(d, o + 16)?];
            ensure!(times > 0, "an animation without frames");
            let (mut frames, mut waits, mut textures) = (Vec::new(), Vec::new(), Vec::new());
            for k in 0..times as usize {
                let o = at + frames_at as usize + ANIMATION_FRAME * k;
                let h = |j: usize| -> Result<i16> {
                    Ok(i16::from_le_bytes([byte_at(d, o + 2 * j)?, byte_at(d, o + 2 * j + 1)?]))
                };
                let f = |j: usize| -> Result<f32> { h(j).map(f32::from) };
                let (sx, sy, cx, cy) = (f(0)?, f(1)?, f(2)?, f(3)?);
                frames.push(SpriteFrame {
                    half: [sx * 0.5, sy * 0.5],
                    offset: [sx * 0.5 - cx, sy * 0.5 - cy],
                    corners: Some([[f(4)?, f(5)?], [f(6)?, f(7)?]]),
                    turn: f32_at(d, o + 20)?,
                });
                textures.push(h(8)?.max(0) as u32);
                waits.push(i32::from(h(9)?));
            }
            let colors = if flags & MODE_COLORS != 0 {
                let at = at + colors_at as usize;
                Some((0..times as usize).map(|k| u32_at(d, at + 4 * k)).collect::<Result<_>>()?)
            } else {
                None
            };
            Ok(AnimationData { frames, waits, textures, colors, attr, flags })
        })
        .collect()
}

/// The animation particles' frame-animated sprites draw (by the first animation's flags), and the blend mode they draw
/// with for the particles' mode.
fn parse_animations(d: &[u8], at: usize, mode: u16) -> Result<(Vec<Animation>, u16)> {
    let anims = read_animations(d, at)?;
    let first = &anims[0];
    ensure!(
        first.flags & MODE_SEVERAL == 0,
        "frame-animated sprites of several animations at once are not ported"
    );
    let drawn: Vec<usize> = match first.attr {
        f if f & ANIMATION_PAIR == 0 => vec![0],
        f if f & ANIMATION_BOTH != 0 => vec![0, 1],
        f if f & ANIMATION_SECOND != 0 => vec![1],
        _ => vec![0],
    };
    let mut out = Vec::new();
    for i in drawn {
        let a = anims.get(i).context("frame-animated sprites missing an animation")?;
        out.push(Animation {
            frames: a.frames.clone(),
            waits: a.waits.clone(),
            stops: a.flags & MODE_STOP != 0,
            colors: a.colors.clone().unwrap_or_default(),
        });
    }
    ensure!(out.len() == 1, "frame-animated sprites drawing two animations are not ported");
    // The particles' mode replaces the animation's blend: 2 add, 3 subtract, else alpha.
    Ok((out, if matches!(mode, 2 | 3) { mode } else { 1 }))
}

/// A frame-animated picture standing at a point (an effect of its own): its animations, the place's picture its
/// pictures are counted from, the animation shown, its frame and how long that is still held, and whether it still
/// runs (an animation may stop at its end).
#[derive(Clone, Debug, PartialEq)]
pub struct FrameBillboard {
    anims: Vec<AnimationData>,
    first_picture: u32,
    number: usize,
    key: usize,
    wait: i32,
    running: bool,
    pictures: Vec<Picture>,
    /// How large it is, and what its colour is multiplied by.
    pub scale: f32,
    pub color: u32,
}

impl FrameBillboard {
    /// A frame-animated picture file; it shows animation 0.
    pub fn parse(d: &[u8]) -> Result<Self> {
        let anims = read_animations(d, 0)?;
        let tmxofs = u32_at(d, 0)? as usize;
        let mut b = Self {
            anims,
            first_picture: picture_index(d, tmxofs + 4),
            number: 0,
            key: 0,
            wait: 0,
            running: true,
            pictures: Vec::new(),
            scale: 1.0,
            color: SPRITE_COLOR,
        };
        b.set_number(0)?;
        Ok(b)
    }

    /// Show animation `n` from its start (only single animations are ported).
    pub fn set_number(&mut self, n: usize) -> Result<()> {
        let a = self.anims.get(n).context("no such animation")?;
        ensure!(
            a.flags & MODE_SEVERAL == 0 && a.attr & ANIMATION_PAIR == 0,
            "frame-animated pictures of several animations are not ported"
        );
        (self.number, self.key, self.wait, self.running) = (n, 0, a.waits[0], true);
        Ok(())
    }

    pub fn number(&self) -> usize {
        self.number
    }

    /// How many pictures of the place's list it reaches to.
    pub fn picture_count(&self) -> u32 {
        let last = self.anims.iter().flat_map(|a| &a.textures).max().copied().unwrap_or(0);
        self.first_picture + last + 1
    }

    /// The place's picture list, resolved to files (a frame's picture is its number after the file's first; past the
    /// list's end, the list's first).
    pub fn set_pictures(&mut self, pictures: Vec<Picture>) {
        self.pictures = pictures;
    }

    /// One tick: the frame steps on (each held for its wait), then the picture is drawn at `pos`.
    pub fn draw(&mut self, pos: [f32; 3]) -> Option<SpriteBatch> {
        if !self.running {
            return None;
        }
        let a = &self.anims[self.number];
        let times = a.frames.len();
        if self.wait > 0 {
            self.wait -= 1;
        } else {
            self.key += 1;
            if self.key >= times {
                if a.flags & MODE_STOP != 0 {
                    self.running = false;
                    self.key = times - 1;
                } else {
                    self.key = 0;
                }
            }
            self.wait = a.waits[self.key];
        }
        let color = a.colors.as_ref().map_or(SPRITE_COLOR, |c| c[self.key]);
        let mode = if a.flags & 2 != 0 {
            2
        } else if a.flags & 4 != 0 {
            3
        } else {
            1
        };
        let index = (a.textures[self.key] + self.first_picture) as usize;
        let picture =
            self.pictures.get(index).or(self.pictures.first()).cloned().unwrap_or(Picture::Own(index as u32));
        Some(SpriteBatch {
            picture,
            mode,
            sprites: vec![Sprite {
                pos,
                size: self.scale,
                rot: 0.0,
                color: color_multiply(self.color, color),
                frame: 0,
            }],
            frames: vec![a.frames[self.key]],
            plane: None,
        })
    }
}

/// The sprites of one effect this tick: the general sprite picture they use, their blend mode (1 alpha, 2 add, 3
/// subtract) and the sprites.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpriteBatch {
    pub picture: Picture,
    pub mode: u16,
    pub sprites: Vec<Sprite>,
    /// Frames cut from the picture (none: the whole picture).
    pub frames: Vec<SpriteFrame>,
    /// The rows of the plane they lie on (none: they face the camera).
    pub plane: Option<[[f32; 3]; 3]>,
}

/// The ribbon one particle leaves: its points, as pairs either side of where it was (newest first), their colours,
/// how many there are, and the list's colour (the particle's alpha over grey).
#[derive(Clone, Debug, Default, PartialEq)]
struct RibbonList {
    points: Vec<[f32; 3]>,
    colors: Vec<u32>,
    count: usize,
    color: u32,
}

/// Ribbons behind the particles: width, blend mode, and each particle's list.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Ribbons {
    /// Points across: the edges, or an edge, the middle and the other edge.
    across: usize,
    width: f32,
    mode: u16,
    lists: Vec<RibbonList>,
}

/// A strip of point pairs (a ribbon or a polygon ring) as a mesh: quads between pairs, each point's colour (rgb a
/// 255th, alpha a 128th) times the list's colour (128 is one; its alpha times `alpha_ratio` when that is not 0);
/// nothing when it has no quad or the list's colour has no alpha.
pub(crate) fn strip_mesh(
    points: &[[f32; 3]],
    colors: &[u32],
    color: u32,
    mode: u16,
    alpha_ratio: f32,
) -> Option<EffectMesh> {
    let faces = points.len().saturating_sub(2) / 2;
    if points.is_empty() || color < 0x100_0000 || faces == 0 {
        return None;
    }
    let mut blend = to_float(color);
    if alpha_ratio != 0.0 {
        blend[3] *= alpha_ratio;
    }
    let colors = colors[..points.len()].iter().map(|&c| vertex_color(c, blend)).collect();
    let indices = (0..faces as u32).flat_map(|f| RIBBON_FACE.map(|i| i + 2 * f)).collect();
    Some(EffectMesh { material: mode, positions: points.to_vec(), colors, indices, ..EffectMesh::default() })
}

/// A point's colour: its red, green and blue a 255th, its alpha a 128th, times `blend`.
pub(crate) fn vertex_color(c: u32, blend: [f32; 4]) -> [f32; 4] {
    let rgb = |i: usize| (c >> (8 * i) & 0xFF) as f32 * 0.003_921_569 * blend[i];
    [rgb(0), rgb(1), rgb(2), ((c >> 24) as f32 * 0.007_812_5 * blend[3]).min(1.0)]
}

/// Colour bytes as fractions (128 is one).
pub(crate) fn to_float(c: u32) -> [f32; 4] {
    std::array::from_fn(|i| (c >> (8 * i) & 0xFF) as f32 * 0.007_812_5)
}

/// Fractions back to bytes (128 is one; cut down to a byte).
pub(crate) fn to_bytes(v: [f32; 4]) -> u32 {
    (0..4).fold(0, |out, i| out | (((v[i] * 128.0) as i32 as u32) & 0xFF) << (8 * i))
}

/// The colours of `pairs` pairs of points from `color`, its alpha fading to nothing along them.
fn fade(colors: &mut [u32], color: u32, pairs: usize) {
    let step = to_float(color & ALPHA).map(|v| v * (1.0 / pairs as f32));
    let mut c = to_float(color);
    for k in 0..pairs {
        let b = to_bytes(c);
        colors[2 * k] = b;
        colors[2 * k + 1] = b;
        c = std::array::from_fn(|i| c[i] - step[i]);
    }
}

/// A particle's last offsets from the effect's place, oldest first: its ribbon is laid out from them anew each tick.
type Trail = VecDeque<[f32; 3]>;

impl Ribbons {
    /// `colors`: of the middle and of the edges, when the ribbon has a middle.
    pub(crate) fn new(
        number: usize,
        length: u16,
        width: f32,
        colors: [u32; 2],
        middle: bool,
        mode: u16,
    ) -> Self {
        let across = if middle { 3 } else { 2 };
        let rows = usize::from(length) + 1;
        let mut list = RibbonList {
            points: vec![[0.0; 3]; rows * across],
            colors: vec![0; rows * across],
            count: 0,
            color: LIST_RESET,
        };
        fade_rows(&mut list.colors, across, colors, rows);
        Self { across, width, mode, lists: vec![list; number] }
    }

    pub(crate) fn reset(&mut self, n: usize) {
        let l = &mut self.lists[n];
        (l.count, l.color) = (0, LIST_RESET);
    }

    /// Particle `n` moved from `old` to `new` in colour `abgr`, seen along `look`: points either side of `old` (and there),
    /// across its motion and the view.
    pub(crate) fn set(&mut self, n: usize, (old, new): ([f32; 3], [f32; 3]), abgr: u32, look: [f32; 3]) {
        let way: [f32; 3] = std::array::from_fn(|i| new[i] - old[i]);
        let off = normalized_xyz(cross(way, look)).map(|v| v * self.width);
        let (l, across) = (&mut self.lists[n], self.across);
        let points = l.points.len();
        l.points.copy_within(0..points - across, across);
        if l.count < points {
            l.count += across;
        }
        l.points[across - 2] = old;
        l.points[0] = std::array::from_fn(|i| old[i] + off[i]);
        l.points[across - 1] = std::array::from_fn(|i| old[i] - off[i]);
        let rows = l.count / across;
        if rows >= 2 {
            let colors = [l.colors[across - 2], l.colors[0]];
            fade_rows(&mut l.colors, across, colors, rows);
        }
        l.color = abgr & LIST_KEEP | LIST_GREY;
    }

    /// Lay out particle `n`'s ribbon along its trail around `base`.
    fn follow(&mut self, n: usize, trail: &Trail, base: [f32; 3], abgr: u32, look: [f32; 3]) {
        self.lists[n].count = 0;
        let at = |p: &[f32; 3]| -> [f32; 3] { std::array::from_fn(|i| p[i] + base[i]) };
        for (old, new) in trail.iter().zip(trail.iter().skip(1)) {
            self.set(n, (at(old), at(new)), abgr, look);
        }
        self.lists[n].color = abgr & LIST_KEEP | LIST_GREY;
    }

    /// The ribbons as meshes.
    pub(crate) fn draw(&self, out: &mut Vec<EffectMesh>) {
        for l in &self.lists {
            let count = l.count.min(l.points.len());
            if self.across == 2 {
                out.extend(strip_mesh(&l.points[..count], &l.colors, l.color, self.mode, 0.0));
                continue;
            }
            // Either half.
            for side in 0..2 {
                let half = |k: usize| k % 3 == side || k % 3 == side + 1;
                let points: Vec<_> = (0..count).filter(|&k| half(k)).map(|k| l.points[k]).collect();
                let colors: Vec<_> = (0..count).filter(|&k| half(k)).map(|k| l.colors[k]).collect();
                out.extend(strip_mesh(&points, &colors, l.color, self.mode, 0.0));
            }
        }
    }
}

/// The colours of `rows` rows of a ribbon, fading along it: `[middle, edge]` (only the edge's without a middle).
fn fade_rows(colors: &mut [u32], across: usize, [middle, edge]: [u32; 2], rows: usize) {
    if across == 2 {
        return fade(colors, edge, rows);
    }
    let mut line = vec![0; rows * 2];
    fade(&mut line, edge, rows);
    let edges: Vec<u32> = line.iter().step_by(2).copied().collect();
    fade(&mut line, middle, rows);
    for (k, row) in colors.chunks_exact_mut(3).take(rows).enumerate() {
        row.copy_from_slice(&[edges[k], line[2 * k], edges[k]]);
    }
}

/// Copies a particle leaves of its sprite where it was: the places (newest first), its colour and size.
#[derive(Clone, Debug, Default, PartialEq)]
struct AfterImages {
    places: VecDeque<[f32; 3]>,
    color: u32,
    size: f32,
}

/// A particle effect.
#[derive(Clone, Debug, PartialEq)]
pub struct ParticleEffect {
    /// The copies each particle leaves, at most so many, and the turn and frame of the last sprite drawn, which they share.
    images: Vec<AfterImages>,
    images_most: usize,
    drawn: (f32, Shown),
    kind: Kind,
    /// Its particles go with its place as that moves; where that was last.
    follows: bool,
    was: Option<[f32; 3]>,
    /// The trails of ribbons that go along, and how long they get.
    trails: Vec<Trail>,
    trail_length: usize,
    /// Sprites of the effect's size, not growing or turning.
    plain: bool,
    ribbons: Option<Ribbons>,
    pos: [f32; 3],
    scale: [f32; 2],
    frame: i32,
    picture: Picture,
    mode: u16,
    animation: Option<Box<Animation>>,
    color: ColorAnim,
    scl: f32,
    rot_s: f32,
    scl_r: f32,
    rot_r: f32,
    alternate: bool,
    warm_up: u32,
    file_rot: M4,
    rot: M4,
    abgr: u32,
    running: bool,
    particles: Vec<Particle>,
}

impl Default for Picture {
    fn default() -> Self {
        Self::General(0)
    }
}

/// What the sprite of a particle of age `age` shows, after a set that showed `before` (one that is over stays so).
fn anim_at(a: Option<&Animation>, age: i32, before: Shown) -> Shown {
    match a {
        Some(a) if !before.over => a.at_age(age),
        _ => before,
    }
}

impl ParticleEffect {
    /// A particle file (its own bytes).
    pub fn parse(d: &[u8]) -> Result<Self> {
        let (major, minor) = (u32_at(d, 0)?, u32_at(d, 4)?);
        ensure!(matches!(major, PLAIN | PARTICLES), "particle files of major kind {major} are not ported");
        let plain = major == PLAIN;
        // Exp files: sprites of the general pictures (kind 3, no data) or with a picture of their own (its data first).
        let (b, own) = if plain {
            (HEADER, None)
        } else {
            let (kind, size) = (u32_at(d, HEADER)?, u32_at(d, HEADER + 4)? as usize);
            let at = HEADER + SPRITE_HEADER;
            match (kind, size) {
                (OWN_SPRITES, 0) => (at, None),
                (PICTURE_SPRITES | FRAME_SPRITES, _) => (at + size, Some(picture_index(d, at))),
                _ => bail!("particle effects of kind {kind} (size {size}) are not ported"),
            }
        };
        let number = u32_at(d, b + 32)? as usize;
        let frame = u32_at(d, b + 36)? as i32;
        let mut color = ColorAnim::parse(d, b + COLOR_ANIM)?;
        ensure!(
            matches!(color.kind, 1..=3),
            "particle colour animations of kind {} are not ported",
            color.kind
        );
        color.set_table(frame);
        let s = b + u32_at(d, b + STRUCT_SIZE)? as usize;
        let f = |k: usize| f32_at(d, s + 8 + 4 * k);
        let kind = match minor {
            SMOKE | SMOKE_OFFSET => Kind::Smoke {
                repeat: byte_at(d, s)? != 0,
                timing: u32_at(d, s + 4)?,
                radius: f(0)?,
                up: f(1)?,
                angle: f(2)?,
                amplitude: f(3)?,
                amplitude_s: f(4)?,
                accele: f(5)?,
                up_r: f(6)?,
                amplitude_r: f(7)?,
                sphere_r: None,
            },
            SPHERE_SMOKE => Kind::Smoke {
                repeat: byte_at(d, s)? != 0,
                timing: u32_at(d, s + 4)?,
                radius: f(0)?,
                up: f(1)?,
                angle: f(2)?,
                amplitude: f(3)?,
                amplitude_s: f(4)?,
                accele: f(5)?,
                up_r: f(6)?,
                amplitude_r: f(7)?,
                sphere_r: Some(f(8)?),
            },
            SPARK => {
                let (kind, random) = (byte_at(d, s)?, byte_at(d, s + 8)? != 0);
                ensure!(
                    kind == SPARK_CIRCLE || (matches!(kind, SPARK_EVERY_WAY_IN | SPARK_BACK) && random),
                    "spark particles of type {kind} (random {random}) are not ported"
                );
                Kind::Spark {
                    kind,
                    arc: TURN,
                    repeat: byte_at(d, s + 1)? != 0,
                    timing: u32_at(d, s + 4)?,
                    random,
                    radius: f32_at(d, s + 12)?,
                    spread: f32_at(d, s + 16)?,
                    gravity: f32_at(d, s + 20)?,
                    speed: f32_at(d, s + 24)?,
                    accele: f32_at(d, s + 28)?,
                    speed_r: f32_at(d, s + 32)?,
                }
            }
            SPARK_OFFSET => {
                let (kind, random) = (byte_at(d, s)?, byte_at(d, s + 8)? != 0);
                ensure!(
                    matches!(kind, SPARK_EVERY_WAY | SPARK_CIRCLE) && random,
                    "offset spark particles of type {kind} (random {random}) are not ported"
                );
                Kind::SparkOffset {
                    circle: (kind == SPARK_CIRCLE).then_some([f32_at(d, s + 12)?, f32_at(d, s + 16)?]),
                    repeat: byte_at(d, s + 1)? != 0,
                    timing: u32_at(d, s + 4)?,
                    gravity: f32_at(d, s + 20)?,
                    speed: f32_at(d, s + 24)?,
                    accele: f32_at(d, s + 28)?,
                    speed_r: f32_at(d, s + 32)?,
                }
            }
            SPARK2 => {
                // Only type 0 sets its sparks up (along an arc); the angle is in degrees outside battles.
                let kind = byte_at(d, s)?;
                ensure!(kind == SPARK_CIRCLE, "spark2 particles of type {kind} are not ported");
                Kind::Spark {
                    kind,
                    arc: f32_at(d, s + 36)? * DEGREE,
                    repeat: byte_at(d, s + 1)? != 0,
                    timing: u32_at(d, s + 4)?,
                    random: false,
                    radius: f32_at(d, s + 12)?,
                    spread: f32_at(d, s + 16)?,
                    gravity: f32_at(d, s + 20)?,
                    speed: f32_at(d, s + 24)?,
                    accele: f32_at(d, s + 28)?,
                    speed_r: f32_at(d, s + 32)?,
                }
            }
            SPIRAL => Kind::Spiral {
                repeat: byte_at(d, s + 1)? != 0,
                radius: f32_at(d, s + 8)?,
                simulations: u32_at(d, s + 12)?.max(1),
                up: f32_at(d, s + 16)?,
                roll: f32_at(d, s + 20)?,
                radius_e: f32_at(d, s + 24)?,
                accele: f32_at(d, s + 28)?,
                radius_r: f32_at(d, s + 32)?,
                radius_e_r: f32_at(d, s + 36)?,
            },
            NOP => Kind::Nop,
            SPHERE_ATOM => Kind::SphereAtom {
                kind: byte_at(d, s)?,
                repeat: byte_at(d, s + 1)? != 0,
                timing: u32_at(d, s + 4)?,
                radius: f(0)?,
                radius_e: f(1)?,
                speed: f(2)?,
                accele: f(3)?,
            },
            SPHERE_SPIRAL | SPHERE_SPIRAL2 => Kind::SphereSpiral {
                axis_random: byte_at(d, s)? == 1,
                repeat: byte_at(d, s + 1)? != 0,
                timing: u32_at(d, s + 4)?,
                radius: f(0)?,
                roll: f(1)?,
                radius_e: f(2)?,
                radius_r: f(3)?,
                radius_e_r: f(4)?,
            },
            k => bail!("particles of kind {k} are not ported"),
        };
        let effect = u16::from_le_bytes([byte_at(d, b + EFFECT)?, byte_at(d, b + EFFECT + 1)?]);
        let ribbons = match effect {
            0 | AFTER_IMAGES => None,
            RIBBON | WIDE_RIBBON => {
                let length =
                    u16::from_le_bytes([byte_at(d, b + RIBBON_LENGTH)?, byte_at(d, b + RIBBON_LENGTH + 1)?]);
                let mode = u16::from_le_bytes([byte_at(d, b + 44)?, byte_at(d, b + 45)?]);
                let (width, color) = (f32_at(d, b + RIBBON_WIDTH)?, u32_at(d, b + RIBBON_COLOR)?);
                let middle = effect == WIDE_RIBBON;
                let edge = if middle { u32_at(d, b + RIBBON_COLOR + 4)? } else { color };
                Some(Ribbons::new(number, length, width, [color, edge], middle, mode))
            }
            t => bail!("particle effects of type {t} are not ported"),
        };
        let trail_length = usize::from(byte_at(d, b + RIBBON_LENGTH)?)
            | usize::from(byte_at(d, b + RIBBON_LENGTH + 1)?) << 8;
        let images = if effect == AFTER_IMAGES { vec![AfterImages::default(); number] } else { Vec::new() };
        let trails = if minor == SPHERE_SPIRAL2 && (ribbons.is_some() || effect == AFTER_IMAGES) {
            vec![Trail::new(); number]
        } else {
            Vec::new()
        };
        let scale = [f32_at(d, b + 16)?, f32_at(d, b + 20)?];
        ensure!(!plain || scale[0] == scale[1], "plain particles of unequal sides are not ported");
        let mode = u16::from_le_bytes([byte_at(d, b + 44)?, byte_at(d, b + 45)?]);
        let (animation, mode) = if !plain && u32_at(d, HEADER)? == FRAME_SPRITES {
            let (mut a, mode) = parse_animations(d, HEADER + SPRITE_HEADER, mode)?;
            (a.pop().map(Box::new), mode)
        } else {
            (None, mode)
        };
        // A Nop effect grows nothing (its expansion is set to its size) and shows only its first particle.
        let nop = kind == Kind::Nop;
        // A sphere atom keeps its sphere's radius in the first particle (every particle starts with it).
        let sphere_radius = if let Kind::SphereAtom { radius, .. } = kind { radius } else { 0.0 };
        let mut file_rot = IDENTITY;
        for (r, row) in file_rot.iter_mut().enumerate() {
            for (c, v) in row.iter_mut().enumerate() {
                *v = f32_at(d, b + ROT + 4 * (4 * r + c))?;
            }
        }
        Ok(Self {
            kind,
            follows: minor == SMOKE_OFFSET,
            was: None,
            trails,
            trail_length,
            plain,
            ribbons,
            images,
            images_most: trail_length,
            drawn: (0.0, Shown::default()),
            pos: [f32_at(d, b)?, f32_at(d, b + 4)?, f32_at(d, b + 8)?],
            scale,
            frame,
            picture: own.map_or(Picture::General(u32_at(d, b + 40)?), Picture::Own),
            mode,
            animation,
            color,
            scl: if nop { scale[0] } else { f32_at(d, b + EXPANSION)? },
            rot_s: f32_at(d, b + EXPANSION + 4)?,
            scl_r: f32_at(d, b + EXPANSION + 8)?,
            rot_r: f32_at(d, b + EXPANSION + 12)?,
            alternate: byte_at(d, b + ROT_TYPE)? != 0,
            warm_up: u32_at(d, b + D_FRAME)?,
            rot: file_rot,
            file_rot,
            abgr: SPRITE_COLOR,
            running: true,
            particles: (0..number)
                .map(|n| Particle {
                    // A Nop effect's other particles are never shown.
                    frame: if nop && n > 0 { i32::MIN } else { WAITING },
                    val: [0.0, sphere_radius, 0.0, 0.0],
                    ..Default::default()
                })
                .collect(),
        })
    }

    /// A Nop effect's frame: its one sprite is set up again whenever its age is 0 (from the second frame on, every
    /// frame), stands at the effect's point and stays alive (the life follows its age).
    fn step_nop(&mut self, rng: &mut Rng) {
        let (pos, scale, scl_r, rot_r, abgr) = (self.pos, self.scale[0], self.scl_r, self.rot_r, self.abgr);
        let color = self.color.alpha << 24 | self.color.colors[0];
        let Some(p) = self.particles.first_mut() else { return };
        if p.frame == WAITING || p.frame == 0 {
            p.frame = -1;
            p.scale = spread(rng, scl_r) * scale;
            p.rot = if rot_r != 0.0 { spread(rng, rot_r) * TURN } else { 0.0 };
        }
        p.pos = pos;
        let age = p.frame;
        p.frame = age + 1;
        self.frame = age + 2;
        let (c, e) = (to_float(color), to_float(abgr));
        p.color = to_bytes(std::array::from_fn(|i| c[i] * e[i]));
    }

    /// Whether it still goes on.
    pub fn lasts(&self) -> bool {
        self.running
    }

    /// Its particles don't start over any more.
    pub fn end_loop(&mut self) {
        match &mut self.kind {
            Kind::Smoke { repeat, .. }
            | Kind::Spark { repeat, .. }
            | Kind::SparkOffset { repeat, .. }
            | Kind::Spiral { repeat, .. }
            | Kind::SphereAtom { repeat, .. }
            | Kind::SphereSpiral { repeat, .. } => *repeat = false,
            Kind::Nop => {}
        }
    }

    /// The index of the place's picture the sprites use, while not yet resolved to a file.
    pub fn own_picture(&self) -> Option<u32> {
        if let Picture::Own(i) = self.picture { Some(i) } else { None }
    }

    pub fn set_picture(&mut self, picture: Picture) {
        self.picture = picture;
    }

    /// Make the effect `s` times as large: its sprites, how they grow, and the lengths of its kind.
    pub fn scale_by(&mut self, s: f32) {
        self.scale = self.scale.map(|v| v * s);
        self.scl *= s;
        let by = |list: &mut [&mut f32]| list.iter_mut().for_each(|v| **v *= s);
        match &mut self.kind {
            Kind::Smoke { radius, up, amplitude, .. } => by(&mut [radius, up, amplitude]),
            Kind::Spark { radius, gravity, speed, .. } => by(&mut [radius, gravity, speed]),
            Kind::SparkOffset { circle, gravity, speed, .. } => {
                by(&mut [gravity, speed]);
                if let Some([radius, _]) = circle {
                    *radius *= s;
                }
            }
            Kind::Spiral { radius, up, radius_e, .. } => by(&mut [radius, up, radius_e]),
            Kind::SphereSpiral { radius, radius_e, .. } => by(&mut [radius, radius_e]),
            Kind::SphereAtom { radius, radius_e, speed, .. } => by(&mut [radius, radius_e, speed]),
            Kind::Nop => {}
        }
    }

    /// The colour (and alpha) everything is multiplied by.
    pub fn set_color(&mut self, abgr: u32) {
        self.abgr = abgr;
    }

    /// Where the effect stands: position and rotation (a quaternion, as the original stores it).
    pub fn place(&mut self, pos: [f32; 3], rot: [f32; 4]) {
        self.pos = pos;
        self.rot = mul(&self.file_rot, &rotation(rot));
    }

    /// Where the effect stands, turned as it is.
    pub fn put(&mut self, pos: [f32; 3]) {
        self.pos = pos;
    }

    fn start(&mut self, n: usize, rng: &mut Rng, order: &mut Rng) {
        let (base, rot) = (self.pos, self.rot);
        let (scale, scl_r, rot_r, life) = (self.scale[0], self.scl_r, self.rot_r, self.frame);
        let count = self.particles.len();
        let p = &mut self.particles[n];
        match self.kind {
            Kind::Smoke { radius, up, amplitude, up_r, amplitude_r, timing, sphere_r, .. } => {
                let at = if let Some(sr) = sphere_r {
                    let v = normalized_xyz(std::array::from_fn(|_| plus_minus(rng)));
                    let at: [f32; 3] = std::array::from_fn(|i| spread(rng, sr) * radius * v[i]);
                    apply(&rot, [at[0], at[1], at[2], 0.0])
                } else {
                    let r = plus_minus(rng) * radius;
                    let x = plus_minus(rng);
                    let z = plus_minus(rng);
                    let v = normalized_xyz([x, 0.0, z]);
                    apply(&rot, [v[0] * r, 0.0, v[2] * r, 0.0])
                };
                p.pos = std::array::from_fn(|i| at[i] + base[i]);
                let x = plus_minus(rng);
                let z = plus_minus(rng);
                p.dir = normalized_xyz([x, 0.0, z]);
                let a = amplitude * spread(rng, amplitude_r);
                p.val = [a, 0.0, 0.0, up * spread(rng, up_r)];
                p.color = 0;
                // Sphere smoke waits one frame longer.
                let wait = (order.next_u32() % (timing + 1)) as i32;
                p.frame = if sphere_r.is_some() { -1 - wait } else { -wait };
            }
            Kind::Spark { kind: SPARK_EVERY_WAY_IN, gravity, speed, speed_r, timing, .. } => {
                // From the effect's point, a random way with its height turned over (not turned with the effect).
                p.pos = base;
                let x = plus_minus(rng);
                let y = -plus_minus(rng);
                let z = plus_minus(rng);
                let k = speed * spread(rng, speed_r);
                p.dir = normalized_xyz([x, y, z]).map(|v| v * k);
                p.val[2] = gravity / 100.0;
                p.frame = -((order.next_u32() % (timing + 1)) as i32);
                p.color = 0;
            }
            Kind::Spark { kind: SPARK_BACK, gravity, speed, speed_r, accele, timing, .. } => {
                // Where a random flight would end after the life, flying back the other way (unturned: the original
                // also resets the effect's turn here, which these sparks never use).
                let (fall, k) = (gravity / 100.0, accele / 100.0 + 1.0);
                let v = normalized_xyz(std::array::from_fn(|_| plus_minus(rng)));
                let speed = speed * spread(rng, speed_r);
                let mut step = v.map(|c| c * speed);
                p.dir = step.map(|c| -c);
                let mut at = base;
                for _ in 0..life.max(1) {
                    (0..3).for_each(|i| at[i] += step[i]);
                    step = step.map(|c| c * k);
                    step[1] += fall;
                }
                p.pos = at;
                p.val[2] = -fall;
                p.frame = -((order.next_u32() % (timing + 1)) as i32);
                p.color = 0;
            }
            Kind::Spark { random, arc, radius, spread: out, gravity, speed, speed_r, timing, .. } => {
                let fall = gravity / 100.0;
                let (at, dir, fall) = if random {
                    let x = plus_minus(rng);
                    let z = plus_minus(rng);
                    let v = normalized_xyz([x, 0.0, z]);
                    let at = [v[0] * radius, 0.0, v[2] * radius];
                    let x = plus_minus(order) * out;
                    let z = plus_minus(order) * out;
                    let v = normalized_xyz([x, -(1.0 - out), z]);
                    let k = speed * spread(rng, speed_r);
                    (at, v.map(|c| c * k), spread(rng, 0.5) * fall)
                } else {
                    let a = arc / count as f32 * n as f32;
                    let (c, s) = (cos(a), sin(a));
                    let dir = [c * out * speed, (1.0 - out) * -speed, s * out * speed];
                    ([c * radius, 0.0, s * radius], dir, fall)
                };
                let at = apply(&rot, [at[0], at[1], at[2], 0.0]);
                p.pos = std::array::from_fn(|i| at[i] + base[i]);
                p.dir = dir;
                p.val[2] = fall;
                p.frame = -((order.next_u32() % (timing + 1)) as i32);
                p.color = 0;
            }
            Kind::SparkOffset { circle: Some([radius, out]), gravity, speed, speed_r, timing, .. } => {
                // As a circle spark, but the offset from the effect's point is kept apart.
                let x = plus_minus(rng);
                let z = plus_minus(rng);
                let v = normalized_xyz([x, 0.0, z]);
                let at = apply(&rot, [v[0] * radius, 0.0, v[2] * radius, 0.0]);
                p.pos = base;
                let x = plus_minus(order) * out;
                let z = plus_minus(order) * out;
                let k = speed * spread(rng, speed_r);
                p.dir = normalized_xyz([x, -(1.0 - out), z]).map(|v| v * k);
                p.val = [at[0], at[1], at[2], spread(rng, 0.5) * (gravity / 100.0)];
                p.frame = -((order.next_u32() % (timing + 1)) as i32);
                p.color = 0;
            }
            Kind::SparkOffset { gravity, speed, speed_r, timing, .. } => {
                // The offset starts at the effect's point; the way is random, its height turned over.
                p.val = [0.0, 0.0, 0.0, gravity / 100.0];
                p.pos = base;
                let x = plus_minus(rng);
                let y = -plus_minus(rng);
                let z = plus_minus(rng);
                let k = speed * spread(rng, speed_r);
                p.dir = normalized_xyz([x, y, z]).map(|v| v * k);
                p.frame = -((order.next_u32() % (timing + 1)) as i32);
                p.color = 0;
            }
            Kind::Spiral { radius, simulations, up, radius_e, radius_r, radius_e_r, .. } => {
                // No wait: it starts at once, at its spot on the circle.
                p.frame = 0;
                p.color = 0;
                let k = n as u32 % simulations;
                let a = if k == 0 { 0.0 } else { TURN / simulations as f32 * k as f32 };
                let r = spread(rng, radius_r) * radius;
                p.dir = [spread(rng, radius_e_r) * radius_e, 0.0, 0.0];
                p.val = [a, r, up, 0.0];
                let at = apply(&rot, [cos(a) * radius, 0.0, sin(a) * radius, 0.0]);
                p.pos = std::array::from_fn(|i| at[i] + base[i]);
            }
            Kind::Nop => {}
            Kind::SphereAtom { kind, radius, speed, timing, .. } => {
                if kind == ATOM_CIRCLE {
                    p.pos = base;
                    let a = TURN / count as f32 * n as f32;
                    p.dir = normalized_xyz([cos(a), sin(a), 0.0]);
                } else {
                    let v = normalized_xyz(std::array::from_fn(|_| plus_minus(rng)));
                    let at: [f32; 3] = std::array::from_fn(|i| rng.next_f32() * radius * v[i]);
                    let at = apply(&rot, [at[0], at[1], at[2], 0.0]);
                    p.pos = std::array::from_fn(|i| at[i] + base[i]);
                    p.dir = normalized_xyz(std::array::from_fn(|_| plus_minus(rng)));
                }
                p.frame = -((order.next_u32() % (timing + 1)) as i32);
                p.val[0] = speed;
                p.color = 0;
            }
            Kind::SphereSpiral { axis_random, radius, radius_r, radius_e, radius_e_r, timing, .. } => {
                p.color = 0;
                p.frame = -((order.next_u32() % (timing + 1)) as i32);
                let v = normalized_xyz(std::array::from_fn(|_| plus_minus(rng)));
                let dir: [f32; 3] = std::array::from_fn(|i| spread(rng, radius_r) * radius * v[i]);
                let len = length(dir);
                p.dir = apply_xyz(&rot, dir);
                p.pos = std::array::from_fn(|i| base[i] + p.dir[i]);
                let axis = if axis_random {
                    normalized_xyz(std::array::from_fn(|_| plus_minus(rng)))
                } else {
                    [0.0, -1.0, 0.0]
                };
                let w = (spread(rng, radius_e_r) * radius_e - len) / life as f32;
                p.val = [axis[0], axis[1], axis[2], w];
            }
        }
        p.scale = spread(rng, scl_r) * scale;
        p.rot = if rot_r != 0.0 { spread(rng, rot_r) * TURN } else { 0.0 };
        if let Some(r) = &mut self.ribbons {
            r.reset(n);
        }
        if let Some(t) = self.trails.get_mut(n) {
            t.clear();
        }
        if let Some(l) = self.images.get_mut(n) {
            l.places.clear();
        }
    }

    /// One frame of the particles' own motion. A particle past its life starts again if the effect repeats, else stays
    /// done; the effect stops on a frame that finds every particle done.
    fn step(&mut self, rng: &mut Rng, order: &mut Rng, look: [f32; 3]) {
        if self.kind == Kind::Nop {
            self.step_nop(rng);
            return;
        }
        let (life, repeat) = (self.frame, self.kind.repeats());
        // A sphere atom's radius moves toward its end, by an even step a frame, stopping there.
        if let Kind::SphereAtom { radius, radius_e, .. } = self.kind
            && let Some(first) = self.particles.first_mut()
        {
            let (step, now) = ((radius_e - radius) / life as f32, first.val[1]);
            if step >= 0.0 && now < radius_e {
                first.val[1] = (now + step).min(radius_e);
            } else if step < 0.0 && now > radius_e {
                first.val[1] = (now + step).max(radius_e);
            }
        }
        let atom_radius = self.particles.first().map_or(0.0, |p| p.val[1]);
        // Smoke that goes along is carried by the way its place went.
        let was =
            self.was.replace(self.pos).filter(|_| self.follows && matches!(self.kind, Kind::Smoke { .. }));
        let carried: [f32; 3] = was.map_or([0.0; 3], |w| std::array::from_fn(|i| self.pos[i] - w[i]));
        let mut done = 0;
        for n in 0..self.particles.len() {
            let starts = self.particles[n].frame == WAITING;
            if starts {
                self.start(n, rng, order);
            }
            let (rot, base, abgr, color) = (self.rot, self.pos, self.abgr, self.color);
            let p = &mut self.particles[n];
            let old = p.pos;
            if p.frame >= 0 {
                p.color = multiply(color.at(p.frame), abgr);
                match self.kind {
                    Kind::Smoke { angle, amplitude_s, accele, .. } => {
                        p.val[0] += amplitude_s;
                        p.val[1] += angle * DEGREE;
                        let up = p.val[3];
                        let s = sin(p.val[1]);
                        let d = p.val[0] * (s - p.val[2]);
                        p.val[2] = s;
                        let m = apply(&rot, [p.dir[0] * d, up, p.dir[2] * d, 0.0]);
                        (0..3).for_each(|i| p.pos[i] += m[i]);
                        p.val[3] = (accele / 100.0 + 1.0) * up;
                    }
                    Kind::Spark { kind, accele, .. } => {
                        let k = accele / 100.0 + 1.0;
                        p.dir = p.dir.map(|v| v * k);
                        p.dir[1] += p.val[2];
                        // Only circle sparks fly turned with the effect.
                        let rot = if kind == SPARK_CIRCLE { rot } else { IDENTITY };
                        let m = apply(&rot, [p.dir[0], p.dir[1], p.dir[2], 0.0]);
                        (0..3).for_each(|i| p.pos[i] += m[i]);
                    }
                    Kind::SparkOffset { circle, accele, .. } => {
                        let k = accele / 100.0 + 1.0;
                        p.dir = p.dir.map(|v| v * k);
                        p.dir[1] += p.val[3];
                        // Those from a circle fly turned with the effect.
                        let rot = if circle.is_some() { rot } else { IDENTITY };
                        let m = apply(&rot, [p.dir[0], p.dir[1], p.dir[2], 0.0]);
                        (0..3).for_each(|i| p.val[i] += m[i]);
                        p.pos = std::array::from_fn(|i| base[i] + p.val[i]);
                    }
                    Kind::Spiral { radius, roll, accele, .. } => {
                        p.val[0] += roll * DEGREE;
                        p.val[1] = (p.val[1] + (p.dir[0] - radius) / life as f32).max(0.0);
                        p.val[3] += p.val[2];
                        let (a, r) = (p.val[0], p.val[1]);
                        let off = apply(&rot, [cos(a) * r, p.val[3], sin(a) * r, 0.0]);
                        p.pos = std::array::from_fn(|i| base[i] + off[i]);
                        p.val[2] *= accele / 100.0 + 1.0;
                    }
                    Kind::Nop => {}
                    Kind::SphereAtom { accele, .. } => {
                        let speed = p.val[0];
                        (0..3).for_each(|i| p.pos[i] += p.dir[i] * speed);
                        p.val[0] = speed * (accele / 100.0 + 1.0);
                        // Out of the sphere: bounce off its wall and stand on it.
                        let out: [f32; 3] = std::array::from_fn(|i| p.pos[i] - base[i]);
                        if length(out) > atom_radius {
                            let way = normalized_xyz(out);
                            let inward = normalized_xyz(out.map(|v| -v));
                            let t = 2.0 * (0..3).map(|i| inward[i] * -p.dir[i]).sum::<f32>();
                            p.dir = normalized_xyz(std::array::from_fn(|i| inward[i] * t + p.dir[i]));
                            p.pos = std::array::from_fn(|i| base[i] + way[i] * atom_radius);
                        }
                    }
                    Kind::SphereSpiral { roll, .. } => {
                        let r = p.val[3] + length(p.dir);
                        p.dir = normalized_xyz(p.dir).map(|v| v * r);
                        let axis = apply_xyz(&rot, [p.val[0], p.val[1], p.val[2]]);
                        p.dir = turn_about(roll * DEGREE, axis, p.dir);
                        p.pos = std::array::from_fn(|i| p.dir[i] + base[i]);
                    }
                }
                if !starts {
                    (0..3).for_each(|i| p.pos[i] += carried[i]);
                }
                let (new, color, offset, size) = (p.pos, p.color, p.dir, p.scale);
                if let Some(trail) = self.trails.get_mut(n) {
                    trail.push_back(offset);
                    if trail.len() > self.trail_length {
                        trail.pop_front();
                    }
                }
                match (&mut self.ribbons, self.trails.get(n)) {
                    (Some(r), Some(trail)) => r.follow(n, trail, base, color, look),
                    (Some(r), None) => r.set(n, (old, new), color, look),
                    _ => {}
                }
                if let Some(l) = self.images.get_mut(n) {
                    (l.color, l.size) = (color, size);
                    if let Some(trail) = self.trails.get(n) {
                        let at = |o: &[f32; 3]| std::array::from_fn(|i| o[i] + base[i]);
                        l.places = trail.iter().rev().map(at).collect();
                    } else {
                        l.places.push_front(old);
                        l.places.truncate(self.images_most);
                    }
                }
            }
            let p = &mut self.particles[n];
            let mut next = p.frame + 1;
            if next >= life {
                if repeat {
                    next = WAITING;
                } else {
                    if let Some(r) = &mut self.ribbons {
                        r.reset(n);
                    }
                    if let Some(l) = self.images.get_mut(n) {
                        l.places.clear();
                    }
                    done += 1;
                    if done >= self.particles.len() {
                        self.running = false;
                    }
                }
            }
            self.particles[n].frame = next;
        }
    }

    /// One tick: the particles move (the first tick runs the warm-up frames instead) and their sprites are drawn, their
    /// ribbons (seen along `look`, from the camera to what it looks at) into `meshes`.
    pub fn draw(
        &mut self,
        (rng, order): (&mut Rng, &mut Rng),
        look: [f32; 3],
        meshes: &mut Vec<EffectMesh>,
    ) -> Option<SpriteBatch> {
        if !self.running {
            return None;
        }
        let growth = (self.scl - self.scale[0]) / self.frame as f32;
        let spin = self.rot_s * DEGREE;
        let flip = if self.alternate { -1.0 } else { 1.0 };
        if self.warm_up != 0 {
            for _ in 0..self.warm_up {
                self.step(rng, order, look);
            }
            for _ in 0..self.warm_up {
                let mut sign = 1.0;
                for p in &mut self.particles {
                    if p.frame >= 0 {
                        p.scale += growth;
                        p.rot += sign * spin;
                    }
                    sign *= flip;
                }
            }
            self.warm_up = 0;
        } else {
            self.step(rng, order, look);
        }
        let frames = self.animation.as_ref().map_or_else(Vec::new, |a| a.frames.clone());
        let mut batch = SpriteBatch {
            picture: self.picture.clone(),
            mode: self.mode,
            sprites: Vec::new(),
            frames,
            plane: None,
        };
        let anim = self.animation.clone();
        let (mut drawn, plain) = (self.drawn, self.plain);
        // (An animation's end ends all the sprites after it, for good.)
        let mut sprite = |pos, size, rot, color, shown: Shown, over: bool| {
            if over {
                return;
            }
            let color = match anim.as_ref().and_then(|a| a.colors.get(shown.key)) {
                Some(&c) => crate::effects::color_multiply(color, c),
                None => color,
            };
            batch.sprites.push(Sprite { pos, size, rot, color, frame: shown.key });
        };
        if let Some(r) = self.ribbons.as_ref().filter(|_| !plain) {
            r.draw(meshes);
        }
        let mut sign = 1.0;
        for p in &mut self.particles {
            if (0..self.frame).contains(&p.frame) {
                let over = drawn.1.over;
                let shown = anim_at(self.animation.as_deref(), p.frame, drawn.1);
                // Plain particles: the effect's size, unturned.
                let (size, rot) = if plain { (self.scale[0], 0.0) } else { (p.scale, p.rot) };
                sprite(p.pos, size, rot, p.color, shown, over);
                drawn = (rot, shown);
                if !plain {
                    p.scale = (p.scale + growth).max(0.0);
                    p.rot += sign * spin;
                }
            }
            sign *= flip;
        }
        if let Some(r) = self.ribbons.as_ref().filter(|_| plain) {
            r.draw(meshes);
        }
        for l in self.images.iter().filter(|l| !l.places.is_empty()) {
            let step = (l.color >> 24 << 24) / (l.places.len() as u32 + 1);
            let mut alpha = l.color & 0xFF00_0000;
            for &at in &l.places {
                alpha -= step;
                let over = drawn.1.over;
                if let Some(a) = self.animation.as_ref().filter(|_| !over) {
                    drawn.1 = a.step(drawn.1);
                }
                let color = alpha & 0xFF00_0000 | l.color & 0xFF_FFFF;
                sprite(at, l.size, drawn.0, color, drawn.1, over);
            }
        }
        self.drawn = drawn;
        Some(batch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_animations_fade_in_hold_and_fade_out() {
        let mut c = ColorAnim {
            kind: 1,
            colors: [0x8064_2300, 0, 0],
            alpha: 0x20,
            alpha_s: 4,
            alpha_e: 4,
            ..Default::default()
        };
        c.set_table(100);
        assert_eq!(c.at(2), 0x1000_0000 | 0x64_2300);
        assert_eq!(c.at(50), 0x2000_0000 | 0x64_2300);
        assert_eq!(c.at(98), 0x1000_0000 | 0x64_2300);
        assert_eq!(c.at(101), 0);
    }

    /// `sparks()` turned into kind `minor` with the settings `values` (offset, value) after zeroed ones.
    fn kind_file(minor: u32, values: &[(usize, f32)]) -> Vec<u8> {
        let mut d = sparks();
        d[4..8].copy_from_slice(&minor.to_le_bytes());
        let s = HEADER + SPRITE_HEADER + 336;
        d.resize(s + 48, 0);
        d[s..s + 48].fill(0);
        for &(o, v) in values {
            d[s + o..s + o + 4].copy_from_slice(&v.to_bits().to_le_bytes());
        }
        d
    }

    #[test]
    fn nop_effects_hold_one_sprite_at_their_point() {
        let mut e = ParticleEffect::parse(&kind_file(NOP, &[])).unwrap();
        e.place([1.0, 2.0, 3.0], [0.0, 0.0, 0.0, 1.0]);
        let (mut rng, mut order) = (Rng::seeded(1), Rng::seeded(2));
        for _ in 0..5 {
            let b = e.draw((&mut rng, &mut order), [0.0, 0.0, 1.0], &mut Vec::new()).unwrap();
            assert_eq!(b.sprites.len(), 1);
            assert_eq!(b.sprites[0].pos, [1.0, 2.0, 3.0]);
            // The first colour (0x80808080 less its alpha byte) with the animation's alpha 0, times the effect's grey.
            assert_eq!(b.sprites[0].color, 0x0080_8080);
        }
    }

    #[test]
    fn spirals_turn_about_the_point_and_sparks2_spread_over_an_arc() {
        // Spiral: radius 10 easing to 0 over the life of 3, 4 spots, turning 90 degrees a frame, not rising.
        let d = kind_file(SPIRAL, &[(8, 10.0), (20, 90.0)]);
        let mut d = d;
        d[HEADER + SPRITE_HEADER + 336 + 12..][..4].copy_from_slice(&4u32.to_le_bytes());
        let mut e = ParticleEffect::parse(&d).unwrap();
        e.place([0.0; 3], [0.0, 0.0, 0.0, 1.0]);
        let (mut rng, mut order) = (Rng::seeded(1), Rng::seeded(2));
        e.draw((&mut rng, &mut order), [0.0, 0.0, 1.0], &mut Vec::new()).unwrap();
        // Particle 1 started a quarter turn round and turned another quarter: half a turn, at radius 10 - 10/3.
        let p = e.particles[1].pos;
        assert!((p[0] + 20.0 / 3.0).abs() < 1e-3 && p[2].abs() < 1e-3, "{p:?}");
        // Spark2: four sparks over a 90-degree arc, a quarter of it apart.
        let d = kind_file(SPARK2, &[(12, 10.0), (24, 1.0), (36, 90.0)]);
        let mut e = ParticleEffect::parse(&d).unwrap();
        e.place([0.0; 3], [0.0, 0.0, 0.0, 1.0]);
        e.draw((&mut rng, &mut order), [0.0, 0.0, 1.0], &mut Vec::new()).unwrap();
        let a = e.particles[1].pos;
        let want = 22.5f32.to_radians();
        assert!((a[2].atan2(a[0]) - want).abs() < 1e-2, "{a:?}");
    }

    #[test]
    fn frame_pictures_hold_frames_for_their_wait_and_may_stop() {
        // Header (no picture block), one animation of two frames (held 1 and 0 ticks) that stops at its end.
        let mut d = vec![0u8; 28 + 2 * ANIMATION_FRAME];
        let put = |d: &mut Vec<u8>, o: usize, v: u32| d[o..o + 4].copy_from_slice(&v.to_le_bytes());
        put(&mut d, 4, 1);
        for (k, v) in [28, 0, 0, 2, MODE_STOP].into_iter().enumerate() {
            put(&mut d, 8 + 4 * k, v);
        }
        d[28 + 18] = 1;
        let mut b = FrameBillboard::parse(&d).unwrap();
        let key = |b: &mut FrameBillboard| b.draw([0.0; 3]).map(|_| b.key);
        assert_eq!([key(&mut b), key(&mut b), key(&mut b), key(&mut b)], [Some(0), Some(1), Some(1), None]);
    }

    #[test]
    fn animation_frames_follow_the_age_one_step_on() {
        let of = |n: usize, stops| Animation {
            frames: vec![SpriteFrame::default(); n],
            waits: vec![1; n],
            stops,
            colors: Vec::new(),
        };
        let a = of(4, false);
        assert_eq!([0, 1, 2, 3, 4, 7].map(|age| a.at_age(age).key), [1, 2, 3, 0, 1, 0]);
        let one = of(1, false);
        assert_eq!(one.at_age(9).key, 0);
        // Copies of a sprite go on from its frame, each held for its wait.
        let first = a.at_age(0);
        assert_eq!((a.step(first).key, a.step(a.step(first)).key), (1, 2));
        // One that stops shows its last frame, then nothing.
        let end = of(4, true).at_age(3);
        assert_eq!((end.key, end.over), (3, true));
    }

    #[test]
    fn three_colour_animations_go_through_the_middle_colour() {
        let mut c = ColorAnim {
            kind: 3,
            colors: [0x8000_0010, 0x8000_0030, 0x8000_0000],
            alpha: 0x40,
            ..Default::default()
        };
        c.set_table(20);
        // Halfway the middle colour, then on to the last.
        assert_eq!(c.at(0) & 0xFF_FFFF, 0x10);
        assert_eq!(c.at(10) & 0xFF_FFFF, 0x30);
        assert_eq!(c.at(15) & 0xFF_FFFF, 0x18);
    }

    /// A particle file of sparks: four from a circle of radius 10, living 3 frames, not repeating.
    fn sparks() -> Vec<u8> {
        let mut d = vec![0u8; 32 + 336 + 40];
        let put = |d: &mut Vec<u8>, o: usize, v: u32| d[o..o + 4].copy_from_slice(&v.to_le_bytes());
        put(&mut d, 0, PARTICLES);
        put(&mut d, 4, SPARK);
        put(&mut d, HEADER, OWN_SPRITES);
        let b = HEADER + SPRITE_HEADER;
        put(&mut d, b + 16, 1.0f32.to_bits());
        put(&mut d, b + 32, 4);
        put(&mut d, b + 36, 3);
        put(&mut d, b + COLOR_ANIM, 1);
        put(&mut d, b + COLOR_ANIM + 4, 0x8080_8080);
        put(&mut d, b + STRUCT_SIZE, 336);
        for i in 0..4 {
            put(&mut d, b + ROT + 4 * (5 * i), 1.0f32.to_bits());
        }
        let s = b + 336;
        for (o, v) in [(12, 10.0f32), (16, 0.5), (24, 2.0)] {
            put(&mut d, s + o, v.to_bits());
        }
        d
    }

    #[test]
    fn sphere_smoke_starts_inside_a_sphere_and_waits_a_frame_longer() {
        let mut d = sparks();
        d[4..8].copy_from_slice(&SPHERE_SMOKE.to_le_bytes());
        let s = HEADER + SPRITE_HEADER + 336;
        d.resize(s + 44, 0);
        d[s..s + 44].fill(0);
        // Radius 50, rising 2 a frame, no sway; the radius spread 0.5.
        for (o, v) in [(8, 50.0f32), (12, -2.0), (40, 0.5)] {
            d[s + o..s + o + 4].copy_from_slice(&v.to_bits().to_le_bytes());
        }
        let mut e = ParticleEffect::parse(&d).unwrap();
        e.place([0.0, -100.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        let (mut rng, mut order) = (Rng::seeded(1), Rng::seeded(2));
        // Timing 0: every particle waits exactly one frame, so nothing moves yet.
        e.draw((&mut rng, &mut order), [0.0, 0.0, 1.0], &mut Vec::new()).unwrap();
        assert!(e.particles.iter().all(|p| p.frame == 0));
        let start: Vec<[f32; 3]> = e.particles.iter().map(|p| p.pos).collect();
        assert!(start.iter().any(|p| p[1] != -100.0));
        assert!(start.iter().all(|p| length([p[0], p[1] + 100.0, p[2]]) <= 50.0));
        e.draw((&mut rng, &mut order), [0.0, 0.0, 1.0], &mut Vec::new()).unwrap();
        for (p, s) in e.particles.iter().zip(&start) {
            assert!((p.pos[1] - (s[1] - 2.0)).abs() < 1e-4);
        }
    }

    #[test]
    fn sphere_atoms_bounce_inside_a_shrinking_sphere() {
        let mut d = sparks();
        d[4..8].copy_from_slice(&SPHERE_ATOM.to_le_bytes());
        let s = HEADER + SPRITE_HEADER + 336;
        d[s..s + 24].fill(0);
        for (o, v) in [(8, 10.0f32), (12, 0.0), (16, 6.0)] {
            d[s + o..s + o + 4].copy_from_slice(&v.to_bits().to_le_bytes());
        }
        let mut e = ParticleEffect::parse(&d).unwrap();
        e.place([0.0; 3], [0.0, 0.0, 0.0, 1.0]);
        let (mut rng, mut order) = (Rng::seeded(1), Rng::seeded(2));
        e.draw((&mut rng, &mut order), [0.0, 0.0, 1.0], &mut Vec::new()).unwrap();
        // The radius steps from 10 toward 0 over the life of 3; a particle that went past it stands on it, bounced
        // back (each leaves the centre on an upright circle).
        let r = 10.0 - 10.0 / 3.0;
        assert!((e.particles[0].val[1] - r).abs() < 1e-4);
        for p in &e.particles {
            assert!((length(p.pos) - 6.0).abs() < 1e-4 && p.pos[2] == 0.0, "{:?}", p.pos);
        }
        e.draw((&mut rng, &mut order), [0.0, 0.0, 1.0], &mut Vec::new()).unwrap();
        let r = r - 10.0 / 3.0;
        for p in &e.particles {
            assert!((length(p.pos) - r).abs() < 1e-3, "{:?}", p.pos);
            // Bounced: heading back in.
            assert!((0..3).map(|i| p.pos[i] * p.dir[i]).sum::<f32>() < 0.0);
        }
    }

    #[test]
    fn sparks_of_other_types_fly_out_every_way_or_back_to_the_point() {
        let mut d = sparks();
        let s = HEADER + SPRITE_HEADER + 336;
        d[s] = SPARK_EVERY_WAY_IN;
        d[s + 8] = 1;
        let mut e = ParticleEffect::parse(&d).unwrap();
        // Turned a quarter: these sparks do not turn with the effect.
        e.place([5.0, 0.0, 0.0], [0.0, 0.70710677, 0.0, 0.70710677]);
        let (mut rng, mut order) = (Rng::seeded(1), Rng::seeded(2));
        e.draw((&mut rng, &mut order), [0.0, 0.0, 1.0], &mut Vec::new()).unwrap();
        for p in &e.particles {
            let moved: [f32; 3] = std::array::from_fn(|i| p.pos[i] - [5.0, 0.0, 0.0][i]);
            assert!((length(moved) - length(p.dir)).abs() < 1e-3, "{:?}", (p.pos, p.dir));
        }
        // Type 2 starts where the flight ends and comes back: one step after the start it is nearer.
        d[s] = SPARK_BACK;
        let mut e = ParticleEffect::parse(&d).unwrap();
        e.place([0.0; 3], [0.0, 0.0, 0.0, 1.0]);
        e.draw((&mut rng, &mut order), [0.0, 0.0, 1.0], &mut Vec::new()).unwrap();
        let far = e.particles.iter().map(|p| length(p.pos)).fold(0.0, f32::max);
        e.draw((&mut rng, &mut order), [0.0, 0.0, 1.0], &mut Vec::new()).unwrap();
        assert!(e.particles.iter().map(|p| length(p.pos)).fold(0.0, f32::max) < far);
    }

    #[test]
    fn sparks_leave_a_circle_and_stop_after_their_life() {
        let mut e = ParticleEffect::parse(&sparks()).unwrap();
        e.place([0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        let (mut rng, mut order) = (Rng::seeded(1), Rng::seeded(2));
        let mut meshes = Vec::new();
        let mut draw = |e: &mut ParticleEffect| e.draw((&mut rng, &mut order), [0.0, 0.0, 1.0], &mut meshes);
        draw(&mut e).unwrap();
        // Evenly around the circle, then one step out (spread 0.5) and up (y down) at speed 2.
        let p = e.particles[1];
        assert!((p.pos[0] - 0.0).abs() < 1e-3 && (p.pos[2] - 11.0).abs() < 1e-3, "{:?}", p.pos);
        assert!((p.pos[1] + 1.0).abs() < 1e-3, "{:?}", p.pos);
        draw(&mut e).unwrap();
        draw(&mut e).unwrap();
        // Not repeating: every particle is done after its life, and the effect stops.
        assert!(e.particles.iter().all(|p| p.frame >= 3));
        assert_eq!(draw(&mut e), None);
    }

    #[test]
    fn ribbons_trail_their_particle_and_fade_along() {
        // Three pairs of points; the colour's alpha (128) fades a third each pair.
        let mut r = Ribbons::new(1, 2, 1.0, [0x8040_2010; 2], false, 2);
        assert_eq!(r.lists[0].points.len(), 6);
        assert_eq!(r.lists[0].colors[..2], [0x8040_2010, 0x8040_2010]);
        assert_eq!(r.lists[0].colors[2] >> 24, 0x55);
        // Moving along x, seen along z: the pair stands either side along y, at the old place.
        for x in 0..4 {
            let x = x as f32;
            r.set(0, ([x, 0.0, 0.0], [x + 1.0, 0.0, 0.0]), 0x6012_3456, [0.0, 0.0, 1.0]);
        }
        let l = &r.lists[0];
        assert_eq!((l.count, l.color), (6, 0x6080_8080));
        assert_eq!(l.points[0], [3.0, -1.0, 0.0]);
        assert_eq!(l.points[3], [2.0, 1.0, 0.0]);
        let mut meshes = Vec::new();
        r.draw(&mut meshes);
        assert_eq!(meshes[0].indices, vec![0, 1, 3, 0, 3, 2, 2, 3, 5, 2, 5, 4]);
        assert_eq!((meshes[0].material, meshes[0].colors.len()), (2, 6));
        r.reset(0);
        meshes.clear();
        r.draw(&mut meshes);
        assert!(meshes.is_empty());
    }

    #[test]
    fn colours_multiply_with_128_as_one() {
        assert_eq!(multiply(0x8040_2010, 0x8080_8080), 0x8040_2010);
        assert_eq!(multiply(0x8080_8080, 0x4040_4040), 0x4040_4040);
    }
}
