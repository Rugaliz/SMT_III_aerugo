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
        let arcs = ArcParams {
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
        };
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
