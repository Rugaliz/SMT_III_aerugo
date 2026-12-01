//! Lip movement: the mouth of the unit that speaks follows times listed for each voice.

use std::collections::HashMap;

/// What the messages do to the lips.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LipEvent {
    /// A page with lip movement begins.
    Page,
    /// The voice of message `0` begins.
    Voice(String),
    /// The voice is cut off.
    Stop,
}

/// The state of speech this tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Speech {
    /// A page is being spoken, or revealed.
    pub speaking: bool,
    /// A voice plays.
    pub voice: bool,
}

/// What the mouth does now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mouth {
    Moves,
    Rests,
}

/// The lips of the scene.
#[derive(Clone, Debug, Default)]
pub struct Lips {
    /// Times of each voice: the mouth moves from the second to the third, the fourth to the fifth...
    times: HashMap<String, Vec<f32>>,
    /// The unit whose mouth moves.
    pub unit: Option<i32>,
    /// The unit pages with lip movement are spoken by.
    pub speaker: Option<i32>,
    line: Option<String>,
    moving: bool,
    time: f32,
}

/// The times of an event's voices: UTF-16 lines of a voice, a count and the times.
pub fn parse_times(data: &[u8]) -> HashMap<String, Vec<f32>> {
    let units: Vec<u16> = data.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
    let text = String::from_utf16_lossy(&units);
    let mut out = HashMap::new();
    for line in text.trim_start_matches('\u{feff}').lines().filter(|l| !l.is_empty()) {
        let mut f = line.split(',');
        let Some(name) = f.next() else { continue };
        let times = std::iter::once(0.0).chain(f.skip(1).filter_map(|t| t.trim().parse().ok())).collect();
        out.insert(name.to_string(), times);
    }
    out
}

impl Lips {
    pub fn set_times(&mut self, times: HashMap<String, Vec<f32>>) {
        self.times = times;
    }

    /// The voice of a message begins. `english`: it is an English one.
    pub fn voice(&mut self, id: &str, english: bool) {
        let name = if english { format!("{id}_e") } else { id.to_string() };
        self.line = self.times.contains_key(&name).then_some(name);
        (self.moving, self.time) = (false, 0.0);
    }

    /// Nothing is spoken any more. Returns the unit whose mouth comes to rest.
    pub fn stop(&mut self) -> Option<i32> {
        (self.line, self.moving, self.time) = (None, false, 0.0);
        self.unit.take()
    }

    /// A voice with times is being spoken.
    pub fn timed(&self) -> bool {
        self.line.is_some()
    }

    /// `dt` seconds on: the unit whose mouth changes, and what it does.
    pub fn tick(&mut self, dt: f32) -> Option<(i32, Mouth)> {
        let unit = self.unit?;
        let times = self.times.get(self.line.as_ref()?)?;
        if self.speaker != Some(unit) {
            return None;
        }
        self.time += dt;
        let i = times
            .windows(2)
            .position(|t| t[0] <= self.time && t[1] >= self.time)
            .unwrap_or(times.len().saturating_sub(1));
        let moves = i % 2 == 1;
        if moves == self.moving {
            return None;
        }
        self.moving = moves;
        Some((unit, if moves { Mouth::Moves } else { Mouth::Rests }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouths_follow_the_times_of_the_voice() {
        let file: Vec<u8> =
            "E602_L0001_e,4,0.1,0.5,1.0,1.5\r\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut l = Lips::default();
        l.set_times(parse_times(&file));
        (l.unit, l.speaker) = (Some(7), Some(7));
        l.voice("E602_L0002", true);
        assert!(!l.timed());
        l.voice("E602_L0001", true);
        assert!(l.timed());
        let mut changes = Vec::new();
        for tick in 1..=20 {
            if let Some((unit, m)) = l.tick(0.1) {
                assert_eq!(unit, 7);
                changes.push((tick, m));
            }
        }
        let of = |m| changes.iter().filter(|c| c.1 == m).map(|c| c.0).collect::<Vec<_>>();
        assert_eq!(of(Mouth::Moves).len(), 2);
        assert_eq!(of(Mouth::Rests).len(), 2);
        assert!(changes.windows(2).all(|c| c[0].0 < c[1].0 && c[0].1 != c[1].1), "{changes:?}");
        assert_eq!(l.stop(), Some(7));
        assert!(!l.timed());
    }
}
