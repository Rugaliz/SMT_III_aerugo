//! The field's collision: faces that stop the player and the follow camera, and areas on the ground.

use crate::blocks::block_of;
use crate::scene_files::{FaceNames, FieldFace};

type Vec3 = [f32; 3];

/// Face attributes that make a face an area instead of something solid.
const AREAS: u32 = 0x40 | 0x100 | 0x200 | 0x400 | 0x800 | 0x1000 | 0x2000 | 0x4000 | 0x8000;
/// An area that is a slope.
const SLOPE: u32 = 0x100;
/// Areas that name the floor, the place, and the area the player is in.
const FLOOR_NAME: u32 = 0x40;
const PLACE_NAME: u32 = 0x1000;
const AREA_NAME: u32 = 0x800;
/// Areas that put an encounter pack in force.
const ENCOUNTERS: u32 = 0x2000;
/// Areas that say what the ground is made of.
const GROUND: u32 = 0x200;
/// Areas checked before the area names and slopes, which they rule out: encounters, footsteps, sky and water,
/// and a kind with no effect here; and one checked between the area names and the slopes.
const BEFORE_NAMES: u32 = 0x2000 | 0x200 | 0x8000 | 0x400;
const BEFORE_SLOPES: u32 = 0x4000;
/// Names are numbered below this; others are no name.
const NAMES: u32 = 0x40;
/// Faces the camera passes through, and those it only makes transparent.
const CAMERA_FREE: u32 = 0xA01;
const CAMERA_FADES: u32 = 0x400;
/// Sight is blocked this far beyond a face's edges too.
const SIGHT_REACH: f32 = 70.0;
/// How far from faces a body stays: floors and the others.
const FLOOR_REACH: f32 = 45.0;
const REACH: f32 = 60.0;
/// How far above the feet a body is checked.
const BODY_HEIGHT: f32 = 35.0;
/// A face whose normal points up at least this much is a floor (y points down).
const FLOOR_NORMAL: f32 = -0.75;
/// The camera's distance from faces.
const CAMERA_REACH: f32 = 2.0;
/// Movements shorter than this are not checked.
const STILL: f32 = 0.1;
/// Distances to a face's edges below this count as outside.
const OUTSIDE: f32 = 0.001;
/// Length of the planes standing on a face's edges.
const EDGE_HEIGHT: f32 = 10.0;
/// Plane components closer to zero than this are zero.
const TINY: f32 = 0.0001;
/// The flattest floors come first.
const FLAT: f32 = -0.98;

fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn add(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] + b[i])
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] - b[i])
}

fn along(a: Vec3, n: Vec3, t: f32) -> Vec3 {
    std::array::from_fn(|i| a[i] + n[i] * t)
}

/// The unit normal of the plane through three points.
fn normal(a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let (e, f) = (sub(b, a), sub(c, b));
    let n = [e[1] * f[2] - f[1] * e[2], e[2] * f[0] - f[2] * e[0], e[0] * f[1] - f[0] * e[1]];
    let len = dot(n, n).sqrt();
    n.map(|v| {
        let v = v / len;
        if len <= 0.0 || v.abs() < TINY { 0.0 } else { v }
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Plane {
    normal: Vec3,
    distance: f32,
}

impl Plane {
    fn height(&self, p: Vec3) -> f32 {
        dot(p, self.normal) - self.distance
    }
}

/// A face, prepared for checks.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    attributes: u32,
    names: FaceNames,
    corners: Vec<Vec3>,
    plane: Plane,
    /// The axis the face looks along most.
    axis: usize,
    edges: Vec<Plane>,
    /// Bounds in the two other axes.
    min: [f32; 2],
    max: [f32; 2],
    /// The block of the person it stands around (0 or less: none; set people bits leave it out).
    person: i32,
    /// The area's piece it belongs to (scripts switch their walls off).
    piece: Option<i32>,
    /// Which of the models that move it belongs to.
    mover: Option<usize>,
}

impl Face {
    pub fn middle(&self) -> Vec3 {
        let n = self.corners.len().max(1) as f32;
        std::array::from_fn(|k| self.corners.iter().map(|c| c[k]).sum::<f32>() / n)
    }

    /// The height of `p` over the face's plane.
    pub fn height(&self, p: Vec3) -> f32 {
        self.plane.height(p)
    }

    /// Whether `p`, seen along the face's axis, is on the face.
    pub fn covers(&self, mut p: Vec3) -> bool {
        p[self.axis] = 0.0;
        self.edges.iter().all(|e| e.height(p) >= 0.0)
    }

    pub fn new(f: &FieldFace) -> Self {
        let c = &f.corners;
        let n = normal(c[0], c[1], c[2]);
        let [x, y, z] = n.map(f32::abs);
        let axis = if x >= y && x >= z {
            0
        } else if y >= x && y >= z {
            1
        } else {
            2
        };
        let flat = |mut p: Vec3| {
            p[axis] = 0.0;
            p
        };
        let others = other_axes(axis);
        let bound = |i: usize, pick: fn(f32, f32) -> f32| {
            c.iter().map(|p| p[others[i]]).reduce(pick).unwrap_or_default()
        };
        let count = c.len() as f32;
        let centre = flat(std::array::from_fn(|i| c.iter().map(|p| p[i]).sum::<f32>() / count));
        let edges = (0..c.len()).map(|i| {
            let (a, b) = (flat(c[i]), flat(c[(i + 1) % c.len()]));
            let mut up = b;
            up[axis] += EDGE_HEIGHT;
            let n = normal(a, b, up);
            let e = Plane { normal: n, distance: dot(n, a) };
            // Inside is in front of every edge.
            if e.height(centre) < 0.0 {
                let n = n.map(|v| -v);
                return Plane { normal: n, distance: dot(n, a) };
            }
            e
        });
        Self {
            attributes: f.attributes,
            names: f.names,
            plane: Plane { normal: n, distance: dot(n, c[0]) },
            axis,
            edges: edges.collect(),
            min: [bound(0, f32::min), bound(1, f32::min)],
            max: [bound(0, f32::max), bound(1, f32::max)],
            person: 0,
            piece: None,
            mover: None,
            corners: c.clone(),
        }
    }

    /// Which of the five groups of an object's faces this one belongs to.
    fn group(&self) -> Option<u32> {
        let [x, y, z] = self.plane.normal.map(f32::abs);
        let ny = self.plane.normal[1];
        let upright = x < y && z < y && ny <= 0.0;
        if upright && ny <= FLAT {
            Some(0)
        } else if upright {
            Some(1)
        } else if y <= x && z <= x {
            Some(2)
        } else if x < z && y <= z {
            Some(3)
        } else if x <= y && z <= y && ny > 0.0 {
            Some(4)
        } else {
            None
        }
    }

    /// How near a body at `p` may come to the face, when it is beside it within `reach`: `reach`, or less
    /// beyond an edge (`corner` is the reach there).
    fn reach(&self, p: Vec3, reach: f32, corner: f32) -> Option<f32> {
        let mut flat = p;
        flat[self.axis] = 0.0;
        let q = other_axes(self.axis).map(|i| p[i]);
        let mut near = reach;
        for e in &self.edges {
            let d = e.height(flat);
            if d + reach < 0.0 || (0..2).any(|i| q[i] < self.min[i] - reach || q[i] > self.max[i] + reach) {
                return None;
            }
            if d < 0.0 {
                near = d + corner;
            }
        }
        (near >= OUTSIDE).then_some(near)
    }
}

fn other_axes(axis: usize) -> [usize; 2] {
    match axis {
        0 => [1, 2],
        1 => [0, 2],
        _ => [0, 1],
    }
}

/// What a body checked against the collision found last.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Body {
    old: Vec3,
    /// The floor and the slope it is on.
    pub floor: Option<usize>,
    pub slope: Option<usize>,
    /// The name of the place it is on (found anew by every check), and of the area it last walked into.
    pub place: Option<u8>,
    pub area: Option<u8>,
    /// The automap blocks of the area faces the last check moved it over.
    pub blocks: Vec<u8>,
    /// The encounter pack of the last encounter area the last move was on (0: none; kept while not moving).
    pub encounters: i32,
    /// The kind of ground it is on (0: none is named; found anew by every check).
    pub ground: u8,
}

/// A name's number, if it is one.
fn name(n: u32) -> Option<u8> {
    (n < NAMES).then_some(n as u8)
}

impl Body {
    /// Something it stands on took it along.
    pub fn carry(&mut self, by: Vec3) {
        for (o, b) in self.old.iter_mut().zip(by) {
            *o += b;
        }
    }

    /// What an area face it is on tells it. Whether the face was one that names something.
    fn read_names(&mut self, f: &Face) -> bool {
        let a = f.attributes;
        if a & FLOOR_NAME != 0 {
            let b = u32::from(f.names.floor);
            self.place = name((b >> 4) + (b & 0xF) * 10);
        } else if a & PLACE_NAME != 0 {
            self.place = name(u32::from(f.names.place));
        } else if a & ENCOUNTERS != 0 {
            self.encounters = i32::from(f.names.encounters);
        } else if a & GROUND != 0 {
            self.ground = f.names.ground;
        } else if a & BEFORE_NAMES == 0 && a & AREA_NAME != 0 {
            self.blocks.push(f.names.block);
            if f.names.area != 0 {
                self.area = name(u32::from(f.names.area));
            }
        } else {
            return false;
        }
        true
    }
}

/// The collision of an area.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Collision {
    faces: Vec<Face>,
    /// People's blocks whose bit is set: their faces are left out.
    pub hidden_people: Vec<i32>,
    /// Likewise the pieces of the area.
    pub off_pieces: Vec<i32>,
    /// The models walls move with, and how far each is from its place.
    movers: Vec<(String, Vec3)>,
}

/// The faces of the walls set around a person or box: corners (by index of the eight) and their attributes.
const PRISM_FACES: [[usize; 4]; 4] = [[0, 1, 5, 4], [1, 3, 7, 5], [3, 2, 6, 7], [2, 0, 4, 6]];
const PRISM_ATTRIBUTES: u32 = 0x80;
/// Faces that carry those on them along.
const CARRIES: u32 = 0x80;

impl Collision {
    pub fn new(objects: &[Vec<FieldFace>]) -> Self {
        let mut faces = Vec::new();
        for o in objects {
            let all: Vec<Face> = o.iter().filter(|f| f.corners.len() >= 3).map(Face::new).collect();
            for g in 0..5 {
                faces.extend(all.iter().filter(|f| f.group() == Some(g)).cloned());
            }
        }
        Self { faces, ..Self::default() }
    }

    /// The walls of objects of these names, each a piece by the number in its name, and the models they move with.
    pub fn of_pieces(objects: &[Vec<FieldFace>], names: &[String], models: &[String]) -> Self {
        let mut all = Self::default();
        for (i, o) in objects.iter().enumerate() {
            let piece = names.get(i).map(|n| block_of(n));
            let mover = models.get(i).filter(|m| !m.is_empty()).map(|m| {
                all.movers.iter().position(|(n, _)| n == m).unwrap_or_else(|| {
                    all.movers.push((m.clone(), [0.0; 3]));
                    all.movers.len() - 1
                })
            });
            let own = Self::new(std::slice::from_ref(o)).faces;
            all.faces.extend(own.into_iter().map(|f| Face { piece, mover, ..f }));
        }
        all
    }

    /// Set walls around `at`, `half` out each way and `height` up from it (y down), for a person of block `person` (0 or
    /// less: none).
    pub fn add_prism(&mut self, at: Vec3, half: f32, height: f32, person: i32) {
        let [x, y, z] = at;
        let corner = |i: usize| {
            let cx = if i & 1 == 0 { x - half } else { x + half };
            let cy = if i & 4 == 0 { y - height } else { y };
            let cz = if i & 2 == 0 { z + half } else { z - half };
            [cx, cy, cz]
        };
        let faces: Vec<Face> = PRISM_FACES
            .iter()
            .map(|f| {
                let corners = f.iter().map(|&i| corner(i)).collect();
                let face = FieldFace { attributes: PRISM_ATTRIBUTES, corners, ..FieldFace::default() };
                Face { person, ..Face::new(&face) }
            })
            .collect();
        for g in 0..5 {
            self.faces.extend(faces.iter().filter(|f| f.group() == Some(g)).cloned());
        }
    }

    /// Put the models that move walls where `at` says they are (none: in place).
    pub fn move_pieces(&mut self, at: impl Fn(&str) -> Option<Vec3>) {
        for (name, offset) in &mut self.movers {
            *offset = at(name).unwrap_or_default();
        }
    }

    /// How far a face is from its place.
    fn offset(&self, f: &Face) -> Vec3 {
        f.mover.map_or([0.0; 3], |m| self.movers[m].1)
    }

    /// The model that carries someone at `to` (the feet), and how far it is from its place.
    pub fn carrier(&self, to: Vec3) -> Option<(usize, Vec3)> {
        let pos = [to[0], to[1] - BODY_HEIGHT, to[2]];
        let on = |f: &&Face| {
            let at = sub(pos, self.offset(f));
            f.attributes & CARRIES != 0
                && !self.left_out(f)
                && f.plane.height(at).abs() < FLOOR_REACH
                && f.reach(at, FLOOR_REACH, FLOOR_REACH).is_some()
        };
        // The last such face counts, whether it moves or not.
        let m = self.faces.iter().rfind(on)?.mover?;
        Some((m, self.movers[m].1))
    }

    /// How far model `mover` is from its place.
    pub fn carried_to(&self, mover: usize) -> Vec3 {
        self.movers.get(mover).map_or([0.0; 3], |m| m.1)
    }

    fn switched_off(&self, f: &Face) -> bool {
        f.piece.is_some_and(|p| self.off_pieces.contains(&p))
    }

    fn left_out(&self, f: &Face) -> bool {
        f.person > 0 && self.hidden_people.contains(&f.person) || self.switched_off(f)
    }

    /// Move a body to `to` (the feet). Where it ends up when it touches something.
    pub fn check(&self, body: &mut Body, to: Vec3) -> Option<Vec3> {
        (body.floor, body.slope, body.place) = (None, None, None);
        body.ground = 0;
        body.blocks.clear();
        let mut pos = to;
        pos[1] -= BODY_HEIGHT;
        let way = sub(pos, body.old);
        if dot(way, way).sqrt() < STILL {
            return None;
        }
        body.encounters = 0;
        // The faces looking along the way the body moves least come last.
        let last = if way[0].abs() > way[2].abs() { 0 } else { 2 };
        let mut hit = false;
        let mut standing = false;
        for pass in [false, true] {
            for (i, f) in self.faces.iter().enumerate() {
                if (f.axis == last) != pass || self.left_out(f) {
                    continue;
                }
                let shift = self.offset(f);
                let at = sub(pos, shift);
                let height = f.plane.height(at);
                let solid = f.attributes & AREAS == 0;
                let reach = if f.axis == 1 { FLOOR_REACH } else { REACH };
                if height.abs() >= reach {
                    continue;
                }
                let Some(mut near) = f.reach(at, reach, reach) else { continue };
                if !solid {
                    let a = f.attributes;
                    if !body.read_names(f)
                        && a & (BEFORE_NAMES | AREA_NAME | BEFORE_SLOPES) == 0
                        && a & SLOPE != 0
                    {
                        body.slope = Some(i);
                    }
                    continue;
                }
                let n = f.plane.normal;
                let on = add(along(at, n, -height), shift);
                if n[1] < FLOOR_NORMAL {
                    body.floor = Some(i);
                    if standing && height.abs() > near {
                        near = height.abs();
                    }
                    pos = along(on, n, near);
                    pos[1] -= 1.0;
                    if near == reach {
                        standing = true;
                    }
                } else {
                    if height < 0.0 {
                        continue;
                    }
                    pos = along(on, n, near.max(height.abs()));
                }
                hit = true;
            }
        }
        body.old = pos;
        hit.then_some(pos)
    }

    /// Which way face `i` faces.
    pub fn normal(&self, i: usize) -> Vec3 {
        self.faces[i].plane.normal
    }

    /// As [`check`](Self::check) on the overview, where walls are felt from `reach` on and the ground does not
    /// push.
    pub fn check_overview(&self, body: &mut Body, to: Vec3, reach: f32) -> Option<Vec3> {
        body.place = None;
        let mut pos = to;
        pos[1] -= BODY_HEIGHT;
        let way = sub(pos, body.old);
        if dot(way, way).sqrt() < STILL {
            return None;
        }
        body.encounters = 0;
        let last = if way[0].abs() > way[2].abs() { 0 } else { 2 };
        let mut hit = false;
        for pass in [false, true] {
            for (i, f) in self.faces.iter().enumerate() {
                if (f.axis == last) != pass || self.left_out(f) {
                    continue;
                }
                let height = f.plane.height(pos);
                if height.abs() >= reach {
                    continue;
                }
                let corner = if f.axis == 1 { FLOOR_REACH } else { reach };
                let Some(near) = f.reach(pos, reach, corner) else { continue };
                if f.attributes & AREAS != 0 {
                    body.read_names(f);
                    continue;
                }
                let n = f.plane.normal;
                if f.axis == 1 {
                    let y = (f.plane.distance - n[0] * pos[0] - n[2] * pos[2]) / n[1];
                    pos[1] = y - BODY_HEIGHT;
                    body.floor = Some(i);
                } else if height < 0.0 {
                    continue;
                } else {
                    pos = along(along(pos, n, -height), n, near.max(height));
                }
                hit = true;
            }
        }
        body.old = pos;
        hit.then_some(pos)
    }

    /// Move a camera at `eye` looking at `at` in front of the faces between them. `tilted` cameras are kept in
    /// front of floors too.
    pub fn camera(&self, eye: Vec3, at: Vec3, tilted: bool) -> Vec3 {
        let mut eye = eye;
        for f in &self.faces {
            if !tilted && f.axis == 1 && f.attributes & SLOPE == 0 {
                continue;
            }
            if f.attributes & CAMERA_FREE != 0 || self.switched_off(f) {
                continue;
            }
            let shift = self.offset(f);
            let (from, to) = (f.plane.height(sub(eye, shift)), f.plane.height(sub(at, shift)));
            if (from < 0.0) == (to < 0.0) {
                continue;
            }
            let whole = from.abs() + to.abs();
            let way = sub(at, eye);
            let on = along(eye, way, from.abs() / whole);
            let Some(near) = f.reach(sub(on, shift), CAMERA_REACH, CAMERA_REACH) else { continue };
            if f.attributes & CAMERA_FADES == 0 {
                eye = along(eye, way, (from.abs() + near) / whole);
            }
        }
        eye
    }

    /// Whether no face stands between two places (floors do not count, slopes do).
    pub fn clear(&self, from: Vec3, to: Vec3) -> bool {
        !self.faces.iter().any(|f| {
            if (f.axis == 1 && f.attributes & SLOPE == 0)
                || f.attributes & (CAMERA_FREE | CAMERA_FADES) != 0
                || self.left_out(f)
            {
                return false;
            }
            let shift = self.offset(f);
            let (from, to) = (sub(from, shift), sub(to, shift));
            let (a, b) = (f.plane.height(from), f.plane.height(to));
            (a < 0.0) != (b < 0.0) && {
                let on = along(from, sub(to, from), a.abs() / (a.abs() + b.abs()));
                f.reach(on, SIGHT_REACH, SIGHT_REACH).is_some()
            }
        })
    }

    /// The height of the plane of face `i` at (x, z).
    pub fn height_at(&self, i: usize, x: f32, z: f32) -> Option<f32> {
        let f = self.faces.get(i)?;
        let n = f.plane.normal;
        (n[1] != 0.0).then(|| (f.plane.distance - n[0] * x - n[2] * z) / n[1])
    }

    pub fn face_count(&self) -> usize {
        self.faces.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moving_floor_carries() {
        let corners =
            vec![[-200.0, 0.0, -200.0], [200.0, 0.0, -200.0], [200.0, 0.0, 200.0], [-200.0, 0.0, 200.0]];
        let mut floor = FieldFace { corners, attributes: CARRIES, ..FieldFace::default() };
        if Face::new(&floor).plane.normal[1] > 0.0 {
            floor.corners.reverse();
        }
        let mut c = Collision::of_pieces(&[vec![floor]], &["01all_d01".into()], &["md_01all_d01".into()]);
        assert_eq!(c.carrier([0.0, 10.0, 0.0]), Some((0, [0.0; 3])));
        c.move_pieces(|_| Some([0.0, -300.0, 0.0]));
        assert_eq!(c.carrier([0.0, 10.0, 0.0]), None);
        assert_eq!(c.carrier([0.0, -290.0, 0.0]), Some((0, [0.0, -300.0, 0.0])));
        let mut body = Body { old: [50.0, -345.0, 0.0], ..Body::default() };
        let to = c.check(&mut body, [0.0, -290.0, 0.0]).unwrap();
        assert!((to[1] + 346.0).abs() < 0.01, "{to:?}");
    }

    #[test]
    fn a_switched_off_piece_lets_through() {
        let at = |x: f32, y: f32| [x, y, 100.0];
        let corners = vec![at(-200.0, -300.0), at(200.0, -300.0), at(200.0, 0.0), at(-200.0, 0.0)];
        let wall = vec![FieldFace { corners, ..FieldFace::default() }];
        let mut c = Collision::of_pieces(&[wall], &["atari_hoji_01".into()], &["md_hoji_01".into()]);
        let sees = |c: &Collision| c.clear([0.0, -100.0, 0.0], [0.0, -100.0, 200.0]);
        assert!(!sees(&c));
        c.move_pieces(|n| (n == "md_hoji_01").then_some([0.0, 400.0, 0.0]));
        assert!(sees(&c));
        c.move_pieces(|_| None);
        c.off_pieces = vec![2];
        assert!(!sees(&c));
        c.off_pieces = vec![1];
        assert!(sees(&c));
    }

    fn face(corners: [Vec3; 4]) -> FieldFace {
        FieldFace { corners: corners.to_vec(), ..FieldFace::default() }
    }

    /// A floor at height 0 and a wall at z = -1000 looking towards +z.
    fn room() -> Collision {
        let floor = face([
            [-2000.0, 0.0, 2000.0],
            [-2000.0, 0.0, -2000.0],
            [2000.0, 0.0, -2000.0],
            [2000.0, 0.0, 2000.0],
        ]);
        let wall = face([
            [-2000.0, 0.0, -1000.0],
            [-2000.0, -500.0, -1000.0],
            [2000.0, -500.0, -1000.0],
            [2000.0, 0.0, -1000.0],
        ]);
        Collision::new(&[vec![wall, floor]])
    }

    #[test]
    fn area_faces_name_the_place_and_the_area() {
        // Flat areas: one naming an area, one a floor (0x21: units 2 in the high nibble, tens 1 in the low: 12).
        let at = |y: f32| [[-500.0, y, 500.0], [-500.0, y, -500.0], [500.0, y, -500.0], [500.0, y, 500.0]];
        let area = FieldFace {
            attributes: AREA_NAME,
            names: FaceNames { area: 5, ..FaceNames::default() },
            ..face(at(-30.0))
        };
        let floor = FieldFace {
            attributes: FLOOR_NAME,
            names: FaceNames { floor: 0x21, ..FaceNames::default() },
            ..face(at(-30.0))
        };
        let c = Collision::new(&[vec![area]]);
        let mut b = Body::default();
        c.check(&mut b, [0.0, 0.0, 0.0]);
        assert_eq!((b.place, b.area), (None, Some(5)));
        let c = Collision::new(&[vec![floor]]);
        c.check(&mut b, [0.0, 0.0, 100.0]);
        assert_eq!((b.place, b.area), (Some(12), Some(5)));
        // Standing still: no place, the area stays.
        c.check(&mut b, [0.0, 0.0, 100.0]);
        assert_eq!((b.place, b.area), (None, Some(5)));
    }

    #[test]
    fn the_overview_keeps_marks_on_the_ground_and_off_walls() {
        let c = room();
        let mut b = Body::default();
        let p = c.check_overview(&mut b, [0.0, 20.0, 0.0], 25.0).unwrap();
        assert_eq!(p, [0.0, -BODY_HEIGHT, 0.0]);
        let p = c.check_overview(&mut b, [0.0, 20.0, -990.0], 25.0).unwrap();
        assert_eq!(p, [0.0, -BODY_HEIGHT, -975.0]);
        assert!(c.check_overview(&mut b, [0.0, -100.0, 0.0], 25.0).is_none());
    }

    #[test]
    fn floors_hold_bodies_up_and_walls_keep_their_distance() {
        let c = room();
        assert_eq!(c.faces[0].plane.normal, [0.0, -1.0, 0.0]);
        assert_eq!(c.faces[1].plane.normal, [0.0, 0.0, 1.0]);
        let mut b = Body::default();
        let p = c.check(&mut b, [0.0, 10.0, 0.0]).unwrap();
        assert_eq!(p, [0.0, -46.0, 0.0]);
        assert_eq!(b.floor, Some(0));
        let p = c.check(&mut b, [0.0, 8.0, -980.0]).unwrap();
        assert_eq!(p[2], -940.0);
        // In the air, nothing is touched.
        assert!(c.check(&mut b, [0.0, -100.0, 0.0]).is_none());
    }

    #[test]
    fn cameras_stay_in_front_of_walls() {
        let c = room();
        let eye = c.camera([0.0, -170.0, -1500.0], [0.0, -150.0, 0.0], false);
        assert!((eye[2] + 998.0).abs() < 1e-3, "{eye:?}");
    }

    #[test]
    fn planes_have_heights() {
        assert_eq!(room().height_at(0, 10.0, 20.0), Some(0.0));
    }
}
