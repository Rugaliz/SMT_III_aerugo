//! Areas on the ground of a field: the ones that start scripts and the doors.

use crate::collision::Face;
use crate::process::ProcessId;
use crate::scene::turned;
use crate::scene_files::{AreaShape, FieldFace, FieldObjects, Placement};

type Vec3 = [f32; 3];

/// How far above the player's feet areas are checked.
const BODY: f32 = 45.0;
/// How far around the player round areas reach them.
const PLAYER_SIZE: f32 = 30.0;
/// Round areas are noticed from this near when faced.
const BALL_NEAR: f32 = 200.0;
/// A box is faced from this much of its front on.
const FRONT: f32 = 0.01;

#[derive(Clone, Debug)]
enum Shape {
    Ball(Vec3, f32),
    Wall(Face),
    Box { centre: Vec3, axes: [Vec3; 3], half: Vec3, front: Vec3 },
}

/// An area.
#[derive(Clone, Debug)]
pub struct Area {
    /// The name of its point.
    pub name: String,
    /// The script procedure it starts, and the process running it.
    pub script: Option<String>,
    pub process: Option<ProcessId>,
    /// The treasure number of a treasure box's area.
    pub treasure: Option<u32>,
    /// The block of the person a talk area stands around (its bit set: the area does nothing).
    pub person: Option<i32>,
    /// The way a wall was last walked through.
    crossed: i32,
    /// The way its point is turned (degrees): on stairs, the way they lead.
    pub turn: f32,
    shape: Shape,
}

impl Area {
    /// A ball-shaped area around `centre` that starts `script` (a treasure box's).
    pub fn ball(name: &str, centre: Vec3, radius: f32, script: &str, treasure: u32) -> Self {
        Self {
            name: name.into(),
            script: Some(script.into()),
            process: None,
            treasure: Some(treasure),
            person: None,
            crossed: 0,
            turn: 0.0,
            shape: Shape::Ball(centre, radius),
        }
    }

    /// Its middle, and the way someone at it faces.
    pub fn stand_at(&self) -> (Vec3, Vec3) {
        match &self.shape {
            Shape::Ball(at, _) => (*at, [0.0, 0.0, -1.0]),
            Shape::Wall(face) => (face.middle(), [0.0, 0.0, -1.0]),
            Shape::Box { centre, front, .. } => ([centre[0], centre[1] + BODY, centre[2]], *front),
        }
    }

    pub fn is_ball(&self) -> bool {
        matches!(self.shape, Shape::Ball(..))
    }

    /// The ball-shaped area around a person that starts their talk `script`.
    pub fn person(name: &str, centre: Vec3, radius: f32, script: &str, block: i32) -> Self {
        Self {
            name: name.into(),
            script: Some(script.into()),
            process: None,
            treasure: None,
            person: Some(block),
            crossed: 0,
            turn: 0.0,
            shape: Shape::Ball(centre, radius),
        }
    }
}

/// What the player's step did at an area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch {
    Nothing,
    /// They are outside (said for boxes only).
    Outside,
    Inside,
    /// They walked through a wall.
    Through,
}

fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The areas an object file places.
pub fn areas(objects: &FieldObjects) -> Vec<Area> {
    let make = |point: &Placement, shape: AreaShape| {
        let at = |v: Vec3| -> Vec3 {
            let v = turned(point.rot, v);
            std::array::from_fn(|i| point.pos[i] + v[i])
        };
        match shape {
            AreaShape::Ball(size) => Shape::Ball(point.pos, size),
            AreaShape::Wall([height, width]) => {
                let (w, h) = (width * 0.5, height * 0.5);
                let corners = [[w, -h, 0.0], [-w, -h, 0.0], [-w, h, 0.0], [w, h, 0.0]].map(at).to_vec();
                Shape::Wall(Face::new(&FieldFace { corners, ..FieldFace::default() }))
            }
            AreaShape::Box(size) => {
                let axis = |i: usize| turned(point.rot, std::array::from_fn(|k| f32::from(k == i)));
                let front = axis(2).map(|v| -v);
                let half = size.map(|v| v * 0.5);
                Shape::Box { centre: point.pos, axes: [axis(0), axis(1), axis(2)], half, front }
            }
        }
    };
    let area = |a: &crate::scene_files::GroundArea| {
        let point = objects.points.get(a.point)?;
        Some(Area {
            name: point.name.clone(),
            script: a.script.clone(),
            process: None,
            treasure: None,
            person: None,
            crossed: 0,
            turn: crate::scene::heading_of(point.rot),
            shape: make(point, a.shape),
        })
    };
    objects.areas.iter().filter_map(area).collect()
}

impl Area {
    /// The player moved from `old` to `pos`.
    pub fn touch(&mut self, old: Vec3, pos: Vec3) -> Touch {
        let body = |mut p: Vec3| {
            p[1] -= BODY;
            p
        };
        let feet = pos;
        let (old, pos) = (body(old), body(pos));
        match &self.shape {
            Shape::Ball(centre, size) => {
                let d: Vec3 = std::array::from_fn(|i| feet[i] - centre[i]);
                if dot(d, d).sqrt() < size + PLAYER_SIZE { Touch::Inside } else { Touch::Outside }
            }
            Shape::Wall(face) => {
                let (from, to) = (face.height(old) >= 0.0, face.height(pos) >= 0.0);
                if from == to {
                    return Touch::Nothing;
                }
                if !face.covers(pos) {
                    self.crossed = 0;
                    return Touch::Nothing;
                }
                self.crossed = if to { 1 } else { -1 };
                Touch::Through
            }
            Shape::Box { centre, axes, half, .. } => {
                let d: Vec3 = std::array::from_fn(|i| pos[i] - centre[i]);
                let inside = (0..3).all(|i| dot(d, axes[i]).abs() <= half[i]);
                if inside { Touch::Inside } else { Touch::Outside }
            }
        }
    }

    /// The same more loosely: in front of the player at all, however near.
    pub fn faced_loosely(&self, pos: Vec3, way: Vec3) -> bool {
        match &self.shape {
            Shape::Ball(centre, _) => dot([centre[0] - pos[0], 0.0, centre[2] - pos[2]], way) >= 0.0,
            Shape::Wall(_) => self.crossed == 1,
            Shape::Box { front, .. } => dot(way, *front) >= 0.0,
        }
    }

    /// Whether a player at `pos` looking along `way` (across the ground) faces the area.
    pub fn faced(&self, pos: Vec3, way: Vec3) -> bool {
        match &self.shape {
            Shape::Ball(centre, _) => {
                let d = [centre[0] - pos[0], 0.0, centre[2] - pos[2]];
                dot(d, way) >= 0.0 && dot(d, d).sqrt() <= BALL_NEAR
            }
            Shape::Wall(_) => self.crossed == 1,
            Shape::Box { front, .. } => dot(way, *front) >= FRONT,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene_files::GroundArea;

    fn one(shape: AreaShape, rot: [f32; 4]) -> Area {
        let point = Placement { name: "a".into(), pos: [100.0, -50.0, 0.0], rot, scale: [1.0; 3] };
        let objects = FieldObjects {
            points: vec![point],
            areas: vec![GroundArea { point: 0, script: None, shape }],
            ..FieldObjects::default()
        };
        areas(&objects).remove(0)
    }

    #[test]
    fn boxes_are_entered_and_faced() {
        // Turned by half: its front looks along +z.
        let mut a = one(AreaShape::Box([200.0, 100.0, 50.0]), [0.0, -1.0, 0.0, 0.0]);
        assert_eq!(a.touch([0.0; 3], [190.0, -2.0, 20.0]), Touch::Inside);
        assert_eq!(a.touch([0.0; 3], [190.0, -2.0, 30.0]), Touch::Outside);
        assert!(a.faced([0.0; 3], [0.0, 0.0, 1.0]));
        assert!(!a.faced([0.0; 3], [0.0, 0.0, -1.0]));
    }

    #[test]
    fn round_areas_reach_the_player() {
        let mut a = one(AreaShape::Ball(50.0), [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(a.touch([0.0; 3], [179.0, -50.0, 0.0]), Touch::Inside);
        assert_eq!(a.touch([0.0; 3], [180.0, -50.0, 0.0]), Touch::Outside);
    }

    #[test]
    fn walls_are_walked_through() {
        let mut a = one(AreaShape::Wall([200.0, 100.0]), [0.0, 0.0, 0.0, 1.0]);
        // It looks along -z.
        assert_eq!(a.touch([100.0, 0.0, 10.0], [100.0, 0.0, -10.0]), Touch::Through);
        assert!(a.faced([0.0; 3], [1.0, 0.0, 0.0]));
        assert_eq!(a.touch([100.0, 0.0, -10.0], [100.0, 0.0, 10.0]), Touch::Through);
        assert!(!a.faced([0.0; 3], [1.0, 0.0, 0.0]));
        assert_eq!(a.touch([300.0, 0.0, 10.0], [300.0, 0.0, -10.0]), Touch::Nothing);
    }
}
