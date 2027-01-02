//! The sound system: music on two crossfading channels, sixteen sound effect channels and the voices of
//! events. Game code asks for sounds by number or name; which clips they are and which bundles hold them comes
//! from the sound id tables and the game's bundle tables.
//!
//! Timed changes advance once per frame in the original; the port advances them once per tick.

use std::collections::{HashMap, HashSet};

use crate::sound_ids::{Kind, SoundDef, SoundIds};

/// Seconds per tick.
const TICK_SECONDS: f32 = 1.0 / crate::tick::GAME_TICK_HZ as f32;
const MUSIC_CHANNELS: usize = 2;
const EFFECT_CHANNELS: usize = 16;
const VOICE_CHANNELS: usize = 2;
/// Music fades out over at least this long when other music replaces it.
const MIN_CROSSFADE: f32 = 0.1;
/// Fade of music stopped by the event and menu commands.
const FADE_OUT: f32 = 2.0;
/// Seconds music takes to stop.
const STOP_FADE: f32 = 0.1;
/// Fade into the music a transition asks for.
const TRANSITION_FADE: f32 = 1.0;
/// Music is not started closer to its end than this.
const START_MARGIN: f32 = 0.01;
/// How fast music gets quieter under a voice, and the fade back.
const LOWER_PER_SECOND: f32 = 0.5;
const RAISE_FADE: f32 = 2.0;
/// Fade of an interrupted voice; voices closer than this to their end are cut.
const VOICE_FADE: f32 = 0.05;
const VOICE_END_MARGIN: f32 = 0.1;
/// Sound effects that play through the music group.
const MUSIC_GROUP_EFFECTS: std::ops::RangeInclusive<i32> = 0x57_0050..=0x57_0052;
/// One effect fades out when stopped.
const FADING_EFFECT: i32 = 0x57_0060;
const FADING_EFFECT_FADE: f32 = 0.15;
/// One piece of music always fades the current one first when changed to.
const TRANSITION_STOPS_FIRST: i32 = 0x123_0005;
/// One piece of event music fades out slowly.
const SLOW_FADE_MUSIC: i32 = 0x126_0002;
const SLOW_FADE: f32 = 4.0;

/// Output groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Music,
    Effect,
    Voice,
}

/// A clip in the game's bundles.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ClipRef {
    pub bundle: String,
    /// Path below the bundle's assets, without its extension.
    pub path: String,
}

/// A sound being played.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Playing(pub u64);

/// What plays the clips.
pub trait SoundBackend {
    fn exists(&mut self, clip: &ClipRef) -> bool;
    /// Length in seconds.
    fn length(&mut self, clip: &ClipRef) -> f32;
    fn play(&mut self, clip: &ClipRef, group: Group, looping: bool, volume: f32, start: f32) -> Playing;
    fn playing(&self, p: Playing) -> bool;
    /// Position in seconds.
    fn time(&self, p: Playing) -> f32;
    fn set_volume(&mut self, p: Playing, volume: f32);
    fn stop(&mut self, p: Playing);
}

/// Where the bundle tables put a clip: 1 and 2 music, 3 and 4 effects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BundleKind(pub u8);

/// The game's tables of which bundle holds which music and effects: per bundle key, in file order, the names.
#[derive(Clone, Debug, Default)]
pub struct BundleTable {
    keys: Vec<(String, Vec<(String, BundleKind)>)>,
}

impl BundleTable {
    /// Add a table's text: lines `"name","key",comment`.
    pub fn append(&mut self, text: &str, kind: BundleKind) {
        for line in text.split("\r\n") {
            let columns: Vec<&str> = line.split(',').collect();
            if columns.len() != 3 || columns[0].starts_with("//") || !columns[0].starts_with('"') {
                continue;
            }
            let (name, key) = (columns[0].replace('"', ""), columns[1].replace('"', ""));
            match self.keys.iter_mut().find(|(k, _)| *k == key) {
                Some((_, names)) => names.push((name, kind)),
                None => self.keys.push((key, vec![(name, kind)])),
            }
        }
    }

    /// Names of a key.
    fn names(&self, key: &str) -> impl Iterator<Item = &str> {
        self.keys.iter().filter(move |(k, _)| k == key).flat_map(|(_, n)| n).map(|(n, _)| n.as_str())
    }

    /// The first key holding `name`.
    fn find(&self, name: &str) -> Option<(&str, BundleKind)> {
        self.keys
            .iter()
            .find_map(|(k, names)| names.iter().find(|(n, _)| n == name).map(|(_, kind)| (k.as_str(), *kind)))
    }
}

/// A fade running on a music channel.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fade {
    None,
    /// Rising to (and, under voices, falling below) full volume.
    In {
        seconds: f32,
    },
    Out {
        seconds: f32,
    },
}

#[derive(Clone, Debug)]
struct MusicChannel {
    playing: Option<Playing>,
    clip: Option<ClipRef>,
    volume: f32,
    fade: Fade,
    /// The sound the channel counts as playing: cleared when it starts to fade out.
    id: i32,
    /// Name of the file played.
    file: String,
}

#[derive(Clone, Copy, Debug, Default)]
struct EffectChannel {
    playing: Option<Playing>,
    id: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum VoiceFade {
    None,
    /// Lowering; waits while the message is being spoken.
    Lowering,
    /// Stops next frame.
    Ending,
}

#[derive(Clone, Debug)]
struct VoiceChannel {
    playing: Option<Playing>,
    length: f32,
    volume: f32,
    fade: VoiceFade,
}

/// The sound system's state.
#[derive(Debug)]
pub struct Sounds {
    ids: SoundIds,
    music_table: BundleTable,
    effect_table: BundleTable,
    /// Bundle keys whose effects are loaded, and the effects.
    loaded_keys: HashSet<String>,
    effects: HashMap<i32, (SoundDef, Option<ClipRef>)>,
    music: [MusicChannel; MUSIC_CHANNELS],
    effect_channels: [EffectChannel; EFFECT_CHANNELS],
    voices: [VoiceChannel; VOICE_CHANNELS],
    /// Name and id of the current music.
    now: Option<&'static str>,
    now_id: i32,
    /// Positions to continue music from, by name.
    continue_at: HashMap<&'static str, f32>,
    /// Seconds the current voice still runs, while one counts as playing.
    voice_left: Option<f32>,
    /// English voices and effects replace the Japanese ones; their other ids.
    english: bool,
    english_effects: HashMap<i32, i32>,
    /// Voices of the messages of the loaded events: message id to bundle.
    event_voices: HashMap<String, String>,
    /// Voices are on (their volume setting is not zero).
    voices_on: bool,
    /// A voice is playing: music is lowered.
    lowered: bool,
    /// Scripts have music lowered.
    quiet: bool,
}

/// Volume of music under a voice.
const LOWERED_VOLUME: f32 = 0.4;

fn idle_music() -> MusicChannel {
    MusicChannel { playing: None, clip: None, volume: 1.0, fade: Fade::None, id: 0, file: String::new() }
}

impl Default for Sounds {
    fn default() -> Self {
        Self {
            ids: SoundIds::new(),
            music_table: BundleTable::default(),
            effect_table: BundleTable::default(),
            loaded_keys: HashSet::new(),
            effects: HashMap::new(),
            music: std::array::from_fn(|_| idle_music()),
            effect_channels: Default::default(),
            voices: std::array::from_fn(|_| VoiceChannel {
                playing: None,
                length: 0.0,
                volume: 1.0,
                fade: VoiceFade::None,
            }),
            now: None,
            now_id: 0,
            continue_at: HashMap::new(),
            voice_left: None,
            english: false,
            english_effects: HashMap::new(),
            event_voices: HashMap::new(),
            voices_on: true,
            lowered: false,
            quiet: false,
        }
    }
}

/// Bundle keys resident from the start.
const RESIDENT_EFFECTS: [&str; 5] = ["common", "fcmn", "battle", "ecmn", "fcmn_1"];

/// Music and effect files end in this when they loop; the tables name them without.
const LOOP_SUFFIX: &str = "_L_";

fn table_name(file: &str) -> &str {
    file.strip_suffix(LOOP_SUFFIX).unwrap_or(file)
}

impl Sounds {
    /// Set up with the game's bundle tables. `english`: English voices (`english_effects`: the effects that
    /// replace others then).
    pub fn new(
        music_table: BundleTable,
        effect_table: BundleTable,
        english: bool,
        english_effects: HashMap<i32, i32>,
    ) -> Self {
        let mut s = Self { music_table, effect_table, english, english_effects, ..Self::default() };
        for key in RESIDENT_EFFECTS {
            s.load_effects(key);
        }
        s
    }

    fn english_id(&self, id: i32) -> i32 {
        if self.english { self.english_effects.get(&id).copied().unwrap_or(id) } else { id }
    }

    /// Load the effects of bundle `key`.
    pub fn load_effects(&mut self, key: &str) {
        if !self.effect_table.keys.iter().any(|(k, _)| k == key) || !self.loaded_keys.insert(key.to_string())
        {
            return;
        }
        let names: Vec<String> = self.effect_table.names(key).map(str::to_string).collect();
        for name in names {
            self.load_effect(&name);
        }
    }

    /// Load the effect named `name`.
    pub fn load_effect(&mut self, name: &str) {
        let id = self.ids.find_name(Kind::SoundEffect, name);
        let id = self.english_id(id);
        if id == -1 || self.effects.contains_key(&id) || self.ids.find_number(Kind::SoundEffect, id) == -1 {
            return;
        }
        if let Some(d) = self.ids.last().copied() {
            let clip = self.effect_clip(d.file);
            self.effects.entry(d.id).or_insert((d, clip));
        }
    }

    fn effect_clip(&self, file: &str) -> Option<ClipRef> {
        let (key, kind) = self.effect_table.find(table_name(file))?;
        let dir = match kind.0 {
            3 => "se",
            4 => "se2",
            _ => "bgm",
        };
        Some(ClipRef { bundle: key.to_string(), path: format!("sound/{dir}/{file}") })
    }

    fn music_clip(&self, file: &str) -> Option<ClipRef> {
        let (key, kind) = self.music_table.find(table_name(file))?;
        let dir = match kind.0 {
            1 => "bgm",
            _ => "bgm2",
        };
        Some(ClipRef { bundle: key.to_string(), path: format!("sound/{dir}/{file}") })
    }

    // Sound effects.

    /// Play effect number `n`.
    pub fn play_effect(&mut self, b: &mut dyn SoundBackend, n: i32) {
        if n == -1 {
            return;
        }
        let id = self.ids.find_number(Kind::SoundEffect, n);
        if id != -1 {
            self.play_effect_id(b, id);
        }
    }

    /// Play the effect with id `id`.
    pub fn play_effect_with_id(&mut self, b: &mut dyn SoundBackend, id: i32) {
        self.play_effect_id(b, id);
    }

    /// The id of effect number `n` (-1: none).
    pub fn effect_id(&mut self, n: i32) -> i32 {
        self.ids.find_number(Kind::SoundEffect, n)
    }

    /// The number of the music named `name` (-1: none).
    pub fn music_number(&mut self, name: &str) -> i32 {
        if self.ids.find_name(Kind::Music, name) == -1 {
            return -1;
        }
        self.ids.last().map_or(-1, |d| d.key_id)
    }

    /// How many effects bundle `key` has.
    pub fn effect_count(&self, key: &str) -> usize {
        self.effect_table.names(key).count()
    }

    /// Whether the sound of a fall plays, but for its last second.
    pub fn fall_plays(&self, b: &mut dyn SoundBackend) -> bool {
        for c in &self.effect_channels {
            let Some(p) = c.playing.filter(|&p| b.playing(p)) else { continue };
            let Some((def, Some(clip))) = self.effects.get(&c.id) else { continue };
            if crate::unit_sounds::is_fall(def.key_name) {
                return b.time(p) <= b.length(clip) - 1.0;
            }
        }
        false
    }

    /// Play the effect named `name`.
    pub fn play_effect_named(&mut self, b: &mut dyn SoundBackend, name: &str) {
        let id = self.ids.find_name(Kind::SoundEffect, name);
        self.play_effect_id(b, id);
    }

    /// Play the effect named `name` this loud (1: as it is).
    pub fn play_effect_as_loud(&mut self, b: &mut dyn SoundBackend, name: &str, loud: f32) {
        let id = self.ids.find_name(Kind::SoundEffect, name);
        self.play_effect_loud(b, id, loud);
    }

    fn play_effect_id(&mut self, b: &mut dyn SoundBackend, id: i32) {
        self.play_effect_loud(b, id, 1.0);
    }

    /// Play the effect with this id this loud (1: as it is).
    pub fn play_effect_loud(&mut self, b: &mut dyn SoundBackend, id: i32, loud: f32) {
        let id = self.english_id(id);
        let Some((def, clip)) = self.effects.get(&id) else {
            log::debug!("sound effect {id:#x} is not loaded");
            return;
        };
        let Some(c) = self.effect_channels.iter_mut().find(|c| !c.playing.is_some_and(|p| b.playing(p)))
        else {
            return;
        };
        let group = if MUSIC_GROUP_EFFECTS.contains(&id) { Group::Music } else { Group::Effect };
        log::debug!("sound effect {id:#x}, loudness {loud:.2}");
        c.playing = clip.as_ref().map(|clip| b.play(clip, group, def.looping, loud, 0.0));
        c.id = id;
    }

    /// Stop effect `id` (−1: all).
    pub fn stop_effects(&mut self, b: &mut dyn SoundBackend, id: i32) {
        for c in &mut self.effect_channels {
            if c.id == id || id == -1 {
                if let Some(p) = c.playing.take() {
                    if id == FADING_EFFECT {
                        log::debug!("effect fade of {FADING_EFFECT_FADE} s not ported: stopped");
                    }
                    b.stop(p);
                }
                c.id = 0;
            }
        }
    }

    /// Stop sound `id` (−1: all): its effects, and music channels playing under that id (fading out).
    pub fn stop_sound(&mut self, b: &mut dyn SoundBackend, id: i32) {
        self.stop_effects(b, id);
        self.fade_out_channels(b, id, STOP_FADE);
    }

    // Music.

    /// Play music number `n` (unless it is the current one).
    pub fn play_music(&mut self, b: &mut dyn SoundBackend, n: i32) {
        let id = self.ids.find_number(Kind::Music, n);
        if id != 0 && id != self.now_id {
            self.start_music(b, id, 0.0, 0.0);
        }
    }

    /// Play the music named `name` (unless it is the current one).
    pub fn play_music_named(&mut self, b: &mut dyn SoundBackend, name: &str) {
        let id = self.ids.find_name(Kind::Music, name);
        if id != self.now_id {
            self.start_music(b, id, 0.0, 0.0);
        }
    }

    /// Crossfade to the music `id`, or with −1 to the one numbered after the current.
    pub fn change_music(&mut self, b: &mut dyn SoundBackend, id: i32) {
        let id = if id == -1 {
            self.now_id.wrapping_add(1)
        } else {
            if id == TRANSITION_STOPS_FIRST {
                self.fade_out_channels(b, self.now_id, TRANSITION_FADE);
            }
            id
        };
        if id != self.now_id {
            self.start_music(b, id, TRANSITION_FADE, 0.0);
        }
    }

    fn start_music(&mut self, b: &mut dyn SoundBackend, id: i32, fade: f32, start: f32) {
        if self.ids.find_number(Kind::Music, id) == -1 {
            return;
        }
        let Some(def) = self.ids.last().copied() else { return };
        let clip = self.music_clip(def.file);
        let start = if start < 0.0 { self.continue_at.get(def.name).copied().unwrap_or(0.0) } else { start };
        let mut again = None;
        for i in 0..MUSIC_CHANNELS {
            if !self.music_playing(b, i) {
                continue;
            }
            // A channel still fading out the same music takes it back.
            if self.music[i].id == 0 && self.music[i].file.contains(def.name) {
                again = Some(i);
            }
            let old = self.music[i].id;
            if old != 0 {
                self.fade_out_channels(b, old, fade.max(MIN_CROSSFADE));
            }
        }
        let Some(i) = again.or_else(|| (0..MUSIC_CHANNELS).find(|&i| !self.music_playing(b, i))) else {
            return;
        };
        self.quiet = false;
        let target = self.music_volume();
        let playing = self.music_playing(b, i);
        let ch = &mut self.music[i];
        if let Some(clip) = clip {
            if ch.clip.as_ref() != Some(&clip) || !playing {
                if let Some(p) = ch.playing.take() {
                    b.stop(p);
                }
                let at = if start < b.length(&clip) - START_MARGIN { start } else { 0.0 };
                ch.volume = 0.0;
                ch.playing = Some(b.play(&clip, Group::Music, def.looping, 0.0, at));
                ch.clip = Some(clip);
            }
        } else {
            log::warn!("music {} ({id:#x}) is in no bundle", def.name);
        }
        if fade <= 0.0 {
            ch.volume = target;
            if let Some(p) = ch.playing {
                b.set_volume(p, target);
            }
        }
        ch.fade = Fade::In { seconds: fade };
        ch.id = id;
        ch.file = def.file.to_string();
        self.now = Some(def.name);
        self.now_id = id;
        // The first step happens at once.
        self.step_music(b, i, TICK_SECONDS);
    }

    fn music_playing(&self, b: &dyn SoundBackend, i: usize) -> bool {
        self.music[i].playing.is_some_and(|p| b.playing(p))
    }

    /// Full volume of music, lowered under a voice.
    fn music_volume(&self) -> f32 {
        if self.lowered || self.quiet { LOWERED_VOLUME } else { 1.0 }
    }

    /// Lower the music, or raise it again (a new piece starts at full volume).
    pub fn set_music_quiet(&mut self, quiet: bool) {
        self.quiet = quiet;
    }

    /// Fade out music `id` (−1: all).
    pub fn fade_out_music(&mut self, b: &mut dyn SoundBackend, id: i32) {
        if id != -1 {
            self.fade_out_channels(b, id, FADE_OUT);
        }
    }

    /// Stop the music named `name`.
    pub fn stop_music_named(&mut self, b: &mut dyn SoundBackend, name: &str) {
        let id = self.ids.find_name(Kind::Music, name);
        self.fade_out_channels(b, id, STOP_FADE);
    }

    /// Fade in music number `n` over `seconds` (unless it is the current one).
    pub fn fade_in_music_number(&mut self, b: &mut dyn SoundBackend, n: i32, seconds: f32) {
        let id = self.ids.find_number(Kind::Music, n);
        if id != 0 && id != self.now_id {
            self.start_music(b, id, seconds, 0.0);
        }
    }

    /// Play music number `n` again from where it was stopped, fading in over `seconds` (unless it is the current one).
    pub fn continue_music_number(&mut self, b: &mut dyn SoundBackend, n: i32, seconds: f32) {
        let id = self.ids.find_number(Kind::Music, n);
        if id != 0 && id != self.now_id {
            self.start_music(b, id, seconds, -1.0);
        }
    }

    /// Stop music number `n`.
    pub fn stop_music_number(&mut self, b: &mut dyn SoundBackend, n: i32) {
        let id = self.ids.find_number(Kind::Music, n);
        self.fade_out_channels(b, id, STOP_FADE);
    }

    /// Fade out music number `n`.
    pub fn fade_out_music_number(&mut self, b: &mut dyn SoundBackend, n: i32) {
        let id = self.ids.find_number(Kind::Music, n);
        if id == SLOW_FADE_MUSIC {
            self.fade_out_channels(b, id, SLOW_FADE);
        } else {
            self.fade_out_music(b, id);
        }
    }

    /// Whether some music is still fading out.
    pub fn music_fading_out(&self) -> bool {
        self.music.iter().any(|m| m.playing.is_some() && matches!(m.fade, Fade::Out { .. }))
    }

    fn fade_out_channels(&mut self, b: &mut dyn SoundBackend, id: i32, seconds: f32) {
        for i in 0..MUSIC_CHANNELS {
            if self.music[i].id != id && id != -1 {
                continue;
            }
            if self.music_playing(b, i) {
                if let (Some(name), Some(p)) = (self.now, self.music[i].playing) {
                    self.continue_at.insert(name, b.time(p));
                }
                self.music[i].fade = Fade::Out { seconds };
                self.step_music(b, i, TICK_SECONDS);
            }
            if self.music[i].id == self.now_id {
                self.now = None;
                self.now_id = 0;
            }
            self.music[i].id = 0;
        }
    }

    fn step_music(&mut self, b: &mut dyn SoundBackend, i: usize, dt: f32) {
        let target = self.music_volume();
        let lowered = self.lowered || self.quiet;
        let ch = &mut self.music[i];
        let Some(p) = ch.playing else {
            ch.fade = Fade::None;
            return;
        };
        match &mut ch.fade {
            Fade::None => return,
            Fade::In { seconds } => {
                if ch.volume < target {
                    ch.volume = (ch.volume + dt / *seconds * target).min(target);
                } else if lowered {
                    if target < ch.volume {
                        ch.volume -= dt * LOWER_PER_SECOND;
                    }
                    *seconds = RAISE_FADE;
                }
            }
            Fade::Out { seconds } => {
                if ch.volume <= 0.0 {
                    b.stop(p);
                    ch.playing = None;
                    ch.fade = Fade::None;
                    return;
                }
                ch.volume -= dt / *seconds;
            }
        }
        b.set_volume(p, ch.volume.clamp(0.0, 1.0));
    }

    // Voices.

    /// Register the voices of event bundle `key` for the messages `ids`.
    pub fn load_event_voices<'a>(
        &mut self,
        b: &mut dyn SoundBackend,
        key: &str,
        ids: impl Iterator<Item = &'a str>,
    ) {
        for id in ids {
            let clip = ClipRef { bundle: key.to_string(), path: format!("sound/voice/{id}") };
            if !self.event_voices.contains_key(id) && b.exists(&clip) {
                self.event_voices.insert(id.to_string(), key.to_string());
            }
        }
    }

    /// Play the voice of message `id`, if it has one. True if it plays.
    pub fn play_message_voice(&mut self, b: &mut dyn SoundBackend, id: &str) -> bool {
        let Some(bundle) = self.event_voices.get(id).cloned() else {
            return false;
        };
        let path = if self.english { format!("sound/voice_e/{id}_e") } else { format!("sound/voice/{id}") };
        let clip = ClipRef { bundle, path };
        if let Some(c) = self.voices.iter_mut().find(|c| !c.playing.is_some_and(|p| b.playing(p))) {
            c.length = b.length(&clip);
            c.playing = Some(b.play(&clip, Group::Voice, false, 1.0, 0.0));
            c.volume = 1.0;
            c.fade = VoiceFade::None;
            self.voice_left = Some(c.length);
        } else {
            log::debug!("no free voice channel");
        }
        self.lower_music(true);
        true
    }

    fn lower_music(&mut self, on: bool) {
        if self.voices_on {
            self.lowered = on;
        }
    }

    /// Voices are English.
    /// English voices from here on.
    pub fn set_english(&mut self, english: bool) {
        self.english = english;
    }

    pub fn english(&self) -> bool {
        self.english
    }

    pub fn voices_on(&self) -> bool {
        self.voices_on
    }

    pub fn voice_playing(&self) -> bool {
        self.voice_left.is_some()
    }

    /// Interrupt the voices.
    pub fn stop_voices(&mut self, b: &mut dyn SoundBackend) {
        for c in &mut self.voices {
            let Some(p) = c.playing else { continue };
            if b.playing(p) && b.time(p) < c.length - VOICE_END_MARGIN {
                c.fade = VoiceFade::Lowering;
            } else {
                b.stop(p);
                c.playing = None;
            }
        }
        self.lower_music(false);
        self.voice_left = None;
    }

    /// One tick. `speaking`: the message shown is being spoken (an interrupted voice then lowers step by
    /// step; otherwise it is cut quickly).
    pub fn update(&mut self, b: &mut dyn SoundBackend, speaking: bool) {
        let dt = TICK_SECONDS;
        for i in 0..MUSIC_CHANNELS {
            self.step_music(b, i, dt);
        }
        for c in &mut self.voices {
            let Some(p) = c.playing else { continue };
            match c.fade {
                VoiceFade::None => {}
                VoiceFade::Lowering if c.volume > 0.0 => {
                    c.volume -= dt / VOICE_FADE;
                    if !speaking {
                        c.volume *= 0.5;
                        c.fade = VoiceFade::Ending;
                    }
                    b.set_volume(p, c.volume.clamp(0.0, 1.0));
                }
                VoiceFade::Lowering | VoiceFade::Ending => {
                    b.stop(p);
                    c.playing = None;
                    c.fade = VoiceFade::None;
                }
            }
        }
        if let Some(left) = &mut self.voice_left {
            *left -= dt;
            if *left <= 0.0 {
                self.voice_left = None;
                self.lower_music(false);
            }
        }
    }
}

/// Number of event `event`'s sound `n`.
pub fn event_sound(event: i32, n: i32) -> Option<i32> {
    if !(600..856).contains(&event) {
        return None;
    }
    // Events with their own numbering, and the two sets of later events, are not ported yet.
    if matches!(event, 0x324 | 0x280 | 0x290 | 0x294 | 0x2D3 | 0x2D8..=0x2DB | 799) || event >= 800 {
        log::warn!("sounds of event {event}: numbering not ported");
        return None;
    }
    Some((event - 0x159) * 0x1_0000 + n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Backend {
        next: u64,
        playing: HashMap<u64, (ClipRef, f32)>,
    }

    impl SoundBackend for Backend {
        fn exists(&mut self, c: &ClipRef) -> bool {
            c.path.ends_with("0000")
        }
        fn length(&mut self, _: &ClipRef) -> f32 {
            1.0
        }
        fn play(&mut self, c: &ClipRef, _: Group, _: bool, volume: f32, _: f32) -> Playing {
            self.next += 1;
            self.playing.insert(self.next, (c.clone(), volume));
            Playing(self.next)
        }
        fn playing(&self, p: Playing) -> bool {
            self.playing.contains_key(&p.0)
        }
        fn time(&self, _: Playing) -> f32 {
            0.5
        }
        fn set_volume(&mut self, p: Playing, volume: f32) {
            if let Some(x) = self.playing.get_mut(&p.0) {
                x.1 = volume;
            }
        }
        fn stop(&mut self, p: Playing) {
            self.playing.remove(&p.0);
        }
    }

    fn sounds() -> Sounds {
        let mut music = BundleTable::default();
        music
            .append("//x\r\n\"E001_BGM01\",\"e601\",\t//a\r\n\"E001_BGM02\",\"e601\",//b\r\n", BundleKind(1));
        let mut effects = BundleTable::default();
        effects.append("\"COMSE_SE08\",\"common\",//ok\r\n\"E001_SE4F\",\"e601\",//e", BundleKind(3));
        Sounds::new(music, effects, true, HashMap::new())
    }

    fn volumes(b: &Backend) -> Vec<(String, f32)> {
        let mut v: Vec<_> = b.playing.values().map(|(c, v)| (c.path.clone(), *v)).collect();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    }

    #[test]
    fn music_crossfades_between_its_channels() {
        let (mut s, mut b) = (sounds(), Backend::default());
        s.play_music(&mut b, event_sound(601, 1).unwrap());
        assert_eq!(volumes(&b), [("sound/bgm/E001_BGM01_L_".to_string(), 1.0)]);
        // The current music is not started again.
        s.play_music(&mut b, 0x100_0001);
        assert_eq!(b.playing.len(), 1);
        s.change_music(&mut b, -1);
        assert_eq!(b.playing.len(), 2);
        for _ in 0..15 {
            s.update(&mut b, false);
        }
        let v = volumes(&b);
        assert!((v[0].1 - 0.4667).abs() < 0.01 && (v[1].1 - 0.5333).abs() < 0.01, "{v:?}");
        for _ in 0..20 {
            s.update(&mut b, false);
        }
        assert_eq!(volumes(&b), [("sound/bgm/E001_BGM02".to_string(), 1.0)]);
        s.fade_out_music_number(&mut b, 0x100_0002);
        for _ in 0..62 {
            s.update(&mut b, false);
        }
        assert!(b.playing.is_empty());
    }

    #[test]
    fn music_is_lowered_under_a_voice() {
        let (mut s, mut b) = (sounds(), Backend::default());
        s.play_music(&mut b, event_sound(601, 1).unwrap());
        s.load_event_voices(&mut b, "e601", ["E601_L0000"].into_iter());
        let music = |b: &Backend| volumes(b).iter().find(|(p, _)| p.contains("bgm")).unwrap().1;
        let mut lowest = f32::MAX;
        // Two voices of a second each, one after the other.
        for tick in 0..50 {
            if tick % 25 == 0 {
                assert!(s.play_message_voice(&mut b, "E601_L0000"));
            }
            s.update(&mut b, true);
            lowest = lowest.min(music(&b));
        }
        assert!((lowest - LOWERED_VOLUME).abs() < 0.02, "{lowest}");
        s.stop_voices(&mut b);
        for _ in 0..40 {
            s.update(&mut b, false);
        }
        assert_eq!(music(&b), 1.0);
    }

    #[test]
    fn effects_play_when_their_bundle_is_loaded() {
        let (mut s, mut b) = (sounds(), Backend::default());
        s.play_effect(&mut b, 8);
        assert_eq!(b.playing.len(), 1);
        s.play_effect(&mut b, event_sound(601, 111).unwrap());
        assert_eq!(b.playing.len(), 1);
        s.load_effects("e601");
        s.play_effect(&mut b, event_sound(601, 111).unwrap());
        assert!(volumes(&b).iter().any(|(p, _)| p == "sound/se/E001_SE4F"), "{:?}", volumes(&b));
    }

    #[test]
    fn voices_follow_their_messages() {
        let (mut s, mut b) = (sounds(), Backend::default());
        s.load_event_voices(&mut b, "e601", ["E601_L0000", "E601_L0014"].into_iter());
        assert!(!s.play_message_voice(&mut b, "E601_L0014"));
        assert!(s.play_message_voice(&mut b, "E601_L0000"));
        assert_eq!(volumes(&b)[0].0, "sound/voice_e/E601_L0000_e");
        assert!(s.voice_playing());
        s.stop_voices(&mut b);
        assert!(!s.voice_playing());
        s.update(&mut b, false);
        s.update(&mut b, false);
        assert!(b.playing.is_empty());
    }
}
