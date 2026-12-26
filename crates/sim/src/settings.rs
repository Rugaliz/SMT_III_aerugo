//! The game's settings: their values, presets and defaults, and what the rest of the game asks of them.

use crate::config_tables::{MOUSE_PRESETS, PAD_PRESETS, PAD_ROWS};
use crate::input::KEYBOARD_PRESETS;

/// The groups of settings, as the settings screen's tabs.
pub const AUDIO: usize = 0;
pub const GAME: usize = 1;
pub const GRAPHICS: usize = 2;
pub const DISPLAY: usize = 3;
pub const PAD: usize = 4;
pub const KEYBOARD: usize = 5;
pub const GROUPS: usize = 6;
/// Values kept of a group.
pub const VALUES: usize = 256;

/// Positions: audio.
pub const MUSIC_VOLUME: usize = 1;
pub const MUSIC_SET: usize = 2;
pub const EFFECT_VOLUME: usize = 3;
pub const MOVIE_VOLUME: usize = 4;
pub const VOICE_VOLUME: usize = 5;
pub const VOICE_LANGUAGE: usize = 6;
/// Game.
pub const DIFFICULTY: usize = 1;
pub const CURSOR_MEMORY: usize = 2;
pub const AUTO_REPEAT: usize = 3;
pub const CAMERA_VERTICAL: usize = 4;
pub const CAMERA_HORIZONTAL: usize = 5;
/// Graphics.
pub const GRAPHICS_PRESET: usize = 1;
pub const RENDER_SIZE: usize = 2;
pub const SHADOWS: usize = 3;
pub const ANTIALIASING: usize = 4;
pub const BRIGHTNESS: usize = 5;
pub const CONTRAST: usize = 6;
/// Display.
pub const RESOLUTION: usize = 1;
pub const MONITOR: usize = 2;
pub const SCREEN_MODE: usize = 3;
pub const VSYNC: usize = 4;
/// Gamepad.
pub const PAD_PRESET: usize = 1;
pub const PAD_ANALOG: usize = 2;
pub const PAD_FIRST: usize = 3;
/// Keyboard and mouse.
pub const KEY_PRESET: usize = 1;
pub const MOUSE_PRESET: usize = 2;
pub const MOUSE_SPEED: usize = 3;
pub const KEY_FIRST: usize = 4;

/// Screen modes.
pub const MODE_WINDOW: i32 = 0;
pub const MODE_FULLSCREEN: i32 = 1;
pub const MODE_BORDERLESS: i32 = 2;

pub const LOUDEST: i32 = 10;
const VOLUME_NORMAL: f32 = 5.0;
pub const LEVELS: i32 = 19;
pub const LEVEL_NORMAL: usize = 9;

/// Graphics presets: the render size, shadows and antialiasing, then brightness and contrast.
pub const GRAPHICS_PRESETS: [[i32; 7]; 3] =
    [[0, 0, 0, 1, 1, 9, 9], [0, 1, 1, 0, 0, 9, 9], [0, 2, 2, 0, 0, 9, 9]];
/// Port design: the first time the port starts, the 3D scenes are drawn at full size (the original starts with
/// its middle preset).
const FIRST_GRAPHICS: usize = 2;
const FIRST_AUDIO: [i32; 8] = [0, 5, 0, 5, 5, 5, 0, 0];
const FIRST_GAME: [i32; 6] = [0, 1, 0, 0, 0, 0];
const FIRST_DISPLAY: [i32; 5] = [0, 0, 0, 1, 1];
const FIRST_ANALOG: i32 = 2;
const FIRST_MOUSE_SPEED: i32 = 2;

/// The movement stick's dead zone (in its byte units) by its setting, and the camera's turn speed.
const ANALOG_ZONES: [u8; 5] = [0x78, 0x60, 0x40, 0x20, 0];
const ANALOG_CAMERA: [f32; 5] = [2.5, 3.5, 4.5, 5.5, 6.5];

/// What the rest of the game asks by number: group and position.
const ASKED: [(u32, usize, usize); 12] = [
    (0, AUDIO, MUSIC_VOLUME),
    (1, AUDIO, EFFECT_VOLUME),
    (2, AUDIO, VOICE_VOLUME),
    (3, AUDIO, MOVIE_VOLUME),
    (4, AUDIO, VOICE_LANGUAGE),
    (5, AUDIO, MUSIC_SET),
    (6, GAME, CAMERA_VERTICAL),
    (7, GAME, CAMERA_HORIZONTAL),
    (8, GRAPHICS, BRIGHTNESS),
    (9, GAME, DIFFICULTY),
    (11, GAME, CURSOR_MEMORY),
    (12, GAME, AUTO_REPEAT),
];

pub type Values = [[i32; VALUES]; GROUPS];

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// In use, and as the settings screen changes them.
    pub now: Box<Values>,
    /// As last confirmed.
    pub kept: Box<Values>,
    /// The graphics settings that only take effect when they are applied.
    pub graphics: [i32; 7],
    pub display: [i32; 5],
    /// The settings screen is open, and shows what it changed of the picture.
    pub open: bool,
    pub sample: bool,
    /// Counts up when the display settings are applied.
    pub display_changes: u32,
}

/// A group's first values. `western`: the language starts with the English voices.
pub fn first(group: usize, western: bool) -> [i32; VALUES] {
    let mut v = [0; VALUES];
    match group {
        AUDIO => {
            v[..8].copy_from_slice(&FIRST_AUDIO);
            v[VOICE_LANGUAGE] = i32::from(western);
        }
        GAME => v[..6].copy_from_slice(&FIRST_GAME),
        GRAPHICS => {
            v[..7].copy_from_slice(&GRAPHICS_PRESETS[FIRST_GRAPHICS]);
            v[GRAPHICS_PRESET] = FIRST_GRAPHICS as i32;
        }
        DISPLAY => v[..5].copy_from_slice(&FIRST_DISPLAY),
        PAD => {
            v[..34].copy_from_slice(&PAD_PRESETS[0]);
            v[PAD_ANALOG] = FIRST_ANALOG;
        }
        _ => {
            let (keys, mouse) = (&KEYBOARD_PRESETS[0], &MOUSE_PRESETS[0]);
            for (v, (&k, &m)) in v.iter_mut().zip(keys.iter().zip(mouse)) {
                *v = if k != -1 { k } else { m.max(0) };
            }
            v[MOUSE_SPEED] = FIRST_MOUSE_SPEED;
        }
    }
    v
}

impl Settings {
    pub fn new(western: bool) -> Self {
        let now: Box<Values> = Box::new(std::array::from_fn(|g| first(g, western)));
        let mut s = Self {
            kept: now.clone(),
            now,
            graphics: [0; 7],
            display: [0; 5],
            open: false,
            sample: false,
            display_changes: 0,
        };
        s.apply(GRAPHICS);
        s.apply(DISPLAY);
        s
    }

    /// Settings read from where they are kept.
    pub fn restore(&mut self, values: Values) {
        *self.now = values;
        *self.kept = values;
        self.apply(GRAPHICS);
        self.apply(DISPLAY);
    }

    pub fn get(&self, group: usize, at: usize) -> i32 {
        self.now[group][at]
    }

    /// What was changed is not confirmed yet.
    pub fn changed(&self) -> bool {
        self.now != self.kept
    }

    pub fn keep(&mut self) {
        self.kept = self.now.clone();
    }

    /// Take back a group's changes.
    pub fn take_back(&mut self, group: usize) {
        self.now[group] = self.kept[group];
        self.apply(group);
    }

    pub fn set_first(&mut self, group: usize, western: bool) {
        self.now[group] = first(group, western);
        self.kept[group] = self.now[group];
        self.apply(group);
    }

    /// Make a group's changes take effect.
    pub fn apply(&mut self, group: usize) {
        match group {
            GRAPHICS => self.graphics.copy_from_slice(&self.now[GRAPHICS][..7]),
            DISPLAY => {
                self.display.copy_from_slice(&self.now[DISPLAY][..5]);
                self.display_changes += 1;
            }
            _ => {}
        }
    }

    /// The sound's and the game's settings a game was saved with.
    pub fn take_from(&mut self, values: &Values) {
        for group in [AUDIO, GAME] {
            self.now[group] = values[group];
            self.kept[group] = values[group];
        }
    }

    /// The difficulty of a game loaded or started.
    pub fn set_difficulty(&mut self, v: i32) {
        self.now[GAME][DIFFICULTY] = v;
        self.kept[GAME][DIFFICULTY] = v;
    }

    /// Setting `number` as the rest of the game asks for it.
    pub fn asked(&self, number: u32) -> i32 {
        let found = ASKED.iter().find(|a| a.0 == number);
        found.map_or(0, |&(_, group, at)| self.now[group][at])
    }

    /// Loudness of a volume setting (1: normal).
    pub fn volume(&self, at: usize) -> f32 {
        self.now[AUDIO][at] as f32 / VOLUME_NORMAL
    }

    /// The level of brightness or contrast the picture is shown with; `preview`: the settings screen's own
    /// pictures.
    pub fn level(&self, at: usize, preview: bool) -> usize {
        let from = if self.sample || !self.open || preview { &self.now } else { &self.kept };
        usize::try_from(from[GRAPHICS][at]).ok().filter(|&l| l < LEVELS as usize).unwrap_or(LEVEL_NORMAL)
    }

    fn analog(&self) -> usize {
        usize::try_from(self.now[PAD][PAD_ANALOG]).unwrap_or(0)
    }

    pub fn analog_zone(&self) -> u8 {
        ANALOG_ZONES.get(self.analog()).copied().unwrap_or(ANALOG_ZONES[2])
    }

    pub fn analog_camera(&self) -> f32 {
        ANALOG_CAMERA.get(self.analog()).copied().unwrap_or(ANALOG_CAMERA[2])
    }

    /// The gamepad key set for a pad button in a context, if it can be set.
    pub fn pad_key(&self, button: u32, context: i32) -> Option<i32> {
        let row = PAD_ROWS.iter().position(|r| r[1] == button as i32 && r[0] == context)?;
        Some(self.kept[PAD][row])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_values_are_confirmed() {
        let mut s = Settings::new(true);
        assert!(!s.changed());
        assert_eq!(s.get(AUDIO, VOICE_LANGUAGE), 1);
        assert_eq!(s.get(KEYBOARD, KEY_FIRST), KEYBOARD_PRESETS[0][KEY_FIRST]);
        assert_eq!(s.get(KEYBOARD, KEY_FIRST + 1), MOUSE_PRESETS[0][KEY_FIRST + 1]);
        s.now[GRAPHICS][BRIGHTNESS] = 3;
        assert!(s.changed());
        s.open = true;
        assert_eq!((s.level(BRIGHTNESS, false), s.level(BRIGHTNESS, true)), (9, 3));
        s.sample = true;
        assert_eq!(s.level(BRIGHTNESS, false), 3);
        s.take_back(GRAPHICS);
        assert!(!s.changed());
    }

    /// The first preset answers with the pad's own buttons.
    #[test]
    fn first_pad_preset() {
        let s = Settings::new(false);
        assert_eq!(s.pad_key(6, 0), Some(1));
        assert_eq!(s.pad_key(3, 0), Some(10));
        assert_eq!(s.pad_key(8, 1), Some(13));
        assert_eq!(s.pad_key(9, 0), None);
    }
}
