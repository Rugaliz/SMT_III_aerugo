//! Files of a pre-animated cut of an event: the first holds its stage and its units, the second what happens
//! frame by frame.

use anyhow::{Context, Result, ensure};

/// Bytes of the header, of a type table, of a name and of a frame record.
const HEADER: usize = 32;
const TABLE: usize = 16;
const NAME: usize = 32;
const KEY: usize = 16;

/// Kinds of tables.
const CUT_INFO: i32 = 0;
const NAMES: i32 = 1;
const STAGE: i32 = 2;
const UNITS: i32 = 3;
const EFFECTS: i32 = 7;
const KEYS: i32 = 4;
const CAMERAS: i32 = 5;
const FIELD_LIGHTS: i32 = 10;
const FIELD_OBJECTS: i32 = 11;
const SCENE_LIGHTS: i32 = 13;
const FOGS: i32 = 14;
const BLURS: i32 = 15;
const MULTI_BLURS: i32 = 16;
const DISTORTIONS: i32 = 17;
const FILTERS: i32 = 18;

fn i32_at(d: &[u8], o: usize) -> Result<i32> {
    Ok(i32::from_le_bytes(d.get(o..o + 4).context("cut file too short")?.try_into()?))
}

fn f32_at(d: &[u8], o: usize) -> Result<f32> {
    Ok(f32::from_bits(i32_at(d, o)? as u32))
}

/// The type tables: kind, item size, count, address.
fn tables(d: &[u8], magic: &[u8]) -> Result<Vec<[i32; 4]>> {
    ensure!(d.get(8..12) == Some(magic), "not a cut file");
    let count = i32_at(d, 16)?;
    (0..usize::try_from(count)?)
        .map(|i| {
            let o = HEADER + TABLE * i;
            Ok([i32_at(d, o)?, i32_at(d, o + 4)?, i32_at(d, o + 8)?, i32_at(d, o + 12)?])
        })
        .collect()
}

fn names(d: &[u8], count: i32, at: i32) -> Result<Vec<String>> {
    (0..usize::try_from(count)?)
        .map(|i| {
            let o = usize::try_from(at)? + NAME * i;
            let s = d.get(o..o + NAME).context("cut file too short")?;
            let end = s.iter().position(|&b| b == 0).unwrap_or(NAME);
            Ok(String::from_utf8_lossy(&s[..end]).into_owned())
        })
        .collect()
}

fn bytes(d: &[u8], size: i32, count: i32, at: i32) -> Result<Vec<u8>> {
    let (at, len) = (usize::try_from(at)?, usize::try_from(size * count)?);
    Ok(d.get(at..at + len).context("cut file too short")?.to_vec())
}

/// The stage and units of a cut.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CutStage {
    /// The field and area of the stage.
    pub stage: (i32, i32),
    /// The units' names.
    pub units: Vec<String>,
    /// The stage's light and object files.
    pub lights: Vec<u8>,
    pub objects: Vec<u8>,
    /// The effects: name, kind and where their data start in `data` (they run to its end).
    pub effects: Vec<(String, i32, usize)>,
    pub data: Vec<u8>,
}

impl CutStage {
    pub fn parse(d: &[u8]) -> Result<Self> {
        let mut out = Self::default();
        let mut names_1 = Vec::new();
        let mut units = Vec::new();
        let mut effects = Vec::new();
        for [kind, size, count, at] in tables(d, b"PMD1")? {
            let o = usize::try_from(at)?;
            match kind {
                NAMES => names_1 = names(d, count, at)?,
                STAGE if count > 0 => out.stage = (i32_at(d, o + 8)?, i32_at(d, o + 12)?),
                UNITS => {
                    for i in 0..usize::try_from(count)? {
                        units.push(i32_at(d, o + usize::try_from(size)? * i)?);
                    }
                }
                EFFECTS => {
                    for i in 0..usize::try_from(count)? {
                        let e = o + usize::try_from(size)? * i;
                        effects.push((i32_at(d, e)?, i32_at(d, e + 8)?, usize::try_from(i32_at(d, e + 4)?)?));
                    }
                }
                FIELD_LIGHTS => out.lights = bytes(d, size, count, at)?,
                FIELD_OBJECTS => out.objects = bytes(d, size, count, at)?,
                _ => {}
            }
        }
        out.units = units.iter().filter_map(|&n| names_1.get(usize::try_from(n).ok()?).cloned()).collect();
        out.effects = effects
            .iter()
            .filter_map(|&(n, kind, at)| Some((names_1.get(usize::try_from(n).ok()?)?.clone(), kind, at)))
            .collect();
        if !out.effects.is_empty() {
            out.data = d.to_vec();
        }
        Ok(out)
    }
}

/// A frame record: what happens to which object at a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CutKey {
    pub kind: u16,
    pub frame: u16,
    pub length: u16,
    /// A name (or for some kinds a number).
    pub name: i16,
    pub data: [u8; 8],
}

impl CutKey {
    /// Half `i` (0..4) of the data, signed.
    pub fn half(&self, i: usize) -> i16 {
        i16::from_le_bytes([self.data[2 * i], self.data[2 * i + 1]])
    }

    pub fn word(&self, i: usize) -> i32 {
        i32::from_le_bytes(self.data[4 * i..4 * i + 4].try_into().unwrap_or_default())
    }

    pub fn float(&self, i: usize) -> f32 {
        f32::from_bits(self.word(i) as u32)
    }
}

/// The scene's light at a key: its color, its way and the ambient color.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CutLight {
    pub color: [f32; 4],
    pub dir: [f32; 4],
    pub ambient: [f32; 4],
}

/// The fog at a key: minimum, maximum, near, far and its color (bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CutFog {
    pub min: f32,
    pub max: f32,
    pub near: f32,
    pub far: f32,
    pub color: [u8; 4],
}

/// A screen blur at a key: colour, blend, turn and scale per frame, and its centre's offset in screen pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CutBlur {
    pub color: [u8; 4],
    pub blend: i32,
    pub rotate: f32,
    pub scale: f32,
    pub center: [i32; 2],
}

/// A multiple blur at a key.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CutMultiBlur {
    pub area: i32,
    /// Bytes: red, green, blue, alpha.
    pub color: [u8; 4],
    pub blend: i32,
    pub rotate: f32,
    pub scale: f32,
    pub center: [i32; 2],
}

/// A screen distortion at a key.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CutDistortion {
    pub number: u32,
    pub interval: u32,
    pub speed: f32,
    /// Bytes: red, green, blue, alpha.
    pub color: [u8; 4],
    pub blend: i32,
    pub rotate: f32,
    pub distortion: f32,
    pub center: [i32; 2],
    pub area: i32,
    pub width: i32,
}

/// A screen filter at a key: its color, blend and the corners it covers.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CutFilter {
    pub color: [u8; 4],
    pub blend: i32,
    pub corners: [[i32; 2]; 2],
}

/// What happens in a cut, frame by frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CutScript {
    /// The first frame, the last, and the frames of the whole cut.
    pub frames: [i32; 3],
    pub names: Vec<String>,
    pub keys: Vec<CutKey>,
    /// The names (indexes) of its cameras.
    pub cameras: Vec<i32>,
    pub lights: Vec<CutLight>,
    pub fogs: Vec<CutFog>,
    pub blurs: Vec<CutBlur>,
    pub multi_blurs: Vec<CutMultiBlur>,
    pub distortions: Vec<CutDistortion>,
    pub filters: Vec<CutFilter>,
}

impl CutScript {
    pub fn parse(d: &[u8]) -> Result<Self> {
        let mut out = Self::default();
        let vec4 = |o: usize| -> Result<[f32; 4]> {
            Ok([f32_at(d, o)?, f32_at(d, o + 4)?, f32_at(d, o + 8)?, f32_at(d, o + 12)?])
        };
        for [kind, size, count, at] in tables(d, b"PMD2")? {
            let (at, size, count) = (usize::try_from(at)?, usize::try_from(size)?, usize::try_from(count)?);
            let items = (0..count).map(|i| at + size * i);
            match kind {
                CUT_INFO if count > 0 => {
                    out.frames = [i32_at(d, at)?, i32_at(d, at + 4)?, i32_at(d, at + 8)?]
                }
                NAMES => out.names = names(d, count as i32, at as i32)?,
                KEYS => {
                    for o in items {
                        let r = d.get(o..o + KEY).context("cut file too short")?;
                        let half = |i: usize| u16::from_le_bytes([r[2 * i], r[2 * i + 1]]);
                        out.keys.push(CutKey {
                            kind: half(0),
                            frame: half(1),
                            length: half(2),
                            name: half(3) as i16,
                            data: r[8..16].try_into()?,
                        });
                    }
                }
                CAMERAS => out.cameras = items.map(|o| i32_at(d, o)).collect::<Result<_>>()?,
                SCENE_LIGHTS => {
                    for o in items {
                        out.lights.push(CutLight {
                            color: vec4(o)?,
                            dir: vec4(o + 16)?,
                            ambient: vec4(o + 32)?,
                        });
                    }
                }
                BLURS => {
                    for o in items {
                        let c = d.get(o..o + 4).context("cut file too short")?;
                        out.blurs.push(CutBlur {
                            color: [c[0], c[1], c[2], c[3]],
                            blend: i32_at(d, o + 4)?,
                            rotate: f32_at(d, o + 8)?,
                            scale: f32_at(d, o + 12)?,
                            center: [i32_at(d, o + 16)?, i32_at(d, o + 20)?],
                        });
                    }
                }
                // (The corners after these follow from the area and the centre.)
                MULTI_BLURS => {
                    for o in items {
                        let c = d.get(o + 4..o + 8).context("cut file too short")?;
                        out.multi_blurs.push(CutMultiBlur {
                            area: i32_at(d, o)?,
                            color: [c[0], c[1], c[2], c[3]],
                            blend: i32_at(d, o + 8)?,
                            rotate: f32_at(d, o + 12)?,
                            scale: f32_at(d, o + 16)?,
                            center: [i32_at(d, o + 20)?, i32_at(d, o + 24)?],
                        });
                    }
                }
                DISTORTIONS => {
                    for o in items {
                        let c = d.get(o + 12..o + 16).context("cut file too short")?;
                        out.distortions.push(CutDistortion {
                            number: i32_at(d, o)? as u32,
                            interval: i32_at(d, o + 4)? as u32,
                            speed: f32_at(d, o + 8)?,
                            color: [c[0], c[1], c[2], c[3]],
                            blend: i32_at(d, o + 16)?,
                            rotate: f32_at(d, o + 20)?,
                            distortion: f32_at(d, o + 24)?,
                            center: [i32_at(d, o + 28)?, i32_at(d, o + 32)?],
                            area: i32_at(d, o + 36)?,
                            width: i32_at(d, o + 40)?,
                        });
                    }
                }
                FILTERS => {
                    for o in items {
                        let c = d.get(o..o + 4).context("cut file too short")?;
                        let corner =
                            |k: usize| -> Result<[i32; 2]> { Ok([i32_at(d, o + k)?, i32_at(d, o + k + 4)?]) };
                        out.filters.push(CutFilter {
                            color: [c[0], c[1], c[2], c[3]],
                            blend: i32_at(d, o + 4)?,
                            corners: [corner(8)?, corner(16)?],
                        });
                    }
                }
                FOGS => {
                    for o in items {
                        let c = d.get(o + 16..o + 20).context("cut file too short")?;
                        out.fogs.push(CutFog {
                            min: f32_at(d, o)?,
                            max: f32_at(d, o + 4)?,
                            near: f32_at(d, o + 8)?,
                            far: f32_at(d, o + 12)?,
                            color: [c[0], c[1], c[2], c[3]],
                        });
                    }
                }
                _ => {}
            }
        }
        Ok(out)
    }

    /// The name of index `n`.
    pub fn name(&self, n: i32) -> Option<&str> {
        usize::try_from(n).ok().and_then(|n| self.names.get(n)).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(magic: &[u8], tables: &[(i32, i32, i32, Vec<u8>)]) -> Vec<u8> {
        let mut d = vec![0u8; HEADER + TABLE * tables.len()];
        d[8..12].copy_from_slice(magic);
        d[16..20].copy_from_slice(&(tables.len() as i32).to_le_bytes());
        for (i, (kind, size, count, data)) in tables.iter().enumerate() {
            let at = d.len() as i32;
            for (k, v) in [*kind, *size, *count, at].iter().enumerate() {
                let o = HEADER + TABLE * i + 4 * k;
                d[o..o + 4].copy_from_slice(&v.to_le_bytes());
            }
            d.extend_from_slice(data);
        }
        d
    }

    #[test]
    fn cut_scripts_have_keys_and_names() {
        let mut names = vec![0u8; 64];
        names[..5].copy_from_slice(b"cam01");
        names[32..35].copy_from_slice(b"u.P");
        let key = [2u8, 0, 10, 0, 0, 0, 0, 0, 0x92, 0x0A, 0x06, 0x3F, 0, 0, 0, 0];
        let info = [0u8, 0, 0, 0, 100, 0, 0, 0, 0xE8, 3, 0, 0, 0, 0, 0, 0];
        let d = file(b"PMD2", &[(0, 16, 1, info.to_vec()), (1, 32, 2, names), (4, 16, 1, key.to_vec())]);
        let s = CutScript::parse(&d).unwrap();
        assert_eq!(s.frames, [0, 100, 1000]);
        assert_eq!(s.name(s.keys[0].name.into()), Some("cam01"));
        assert_eq!((s.keys[0].kind, s.keys[0].frame), (2, 10));
        assert!((s.keys[0].float(0) - 0.524).abs() < 0.001);
    }

    #[test]
    fn filters_have_color_blend_and_corners() {
        let mut row = vec![0x75, 0x39, 0x7F, 0x78, 0x48, 0, 0, 0];
        for v in [0i32, 0, 511, 447] {
            row.extend(v.to_le_bytes());
        }
        let s = CutScript::parse(&file(b"PMD2", &[(18, 24, 1, row)])).unwrap();
        let f = s.filters[0];
        assert_eq!((f.color, f.blend, f.corners), ([0x75, 0x39, 0x7F, 0x78], 0x48, [[0, 0], [511, 447]]));
    }
}
