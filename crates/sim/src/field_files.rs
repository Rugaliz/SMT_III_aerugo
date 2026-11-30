//! Files of a field: its doors and its sky table.

use anyhow::{Context, Result, ensure};

/// Lift records before the doors.
const LIFTS: usize = 5;
const LIFT_BYTES: usize = 0x20;
const DOORS: usize = 256;
const DOOR_BYTES: usize = 100;
const NAME_BYTES: usize = 12;

/// How a door is used: by returning from an event or battle.
pub const DOOR_AFTER_EVENT: u8 = 8;
/// Doors walked through, and those that are something else.
pub const DOOR: u8 = 1;
pub const DOOR_RUN: u8 = 2;
pub const DOOR_FALL: u8 = 3;
pub const DOOR_JUMP: u8 = 4;
pub const DOOR_LADDER: u8 = 5;
pub const DOOR_WARP: u8 = 10;
/// What a door leads to: a field.
pub const LEADS_TO_FIELD: u8 = 0;

/// A way from one place to another.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Door {
    pub kind: u8,
    /// Event flag that must be set (0: none).
    pub flag: i16,
    /// The area it is in and the name of its point.
    pub from: i16,
    pub name: String,
    /// The event it continues from; for other doors, how their two leaves move.
    pub event: i16,
    pub leaves: i16,
    /// The sound of its opening.
    pub sound: i16,
    pub leads_to: u8,
    /// Damage zone.
    pub zone: u8,
    /// Field (0: the same one) and area.
    pub field: i16,
    pub area: i16,
    pub point: String,
    pub camera_mode: u8,
    pub camera: String,
    pub music: u8,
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
            leads_to: r[48],
            zone: r[49],
            field: i16_at(r, 50),
            area: i16_at(r, 52),
            point: name(&r[56..56 + NAME_BYTES]),
            camera_mode: r[68],
            camera: name(&r[70..70 + NAME_BYTES]),
            music: r[82],
            after_flag: r[84],
            after_script: name(&r[85..DOOR_BYTES]),
        })
        .collect())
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
