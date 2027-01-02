//! The shots the biggest bosses have for themselves: fixed views, and moves along fixed lines.

use super::boss_views as views;
use super::*;

/// A fixed point or way.
#[derive(Clone, Copy, Debug)]
pub struct V3(pub V);

/// A view: where the eye is, which way it looks, and the view's angle (degrees); `None`: the usual shot of the user and its
/// target.
pub type View = Option<(V3, V3, u8)>;

/// The views of a shot, for its two halves (mostly which side the user stands on): one of a row is taken by chance, with
/// the camera's own dice where told.
#[derive(Clone, Copy, Debug)]
pub struct Views {
    pub rows: [&'static [View]; 2],
    pub dice: [bool; 2],
}

/// What bosses' shots keep.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Own {
    /// The move under way, of a few.
    choice: u32,
    ticks: i32,
    rate: f32,
    from: V,
    /// Kagutsuchi was last seen from his other side.
    other_side: bool,
}

const AHRIMAN: [u16; 2] = [0x123, 0x102];
const NOAH: [u16; 2] = [super::NOAH, 0x103];
const KAGUTSUCHI: u16 = 0x125;
const KAGUTSUCHI_2: u16 = 0x108;
const COPIER: u16 = 0x10D;
const SKADI: u16 = 0x115;
const SAMAEL: u16 = 0x11F;
const AVATAR: u16 = 0x120;
const THOR: u16 = 0x141;
const FATES: std::ops::RangeInclusive<u16> = 0x146..=0x148;
const METATRON: u16 = 0x156;
const BEELZEBUB: u16 = 0x157;
const LUCIFER: u16 = 0x158;

/// Ahriman's skills with moves of their own.
const AHRIMAN_GESTURE: usize = 0xA8;
const AHRIMAN_WHIRL: usize = 0xFD;
/// The views his skills open with, by form, how the eye comes nearer.
const AHRIMAN_FROM: [V; 4] = [
    [772.02, -310.88, -535.27],
    [-762.72, -289.89, -902.4],
    [830.26, -1282.93, -627.39],
    [-848.57, -1141.78, -801.32],
];
const AHRIMAN_2_FROM: [V; 2] = [[772.02, -310.88, -535.27], [-804.65, -314.06, -799.75]];
/// The ends of the views of his gesture: the eye and the way.
const GESTURES: [(V, V); 3] = [
    ([-27.54, -835.38, -1959.63], [0.0, 0.29, 0.96]),
    ([591.85, -413.19, -1891.92], [-0.24, 0.07, 0.97]),
    ([-992.18, -402.48, -1582.25], [0.49, 0.07, 0.87]),
];
const WHIRL_START: (V, V) = ([563.22, -147.81, -1820.16], [-0.27, -0.08, 0.96]);

/// Noah's skills that strike, and the frames his motions reach their point in: striking, and otherwise.
const NOAH_STRIKES: [usize; 2] = [0xA9, 0xAA];
const NOAH_FRAMES: [[u32; 2]; 2] = [[40, 35], [35, 35]];

/// The ends of Lucifer's first views, and how long they take.
const LUCIFER_FROM: [(V, V); 2] =
    [([-921.4, 254.56, -1444.55], [0.33, -0.57, 0.75]), ([1064.84, 167.46, -1605.9], [-0.42, -0.46, 0.78])];
const LUCIFER_TO: (V, V) = ([-6.46, 381.44, -1858.1], [-0.01, -0.57, 0.82]);
const LUCIFER_TICKS: f32 = 103.0;

/// The ends of the last move of one of the ways everything goes back to nothing.
const NOTHING_LAST: ((V, V), (V, V)) = (
    ([-826.54, -357.22, -1321.91], [0.31, -0.06, 0.95]),
    ([-733.77, -199.05, -1834.84], [0.31, -0.06, 0.95]),
);
/// Where Beelzebub's flies are seen from: the eye and the way.
const FLIES_TO: [(V, V); 4] = [
    ([-506.18, -813.82, -1240.94], [0.31, 0.46, 0.83]),
    ([654.27, -688.27, -1196.12], [-0.44, 0.34, 0.83]),
    ([-73.93, -873.96, -1427.0], [0.04, 0.47, 0.88]),
    ([-784.13, -51.24, 929.59], [0.5, -0.1, -0.86]),
];

fn degrees(d: f32) -> f32 {
    d.to_radians()
}

/// How far along a move is, at most all the way.
fn along(t: f32) -> f32 {
    t.min(1.0)
}

/// The guest's skills with cameras of their own: a combination of blows, another, a shot, and one more.
const GUEST_COMBO: usize = 0x107;
const GUEST_SHOT: usize = 0x10B;

fn guest_skill(user: &Body, i: &Info) -> bool {
    let guest = matches!(user.id, 0xC0 | 0x153..=0x155) && matches!(i.skill, 0x107 | 0x108 | 0x10B | 0x10D);
    guest && !i.poisoned && !i.returned
}

/// How a camera of the guest's skills sees target `id`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestView {
    /// From its usual points, or the others.
    Model { others: bool },
    /// From a fixed view.
    Fixed,
    /// Not at all: the shot goes its own way.
    Own,
}

pub fn guest_sees(skill: usize, id: u16) -> GuestView {
    match skill {
        GUEST_COMBO if matches!(id, KAGUTSUCHI | KAGUTSUCHI_2 | LUCIFER) => GuestView::Own,
        GUEST_SHOT if matches!(id, 0x102 | 0x123 | LUCIFER) => GuestView::Fixed,
        0x108 => GuestView::Model { others: id == LUCIFER },
        0x10D => {
            GuestView::Model { others: matches!(id, 0x100 | 0x102 | 0x108 | 0x109 | 0x123 | 0x125 | LUCIFER) }
        }
        _ => GuestView::Model { others: false },
    }
}

/// The boss keeps its pose where others' shots would go on moving.
pub(super) fn holds(user: &Body, skill: usize) -> bool {
    match user.id {
        0x102 | 0x103 | 0x123 | 0x124 => true,
        SAMAEL => matches!(skill, 0 | 0xA5 | 0xF2),
        AVATAR => skill == 0xC9,
        id if FATES.contains(&id) => skill == 0,
        _ => false,
    }
}

impl Shots {
    /// Look from `at` along `way`, as views given by their eye are.
    fn look(&mut self, at: V, way: V) {
        (self.target, self.direction, self.distance) = (add(at, way), way, 1.0);
    }

    /// Between two views given by the point just ahead of their eye.
    fn between(&mut self, a: (V, V), b: (V, V), t: f32) {
        let t = t.clamp(0.0, 1.0);
        (self.target, self.direction, self.distance) = (lerp(a.0, b.0, t), lerp(a.1, b.1, t), 1.0);
    }

    fn look_to(&mut self, eye: V, target: V) {
        let way = sub(target, eye);
        (self.target, self.direction, self.distance) = (target, unit(way), len(way));
    }

    /// One of a shot's views.
    fn view(&mut self, b: &mut [Body], i: &Info, rng: &mut Rng, v: &Views, half: bool) -> u32 {
        let (row, dice) = (v.rows[usize::from(half)], v.dice[usize::from(half)]);
        let n = match row.len() {
            1 => 0,
            _ if dice => self.dice.next() & 1,
            n => rng.below(n as u32),
        };
        match row[n as usize] {
            Some((eye, way, angle)) => {
                self.look(eye.0, way.0);
                self.fovy = degrees(angle.into());
            }
            None => {
                let kept = std::mem::take(&mut self.info);
                self.over(b, i, i.user, Self::first(b, i), DEG_27);
                self.info = kept;
            }
        }
        n
    }

    /// Past unit `near` at unit `far`, `turn` degrees aside (mirrored when `far` stands left of it), `room` times as
    /// far as both need.
    fn past(&mut self, b: &mut [Body], near: usize, far: usize, target: usize, turn: f32, room: f32) {
        show_all(b, true);
        let (n, f) = (b[near], b[far]);
        let turn = degrees(if f.pos[0] < n.pos[0] { -turn } else { turn });
        let (a, c) = (add(n.middle(), [0.0, -n.sr() * 0.5, 0.0]), add(f.middle(), [0.0, f.sr() * 0.5, 0.0]));
        self.line(&n, &f, (a, c), turn, room);
        // The one struck looks at the other.
        if !rooted(b[target].id) {
            b[target].face(if target == near { f } else { n }.middle());
        }
        self.raise();
    }

    fn line(&mut self, n: &Body, f: &Body, (a, c): (V, V), turn: f32, room: f32) {
        self.target = lerp(a, c, 0.5);
        let way = sub(c, a);
        self.direction = rot_y(turn, unit(way));
        let size = turn.abs().sin() * (n.sr() + len(way) + f.sr()) * 1.15;
        // (The near one's scale counts for the far one too.)
        let size = size.max(n.height() - n.sr() * 0.5).max(f.height() - f.r * n.scale * 0.5);
        self.distance = size * room / atan(DEG_20);
    }

    /// Behind the unit whose command is chosen, before Ahriman, or the last of all.
    pub(super) fn before_a_boss(&mut self, b: &mut [Body], a: usize, boss: usize) {
        let (c, f) = (b[a], b[boss]);
        let m = f.middle();
        let last = f.id == LUCIFER;
        let (target, far, lowest) = if last {
            (add(m, [0.0, 260.0, -600.0 / f.scale]), 550.0, 0.0)
        } else {
            (add(m, [0.0, f.scale * f.h * 0.35, 0.0]), BEHIND, LEAST_UP)
        };
        let head = [c.middle()[0], -c.height(), c.middle()[2]];
        let mut eye = add(head, unit(sub(head, target)).map(|v| v * far));
        eye[1] = eye[1].min(lowest);
        self.look_to(eye, target);
        if last {
            self.fovy = degrees(50.0);
        }
        b[a].face(target);
    }

    /// The guest's skills that come with cameras of their own: those struck are shown without their strikers, and the guest
    /// takes their place. Whether it is one.
    pub(super) fn guest_acts(&mut self, b: &mut [Body], i: &Info, t: usize) -> bool {
        let u = i.user;
        if !guest_skill(&b[u], i) {
            return false;
        }
        let (ours, theirs) = (b[u].enemy, b[t].enemy);
        for f in b.iter_mut().filter(|f| f.there) {
            if f.enemy == theirs {
                f.shown = Some(true);
            } else if f.enemy == ours {
                f.shown = Some(false);
            }
        }
        match i.skill {
            GUEST_COMBO if matches!(b[t].id, METATRON | super::NOAH | 0x103) => {
                let at = b[u].pos;
                b[t].face(at);
            }
            GUEST_COMBO => {
                let (at, to) = (b[u].pos, b[t].pos);
                if !rooted(b[t].id) {
                    b[t].face_within(at, degrees(5.0));
                }
                // Right behind the one struck.
                let far = b[t].sr() + b[u].scale * b[u].scale * b[u].reach;
                let (s, c) = b[t].heading.sin_cos();
                b[u].pos = [to[0] - s * far, at[1], to[2] - c * far];
                b[u].face(to);
            }
            GUEST_SHOT => b[u].pos[2] += if b[u].enemy { 300.0 } else { -300.0 },
            _ => {}
        }
        true
    }

    /// The guest's skills against the biggest bosses, which the cameras of those skills do not show. Whether the usual moves
    /// are left out.
    pub(super) fn guest_goes_on(&mut self, b: &[Body], i: &Info) -> bool {
        if !guest_skill(&b[i.user], i) {
            return false;
        }
        let n = self.frame;
        match (i.skill, b[Self::first(b, i)].id) {
            (GUEST_COMBO, KAGUTSUCHI | KAGUTSUCHI_2) if n < 70 => {
                self.between(
                    ([764.57, -204.63, -578.03], [-0.44, -0.1, 0.89]),
                    ([-807.44, -260.23, -645.38], [0.43, 0.01, 0.9]),
                    along(n as f32 / 101.0),
                );
                self.fovy = FOVY;
            }
            (GUEST_COMBO, KAGUTSUCHI | KAGUTSUCHI_2) if n == 70 => {
                self.look([524.72, -51.5, -409.74], [-0.36, -0.19, 0.91]);
            }
            (GUEST_COMBO, LUCIFER) => {
                self.between(
                    ([-955.19, -42.79, -948.07], [0.66, -0.32, 0.68]),
                    ([580.34, -57.76, -834.14], [-0.36, -0.19, 0.91]),
                    along(n as f32 / 180.0),
                );
                self.fovy = DEG_45;
            }
            _ => {}
        }
        true
    }

    /// The guest's shot at a boss its camera does not show: a fixed view, by the side the guest stands on.
    pub fn guest_view(&mut self, left: bool) {
        if left {
            self.look([766.27, -455.13, -1641.74], [-0.28, -0.05, 0.96]);
        } else {
            self.look([-709.82, -40.3, -1284.5], [0.44, -0.24, 0.87]);
        }
        self.fovy = DEG_45;
    }

    /// A boss begins a skill. Whether it has a shot of its own.
    pub(super) fn boss_opens(&mut self, b: &mut [Body], i: &Info, rng: &mut Rng) -> bool {
        let u = i.user;
        let alone = |b: &mut [Body]| {
            show_all(b, false);
            b[u].shown = Some(true);
        };
        match (b[u].id, i.skill) {
            (0x123 | 0x102, AHRIMAN_GESTURE) => (self.own.choice, self.own.rate) = (rng.below(3), 1.0),
            (0x123 | 0x102, AHRIMAN_WHIRL) => (self.own.choice, self.own.ticks) = (rng.below(3), 0),
            (id @ (0x123 | 0x102), _) => {
                alone(b);
                let from: &[V] = if id == AHRIMAN[0] { &AHRIMAN_FROM } else { &AHRIMAN_2_FROM };
                self.own.from = from[rng.below(from.len() as u32) as usize];
                self.own.rate = 1.0;
            }
            (0x124 | 0x103, _) => {
                let round = if self.dice.coin() { DEG_30 } else { -DEG_30 };
                let own = SkillShot { up: DEG_15, round, ..SkillShot::default() };
                let kept = std::mem::replace(&mut self.info, own);
                self.front(b, u, false);
                self.info = kept;
                self.target[1] -= b[u].scale * b[u].h * 0.25;
                self.raise();
            }
            (KAGUTSUCHI, _) => {
                alone(b);
                let n = self.view(b, i, rng, &views::KAGUTSUCHI_OPENS, false);
                self.own.other_side = matches!(n, 1 | 2);
            }
            (KAGUTSUCHI_2, 0xDD) => {
                show_all(b, true);
                (self.own.choice, self.own.ticks) = (rng.below(3), 0);
            }
            (KAGUTSUCHI_2, _) => {
                alone(b);
                self.view(b, i, rng, &views::KAGUTSUCHI_2_OPENS, false);
            }
            (LUCIFER, 0x10E | 0x111) => self.own.choice = rng.below(2),
            _ => return false,
        }
        true
    }

    /// The beginning of a boss's skill goes on. Whether it is the boss's own.
    pub(super) fn boss_opening(&mut self, b: &mut [Body], i: &Info) -> bool {
        let u = i.user;
        match (b[u].id, i.skill) {
            (0x123 | 0x102, AHRIMAN_GESTURE) => self.gesture(b, u),
            (0x123 | 0x102, AHRIMAN_WHIRL) => self.whirl(b, u),
            (id @ (0x123 | 0x102), _) => {
                let first = id == AHRIMAN[0];
                self.own.rate *= if first { 0.9 } else { 0.985 };
                let target = if first {
                    add(b[u].middle(), [0.0, -b[u].scale * b[u].h * 0.15, 0.0])
                } else {
                    b[u].point()
                };
                let eye = lerp(target, self.own.from, (self.own.rate * 0.5 + 0.75).min(1.0));
                self.look_to(eye, target);
            }
            (id @ (0x124 | 0x103), skill) => {
                let [strike, other] = NOAH_FRAMES[usize::from(id == NOAH[1])];
                let strikes = NOAH_STRIKES.contains(&skill);
                if self.frame < if strikes { strike } else { other } {
                    self.distance += if strikes { 12.5 } else { -15.0 };
                }
                self.raise();
            }
            (KAGUTSUCHI_2, 0xDD) => self.nothingness(b),
            (KAGUTSUCHI | KAGUTSUCHI_2, _) => {}
            (LUCIFER, 0x10F) => {
                if self.frame == 0 {
                    show_all(b, false);
                    b[u].shown = Some(true);
                }
                self.between(
                    ([1.35, -2119.0, -1037.58], [0.0, 0.25, 0.97]),
                    ([1.35, -263.94, -948.36], [0.0, -0.43, 0.9]),
                    self.frame as f32 / 60.0,
                );
            }
            (LUCIFER, 0x10E | 0x111) => {
                if self.frame == 0 {
                    show_all(b, true);
                }
                let from = LUCIFER_FROM[(self.own.choice & 1) as usize];
                self.between(from, LUCIFER_TO, self.frame as f32 / LUCIFER_TICKS);
            }
            _ => return false,
        }
        true
    }

    /// From Ahriman toward a view of the field, more and more slowly.
    fn gesture(&mut self, b: &mut [Body], u: usize) {
        show_all(b, true);
        let (eye, way) = GESTURES[self.own.choice.min(2) as usize];
        let end = (add(eye, way), way);
        let m = b[u].middle();
        self.own.rate *= 0.95;
        self.between(end, (m, unit(sub(m, end.0))), self.own.rate);
    }

    /// Ahriman's whirl: a view of the field, a ride along those struck, and another view.
    fn whirl(&mut self, b: &mut [Body], u: usize) {
        show_all(b, true);
        let n = self.own.ticks;
        self.own.ticks += 1;
        let t = (n as f32 - 30.0) / 100.0;
        match self.own.choice {
            0 | 2 if n < 30 => self.look(WHIRL_START.0, WHIRL_START.1),
            0 if n < 130 => {
                let at = lerp([-1449.11, -15.0, -2223.37], [1370.34, -15.0, -2046.0], t);
                let mut top = b[u].point();
                top[1] *= 0.5;
                (self.target, self.direction, self.distance) = (at, unit(sub(top, at)), 1.0);
            }
            0 => {
                let way = [-0.52, 0.0, 0.85];
                (self.direction, self.distance) = (way, 1.0);
                self.target = [way[0] * 150.0 + 1448.34, way[1] - 360.37, way[2] * 150.0 - 2173.5];
            }
            2 if n < 130 => self.between(
                ([-629.0, -47.56, -2074.99], [0.29, -0.3, 0.91]),
                ([1022.01, -66.33, -2059.21], [-0.43, -0.3, 0.85]),
                t,
            ),
            2 => self.look([935.28, -1200.02, -1921.78], [-0.35, 0.4, 0.85]),
            _ if n < 135 => self.between(
                ([-940.79, -296.85, -1616.12], [0.42, 0.03, 0.91]),
                ([-1213.17, -5.17, -2024.18], [0.39, -0.26, 0.88]),
                n as f32 / 135.0,
            ),
            _ => self.look([-1710.9, -1781.08, -1442.29], [0.55, 0.58, 0.6]),
        }
    }

    /// Kagutsuchi's second form takes everything back to nothing.
    fn nothingness(&mut self, b: &mut [Body]) {
        show_all(b, true);
        let n = self.own.ticks;
        self.own.ticks += 1;
        let (near, far) = (
            ([-85.61, -824.54, -2005.1], [0.01, 0.02, 1.0]),
            ([-29.45, -965.95, -2785.91], [0.01, 0.17, 0.99]),
        );
        let t = n as f32;
        match self.own.choice {
            0 if n < 38 => self.between(near, far, along(t / 160.0)),
            0 => self.between(
                ([845.78, -529.93, -1833.94], [-0.36, -0.02, 0.93]),
                ([-1291.44, -163.95, -2147.99], [0.43, -0.07, 0.9]),
                along((t - 38.0) / 122.0),
            ),
            _ if n < 75 => self.between(far, near, along(t / 160.0) * 0.7 + 0.3),
            1 => self.between(
                ([-1291.44, -529.93, -1833.94], [0.43, -0.02, 0.93]),
                ([845.78, -163.95, -2147.99], [-0.36, -0.07, 0.9]),
                along((t - 75.0) / 85.0),
            ),
            _ => self.between(NOTHING_LAST.0, NOTHING_LAST.1, along((t - 75.0) / 85.0)),
        }
    }

    /// A boss's skill does its work. Whether it has a shot of its own.
    pub(super) fn boss_acts(&mut self, b: &mut [Body], i: &Info, rng: &mut Rng) -> bool {
        let (u, t) = (i.user, Self::first(b, i));
        match (b[u].id, i.skill) {
            (COPIER, 0xE9) | (KAGUTSUCHI_2, 0xDD) => {}
            (SKADI, 0x9B) => {
                show_all(b, true);
                self.view(b, i, rng, &views::SKADI_QUAKE, false);
            }
            (0x102, 0xAE) => self.past(b, t, u, t, -5.0, 0.9),
            (0x103, 0xA9 | 0xAA) => self.past(b, t, u, t, 15.0, 0.85),
            (0x103 | 0x124, 0xEA) => {
                show_all(b, true);
                self.view(b, i, rng, &views::NOAH_LIGHT, false);
            }
            (0x124, 0xA9 | 0xAA) => self.noah_strikes(b, u, t, i.striking_mark),
            (KAGUTSUCHI_2, 0xDB | 0xDC) => {
                show_all(b, true);
                self.view(b, i, rng, &views::KAGUTSUCHI_PRESSES, false);
            }
            (METATRON, 0xEB) => {
                self.look([-229.65, -432.9, 260.69], [0.47, -0.28, 0.84]);
            }
            (BEELZEBUB, 0x103) => self.flies(b, i),
            (LUCIFER, 0x111) => {
                show_all(b, true);
                self.view(b, i, rng, &views::LUCIFER_ROOT, false);
            }
            (0xCB | 0x161, 0x9F) => self.over_the_user(b, i),
            (SAMAEL, 0xF2) => self.samael_strikes(b, i, rng),
            (SAMAEL, 0 | 0xA5) => self.past(b, t, u, t, 0.0, 0.55),
            (AVATAR, 0xC9) => {
                if self.dice.coin() {
                    self.over(b, i, u, t, DEG_27);
                } else {
                    self.over(b, i, t, u, DEG_20);
                }
            }
            (0x123, 0xAB) => self.past(b, t, u, t, 15.0, 0.55),
            (KAGUTSUCHI, 0xAC) => {
                show_all(b, true);
                if self.dice.coin() {
                    self.view(b, i, rng, &views::KAGUTSUCHI_STRIKES, !self.own.other_side);
                } else {
                    let (n, f) = (b[t], b[u]);
                    let up = |f: &Body| add(f.middle(), [0.0, -f.sr() * 0.5, 0.0]);
                    let turn = if f.pos[0] < n.pos[0] { -DEG_15 } else { DEG_15 };
                    self.line(&n, &f, (up(&n), up(&f)), turn, 1.25);
                    self.raise();
                }
            }
            (KAGUTSUCHI, 0xFE) => {
                show_all(b, true);
                self.view(b, i, rng, &views::KAGUTSUCHI_LIGHT, !self.own.other_side);
            }
            (KAGUTSUCHI, 0xF1) => {
                // (A choice made anew when the shot begins.)
                let _ = rng.below(3);
                self.own.choice = match (self.own.other_side, self.own.other_side && self.dice.coin()) {
                    (false, _) => 0,
                    (true, true) => 1,
                    (true, false) => 2,
                };
            }
            (id, 0) if FATES.contains(&id) => {
                pop(b, true, true);
                self.past(b, t, u, t, -12.5, 1.25);
            }
            _ => return false,
        }
        true
    }

    /// What a boss's own skill shot does as it goes on. Whether the usual moves are left out.
    pub(super) fn boss_goes_on(&mut self, b: &mut [Body], i: &Info, rng: &mut Rng) -> bool {
        let u = i.user;
        match (b[u].id, i.skill) {
            (COPIER, 0xE9) => {
                let mut target = sphere(b, true).1;
                target[1] *= 0.5;
                self.look_to([-397.4, -200.0, -1306.5], target);
                self.direction = rot_y(self.frame as f32 * -0.002_181_661_5, self.direction);
            }
            (0x123 | 0x102, AHRIMAN_GESTURE) => self.gesture(b, u),
            (0x123 | 0x102, AHRIMAN_WHIRL) => self.whirl(b, u),
            (KAGUTSUCHI_2, 0xDD) => self.nothingness(b),
            (KAGUTSUCHI, 0xF1) => self.fall_of_light(b),
            (METATRON, 0xEB) => {
                show_all(b, true);
                if self.frame == 11 {
                    match rng.below(3) {
                        0 => self.look([-733.68, -284.97, -1330.24], [0.44, 0.08, 0.89]),
                        1 => self.look([-603.26, -542.09, 1101.96], [0.39, 0.32, -0.87]),
                        _ => drop(self.view(b, i, rng, &views::AHRIMAN_STRIKES, false)),
                    }
                }
            }
            (BEELZEBUB, 0x103) => {
                if self.frame == 15 {
                    show_all(b, true);
                    let (eye, way) = FLIES_TO[rng.below(4) as usize];
                    self.look(eye, way);
                    self.fovy = DEG_45;
                }
            }
            (LUCIFER, 0x110) => self.another_world(b, rng),
            _ => return holds(&b[u], i.skill),
        }
        true
    }

    /// The great light of Kagutsuchi, seen along those it falls on.
    fn fall_of_light(&mut self, b: &mut [Body]) {
        show_all(b, true);
        let t = along(self.frame as f32 / 75.0);
        let ride = |a: (V, V), c: (V, V)| (lerp(a.0, c.0, t), lerp(a.1, c.1, t));
        let (eye, way) = match self.own.choice {
            0 => ride(
                ([-493.85, -356.29, -1867.78], [0.13, -0.01, 0.99]),
                ([694.0, -355.03, -1961.53], [-0.27, -0.01, 0.96]),
            ),
            1 => ride(
                ([112.83, -508.59, -2211.58], [-0.02, 0.06, 1.0]),
                ([-1067.72, -514.56, -2125.21], [0.4, 0.06, 0.91]),
            ),
            _ if self.frame < 75 => ([902.55, -1261.01, -1762.74], [-0.25, 0.21, 0.94]),
            _ => ([532.59, -458.54, -1988.55], [-0.18, 0.09, 0.98]),
        };
        self.look(eye, way);
    }

    /// Lucifer's other world: the view opens wide, narrows from far, and ends on him.
    fn another_world(&mut self, b: &mut [Body], rng: &mut Rng) {
        let wide = ([52.29, -196.2, -1015.08], [0.0, -0.19, 0.98]);
        let angle = |t: f32, by: f32| degrees(89.0 - t * by);
        match self.frame {
            n @ 0..=50 => {
                if n == 0 {
                    show_all(b, true);
                }
                let t = along((1.0 - n as f32 / 50.0).powi(2));
                self.between(wide, ([-28.66, -257.37, -1595.08], [0.01, -0.19, 0.98]), t);
                self.fovy = angle(t, 49.0);
            }
            n @ 51..=121 => {
                let t = along(((n - 51) as f32 / 70.0).powi(2));
                self.between(wide, ([-45.39, -4.56, -4345.14], [0.0, -0.24, 0.97]), t);
                self.fovy = angle(t, 74.0);
            }
            140 => {
                if rng.below(2) == 0 {
                    self.look([-600.62, -27.32, -1958.34], [0.19, -0.18, 0.97]);
                } else {
                    self.look([974.84, -51.93, -2024.9], [-0.3, -0.16, 0.94]);
                }
                self.fovy = DEG_45;
            }
            _ => {}
        }
    }

    /// Beelzebub's flies: he comes up before those he sends them on, seen alone at first.
    fn flies(&mut self, b: &mut [Body], i: &Info) {
        let theirs = b[Self::first(b, i)].enemy;
        let ahead = |f: &Body| if theirs { f.middle()[2] - f.sr() } else { f.middle()[2] + f.sr() };
        let edge = |a: f32, c: f32| if theirs { a.min(c) } else { a.max(c) };
        let Some(front) = side(b, theirs).map(ahead).reduce(edge) else { return };
        let n = side(b, theirs).count() as f32;
        let x = side(b, theirs).map(|f| f.middle()[0]).sum::<f32>() / n;
        let at = [x, -1.0, front];
        let u = &mut b[i.user];
        u.face(at);
        u.heading -= degrees(8.0);
        u.pos = sub(at, unit(sub(at, u.pos)).map(|v| v * 950.0));
        show_all(b, false);
        b[i.user].shown = Some(true);
        self.look([319.57, -169.19, -939.2], [-0.3, 0.0, 0.96]);
    }

    /// Noah from before the one he strikes.
    fn noah_strikes(&mut self, b: &mut [Body], u: usize, t: usize, mark: Option<V>) {
        let (ours, theirs) = (b[u].enemy, b[t].enemy);
        for f in b.iter_mut().filter(|f| f.there) {
            if f.enemy == theirs {
                f.shown = Some(true);
            } else if f.enemy == ours {
                f.shown = Some(false);
            }
        }
        let point = mark.unwrap_or_else(|| b[u].middle());
        let target = lerp(b[u].middle(), point, 0.25);
        let f = b[t];
        let size = ((f.h * 0.5 + f.r) * 0.5 * f.scale / 70.0).clamp(0.8, 2.0);
        let m = f.middle();
        let from = [m[0] + f.sr(), 0.0, m[2]];
        let way = unit(sub(from, [target[0], 0.0, target[2]])).map(|v| v * (size * 150.0 + 600.0));
        self.look_to([from[0] + way[0], -25.0, from[2] + way[2]], target);
        b[t].face(target);
    }

    fn samael_strikes(&mut self, b: &mut [Body], i: &Info, rng: &mut Rng) {
        show_all(b, true);
        pop(b, true, true);
        self.view(b, i, rng, &views::SAMAEL_STRIKES, false);
    }

    /// The shots of a boss and those it strikes, by the kind of shot. Whether one was taken.
    pub(super) fn boss_strikes(&mut self, b: &mut [Body], i: &Info, rng: &mut Rng, t: usize) -> bool {
        let (u, kind, one) = (i.user, self.info.targets, i.targets.count_ones() < 2);
        let forced = i.returned || i.poisoned;
        let v = match b[u].id {
            SAMAEL => &views::SAMAEL_STRIKES,
            0x123 | METATRON => &views::AHRIMAN_STRIKES,
            0x102 => &views::AHRIMAN_2_STRIKES,
            0x124 | 0x103 => &views::NOAH_STRIKES,
            KAGUTSUCHI => &views::KAGUTSUCHI_STRIKES,
            KAGUTSUCHI_2 => &views::KAGUTSUCHI_2_STRIKES,
            BEELZEBUB => &views::BEELZEBUB_STRIKES,
            LUCIFER => &views::LUCIFER_STRIKES,
            THOR if kind == 0 || kind == 1 && one => {
                if kind == 0 && !forced && self.dice.coin() {
                    self.those_struck(b, i, t, one);
                } else if one {
                    self.past(b, t, u, t, -5.0, 1.15);
                } else {
                    return false;
                }
                return true;
            }
            _ => return false,
        };
        match kind {
            0 if !forced && self.dice.coin() => self.those_struck(b, i, t, one),
            1 if b[u].id == BEELZEBUB && one => return false,
            0 | 1 if b[u].id == SAMAEL => self.samael_strikes(b, i, rng),
            0 | 1 => {
                show_all(b, true);
                let half = match b[u].id {
                    KAGUTSUCHI => !self.own.other_side,
                    LUCIFER if one => b[t].home[0] <= b[u].home[0],
                    LUCIFER => rng.below(2) != 0,
                    _ => false,
                };
                self.view(b, i, rng, v, half);
            }
            _ => return false,
        }
        true
    }

    fn those_struck(&mut self, b: &mut [Body], i: &Info, t: usize, one: bool) {
        if one {
            self.front(b, t, true);
        } else {
            self.targets_side(b, i);
        }
    }

    /// The shots of those who strike a boss, by the kind of shot. Whether one was taken.
    pub(super) fn boss_struck(&mut self, b: &mut [Body], i: &Info, rng: &mut Rng, t: usize) -> bool {
        let (u, kind, one) = (i.user, self.info.targets, i.targets.count_ones() < 2);
        let id = b[t].id;
        let least = match id {
            SAMAEL => (800.0, self.info.width),
            0x123 | 0x156..=0x158 => (1000.0, 1000.0),
            _ => (self.info.height, self.info.width),
        };
        if self.info.height != 0.0 {
            self.info.height = least.0;
        }
        if self.info.width != 0.0 {
            self.info.width = least.1;
        }
        let usual = |s: &mut Self, b: &mut [Body]| {
            if one || matches!(id, 0x103 | KAGUTSUCHI_2 | 0x124 | KAGUTSUCHI) {
                s.over(b, i, u, t, DEG_27);
            } else {
                s.over_the_user(b, i);
            }
        };
        let hide_ours = |b: &mut [Body]| {
            let enemy = b[u].enemy;
            b.iter_mut().filter(|f| f.there && f.enemy == enemy).for_each(|f| f.shown = Some(false));
        };
        let split = side(b, true).count() > 1;
        let v = match (id, kind) {
            (COPIER, 0..=2) => {
                if kind != 1 && !i.returned && !i.poisoned && self.dice.coin() {
                    self.those_struck(b, i, t, one && !split);
                } else if one && !split {
                    self.over(b, i, u, t, DEG_27);
                } else {
                    self.over_the_user(b, i);
                }
                return true;
            }
            (0x123, 0..=2) if one => {
                self.past(b, u, t, t, -15.0, 0.5);
                hide_ours(b);
                return true;
            }
            (LUCIFER, 0..=2 | 8 | 12) => {
                b[t].center[1] -= 75.0 / b[t].scale;
                if one {
                    self.past(b, u, t, t, -5.0, 0.25);
                } else {
                    self.over_the_user(b, i);
                }
                b[t].center[1] += 75.0 / b[t].scale;
                return true;
            }
            (0x102 | 0x103 | KAGUTSUCHI_2 | 0x123..=0x125 | METATRON | BEELZEBUB, 0..=2) => {
                usual(self, b);
                return true;
            }
            (0x123, 8) => {
                self.past(b, u, t, t, -5.0, 0.55);
                return true;
            }
            (0x102, 12) => {
                self.past(b, u, t, t, 10.0, 0.7);
                return true;
            }
            (0x123 | 0x124 | 0x103, 12) => {
                self.past(b, u, t, t, 5.0, 0.55);
                return true;
            }
            (KAGUTSUCHI | KAGUTSUCHI_2, 12) => {
                self.past(b, u, t, t, 5.0, 1.0);
                return true;
            }
            (0x123, 9) => &views::AT_AHRIMAN,
            (0x123, 10) => &views::AT_AHRIMAN_NEAR,
            (0x123, 11) => &views::AT_AHRIMAN_FAR,
            (0x102, 9) => &views::AT_AHRIMAN_2,
            (0x102, 10) => &views::AT_AHRIMAN_2_NEAR,
            (0x102, 11) => &views::AT_AHRIMAN_2_FAR,
            (0x124 | 0x103, 10) => &views::AT_NOAH_NEAR,
            (KAGUTSUCHI, 9 | 11) => &views::AT_KAGUTSUCHI,
            (KAGUTSUCHI, 10) => &views::AT_KAGUTSUCHI_NEAR,
            (KAGUTSUCHI_2, 9) => &views::AT_KAGUTSUCHI_2,
            (KAGUTSUCHI_2, 10) => &views::AT_KAGUTSUCHI_2_NEAR,
            (KAGUTSUCHI_2, 11) => &views::AT_KAGUTSUCHI_2_FAR,
            (METATRON, 9 | 11) => &views::AT_METATRON,
            (METATRON, 10) => &views::AT_METATRON_NEAR,
            (BEELZEBUB, 9 | 11) => &views::AT_BEELZEBUB,
            (BEELZEBUB, 10) => &views::AT_BEELZEBUB_NEAR,
            (LUCIFER, 9 | 11) => &views::AT_LUCIFER,
            (LUCIFER, 10) => &views::AT_LUCIFER_NEAR,
            _ => return false,
        };
        show_all(b, true);
        hide_ours(b);
        let half = b[t].home[0] <= b[u].home[0];
        self.view(b, i, rng, v, half);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hero and a boss where the reference values were taken.
    fn stage(id: u16) -> Vec<Body> {
        let mut b = vec![Body::default(); 16];
        b[0] = Body {
            there: true,
            pos: [-150.0, 0.0, -700.0],
            home: [-150.0, 0.0, -700.0],
            center: [0.0, -80.0, 0.0],
            r: 60.0,
            h: 170.0,
            scale: 1.0,
            ..Body::default()
        };
        b[4] = Body {
            there: true,
            enemy: true,
            id,
            pos: [100.0, 0.0, 900.0],
            home: [100.0, 0.0, 900.0],
            center: [0.0, -250.0, 0.0],
            r: 200.0,
            h: 600.0,
            scale: 1.2,
            mark: Some([50.0, -500.0, 800.0]),
            ..Body::default()
        };
        b
    }

    fn near(s: &Shots, target: V, direction: V, distance: f32) {
        let same = |a: V, c: V, by: f32| a.iter().zip(c).all(|(a, c)| (a - c).abs() < by);
        let close = (s.distance - distance).abs() < distance * 0.0005;
        assert!(same(s.target, target, 0.6) && same(s.direction, direction, 0.0006) && close, "{s:?}");
    }

    #[test]
    fn commands_are_given_before_the_last_bosses() {
        let (mut s, mut b) = (Shots::default(), stage(LUCIFER));
        s.before_a_boss(&mut b, 0, 4);
        near(&s, [100.0, -40.0, 400.0], [0.22027, 0.11014, 0.9692], 1684.96);
        assert!((s.fovy - 0.87266).abs() < 1e-4);
        let mut b = stage(AHRIMAN[0]);
        s.before_a_boss(&mut b, 0, 4);
        near(&s, [100.0, -48.0, 900.0], [0.15398, 0.07206, 0.98544], 2573.63);
    }

    #[test]
    fn one_is_seen_past_the_other() {
        let (mut s, mut b) = (Shots::default(), stage(AHRIMAN[1]));
        s.past(&mut b, 0, 4, 0, -5.0, 0.9);
        near(&s, [-25.0, -145.0, 100.0], [0.06762, -0.04319, 0.99678], 1500.46);
        s.past(&mut b, 4, 0, 0, 10.0, 0.7);
        near(&s, [-25.0, -235.0, 100.0], [0.01904, 0.22274, -0.97469], 1125.35);
        let up = |f: &Body| add(f.middle(), [0.0, -f.sr() * 0.5, 0.0]);
        s.line(&b[0].clone(), &b[4].clone(), (up(&b[0]), up(&b[4])), DEG_15, 1.25);
        near(&s, [-25.0, -265.0, 100.0], [0.39761, -0.18801, 0.89808], 2158.59);
    }

    #[test]
    fn noah_is_seen_from_before_the_one_he_strikes() {
        let (mut s, mut b) = (Shots::default(), stage(NOAH[0]));
        b[0].h = 160.0;
        s.noah_strikes(&mut b, 4, 0, Some([50.0, -500.0, 800.0]));
        near(&s, [87.5, -350.0, 875.0], [0.11092, -0.13786, 0.98422], 2357.48);
        assert!(b[0].shown == Some(true) && b[4].shown == Some(false));
    }

    #[test]
    fn ahriman_is_closed_in_on_and_rides_go_along() {
        let (mut s, mut b) = (Shots::default(), stage(AHRIMAN[0]));
        let i = |skill| Info { user: 4, targets: 1, skill, ..Info::default() };
        (s.own.from, s.own.rate) = (AHRIMAN_FROM[1], 1.0);
        (0..25).for_each(|_| assert!(s.boss_opening(&mut b, &i(0x50))));
        near(&s, [100.0, -408.0, 900.0], [0.43099, -0.059, 0.90043], 1573.14);
        (s.own.choice, s.own.ticks) = (0, 66);
        s.whirl(&mut b, 4);
        near(&s, [-434.11, -15.0, -2159.5], [0.16094, -0.07812, 0.98387], 1.0);
        (s.own.choice, s.own.rate) = (1, 1.0);
        (0..21).for_each(|_| s.gesture(&mut b, 4));
        near(&s, [424.19, -374.6, -940.46], [-0.2173, 0.05974, 0.97479], 1.0);
        b[4].id = AHRIMAN[1];
        (s.own.from, s.own.rate) = (AHRIMAN_2_FROM[1], 1.0);
        (0..60).for_each(|_| assert!(s.boss_opening(&mut b, &i(0x50))));
        near(&s, [50.0, -500.0, 800.0], [0.46875, -0.10198, 0.87742], 1735.55);
    }

    #[test]
    fn another_world_opens_and_narrows() {
        let (mut s, mut b, mut rng) = (Shots::default(), stage(LUCIFER), Rng::seeded(1));
        for (frame, target, way, angle) in [
            (26, [33.639, -210.29, -1148.7], [0.0023, -0.19, 0.98], 1.3563),
            (62, [49.878, -191.47, -1097.3], [0.0, -0.19123, 0.97975], 1.5214),
            (110, [-17.103, -60.057, -3380.8], [0.0, -0.22552, 0.9729], 0.63582),
        ] {
            s.frame = frame;
            s.another_world(&mut b, &mut rng);
            near(&s, target, way, 1.0);
            assert!((s.fovy - angle).abs() < 1e-3);
        }
    }

    #[test]
    fn every_view_is_a_view() {
        let (mut s, mut b, mut rng) = (Shots::default(), stage(KAGUTSUCHI), Rng::seeded(3));
        let i = Info { user: 0, targets: 1 << 4, ..Info::default() };
        for id in [0x102, 0x103, 0x108, 0x123, 0x124, 0x125, 0x156, 0x157, 0x158] {
            b[4].id = id;
            for kind in 0..=12 {
                s.info.targets = kind;
                let taken = s.boss_struck(&mut b, &i, &mut rng, 4);
                let plain = matches!((id, kind), (0x103 | 0x124, 9 | 11) | (0x156 | 0x157, 12));
                let none = matches!(kind, 3..=8) && !matches!((id, kind), (0x123 | 0x158, 8));
                assert!(taken != (plain || none), "{id:x} {kind}");
                assert!(!taken || (len(s.direction) - 1.0).abs() < 0.03, "{id:x} {kind} {:?}", s.direction);
            }
        }
    }
}
