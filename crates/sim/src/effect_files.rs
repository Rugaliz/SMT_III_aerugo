//! Effect data of events: effect files made of timed parts (version "BED300"), and the procedural parts they hold.

use anyhow::{Context, Result, ensure};

/// Where the cuts of an effect file start, the bytes of a cut's header blocks and of a part entry.
const CUTS: usize = 8;
const CUT_HEADER: usize = 4 + 8 + 36 + 28 + 24 + 8;
const PARTS_HEADER: usize = 12;
const PART: usize = 24;
/// Part entries of a cut, and cuts of a file.
const PART_ENTRIES: usize = 60;
const CUT_COUNT: usize = 2;
/// Part kinds: skipped, and a copy of another entry (its offset, modulo the entries, names it).
const SKIPPED: u16 = 0xFFFE;
const COPY: u16 = 0xFFFF;
/// Particle parts start a frame later than their timing says.
pub const PARTICLE_PART: u16 = 0;
/// The bytes of a procedural part's header and of one of its records.
const PROCEDURE_HEADER: usize = 16;
const PROCEDURE_RECORD: usize = 16;

fn u16_at(d: &[u8], o: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(d.get(o..o + 2).context("effect data too short")?.try_into()?))
}

fn u32_at(d: &[u8], o: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(d.get(o..o + 4).context("effect data too short")?.try_into()?))
}

fn i32_at(d: &[u8], o: usize) -> Result<i32> {
    Ok(u32_at(d, o)? as i32)
}

fn f32_at(d: &[u8], o: usize) -> Result<f32> {
    Ok(f32::from_bits(u32_at(d, o)?))
}

/// Where a part is placed around the effect's centre.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PartPlace {
    pub target: u8,
    pub height: u8,
    pub direction: u8,
    pub radius: u32,
}

/// One part of a cut: its kind, where its data start (from the file's start), where it goes and the frame it starts after.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EffectPart {
    pub kind: u16,
    pub offset: u32,
    pub place: PartPlace,
    pub timing: u32,
}

/// Blocks of a file that are numbered once it is loaded: pictures and models, by their code and the mark of a numbered
/// one. The code is at 8 in a block's first 16 bytes, its size at 4, the mark and the number at the end.
pub const PICTURES: &[u8; 4] = b"TMX0";
pub const MODELS: &[u8; 4] = b"PIB0";
const NUMBERED: [(&[u8; 4], u8); 2] = [(PICTURES, 0x24), (MODELS, 0x25)];
const BLOCK_STEP: usize = 16;
const BLOCK_ALIGN: usize = 64;

/// The first block of a kind from `from` on.
fn find_block(d: &[u8], from: usize, code: &[u8; 4]) -> Option<usize> {
    let mut at = (from.next_multiple_of(BLOCK_STEP)..d.len()).step_by(BLOCK_STEP);
    at.find(|&at| d.get(at + 8..at + 12) == Some(code))
}

/// The number of the first block of a kind from `from` on (0 if there is none).
pub fn block_number(d: &[u8], from: usize, code: &[u8; 4]) -> u32 {
    find_block(d, from, code).and_then(|at| d.get(at + 15)).map_or(0, |&n| n.into())
}

/// Number the pictures and the models of an effect file in the order they come.
pub fn number_blocks(d: &mut [u8]) {
    for (code, mark) in NUMBERED {
        let (mut from, mut n) = (0usize, 0u8);
        while let Some(at) = find_block(d, from, code).filter(|at| at + BLOCK_STEP <= d.len()) {
            if d[at + 14] == mark {
                break;
            }
            (d[at + 14], d[at + 15]) = (mark, n);
            n = n.wrapping_add(1);
            let size = u32::from_le_bytes([d[at + 4], d[at + 5], d[at + 6], d[at + 7]]) as usize;
            // The next is looked for past its size, in steps that keep where it lies among 64 bytes.
            let end = (at - at % BLOCK_ALIGN).saturating_add(size);
            from = end
                .checked_next_multiple_of(BLOCK_ALIGN)
                .map_or(d.len(), |e| e.saturating_add(at % BLOCK_ALIGN));
        }
    }
}

/// How long an effect file's two cuts last, and the tick of each at which the units react.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CutTimes {
    pub length: [i32; CUT_COUNT],
    pub react: [i32; CUT_COUNT],
}

/// Where a cut's reaction tick is.
const CUT_REACT: usize = 4 + 8 + 36 + 24;

impl CutTimes {
    pub fn parse(d: &[u8]) -> Result<Self> {
        ensure!(d.get(..3) == Some(b"BED".as_slice()), "not an effect file");
        let mut out = Self::default();
        for i in 0..CUT_COUNT {
            let o = CUTS + i * (CUT_HEADER + PARTS_HEADER + PART_ENTRIES * PART);
            (out.length[i], out.react[i]) = (u32_at(d, o)? as i32, u32_at(d, o + CUT_REACT)? as i32);
        }
        Ok(out)
    }
}

/// A colour that comes and goes: from tick `from` over one time, back again so as to be done by tick `to`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Change {
    from: i32,
    rise: i32,
    to: i32,
    fall: i32,
}

/// The times a change can take, by number.
const CHANGE_TIMES: [i32; 4] = [0, 5, 15, 30];

/// What a change does at a tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    /// The colour comes, over these ticks.
    Come(i32),
    /// The old one comes back.
    Back(i32),
}

impl Change {
    fn parse(d: &[u8], at: usize) -> Result<Self> {
        let time = |o| Ok::<_, anyhow::Error>(CHANGE_TIMES.get(u32_at(d, o)? as usize).copied().unwrap_or(0));
        let tick = |o| Ok::<_, anyhow::Error>(u32_at(d, o)? as i32);
        Ok(Self { from: tick(at)?, rise: time(at + 4)?, to: tick(at + 8)?, fall: time(at + 12)? })
    }

    /// Whether it happens at all.
    pub fn runs(&self) -> bool {
        self.fall <= self.to && self.from < self.to - self.fall
    }

    pub fn at(&self, tick: i32) -> Option<Turn> {
        if tick == self.from {
            Some(Turn::Come(self.rise))
        } else {
            (tick == self.to - self.fall).then_some(Turn::Back(self.fall))
        }
    }
}

/// What a cut does besides its parts: it shakes the screen (how hard, when, how long), lights units from a place, and
/// colours the one it plays on. Colours are bytes red, green, blue in a little-endian word.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CutLook {
    pub shake: [u16; 3],
    pub light_from: PartPlace,
    pub light: u32,
    pub ambient: u32,
    pub light_change: Change,
    pub color: u32,
    pub color_change: Change,
}

impl CutLook {
    pub fn parse(d: &[u8], cut: usize) -> Result<Self> {
        ensure!(d.get(..3) == Some(b"BED".as_slice()), "not an effect file");
        let o = CUTS + cut * (CUT_HEADER + PARTS_HEADER + PART_ENTRIES * PART);
        // After the cut's length: the camera, the light, the model.
        let (camera, light, model) = (o + 4, o + 12, o + 48);
        let byte = |at: usize| d.get(at).copied().context("effect data too short");
        Ok(Self {
            shake: [u16_at(d, camera + 2)?, u16_at(d, camera + 4)?, u16_at(d, camera + 6)?],
            light_from: PartPlace {
                target: byte(light)?,
                height: byte(light + 1)?,
                direction: byte(light + 2)?,
                radius: u32_at(d, light + 4)?,
            },
            light: u32_at(d, light + 8)?,
            ambient: u32_at(d, light + 12)?,
            light_change: Change::parse(d, light + 16)?,
            color: u32_at(d, model)?,
            color_change: Change::parse(d, model + 4)?,
        })
    }
}

/// An effect file: two cuts of parts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EffectFile {
    pub cuts: [Vec<EffectPart>; CUT_COUNT],
    /// The ticks each cut's parts are drawn for (they fade at the end), and whether their sizes follow the unit's.
    pub draws: [i32; CUT_COUNT],
    pub scaled: [bool; CUT_COUNT],
}

impl EffectFile {
    pub fn parse(d: &[u8]) -> Result<Self> {
        ensure!(d.get(..3) == Some(b"BED".as_slice()), "not an effect file");
        let mut out = Self::default();
        let mut o = CUTS;
        for (i, cut) in out.cuts.iter_mut().enumerate() {
            o += CUT_HEADER;
            out.draws[i] = u32_at(d, o + 4)? as i32;
            out.scaled[i] = *d.get(o + 8).context("effect data too short")? != 0;
            let number = usize::from(u16_at(d, o)?).min(PART_ENTRIES);
            o += PARTS_HEADER;
            let mut entries = Vec::with_capacity(PART_ENTRIES);
            for i in 0..PART_ENTRIES {
                let e = o + i * PART;
                let place = PartPlace {
                    target: *d.get(e + 8).context("effect data too short")?,
                    height: *d.get(e + 9).context("effect data too short")?,
                    direction: *d.get(e + 10).context("effect data too short")?,
                    radius: u32_at(d, e + 12)?,
                };
                entries.push(EffectPart {
                    kind: u16_at(d, e)?,
                    offset: u32_at(d, e + 4)?,
                    place,
                    timing: u32_at(d, e + 16)?,
                });
            }
            o += PART_ENTRIES * PART;
            for i in 0..number {
                let mut p = entries[i];
                if p.kind == COPY {
                    let from = entries[p.offset as usize % PART_ENTRIES];
                    (p.kind, p.offset) = (from.kind, from.offset);
                }
                if p.kind == PARTICLE_PART {
                    p.timing += 1;
                }
                if p.kind != SKIPPED {
                    cut.push(p);
                }
            }
        }
        Ok(out)
    }
}

/// An effect file without parts.
pub fn empty_file() -> Vec<u8> {
    let mut d = vec![0; CUTS + CUT_COUNT * (CUT_HEADER + PARTS_HEADER + PART_ENTRIES * PART)];
    d[..6].copy_from_slice(b"BED300");
    d
}

/// A procedural part's header: its kind, the entry of the kind's built-in settings it uses when it has no records, and
/// its records (size, offset from the header, type).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Procedure {
    pub kind: u32,
    pub param: u32,
    pub records: Vec<[u32; 3]>,
}

impl Procedure {
    pub fn parse(d: &[u8], at: usize) -> Result<Self> {
        let count = u32_at(d, at + 8)? as usize;
        let records = (0..count)
            .map(|i| {
                let r = at + PROCEDURE_HEADER + i * PROCEDURE_RECORD;
                Ok([u32_at(d, r)?, u32_at(d, r + 4)?, u32_at(d, r + 8)?])
            })
            .collect::<Result<_>>()?;
        Ok(Self { kind: u32_at(d, at)?, param: u32_at(d, at + 4)?, records })
    }
}

/// The arcs of a lightning sphere.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ArcParams {
    pub pos: [f32; 4],
    pub blend: u32,
    pub number: u32,
    pub repeat: u8,
    pub width: f32,
    pub height: f32,
    pub refraction: f32,
    pub interval: u32,
    pub refresh: u32,
    pub split: u16,
    pub width_center: f32,
    pub color_center: u32,
    pub width_border: f32,
    pub color_border: u32,
    pub width_edge: f32,
    pub color_edge: u32,
}

impl ArcParams {
    pub fn parse(d: &[u8], a: usize) -> Result<Self> {
        Ok(Self {
            pos: [f32_at(d, a)?, f32_at(d, a + 4)?, f32_at(d, a + 8)?, f32_at(d, a + 12)?],
            blend: u32_at(d, a + 16)?,
            number: u32_at(d, a + 20)?,
            repeat: *d.get(a + 24).context("effect data too short")?,
            width: f32_at(d, a + 28)?,
            height: f32_at(d, a + 32)?,
            refraction: f32_at(d, a + 36)?,
            interval: u32_at(d, a + 40)?,
            refresh: u32_at(d, a + 44)?,
            split: u16_at(d, a + 48)?,
            width_center: f32_at(d, a + 52)?,
            color_center: u32_at(d, a + 56)?,
            width_border: f32_at(d, a + 60)?,
            color_border: u32_at(d, a + 64)?,
            width_edge: f32_at(d, a + 68)?,
            color_edge: u32_at(d, a + 72)?,
        })
    }
}

/// A lightning sphere: how long it lasts, fades in and out, and its radius from start to end.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SphereParams {
    pub life: i32,
    pub fade_in: i32,
    pub fade_out: i32,
    pub radius_start: i32,
    pub radius_end: i32,
    pub arcs: ArcParams,
}

impl SphereParams {
    pub fn parse(d: &[u8], o: usize) -> Result<Self> {
        let a = o + 20;
        let arcs = ArcParams::parse(d, a)?;
        Ok(Self {
            life: i32_at(d, o)?,
            fade_in: i32_at(d, o + 4)?,
            fade_out: i32_at(d, o + 8)?,
            radius_start: i32_at(d, o + 12)?,
            radius_end: i32_at(d, o + 16)?,
            arcs,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_come_and_are_back_by_their_end() {
        let c = Change { from: 1, rise: 5, to: 55, fall: 30 };
        assert!(c.runs() && !Change { from: 3, to: 3, ..c }.runs());
        assert_eq!(
            [0, 1, 2, 25, 55].map(|t| c.at(t)),
            [None, Some(Turn::Come(5)), None, Some(Turn::Back(30)), None]
        );
    }

    #[test]
    fn pictures_and_models_are_numbered_apart_in_their_order() {
        let mut d = vec![0u8; 512];
        for (at, code) in [(16, b"TMX0"), (144, b"PIB0"), (208, b"TMX0"), (400, b"PIB0")] {
            d[at + 4] = 48;
            d[at + 8..at + 12].copy_from_slice(code);
        }
        // Inside the first picture's own bytes: passed over.
        d[48 + 8..48 + 12].copy_from_slice(b"TMX0");
        number_blocks(&mut d);
        assert_eq!([31, 159, 223, 415, 63].map(|i| d[i]), [0, 0, 1, 1, 0]);
        let once = d.clone();
        number_blocks(&mut d);
        assert_eq!(d, once);
    }

    #[test]
    fn effect_files_resolve_copies_and_skip_entries() {
        let mut d = vec![0u8; CUTS + CUT_COUNT * (CUT_HEADER + PARTS_HEADER + PART_ENTRIES * PART)];
        d[..6].copy_from_slice(b"BED300");
        let parts = CUTS + CUT_HEADER;
        d[parts..parts + 2].copy_from_slice(&3u16.to_le_bytes());
        let entry = |i: usize| parts + PARTS_HEADER + i * PART;
        d[entry(0)..entry(0) + 2].copy_from_slice(&6u16.to_le_bytes());
        d[entry(0) + 4..entry(0) + 8].copy_from_slice(&0xC40u32.to_le_bytes());
        d[entry(1)..entry(1) + 2].copy_from_slice(&COPY.to_le_bytes());
        d[entry(1) + 16..entry(1) + 20].copy_from_slice(&40u32.to_le_bytes());
        d[entry(2)..entry(2) + 2].copy_from_slice(&SKIPPED.to_le_bytes());
        let f = EffectFile::parse(&d).unwrap();
        assert_eq!(f.cuts[0].len(), 2);
        assert_eq!((f.cuts[0][1].kind, f.cuts[0][1].offset, f.cuts[0][1].timing), (6, 0xC40, 40));
        assert!(f.cuts[1].is_empty());
    }
}
