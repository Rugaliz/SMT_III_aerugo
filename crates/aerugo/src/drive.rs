//! Development: the game driven step by step by another program (`AERUGO_DRIVE=1`), by lines on its standard input.
//!
//! `run <ticks>` plays on and answers with a line of where things stand (`@ tick field area x y z camera control battle prompt`);
//! `tap <key>` presses a key for the next tick, `hold <key>` and `drop <key>` until told otherwise, `shot <file.ppm>`
//! saves the next frame, `heal` gives the party its life and magic back, `quit` ends the game.

use std::collections::HashSet;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use sdl3::keyboard::Scancode;

/// Ticks played for one frame drawn.
const TICKS_A_FRAME: u32 = 8;
/// Frames nobody asked for are drawn this often at most.
const FRAME_TIME: Duration = Duration::from_millis(500);

#[derive(Debug, Default)]
pub struct Drive {
    left: u32,
    taps: HashSet<Scancode>,
    held: HashSet<Scancode>,
    pub shots: Vec<PathBuf>,
    /// The party is to be healed.
    pub heals: bool,
    /// The enemies are to be weakened too.
    pub weakens: bool,
    /// The spells to be in effect in the field (bits).
    pub spells: Option<u32>,
    drawn: Option<Instant>,
}

impl Drive {
    pub fn asked() -> Option<Self> {
        std::env::var_os("AERUGO_DRIVE").map(|_| Self::default())
    }

    /// The ticks to play before the next frame. When all asked for are played, `standing` is told and more is asked for (none: the game ends).
    pub fn next(&mut self, standing: impl Fn() -> String) -> Option<u32> {
        if self.left == 0 {
            println!("@ {}", standing());
            std::io::stdout().flush().ok()?;
        }
        while self.left == 0 {
            let mut line = String::new();
            if std::io::stdin().lock().read_line(&mut line).ok()? == 0 {
                return None;
            }
            let (word, rest) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
            let key = || {
                let k = Scancode::from_name(rest);
                if k.is_none() {
                    log::error!("no key {rest:?}");
                }
                k
            };
            match word {
                "run" => self.left = rest.parse().unwrap_or(1),
                "tap" => self.taps.extend(key()),
                "hold" => self.held.extend(key()),
                "drop" => {
                    key().map(|k| self.held.remove(&k));
                }
                "shot" => self.shots.push(rest.into()),
                "heal" => self.heals = true,
                "weaken" => (self.heals, self.weakens) = (true, true),
                "spells" => self.spells = rest.parse().ok(),
                "quit" => return None,
                _ => log::error!("no such command: {line:?}"),
            }
        }
        // A frame is drawn at once when it is to be saved.
        let ticks = if self.shots.is_empty() { self.left.min(TICKS_A_FRAME) } else { 1 };
        self.left -= ticks;
        Some(ticks)
    }

    /// Whether to draw a frame though none is to be saved.
    pub fn draws(&mut self) -> bool {
        let due = self.drawn.is_none_or(|t| t.elapsed() >= FRAME_TIME);
        if due {
            self.drawn = Some(Instant::now());
        }
        due
    }

    /// The keys down in a tick, and those just pressed.
    pub fn keys(&mut self, held: &mut HashSet<Scancode>, pressed: &mut HashSet<Scancode>) {
        held.extend(self.held.iter().chain(&self.taps));
        pressed.extend(self.taps.drain());
    }
}
