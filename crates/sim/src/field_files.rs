//! Files of a field: its doors and its sky table.

use anyhow::{Context, Result, ensure};

/// Lift records before the doors.
const LIFTS: usize = 5;
const LIFT_BYTES: usize = 0x20;
const DOORS: usize = 256;
const DOOR_BYTES: usize = 100;
const NAME_BYTES: usize = 12;

/// How a door is used: by arriving at a terminal.
pub const DOOR_TERMINAL: u8 = 7;
/// By returning from an event or battle.
pub const DOOR_AFTER_EVENT: u8 = 8;
/// Doors walked through, and those that are something else.
pub const DOOR: u8 = 1;
pub const DOOR_RUN: u8 = 2;
pub const DOOR_FALL: u8 = 3;
pub const DOOR_JUMP: u8 = 4;
pub const DOOR_LADDER: u8 = 5;
pub const DOOR_LIFT: u8 = 6;
pub const DOOR_SCRIPT: u8 = 9;
pub const DOOR_WARP: u8 = 10;
/// What a door leads to: a field.
pub const LEADS_TO_FIELD: u8 = 0;
/// A lift (the door's field is its number, the area the floor).
pub const LEADS_TO_LIFT: u8 = 1;
/// An event (the door's field is its number).
pub const LEADS_TO_EVENT: u8 = 3;
/// A facility: a shop, the fusion, a terminal (`field` is its kind, `area` its number).
pub const LEADS_TO_FACILITY: u8 = 2;

/// A way from one place to another.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Door {
    pub kind: u8,
    /// Event flag that must be set (0: none).
    pub flag: i16,
    /// The area it is in and the name of its point.
    pub from: i16,
    pub name: String,
    /// The event it continues from; at terminals their kind and number; for other doors, how their two leaves
    /// move.
    pub event: i16,
    pub leaves: i16,
    /// The sound of its opening.
    pub sound: i16,
    /// The names of its leaves, parts of the field.
    pub leaf_names: [String; 2],
    pub leads_to: u8,
    /// A dark place (not 0).
    pub zone: u8,
    /// Field (0: the same one) and area.
    pub field: i16,
    pub area: i16,
    /// For events: the field to go on in, when not the door's own.
    pub back: i16,
    pub point: String,
    pub camera_mode: u8,
    /// The settings of the camera there.
    pub camera_lens: u8,
    pub camera: String,
    pub music: u8,
    /// The sound of steps beyond it, from 1 (0: as before).
    pub steps: u8,
    /// Bit 1: a script runs after arriving.
    pub after_flag: u8,
    pub after_script: String,
}

fn i16_at(d: &[u8], o: usize) -> i16 {
    i16::from_le_bytes([d[o], d[o + 1]])
}

fn name(d: &[u8]) -> String {
    let end = d.iter().position(|&b| b == 0).unwrap_or(d.len());
    String::from_utf8_lossy(&d[..end]).into_owned()
}

/// Floors of a lift.
pub const LIFT_FLOORS: usize = 6;

/// A lift: the area inside it, its sound, how many floors it has, and their numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lift {
    pub area: i32,
    pub sound: i16,
    pub count: i16,
    pub floors: [i16; LIFT_FLOORS],
    pub blocks: [i16; LIFT_FLOORS],
}

/// The lifts of a field.
pub fn parse_lifts(d: &[u8]) -> Result<Vec<Lift>> {
    ensure!(d.len() >= LIFTS * LIFT_BYTES, "door file too short");
    let lift = |r: &[u8]| Lift {
        area: i32::from_le_bytes([r[0], r[1], r[2], r[3]]),
        sound: i16_at(r, 4),
        count: i16_at(r, 6),
        floors: std::array::from_fn(|i| i16_at(r, 8 + 2 * i)),
        blocks: std::array::from_fn(|i| i16_at(r, 20 + 2 * i)),
    };
    Ok(d[..LIFTS * LIFT_BYTES].chunks_exact(LIFT_BYTES).map(lift).collect())
}

/// The doors of a field.
pub fn parse_doors(d: &[u8]) -> Result<Vec<Door>> {
    let start = LIFTS * LIFT_BYTES;
    ensure!(d.len() >= start + DOORS * DOOR_BYTES, "door file too short");
    Ok(d[start..start + DOORS * DOOR_BYTES]
        .chunks_exact(DOOR_BYTES)
        .map(|r| Door {
            kind: r[0],
            flag: i16_at(r, 2),
            from: i16_at(r, 4),
            name: name(&r[6..6 + NAME_BYTES]),
            event: i16_at(r, 18),
            leaves: i16_at(r, 20),
            sound: i16_at(r, 22),
            leaf_names: [name(&r[24..24 + NAME_BYTES]), name(&r[36..36 + NAME_BYTES])],
            leads_to: r[48],
            zone: r[49],
            field: i16_at(r, 50),
            area: i16_at(r, 52),
            back: i16_at(r, 54),
            point: name(&r[56..56 + NAME_BYTES]),
            camera_mode: r[68],
            camera_lens: r[69],
            camera: name(&r[70..70 + NAME_BYTES]),
            music: r[82],
            steps: r[83],
            after_flag: r[84],
            after_script: name(&r[85..DOOR_BYTES]),
        })
        .collect())
}

/// Things to look at: groups, views and extras come before the records themselves.
const LOOKS_START: usize = 0xAC0;
const LOOKS: usize = 40;
const LOOK_BYTES: usize = 0x138;
const LOOK_NAME: usize = 12;
/// Lines with a flag, and lines with a message.
pub const FLAG_LINES: usize = 4;
pub const MESSAGE_LINES: usize = 20;
/// Kinds of record: about a person (by the name of their point), about an area on the ground.
pub const LOOK_AT_PERSON: i16 = 0;
pub const LOOK_AT_AREA: i16 = 1;
/// Packs of names that share a record: their number, and the names of each.
const PACKS: usize = 8;
const PACK_MEMBERS: usize = 5;
const PACK_BYTES: usize = 4 + PACK_MEMBERS * PACK_MEMBER_BYTES;
const PACK_MEMBER_BYTES: usize = 16;

/// A line that branches on an event flag (0: none): where to go when it is clear and set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FlagLine {
    pub flag: i16,
    pub go: [u8; 2],
}

/// A line with a message: its kind (0 message, 1 choice, -1 none), where each answer goes, the flags it clears and
/// sets, and what else it does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MessageLine {
    pub kind: i16,
    pub message: i16,
    pub go: [u8; 4],
    pub flags: [i16; 2],
    pub view: u8,
    pub extra: u8,
}

/// What is said and done at a place of a field.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// Its kind (a person's, an area's; others are unused).
    pub kind: i16,
    pub area: i32,
    pub action: u8,
    /// The area on the ground it is about.
    pub name: String,
    pub flags: [FlagLine; FLAG_LINES],
    pub messages: [MessageLine; MESSAGE_LINES],
}

/// How something is looked at: whether the player is shown, the point they stand at and the camera (either may be
/// none).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LookView {
    pub player: bool,
    pub point: String,
    pub camera: String,
}

/// What a line does besides: its kind and parameters.
pub type LookExtra = [i32; 5];

const VIEWS_START: usize = 0x2A0;
const VIEW_BYTES: usize = 0x20;
const EXTRAS_START: usize = 0x7A0;
const EXTRA_BYTES: usize = 0x14;

/// The views and the extras of the things to look at of a field.
pub fn parse_views(d: &[u8]) -> Result<(Vec<LookView>, Vec<LookExtra>)> {
    ensure!(d.len() >= LOOKS_START, "look file too short");
    let int = |r: &[u8], i: usize| i32::from_le_bytes([r[4 * i], r[4 * i + 1], r[4 * i + 2], r[4 * i + 3]]);
    let view = |r: &[u8]| LookView {
        player: int(r, 0) == 1,
        point: name(&r[8..8 + LOOK_NAME]),
        camera: name(&r[20..20 + LOOK_NAME]),
    };
    let views = d[VIEWS_START..EXTRAS_START].chunks_exact(VIEW_BYTES).map(view).collect();
    let extras = d[EXTRAS_START..LOOKS_START].chunks_exact(EXTRA_BYTES);
    Ok((views, extras.map(|r| std::array::from_fn(|i| int(r, i))).collect()))
}

/// More names (with their area) that a record (by number, 0: none) is about.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LookPack {
    pub record: i32,
    pub names: Vec<(i32, String)>,
}

/// The packs of names of a field's things to look at.
pub fn parse_look_packs(d: &[u8]) -> Result<Vec<LookPack>> {
    ensure!(d.len() >= PACKS * PACK_BYTES, "look file too short");
    let pack = |r: &[u8]| LookPack {
        record: i32::from_le_bytes([r[0], r[1], r[2], r[3]]),
        names: r[4..].chunks_exact(PACK_MEMBER_BYTES).map(|m| (i32::from(m[0]), name(&m[1..]))).collect(),
    };
    Ok(d.chunks_exact(PACK_BYTES).take(PACKS).map(pack).collect())
}

/// The things to look at of a field, by record number.
pub fn parse_looks(d: &[u8]) -> Result<Vec<Look>> {
    ensure!(d.len() >= LOOKS_START + LOOKS * LOOK_BYTES, "look file too short");
    let records = d[LOOKS_START..].chunks_exact(LOOK_BYTES).take(LOOKS);
    let look = |r: &[u8]| Look {
        kind: i16_at(r, 0),
        area: i32::from(r[2]),
        action: r[3],
        name: name(&r[4..4 + LOOK_NAME]),
        flags: std::array::from_fn(|i| {
            let o = 4 + LOOK_NAME + 4 * i;
            FlagLine { flag: i16_at(r, o), go: [r[o + 2], r[o + 3]] }
        }),
        messages: std::array::from_fn(|i| {
            let o = 4 + LOOK_NAME + 4 * FLAG_LINES + 14 * i;
            MessageLine {
                kind: i16_at(r, o),
                message: i16_at(r, o + 2),
                go: [r[o + 4], r[o + 5], r[o + 6], r[o + 7]],
                flags: [i16_at(r, o + 8), i16_at(r, o + 10)],
                view: r[o + 12],
                extra: r[o + 13],
            }
        }),
    };
    Ok(records.map(look).collect())
}

/// A record of a field's sky table: the sky filter, the fog and the lights.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sky {
    pub filter: i32,
    pub filter_alpha: i32,
    pub filter_mode: i32,
    pub filter_anime: i32,
    /// Maximum, minimum, near, far.
    pub fog: [f32; 4],
    /// Bytes.
    pub fog_color: [i32; 3],
    /// Color and direction of the first scene light, and the ambient color.
    pub light: [f32; 3],
    pub light_dir: [f32; 3],
    pub ambient: [f32; 3],
    /// The same for the player.
    pub player_light: [f32; 3],
    pub player_light_dir: [f32; 3],
    pub player_ambient: [f32; 3],
}

const SKIES: usize = 256;
const SKY_BYTES: usize = 0xE0;

/// A field's sky table.
pub fn parse_skies(d: &[u8]) -> Result<Vec<Sky>> {
    let skies: Vec<Sky> = d.chunks_exact(SKY_BYTES).take(SKIES).map(sky).collect();
    ensure!(skies.len() == SKIES, "sky file too short");
    Ok(skies)
}

fn sky(r: &[u8]) -> Sky {
    let word = |i: usize| [r[4 * i], r[4 * i + 1], r[4 * i + 2], r[4 * i + 3]];
    let int = |i: usize| i32::from_le_bytes(word(i));
    let vec = |i: usize| [i, i + 1, i + 2].map(|k| f32::from_le_bytes(word(k)));
    Sky {
        filter: int(0) & 0xFF,
        filter_alpha: int(1),
        filter_mode: int(2),
        filter_anime: int(3),
        // The file has maximum, near, minimum, far.
        fog: [int(7), int(9), int(8), int(10)].map(|v| v as f32),
        fog_color: [int(11), int(12), int(13)],
        light: vec(14),
        light_dir: vec(17),
        ambient: vec(32),
        player_light: vec(35),
        player_light_dir: vec(38),
        player_ambient: vec(53),
    }
}

/// The sky table index an area starts with.
pub fn area_sky(f1: &[u8]) -> Result<i32> {
    let int = |o: usize| -> Result<i32> {
        let b: [u8; 4] = f1.get(o..o + 4).context("area file too short")?.try_into()?;
        Ok(i32::from_le_bytes(b))
    };
    int(int(0x1C)? as usize + 4)
}

/// The table of an area file holding its models, and the bytes of a record (its name's place at 8).
const MODEL_TABLE: u32 = 2;
const RECORD: usize = 0x24;

/// The names of an area's models (`.f1`), in order.
pub fn area_models(f1: &[u8]) -> Result<Vec<String>> {
    let word = |o: usize| -> Result<u32> {
        let b: [u8; 4] = f1.get(o..o + 4).context("area file too short")?.try_into()?;
        Ok(u32::from_le_bytes(b))
    };
    let (tables, at) = (word(0x14)? as usize, word(0x18)? as usize);
    let mut out = Vec::new();
    for t in 0..tables {
        let o = at + 12 * t;
        if word(o)? != MODEL_TABLE {
            continue;
        }
        let (count, start) = (word(o + 4)? as usize, word(o + 8)? as usize);
        for i in 0..count {
            let n = word(start + RECORD * i + 8)? as usize;
            let s = f1.get(n..).context("model name out of range")?;
            let end = s.iter().position(|&b| b == 0).unwrap_or(s.len());
            out.push(String::from_utf8_lossy(&s[..end]).into_owned());
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doors() {
        let mut d = vec![0; LIFTS * LIFT_BYTES + DOORS * DOOR_BYTES];
        let r = &mut d[LIFTS * LIFT_BYTES + DOOR_BYTES..];
        r[0] = 8;
        r[18..20].copy_from_slice(&601i16.to_le_bytes());
        r[52] = 2;
        r[56..64].copy_from_slice(b"01pos_01");
        r[82] = 1;
        let doors = parse_doors(&d).unwrap();
        assert_eq!(doors.len(), DOORS);
        assert_eq!(
            doors[1],
            Door { kind: 8, event: 601, area: 2, point: "01pos_01".into(), music: 1, ..Door::default() }
        );
    }

    #[test]
    fn looks_on_the_ground() {
        let mut d = vec![0; LOOKS_START + LOOKS * LOOK_BYTES];
        let r = &mut d[LOOKS_START + LOOK_BYTES..];
        r[..4].copy_from_slice(&[1, 0, 2, 3]);
        r[4..10].copy_from_slice(b"01d_06");
        // The second line with a flag, then the last line with a message.
        r[20..24].copy_from_slice(&[7, 0, 10, 11]);
        r[LOOK_BYTES - 14..LOOK_BYTES].copy_from_slice(&[1, 0, 5, 0, 1, 2, 3, 4, 8, 0, 9, 0, 6, 7]);
        let looks = parse_looks(&d).unwrap();
        assert_eq!(looks.len(), LOOKS);
        let l = &looks[1];
        assert_eq!((l.kind, l.area, l.action, l.name.as_str()), (LOOK_AT_AREA, 2, 3, "01d_06"));
        assert_eq!(l.flags[1], FlagLine { flag: 7, go: [10, 11] });
        assert_eq!(
            l.messages[MESSAGE_LINES - 1],
            MessageLine { kind: 1, message: 5, go: [1, 2, 3, 4], flags: [8, 9], view: 6, extra: 7 }
        );
        assert!(parse_looks(&d[1..]).is_err());
        // A pack of names for record 6.
        d[PACK_BYTES..PACK_BYTES + 4].copy_from_slice(&[6, 0, 0, 0]);
        d[PACK_BYTES + 4..PACK_BYTES + 13].copy_from_slice(b"\x0501npc_01");
        let packs = parse_look_packs(&d).unwrap();
        assert_eq!(packs.len(), PACKS);
        assert_eq!((packs[1].record, &packs[1].names[0]), (6, &(5, "01npc_01".to_string())));
    }

    #[test]
    fn skies() {
        let mut d = vec![0; SKIES * SKY_BYTES];
        let r = &mut d[SKY_BYTES..];
        r[4 * 7..4 * 8].copy_from_slice(&255i32.to_le_bytes());
        r[4 * 8..4 * 9].copy_from_slice(&2000i32.to_le_bytes());
        r[4 * 14..4 * 15].copy_from_slice(&0.7f32.to_le_bytes());
        let s = parse_skies(&d).unwrap()[1];
        assert_eq!(s.fog, [255.0, 0.0, 2000.0, 0.0]);
        assert_eq!(s.light, [0.7, 0.0, 0.0]);
        assert!(parse_skies(&d[1..]).is_err());
    }
}
