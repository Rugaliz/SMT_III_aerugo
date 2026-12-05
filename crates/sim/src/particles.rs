//! Particle effects of events: clouds of textured sprites (smoke rising and swaying, gas spiralling around a centre),
//! read from an event pack's particle files. Positions are in the original's units (y down).

use anyhow::{Context, Result, bail, ensure};

use crate::effects::{cos, normalized_xyz, sin, turn_about};
use crate::rng::Rng;

/// The particle files' header, and the kind of effect ported: particles drawn as sprites of their own.
const HEADER: usize = 16;
const PARTICLES: u32 = 1;
const OWN_SPRITES: u32 = 3;
/// Where the particle block starts, and offsets in it.
const BLOCK: usize = HEADER + 16;
const COLOR_ANIM: usize = 72;
const EXPANSION: usize = 140;
const ROT_TYPE: usize = 156;
const STRUCT_SIZE: usize = 160;
const D_FRAME: usize = 164;
const ROT: usize = 176;
/// Particle kinds ported.
const SMOKE: u32 = 1;
const SPARK: u32 = 2;
const SPHERE_SPIRAL: u32 = 4;
/// Spark particles of this type fly out from a circle (the others are not ported).
const SPARK_CIRCLE: u8 = 0;
/// A particle waiting to start (again).
const WAITING: i32 = -0xFFF_FFFF;
const DEGREE: f32 = 0.017_453_292;
const TURN: f32 = 6.283_185_5;
const SPRITE_COLOR: u32 = 0x8080_8080;

fn u32_at(d: &[u8], o: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(d.get(o..o + 4).context("particle file too short")?.try_into()?))
}

fn f32_at(d: &[u8], o: usize) -> Result<f32> {
    Ok(f32::from_bits(u32_at(d, o)?))
}

fn byte_at(d: &[u8], o: usize) -> Result<u8> {
    d.get(o).copied().context("particle file too short")
}

type M4 = [[f32; 4]; 4];

const IDENTITY: M4 = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

fn mul(a: &M4, b: &M4) -> M4 {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|k| a[r][k] * b[k][c]).sum()))
}

/// The original applies its matrices transposed.
fn apply(m: &M4, v: [f32; 4]) -> [f32; 4] {
    std::array::from_fn(|i| (0..4).map(|j| m[j][i] * v[j]).sum())
}

fn apply_xyz(m: &M4, v: [f32; 3]) -> [f32; 3] {
    let r = apply(m, [v[0], v[1], v[2], 0.0]);
    [r[0], r[1], r[2]]
}

/// The rotation matrix of a quaternion.
fn rotation(q: [f32; 4]) -> M4 {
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
fn spread(rng: &mut Rng, r: f32) -> f32 {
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
    },
    /// Sparks: from a circle of `radius` (evenly, or at random spots), flying out by `spread` and up at `speed`,
    /// speeding up by `accele` percent a frame and falling by `gravity` hundredths.
    Spark {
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
            Self::Smoke { repeat, .. } | Self::Spark { repeat, .. } | Self::SphereSpiral { repeat, .. } => {
                repeat
            }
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

/// A sprite to draw: position (original units), size, turn and colour.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sprite {
    pub pos: [f32; 3],
    pub size: f32,
    pub rot: f32,
    pub color: u32,
}

/// The sprites of one effect this tick: the general sprite picture they use, their blend mode (1 alpha, 2 add, 3
/// subtract) and the sprites.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpriteBatch {
    pub picture: u32,
    pub mode: u16,
    pub sprites: Vec<Sprite>,
}

/// A particle effect.
#[derive(Clone, Debug, PartialEq)]
pub struct ParticleEffect {
    kind: Kind,
    pos: [f32; 3],
    scale: [f32; 2],
    frame: i32,
    picture: u32,
    mode: u16,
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

impl ParticleEffect {
    /// A particle file (its own bytes).
    pub fn parse(d: &[u8]) -> Result<Self> {
        let (major, minor) = (u32_at(d, 0)?, u32_at(d, 4)?);
        ensure!(major == PARTICLES, "particle files of major kind {major} are not ported");
        let (kind, size) = (u32_at(d, HEADER)?, u32_at(d, HEADER + 4)?);
        ensure!(
            kind == OWN_SPRITES && size == 0,
            "particle effects of kind {kind} (size {size}) are not ported"
        );
        let b = BLOCK;
        let number = u32_at(d, b + 32)? as usize;
        let frame = u32_at(d, b + 36)? as i32;
        let mut color = ColorAnim::parse(d, b + COLOR_ANIM)?;
        ensure!(
            matches!(color.kind, 1 | 2),
            "particle colour animations of kind {} are not ported",
            color.kind
        );
        color.set_table(frame);
        let s = b + u32_at(d, b + STRUCT_SIZE)? as usize;
        let f = |k: usize| f32_at(d, s + 8 + 4 * k);
        let kind = match minor {
            SMOKE => Kind::Smoke {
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
            },
            SPARK => {
                let kind = byte_at(d, s)?;
                ensure!(kind == SPARK_CIRCLE, "spark particles of type {kind} are not ported");
                Kind::Spark {
                    repeat: byte_at(d, s + 1)? != 0,
                    timing: u32_at(d, s + 4)?,
                    random: byte_at(d, s + 8)? != 0,
                    radius: f32_at(d, s + 12)?,
                    spread: f32_at(d, s + 16)?,
                    gravity: f32_at(d, s + 20)?,
                    speed: f32_at(d, s + 24)?,
                    accele: f32_at(d, s + 28)?,
                    speed_r: f32_at(d, s + 32)?,
                }
            }
            SPHERE_SPIRAL => Kind::SphereSpiral {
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
        let mut file_rot = IDENTITY;
        for (r, row) in file_rot.iter_mut().enumerate() {
            for (c, v) in row.iter_mut().enumerate() {
                *v = f32_at(d, b + ROT + 4 * (4 * r + c))?;
            }
        }
        Ok(Self {
            kind,
            pos: [f32_at(d, b)?, f32_at(d, b + 4)?, f32_at(d, b + 8)?],
            scale: [f32_at(d, b + 16)?, f32_at(d, b + 20)?],
            frame,
            picture: u32_at(d, b + 40)?,
            mode: u16::from_le_bytes([byte_at(d, b + 44)?, byte_at(d, b + 45)?]),
            color,
            scl: f32_at(d, b + EXPANSION)?,
            rot_s: f32_at(d, b + EXPANSION + 4)?,
            scl_r: f32_at(d, b + EXPANSION + 8)?,
            rot_r: f32_at(d, b + EXPANSION + 12)?,
            alternate: byte_at(d, b + ROT_TYPE)? != 0,
            warm_up: u32_at(d, b + D_FRAME)?,
            rot: file_rot,
            file_rot,
            abgr: SPRITE_COLOR,
            running: true,
            particles: vec![Particle { frame: WAITING, ..Default::default() }; number],
        })
    }

    /// Where the effect stands: position and rotation (a quaternion, as the original stores it).
    pub fn place(&mut self, pos: [f32; 3], rot: [f32; 4]) {
        self.pos = pos;
        self.rot = mul(&self.file_rot, &rotation(rot));
    }

    fn start(&mut self, n: usize, rng: &mut Rng, order: &mut Rng) {
        let (base, rot) = (self.pos, self.rot);
        let (scale, scl_r, rot_r, life) = (self.scale[0], self.scl_r, self.rot_r, self.frame);
        let count = self.particles.len();
        let p = &mut self.particles[n];
        match self.kind {
            Kind::Smoke { radius, up, amplitude, up_r, amplitude_r, timing, .. } => {
                let r = plus_minus(rng) * radius;
                let x = plus_minus(rng);
                let z = plus_minus(rng);
                let v = normalized_xyz([x, 0.0, z]);
                let at = apply(&rot, [v[0] * r, 0.0, v[2] * r, 0.0]);
                p.pos = std::array::from_fn(|i| at[i] + base[i]);
                let x = plus_minus(rng);
                let z = plus_minus(rng);
                p.dir = normalized_xyz([x, 0.0, z]);
                let a = amplitude * spread(rng, amplitude_r);
                p.val = [a, 0.0, 0.0, up * spread(rng, up_r)];
                p.color = 0;
                p.frame = -((order.next_u32() % (timing + 1)) as i32);
            }
            Kind::Spark { random, radius, spread: out, gravity, speed, speed_r, timing, .. } => {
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
                    let a = TURN / count as f32 * n as f32;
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
    }

    /// One frame of the particles' own motion. A particle past its life starts again if the effect repeats, else stays
    /// done; the effect stops on a frame that finds every particle done.
    fn step(&mut self, rng: &mut Rng, order: &mut Rng) {
        let (life, repeat) = (self.frame, self.kind.repeats());
        let mut done = 0;
        for n in 0..self.particles.len() {
            if self.particles[n].frame == WAITING {
                self.start(n, rng, order);
            }
            let (rot, base, abgr, color) = (self.rot, self.pos, self.abgr, self.color);
            let p = &mut self.particles[n];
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
                    Kind::Spark { accele, .. } => {
                        let k = accele / 100.0 + 1.0;
                        p.dir = p.dir.map(|v| v * k);
                        p.dir[1] += p.val[2];
                        let m = apply(&rot, [p.dir[0], p.dir[1], p.dir[2], 0.0]);
                        (0..3).for_each(|i| p.pos[i] += m[i]);
                    }
                    Kind::SphereSpiral { roll, .. } => {
                        let r = p.val[3] + length(p.dir);
                        p.dir = normalized_xyz(p.dir).map(|v| v * r);
                        let axis = apply_xyz(&rot, [p.val[0], p.val[1], p.val[2]]);
                        p.dir = turn_about(roll * DEGREE, axis, p.dir);
                        p.pos = std::array::from_fn(|i| p.dir[i] + base[i]);
                    }
                }
            }
            let mut next = p.frame + 1;
            if next >= life {
                if repeat {
                    next = WAITING;
                } else {
                    done += 1;
                    if done >= self.particles.len() {
                        self.running = false;
                    }
                }
            }
            self.particles[n].frame = next;
        }
    }

    /// One tick: the particles move (the first tick runs the warm-up frames instead) and their sprites are drawn.
    pub fn draw(&mut self, rng: &mut Rng, order: &mut Rng) -> Option<SpriteBatch> {
        if !self.running {
            return None;
        }
        let growth = (self.scl - self.scale[0]) / self.frame as f32;
        let spin = self.rot_s * DEGREE;
        let flip = if self.alternate { -1.0 } else { 1.0 };
        if self.warm_up != 0 {
            for _ in 0..self.warm_up {
                self.step(rng, order);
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
            self.step(rng, order);
        }
        let mut batch = SpriteBatch { picture: self.picture, mode: self.mode, sprites: Vec::new() };
        let mut sign = 1.0;
        for p in &mut self.particles {
            if (0..self.frame).contains(&p.frame) {
                batch.sprites.push(Sprite { pos: p.pos, size: p.scale, rot: p.rot, color: p.color });
                p.scale = (p.scale + growth).max(0.0);
                p.rot += sign * spin;
            }
            sign *= flip;
        }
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

    /// A particle file of sparks: four from a circle of radius 10, living 3 frames, not repeating.
    fn sparks() -> Vec<u8> {
        let mut d = vec![0u8; 32 + 336 + 40];
        let put = |d: &mut Vec<u8>, o: usize, v: u32| d[o..o + 4].copy_from_slice(&v.to_le_bytes());
        put(&mut d, 0, PARTICLES);
        put(&mut d, 4, SPARK);
        put(&mut d, HEADER, OWN_SPRITES);
        let b = BLOCK;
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
    fn sparks_leave_a_circle_and_stop_after_their_life() {
        let mut e = ParticleEffect::parse(&sparks()).unwrap();
        e.place([0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
        let (mut rng, mut order) = (Rng::seeded(1), Rng::seeded(2));
        e.draw(&mut rng, &mut order).unwrap();
        // Evenly around the circle, then one step out (spread 0.5) and up (y down) at speed 2.
        let p = e.particles[1];
        assert!((p.pos[0] - 0.0).abs() < 1e-3 && (p.pos[2] - 11.0).abs() < 1e-3, "{:?}", p.pos);
        assert!((p.pos[1] + 1.0).abs() < 1e-3, "{:?}", p.pos);
        e.draw(&mut rng, &mut order).unwrap();
        e.draw(&mut rng, &mut order).unwrap();
        // Not repeating: every particle is done after its life, and the effect stops.
        assert!(e.particles.iter().all(|p| p.frame >= 3));
        assert_eq!(e.draw(&mut rng, &mut order), None);
    }

    #[test]
    fn colours_multiply_with_128_as_one() {
        assert_eq!(multiply(0x8040_2010, 0x8080_8080), 0x8040_2010);
        assert_eq!(multiply(0x8080_8080, 0x4040_4040), 0x4040_4040);
    }
}
