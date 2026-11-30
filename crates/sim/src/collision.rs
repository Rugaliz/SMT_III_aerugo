//! The field's collision: faces that stop the player and the follow camera, and areas on the ground.

use crate::scene_files::FieldFace;

type Vec3 = [f32; 3];

/// Face attributes that make a face an area instead of something solid.
const AREAS: u32 = 0x40 | 0x100 | 0x200 | 0x400 | 0x800 | 0x1000 | 0x2000 | 0x4000 | 0x8000;
/// An area that is a slope.
const SLOPE: u32 = 0x100;
/// Faces the camera passes through, and those it only makes transparent.
const CAMERA_FREE: u32 = 0xA01;
const CAMERA_FADES: u32 = 0x400;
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
    corners: Vec<Vec3>,
    plane: Plane,
    /// The axis the face looks along most.
    axis: usize,
    edges: Vec<Plane>,
    /// Bounds in the two other axes.
    min: [f32; 2],
    max: [f32; 2],
}

impl Face {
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
            plane: Plane { normal: n, distance: dot(n, c[0]) },
            axis,
            edges: edges.collect(),
            min: [bound(0, f32::min), bound(1, f32::min)],
            max: [bound(0, f32::max), bound(1, f32::max)],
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
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Body {
    old: Vec3,
    /// The floor and the slope it is on.
    pub floor: Option<usize>,
    pub slope: Option<usize>,
}

/// The collision of an area.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Collision {
    faces: Vec<Face>,
}

impl Collision {
    pub fn new(objects: &[Vec<FieldFace>]) -> Self {
        let mut faces = Vec::new();
        for o in objects {
            let all: Vec<Face> = o.iter().filter(|f| f.corners.len() >= 3).map(Face::new).collect();
            for g in 0..5 {
                faces.extend(all.iter().filter(|f| f.group() == Some(g)).cloned());
            }
        }
        Self { faces }
    }

    /// Move a body to `to` (the feet). Where it ends up when it touches something.
    pub fn check(&self, body: &mut Body, to: Vec3) -> Option<Vec3> {
        (body.floor, body.slope) = (None, None);
        let mut pos = to;
        pos[1] -= BODY_HEIGHT;
        let way = sub(pos, body.old);
        if dot(way, way).sqrt() < STILL {
            return None;
        }
        // The faces looking along the way the body moves least come last.
        let last = if way[0].abs() > way[2].abs() { 0 } else { 2 };
        let mut hit = false;
        let mut standing = false;
        for pass in [false, true] {
            for (i, f) in self.faces.iter().enumerate() {
                if (f.axis == last) != pass {
                    continue;
                }
                let height = f.plane.height(pos);
                let solid = f.attributes & AREAS == 0;
                let reach = if solid && f.axis == 1 { FLOOR_REACH } else { REACH };
                if height.abs() >= reach {
                    continue;
                }
                let corner = if f.axis == 1 { FLOOR_REACH } else { reach };
                let Some(mut near) = f.reach(pos, reach, corner) else { continue };
                if !solid {
                    if f.attributes & SLOPE != 0 {
                        body.slope = Some(i);
                    }
                    continue;
                }
                let n = f.plane.normal;
                let on = along(pos, n, -height);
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

    /// As [`check`](Self::check) on the overview, where walls are felt from `reach` on and the ground does not
    /// push.
    pub fn check_overview(&self, body: &mut Body, to: Vec3, reach: f32) -> Option<Vec3> {
        let mut pos = to;
        pos[1] -= BODY_HEIGHT;
        let way = sub(pos, body.old);
        if dot(way, way).sqrt() < STILL {
            return None;
        }
        let last = if way[0].abs() > way[2].abs() { 0 } else { 2 };
        let mut hit = false;
        for pass in [false, true] {
            for f in &self.faces {
                if (f.axis == last) != pass || f.attributes & AREAS != 0 {
                    continue;
                }
                let height = f.plane.height(pos);
                if height.abs() >= reach {
                    continue;
                }
                let corner = if f.axis == 1 { FLOOR_REACH } else { reach };
                let Some(near) = f.reach(pos, reach, corner) else { continue };
                let n = f.plane.normal;
                if f.axis == 1 {
                    let y = (f.plane.distance - n[0] * pos[0] - n[2] * pos[2]) / n[1];
                    pos[1] = y - BODY_HEIGHT;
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
            if f.attributes & CAMERA_FREE != 0 {
                continue;
            }
            let (from, to) = (f.plane.height(eye), f.plane.height(at));
            if (from < 0.0) == (to < 0.0) {
                continue;
            }
            let whole = from.abs() + to.abs();
            let way = sub(at, eye);
            let on = along(eye, way, from.abs() / whole);
            let Some(near) = f.reach(on, CAMERA_REACH, CAMERA_REACH) else { continue };
            if f.attributes & CAMERA_FADES == 0 {
                eye = along(eye, way, (from.abs() + near) / whole);
            }
        }
        eye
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

    fn face(corners: [Vec3; 4]) -> FieldFace {
        FieldFace { attributes: 0, corners: corners.to_vec() }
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
