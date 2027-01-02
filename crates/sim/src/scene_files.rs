//! Files describing an event's scene: the event pack, the asset list and the field's object file.

use anyhow::{Context, Result, ensure};

fn u16_at(d: &[u8], o: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(d.get(o..o + 2).context("file too short")?.try_into()?))
}

fn u32_at(d: &[u8], o: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(d.get(o..o + 4).context("file too short")?.try_into()?))
}

fn f32_at(d: &[u8], o: usize) -> Result<f32> {
    Ok(f32::from_bits(u32_at(d, o)?))
}

fn vec4_at(d: &[u8], o: usize) -> Result<[f32; 4]> {
    Ok([f32_at(d, o)?, f32_at(d, o + 4)?, f32_at(d, o + 8)?, f32_at(d, o + 12)?])
}

/// A zero-terminated name.
fn name_at(d: &[u8], o: usize) -> Result<String> {
    let s = d.get(o..).context("name out of range")?;
    let end = s.iter().position(|&b| b == 0).unwrap_or(s.len());
    Ok(String::from_utf8_lossy(&s[..end]).into_owned())
}

/// Kinds of event pack items.
/// The numbers of the stage's field and area.
pub const PACK_FIELD_NUMBER: u32 = 1;
pub const PACK_FIELD_MODEL: u32 = 2;
pub const PACK_FIELD_OBJECTS: u32 = 3;
pub const PACK_UNIT: u32 = 5;
pub const PACK_MOTION_SOUNDS: u32 = 6;
/// Bytes of a motion's sound.
const MOTION_SOUND_BYTES: usize = 16;

/// One item of an event pack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackItem {
    pub kind: u32,
    pub id: u32,
    pub name: String,
    /// The item it belongs to, and its own number there.
    pub link: u32,
    pub number: u32,
    offset: usize,
    size: usize,
    count: usize,
}

/// An event pack: a table of items (fields, units, texts) and their data.
#[derive(Clone, Debug, Default)]
pub struct EventPack {
    data: Vec<u8>,
    pub items: Vec<PackItem>,
}

impl EventPack {
    pub fn parse(data: Vec<u8>) -> Result<Self> {
        ensure!(data.get(8..12) == Some(b"BE  "), "not an event pack");
        let n = u32_at(&data, 0x10)? as usize;
        let mut raw = Vec::new();
        let mut names = 0;
        for i in 0..n {
            let o = 0x20 + 0x20 * i;
            let f = |k: usize| u32_at(&data, o + 4 * k);
            let (kind, size, count, offset) = (f(0)?, f(1)?, f(2)?, f(3)?);
            let (id, link, name, number) = (f(4)?, f(5)?, f(6)?, f(7)?);
            // The first kind is the name table.
            if kind == 0 {
                names = offset as usize;
            }
            raw.push((kind, [size, count, offset].map(|v| v as usize), id, link, name, number));
        }
        let mut items = Vec::new();
        for (kind, [size, count, offset], id, link, name, number) in raw {
            let name = match name {
                u32::MAX => String::new(),
                n => name_at(&data, names + 0x20 * n as usize)?,
            };
            items.push(PackItem { kind, id, name, link, number, offset, size, count });
        }
        Ok(Self { data, items })
    }

    pub fn item(&self, kind: u32, id: u32) -> Option<&PackItem> {
        self.items.iter().find(|i| i.kind == kind && i.id == id)
    }

    /// The sounds of unit `id`'s motions: motion, frame and sound.
    pub fn motion_sounds(&self, id: u32) -> Vec<(i32, i32, i32)> {
        let items = self.items.iter().filter(|i| i.kind == PACK_MOTION_SOUNDS && i.link == id);
        let sound = |i: &PackItem, n: usize| {
            let o = i.offset + n * MOTION_SOUND_BYTES;
            Some((
                i.number as i32,
                u32_at(&self.data, o).ok()? as i32,
                u32_at(&self.data, o + 4).ok()? as i32,
            ))
        };
        items.flat_map(|i| (0..i.count).filter_map(move |n| sound(i, n))).collect()
    }

    /// The first item with id `id`, of any kind.
    pub fn item_by_id(&self, id: u32) -> Option<&PackItem> {
        self.items.iter().find(|i| i.id == id)
    }

    pub fn bytes(&self, item: &PackItem) -> Option<&[u8]> {
        self.data.get(item.offset..item.offset + item.size)
    }
}

/// An entry of an event's asset list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListEntry {
    pub bundle: String,
    pub kind: u32,
    pub name: String,
    pub prefab: String,
    pub dir: String,
}

/// Kinds of list entries.
pub const LIST_FIELD: u32 = 10;
pub const LIST_LIPS: u32 = 13;

/// The asset list (UTF-16 lines of comma-separated fields).
pub fn parse_list(data: &[u8]) -> Vec<ListEntry> {
    let units: Vec<u16> = data.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
    let text = String::from_utf16_lossy(&units);
    let mut out = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let f: Vec<&str> = line.trim().split(',').collect();
        let Some(kind) = f.get(1).and_then(|k| k.parse().ok()) else { continue };
        let at = |i: usize| f.get(i).map_or(String::new(), |s| (*s).to_string());
        // Fields name their prefab directly.
        let (name, prefab, dir) =
            if kind == LIST_FIELD { (at(2), at(2), at(3)) } else { (at(2), at(3), at(4)) };
        out.push(ListEntry { bundle: at(0), kind, name, prefab, dir });
    }
    out
}

/// A placed object of a field.
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub name: String,
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub scale: [f32; 3],
}

/// A camera: its placement and vertical field of view (radians).
#[derive(Clone, Debug, PartialEq)]
pub struct FieldCamera {
    pub place: Placement,
    pub fovy: f32,
}

/// A keyed value: (frame, value).
#[derive(Clone, Debug, PartialEq)]
pub struct Track<const N: usize> {
    pub keys: Vec<(f32, [f32; N])>,
}

impl<const N: usize> Default for Track<N> {
    fn default() -> Self {
        Self { keys: Vec::new() }
    }
}

impl<const N: usize> Track<N> {
    /// Value at `frame`, linear between keys.
    pub fn at(&self, frame: f32) -> Option<[f32; N]> {
        let i = self.keys.partition_point(|k| k.0 <= frame);
        let a = self.keys.get(i.saturating_sub(1))?;
        Some(match self.keys.get(i) {
            Some(b) if i > 0 && b.0 > a.0 => {
                let t = (frame - a.0) / (b.0 - a.0);
                std::array::from_fn(|k| a.1[k] * (1.0 - t) + b.1[k] * t)
            }
            _ => a.1,
        })
    }

    /// As [`at`](Self::at) for rotations: the shorter way around, normalized.
    pub fn rotation_at(&self, frame: f32) -> Option<[f32; N]> {
        let i = self.keys.partition_point(|k| k.0 <= frame);
        let a = self.keys.get(i.saturating_sub(1))?;
        let Some(b) = self.keys.get(i).filter(|b| i > 0 && b.0 > a.0) else { return Some(a.1) };
        let t = (frame - a.0) / (b.0 - a.0);
        let dot: f32 = a.1.iter().zip(b.1).map(|(x, y)| x * y).sum();
        let sign = if dot < 0.0 { -1.0 } else { 1.0 };
        let q: [f32; N] = std::array::from_fn(|k| a.1[k] * (1.0 - t) + b.1[k] * sign * t);
        let n = q.iter().map(|v| v * v).sum::<f32>().sqrt();
        Some(q.map(|v| v / n))
    }

    pub fn last_frame(&self) -> f32 {
        self.keys.last().map_or(0.0, |k| k.0)
    }
}

/// A motion path.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FieldPath {
    pub name: String,
    pub pos: Track<3>,
    pub rot: Track<4>,
    pub fovy: Track<1>,
    /// For lights: distances, softness and bias, color and ambient color.
    pub light: Track<10>,
}

impl FieldPath {
    /// The frame it ends at.
    pub fn last_frame(&self) -> f32 {
        let t =
            [self.pos.last_frame(), self.rot.last_frame(), self.fovy.last_frame(), self.light.last_frame()];
        t.into_iter().fold(0.0, f32::max)
    }
}

/// A face of the collision: its attributes, the names it gives the place and its three or four corners.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FieldFace {
    pub attributes: u32,
    pub names: FaceNames,
    pub corners: Vec<[f32; 3]>,
}

/// The names an area face gives: a floor (two decimal digits as nibbles, low one tens), a place, and an area; the
/// automap block it uncovers; and the encounter pack it puts in force.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FaceNames {
    pub floor: u8,
    pub place: u16,
    pub area: u8,
    pub block: u8,
    pub encounters: i16,
    /// The kind of ground, for the sound of steps.
    pub ground: u8,
}

/// The shape of an area on the ground, around its point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AreaShape {
    /// Within this distance.
    Ball(f32),
    /// An upright rectangle to walk through: height and width.
    Wall([f32; 2]),
    /// A box: sizes along its point's axes.
    Box([f32; 3]),
}

/// An area on the ground where something happens.
#[derive(Clone, Debug, PartialEq)]
pub struct GroundArea {
    /// The number of its point.
    pub point: usize,
    /// The script procedure it starts.
    pub script: Option<String>,
    pub shape: AreaShape,
}

/// What a field's object file places.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FieldObjects {
    /// The script procedure that runs on entering.
    pub start_script: String,
    pub cameras: Vec<FieldCamera>,
    pub paths: Vec<FieldPath>,
    pub points: Vec<Placement>,
    /// Balls trails are strung between, with their radius (from the stage's model file).
    pub balls: Vec<(Placement, f32)>,
    pub areas: Vec<GroundArea>,
    /// The collision objects' faces, and the objects' names (then those of models without any).
    pub collision: Vec<Vec<FieldFace>>,
    pub collision_names: Vec<String>,
    /// The model each collision object moves with (empty: none).
    pub collision_models: Vec<String>,
    /// Treasure boxes: the number of their point and their treasure number.
    pub boxes: Vec<(usize, u32)>,
    /// People: the number of their point, their kind and the script procedure talking to them starts.
    pub people: Vec<(usize, u32, Option<String>)>,
}

const TABLE_COLLISION: u32 = 3;
const TABLE_CAMERAS: u32 = 4;
const TABLE_EVENTS: u32 = 6;
const TABLE_PATHS: u32 = 9;
const TABLE_POINTS: u32 = 10;
const TABLE_LIGHTS: u32 = 12;
const TABLE_EFFECTS: u32 = 11;
/// The kind of effect point that is a ball for magatsuhi trails.
const EFFECT_BALL: u32 = 100;
/// Where an area's four effect file names are, in its area data.
const EFFECT_NAMES: usize = 8;
const RECORD: usize = 0x24;
/// Kinds of points: one with an area, and a treasure box.
const POINT_AREA: u32 = 1;
const POINT_BOX: u32 = 3;
const POINT_PERSON: u32 = 2;
const COLLISION_FACES: u32 = 0;
const FACE: usize = 0x24;
const FACE_CORNERS: usize = 0x0C;
/// Where a face's floor, place and area names are.
const FACE_FLOOR: usize = 4;
const FACE_GROUND: usize = 5;
const FACE_PLACE: usize = 8;
const FACE_AREA: usize = 11;
const FACE_BLOCK: usize = 10;
const FACE_ENCOUNTERS: usize = 0x1E;
const TRACK_POS: u32 = 0;
const TRACK_ROT: u32 = 2;
const TRACK_FOVY: u32 = 4;
const TRACK_LIGHT: u32 = 5;

/// A placed light: the distances up to which it shines fully and at all, how soft it makes shading, its color and
/// the ambient color.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldLight {
    pub place: Placement,
    pub inside: f32,
    pub outside: f32,
    pub soften: f32,
    pub bias: f32,
    pub color: [f32; 3],
    pub ambient: [f32; 3],
}

impl FieldLight {
    /// The way it shines on something at `centre`, and how much.
    pub fn reach(&self, centre: [f32; 3]) -> ([f32; 3], f32) {
        let way: [f32; 3] = std::array::from_fn(|i| centre[i] - self.place.pos[i]);
        let far = way.iter().map(|v| v * v).sum::<f32>().sqrt();
        let k = if far <= self.inside {
            1.0
        } else if far < self.outside {
            1.0 - (far - self.inside) / (self.outside - self.inside)
        } else {
            0.0
        };
        (way, k)
    }
}

/// An effect an area file places at a point: its place, its kind, which of the area's effect files it shows, how far
/// toward the camera it is drawn, the group that shows or hides it (0: none) and (frame-animated pictures) the animation
/// it starts on.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectPoint {
    pub place: Placement,
    pub kind: u32,
    pub file: u32,
    pub toward_camera: u32,
    pub group: i32,
    /// The animation a frame-animated picture starts on.
    pub animation: u32,
}

/// An area's effects: the names of its (up to) four effect files, and its effect points.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AreaEffects {
    pub files: [Option<String>; 4],
    pub points: Vec<EffectPoint>,
}

/// The balls in a field's model file that magatsuhi trails are strung between, with their radius.
pub fn parse_balls(d: &[u8]) -> Result<Vec<(Placement, f32)>> {
    ensure!(d.get(4..8) == Some(b"FLD1"), "not a field model file");
    let mut out = Vec::new();
    let (tables, at) = (u32_at(d, 0x14)? as usize, u32_at(d, 0x18)? as usize);
    for o in (0..tables).map(|t| at + 12 * t) {
        if u32_at(d, o)? != TABLE_EFFECTS {
            continue;
        }
        let (count, start) = (u32_at(d, o + 4)? as usize, u32_at(d, o + 8)? as usize);
        for r in (0..count).map(|i| start + RECORD * i) {
            let data = u32_at(d, r + 0x20)? as usize;
            if u32_at(d, data + 4)? == EFFECT_BALL {
                out.push((FieldObjects::placement(d, r)?, f32_at(d, data + 0xC)? * 0.5));
            }
        }
    }
    Ok(out)
}

/// The effects of a field's model file.
pub fn parse_effects(d: &[u8]) -> Result<AreaEffects> {
    ensure!(d.get(4..8) == Some(b"FLD1"), "not a field model file");
    let area = u32_at(d, 0x1C)? as usize;
    let mut out = AreaEffects::default();
    for (i, f) in out.files.iter_mut().enumerate() {
        let at = u32_at(d, area + EFFECT_NAMES + 4 * i)? as usize;
        *f = if at == 0 { None } else { Some(name_at(d, at)?) };
    }
    let (tables, at) = (u32_at(d, 0x14)? as usize, u32_at(d, 0x18)? as usize);
    for t in 0..tables {
        let o = at + 12 * t;
        let (kind, count, start) = (u32_at(d, o)?, u32_at(d, o + 4)? as usize, u32_at(d, o + 8)? as usize);
        if kind != TABLE_EFFECTS {
            continue;
        }
        for i in 0..count {
            let r = start + RECORD * i;
            let data = u32_at(d, r + 0x20)? as usize;
            ensure!(u32_at(d, r + 0x10)? != 0, "effect point {i} has no place");
            out.points.push(EffectPoint {
                place: FieldObjects::placement(d, r)?,
                kind: u32_at(d, data + 4)?,
                file: u32_at(d, data + 8)?,
                toward_camera: u32_at(d, data + 0x18)?,
                group: u32_at(d, data + 0x1C)? as i32,
                animation: u32_at(d, data + 0x20)?,
            });
        }
    }
    Ok(out)
}

/// The lights of a field's model file, and the paths they move along.
pub fn parse_lights(d: &[u8]) -> Result<(Vec<FieldLight>, Vec<FieldPath>)> {
    ensure!(d.get(4..8) == Some(b"FLD1"), "not a field model file");
    let (tables, at) = (u32_at(d, 0x14)? as usize, u32_at(d, 0x18)? as usize);
    let (mut out, mut paths) = (Vec::new(), Vec::new());
    for t in 0..tables {
        let o = at + 12 * t;
        let (kind, count, start) = (u32_at(d, o)?, u32_at(d, o + 4)? as usize, u32_at(d, o + 8)? as usize);
        for i in 0..count {
            let r = start + RECORD * i;
            if kind == TABLE_PATHS {
                paths.push(FieldObjects::path(d, r)?);
            }
            if kind != TABLE_LIGHTS {
                continue;
            }
            let data = u32_at(d, r + 0x20)? as usize;
            let f = |i: usize| f32_at(d, data + 4 * i);
            out.push(FieldLight {
                place: FieldObjects::placement(d, r)?,
                inside: f(3)?,
                outside: f(4)?,
                soften: f(5)?,
                bias: f(6)?,
                color: [f(7)?, f(8)?, f(9)?],
                ambient: [f(10)?, f(11)?, f(12)?],
            });
        }
    }
    Ok((out, paths))
}

impl FieldObjects {
    pub fn parse(d: &[u8]) -> Result<Self> {
        ensure!(d.get(4..8) == Some(b"FLD2"), "not a field object file");
        let (tables, at) = (u32_at(d, 0x14)? as usize, u32_at(d, 0x18)? as usize);
        let area = u32_at(d, 0x1C)? as usize;
        let start_script = name_at(d, u32_at(d, area + 4)? as usize)?;
        let mut out = Self { start_script, ..Self::default() };
        let mut events = Vec::new();
        let mut areas = Vec::new();
        let mut people = Vec::new();
        for t in 0..tables {
            let o = at + 12 * t;
            let (kind, count, start) =
                (u32_at(d, o)?, u32_at(d, o + 4)? as usize, u32_at(d, o + 8)? as usize);
            for i in 0..count {
                let r = start + RECORD * i;
                match kind {
                    TABLE_COLLISION => {
                        out.collision.push(Self::faces(d, r)?);
                        out.collision_names.push(Self::placement(d, r)?.name);
                        // One link at most: how many, its kind, and the name.
                        let link = u32_at(d, r + 0x18)? as usize;
                        let model = if link == 0 || u32_at(d, link)? == 0 {
                            String::new()
                        } else {
                            name_at(d, u32_at(d, link + 8)? as usize)?
                        };
                        out.collision_models.push(model);
                    }
                    TABLE_CAMERAS => {
                        let fovy = f32_at(d, u32_at(d, r + 0x20)? as usize)?;
                        out.cameras.push(FieldCamera { place: Self::placement(d, r)?, fovy });
                    }
                    TABLE_PATHS => out.paths.push(Self::path(d, r)?),
                    TABLE_EVENTS => {
                        let data = u32_at(d, r + 0x20)? as usize;
                        events.push(name_at(d, u32_at(d, data + 4)? as usize)?);
                    }
                    TABLE_POINTS => {
                        if let Some(a) = Self::area(d, r)? {
                            areas.push((out.points.len(), a));
                        }
                        if let Some(b) = Self::treasure_box(d, r)? {
                            out.boxes.push((out.points.len(), b));
                        }
                        if let Some((kind, event)) = Self::person(d, r)? {
                            people.push((out.points.len(), kind, event));
                        }
                        out.points.push(Self::placement(d, r)?);
                    }
                    k => log::debug!("field object table {k} is not ported"),
                }
            }
        }
        out.people = people
            .into_iter()
            .map(|(point, kind, event): (usize, u32, i32)| {
                (point, kind, usize::try_from(event).ok().and_then(|e| events.get(e)).cloned())
            })
            .collect();
        out.areas = areas
            .into_iter()
            .map(|(point, (event, shape))| {
                let script = usize::try_from(event).ok().and_then(|e| events.get(e)).cloned();
                GroundArea { point, script, shape }
            })
            .collect();
        Ok(out)
    }

    /// The area of a point: its event (negative: none) and its shape.
    fn area(d: &[u8], r: usize) -> Result<Option<(i32, AreaShape)>> {
        let data = u32_at(d, r + 0x20)? as usize;
        if data == 0 || u32_at(d, data)? != POINT_AREA {
            return Ok(None);
        }
        let event = u32_at(d, data + 4)? as i32;
        let o = u32_at(d, data + 12)? as usize;
        let f = |i: usize| f32_at(d, o + 4 * i);
        // The sizes come height first.
        let shape = match u32_at(d, o)? & 0xFFFF {
            0 => AreaShape::Ball(f(1)?),
            1 => AreaShape::Wall([f(1)?, f(2)?]),
            2 => AreaShape::Box([f(2)?, f(1)?, f(3)?]),
            k => {
                log::warn!("area shape {k} is not ported");
                return Ok(None);
            }
        };
        Ok(Some((event, shape)))
    }

    /// The kind and event number of a point that places a person.
    fn person(d: &[u8], r: usize) -> Result<Option<(u32, i32)>> {
        let data = u32_at(d, r + 0x20)? as usize;
        if data == 0 || u32_at(d, data)? != POINT_PERSON {
            return Ok(None);
        }
        Ok(Some((u32_at(d, u32_at(d, data + 12)? as usize)?, u32_at(d, data + 4)? as i32)))
    }

    /// The treasure number of a point that places a box.
    fn treasure_box(d: &[u8], r: usize) -> Result<Option<u32>> {
        let data = u32_at(d, r + 0x20)? as usize;
        if data == 0 || u32_at(d, data)? != POINT_BOX {
            return Ok(None);
        }
        Ok(Some(u32_at(d, u32_at(d, data + 12)? as usize)?))
    }

    fn placement(d: &[u8], r: usize) -> Result<Placement> {
        let _index = u16_at(d, r)?;
        let name = name_at(d, u32_at(d, r + 8)? as usize)?;
        let p = u32_at(d, r + 0x10)? as usize;
        let (pos, rot, scale) = (vec4_at(d, p)?, vec4_at(d, p + 16)?, vec4_at(d, p + 32)?);
        Ok(Placement { name, pos: [pos[0], pos[1], pos[2]], rot, scale: [scale[0], scale[1], scale[2]] })
    }

    fn faces(d: &[u8], r: usize) -> Result<Vec<FieldFace>> {
        let place = Self::placement(d, r)?;
        let data = u32_at(d, r + 0x20)? as usize;
        let (kind, poly) = (u32_at(d, data)?, u32_at(d, data + 8)? as usize);
        if kind != COLLISION_FACES {
            log::warn!("collision {}: kind {kind} is not ported", place.name);
            return Ok(Vec::new());
        }
        let f = |i: usize| u32_at(d, poly + 4 * i).map(|v| v as usize);
        let (count, triangles, points, faces) = (f(1)?, f(2)?, f(3)?, f(4)?);
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            // The triangles come first.
            let corners = if i < triangles { 3 } else { 4 };
            let o = faces + FACE * i;
            let names = FaceNames {
                floor: *d.get(o + FACE_FLOOR).context("collision face")?,
                place: u16_at(d, o + FACE_PLACE)?,
                area: *d.get(o + FACE_AREA).context("collision face")?,
                block: *d.get(o + FACE_BLOCK).context("collision face")?,
                encounters: u16_at(d, o + FACE_ENCOUNTERS)? as i16,
                ground: *d.get(o + FACE_GROUND).context("collision face")?,
            };
            let mut face = FieldFace { attributes: u32_at(d, o)?, names, corners: Vec::new() };
            for c in 0..corners {
                let p = vec4_at(d, points + 16 * u32_at(d, o + FACE_CORNERS + 4 * c)? as usize)?;
                face.corners.push(std::array::from_fn(|k| place.pos[k] + p[k]));
            }
            out.push(face);
        }
        Ok(out)
    }

    fn path(d: &[u8], r: usize) -> Result<FieldPath> {
        let name = name_at(d, u32_at(d, r + 8)? as usize)?;
        let data = u32_at(d, r + 0x20)? as usize;
        let mut path = FieldPath { name, ..FieldPath::default() };
        for t in 0..u32_at(d, data)? as usize {
            let o = data + 4 + 8 * t;
            let (kind, at) = (u32_at(d, o)?, u32_at(d, o + 4)? as usize);
            match kind {
                TRACK_POS => path.pos = Self::track(d, at)?,
                TRACK_ROT => path.rot = Self::track(d, at)?,
                TRACK_FOVY => path.fovy = Self::track(d, at)?,
                TRACK_LIGHT => path.light = Self::track(d, at)?,
                _ => log::warn!("path {}: track {kind} is not ported", path.name),
            }
        }
        Ok(path)
    }

    fn track<const N: usize>(d: &[u8], at: usize) -> Result<Track<N>> {
        let n = u32_at(d, at)? as usize;
        let (values, frames) = (u32_at(d, at + 4)? as usize, u32_at(d, at + 8)? as usize);
        let mut t = Track::default();
        for k in 0..n {
            let mut v = [0.0; N];
            for (i, x) in v.iter_mut().enumerate() {
                *x = f32_at(d, values + 4 * (N * k + i))?;
            }
            t.keys.push((u32_at(d, frames + 4 * k)? as f32, v));
        }
        Ok(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lights_of_field_models() {
        let mut d = vec![0u8; 0x140];
        let mut put = |o: usize, v: &[u32]| {
            for (i, x) in v.iter().enumerate() {
                d[o + 4 * i..o + 4 * i + 4].copy_from_slice(&x.to_le_bytes());
            }
        };
        put(4, &[u32::from_le_bytes(*b"FLD1")]);
        put(0x14, &[1, 0x40]);
        put(0x40, &[TABLE_LIGHTS, 1, 0x60]);
        put(0x68, &[0xA0]);
        put(0x70, &[0xB0]);
        put(0x80, &[0xE0]);
        put(0xA0, &[u32::from_le_bytes(*b"lig1")]);
        put(0xB0, &[1.0f32, 2.0, 3.0].map(f32::to_bits));
        put(0xEC, &[10.0f32, 20.0, 11.0, 0.0, 0.9, 0.8, 0.7, 0.3, 0.2, 0.1].map(f32::to_bits));
        let l = &parse_lights(&d).unwrap().0[0];
        assert_eq!((l.place.name.as_str(), l.place.pos), ("lig1", [1.0, 2.0, 3.0]));
        assert_eq!((l.inside, l.outside, l.soften, l.bias), (10.0, 20.0, 11.0, 0.0));
        assert_eq!((l.color, l.ambient), ([0.9, 0.8, 0.7], [0.3, 0.2, 0.1]));
    }

    #[test]
    fn tracks_are_linear_and_hold_at_their_ends() {
        let t = Track { keys: vec![(0.0, [1.0]), (10.0, [3.0])] };
        assert_eq!(t.at(0.0), Some([1.0]));
        assert_eq!(t.at(5.0), Some([2.0]));
        assert_eq!(t.at(12.0), Some([3.0]));
        assert_eq!(t.last_frame(), 10.0);
    }

    #[test]
    fn lists_are_utf16_lines() {
        let s: Vec<u8> = "e601,04,A.PB,a,dir/a\r\nf601,10,f601_001,field/e\r\ne601,07,E601\r\n"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let l = parse_list(&s);
        assert_eq!((l[0].prefab.as_str(), l[0].dir.as_str()), ("a", "dir/a"));
        assert_eq!(
            (l[1].bundle.as_str(), l[1].prefab.as_str(), l[1].dir.as_str()),
            ("f601", "f601_001", "field/e")
        );
        assert_eq!(l.len(), 3);
    }

    #[test]
    fn event_packs_name_their_items() {
        let mut d = vec![0u8; 0x200];
        d[8..12].copy_from_slice(b"BE  ");
        d[0x10..0x14].copy_from_slice(&2u32.to_le_bytes());
        let put = |d: &mut Vec<u8>, i: usize, v: [u32; 8]| {
            for (k, x) in v.iter().enumerate() {
                d[0x20 + 0x20 * i + 4 * k..][..4].copy_from_slice(&x.to_le_bytes());
            }
        };
        put(&mut d, 0, [0, 0x20, 2, 0x100, 0, 0, u32::MAX, 0]);
        put(&mut d, 1, [5, 4, 1, 0x180, 9, 0, 1, 0]);
        d[0x120..0x128].copy_from_slice(b"unit.PB\0");
        let p = EventPack::parse(d).unwrap();
        assert_eq!(p.item(PACK_UNIT, 9).map(|i| i.name.as_str()), Some("unit.PB"));
        assert!(p.item(PACK_UNIT, 3).is_none());
    }
}
