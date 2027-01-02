//! Playing the game's sounds: clips are found in the bundles, decoded in the background and played through the
//! mixer as soon as they are ready.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, OnceLock, Weak};

use aerugo_audio::{Bank, Decoded, Group as MixerGroup, Play, SetupHeaders, SharedMixer, VoiceId, decode};
use aerugo_sim::sound::{BundleKind, BundleTable, ClipRef, Group, Playing, SoundBackend, Sounds};
use aerugo_unity::ReadOpts;
use anyhow::{Context, Result, bail};
use serde_json::Value;

use crate::assets::Assets;
use crate::player_files::PlayerFiles;

/// The game's tables of bundle contents, with what they list.
const BUNDLE_TABLES: [(&str, u8); 4] =
    [("table/BGMTable", 1), ("table/BGM2Table", 2), ("table/SETable", 3), ("table/SE2Table", 4)];
/// The list of effects with English versions.
const ENGLISH_LIST_BUNDLE: &str = "common";
const ENGLISH_LIST_SCRIPT: &str = "LangSoundList";
const CLIP_EXTENSION: &str = "wav";

/// Decoded effects are let go, the oldest first, beyond this (bytes).
const MOST_KEPT: usize = 128 << 20;

/// A decoded clip and its loop region in frames.
type Clip = (Arc<Decoded>, Option<(u64, u64)>);
/// A clip, once decoded (`None`: it could not be).
type Slot = OnceLock<Option<Clip>>;

struct ClipInfo {
    length: f32,
    slot: Weak<Slot>,
}

enum State {
    /// Waiting for the clip.
    Waiting {
        slot: Arc<Slot>,
        group: Group,
        looping: bool,
        volume: f32,
        start: f32,
    },
    Voice(VoiceId),
}

pub struct GameSound {
    assets: Rc<RefCell<Assets>>,
    headers: Arc<SetupHeaders>,
    mixer: SharedMixer,
    clips: HashMap<ClipRef, ClipInfo>,
    /// Effects stay decoded, the latest at least.
    kept: Vec<Arc<Slot>>,
    sounds: HashMap<u64, State>,
    next: u64,
}

impl std::fmt::Debug for GameSound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GameSound").field("sounds", &self.sounds.len()).finish_non_exhaustive()
    }
}

/// The sound system set up from the game's tables. `english`: English voices.
pub fn load_sounds(assets: &mut Assets, english: bool) -> Result<Sounds> {
    let game = assets.game().to_path_buf();
    let mut player = PlayerFiles::open(&game, assets.bundle("font-en")?)?;
    let (mut music, mut effects) = (BundleTable::default(), BundleTable::default());
    for (path, kind) in BUNDLE_TABLES {
        let bytes = player.text_bytes(path)?;
        let units: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        let text = String::from_utf16_lossy(&units);
        let table = if kind <= 2 { &mut music } else { &mut effects };
        table.append(&text, BundleKind(kind));
    }
    let list = english_effects(assets).unwrap_or_else(|e| {
        log::error!("English effects: {e:#}");
        HashMap::new()
    });
    Ok(Sounds::new(music, effects, english, list))
}

/// Ids of effects and of their English versions.
fn english_effects(assets: &mut Assets) -> Result<HashMap<i32, i32>> {
    let ar = assets.bundle(ENGLISH_LIST_BUNDLE)?;
    let opts = ReadOpts { max_array: usize::MAX, max_bytes: 0, max_string: 64 };
    let (_, r) = ar
        .container
        .iter()
        .find(|(p, _)| p.to_lowercase().contains(&ENGLISH_LIST_SCRIPT.to_lowercase()))
        .context("no list")?;
    let (_, v, _) = ar.read(*r, opts)?;
    let mut out = HashMap::new();
    for e in v["_LangSoundListTbl"].as_array().context("list entries")? {
        if let (Some(a), Some(b)) = (e["_id"].as_i64(), e["_id_e"].as_i64()) {
            out.entry(a as i32).or_insert(b as i32);
        }
    }
    Ok(out)
}

fn decode_clip(data: &[u8], headers: &SetupHeaders) -> Result<Clip> {
    let bank = Bank::parse(data)?;
    let s = bank.samples.first().context("empty bank")?;
    let pcm = Arc::new(decode(&bank, s, headers)?);
    Ok((pcm, s.looping.map(|l| (u64::from(l.start), u64::from(l.end)))))
}

impl GameSound {
    /// `game` is the installation directory; its player library holds the Vorbis setup headers.
    pub fn new(game: &Path, assets: Rc<RefCell<Assets>>, mixer: SharedMixer) -> Result<Self> {
        Ok(Self {
            assets,
            headers: Arc::new(SetupHeaders::load(&game.join("UnityPlayer.dll"))?),
            mixer,
            clips: HashMap::new(),
            kept: Vec::new(),
            sounds: HashMap::new(),
            next: 0,
        })
    }

    /// A clip's object value.
    fn clip_value(&self, clip: &ClipRef) -> Result<Value> {
        let mut a = self.assets.borrow_mut();
        let r = a
            .find_file(&clip.bundle, &clip.path, CLIP_EXTENSION)
            .with_context(|| format!("no clip {} in bundle {}", clip.path, clip.bundle))?;
        let opts = ReadOpts { max_array: 16, max_bytes: 0, max_string: 256 };
        let (class, v, _) = a.bundle(&clip.bundle)?.read(r, opts)?;
        if class != "AudioClip" {
            bail!("{} is a {class}", clip.path);
        }
        Ok(v)
    }

    /// The clip's slot, decoding it in the background if it is not decoded.
    fn slot(&mut self, clip: &ClipRef) -> Result<Arc<Slot>> {
        if let Some(s) = self.clips.get(clip).and_then(|c| c.slot.upgrade()) {
            return Ok(s);
        }
        let v = self.clip_value(clip)?;
        let res = &v["m_Resource"];
        let data = {
            let mut a = self.assets.borrow_mut();
            let source = res["m_Source"].as_str().context("clip source")?;
            let (offset, size) = (res["m_Offset"].as_u64(), res["m_Size"].as_u64());
            a.bundle(&clip.bundle)?
                .stream(source, offset.context("clip offset")?, size.context("clip size")?)?
                .to_vec()
        };
        let slot = Arc::new(Slot::new());
        let length = v["m_Length"].as_f64().unwrap_or(0.0) as f32;
        self.clips.insert(clip.clone(), ClipInfo { length, slot: Arc::downgrade(&slot) });
        let (out, headers, name) = (slot.clone(), self.headers.clone(), clip.path.clone());
        std::thread::spawn(move || {
            let r = decode_clip(&data, &headers).inspect_err(|e| log::error!("clip {name}: {e:#}")).ok();
            let _ = out.set(r);
        });
        Ok(slot)
    }

    /// Start the sounds whose clips are ready and forget the ended ones.
    pub fn update(&mut self) {
        let mixer = &self.mixer;
        self.sounds.retain(|_, state| {
            if let State::Waiting { slot, group, looping, volume, start } = state {
                match slot.get() {
                    None => return true,
                    Some(None) => return false,
                    Some(Some((pcm, points))) => {
                        let group = match group {
                            Group::Music => MixerGroup::Bgm,
                            Group::Effect => MixerGroup::Se,
                            Group::Voice => MixerGroup::Voice,
                        };
                        // Looping clips without loop points loop whole.
                        let looping = looping.then(|| points.unwrap_or((0, pcm.frames() as u64)));
                        let mut m = mixer.lock();
                        let id = m.play(pcm.clone(), Play { group, volume: *volume, looping });
                        if *start > 0.0 {
                            m.set_time(id, f64::from(*start));
                        }
                        drop(m);
                        *state = State::Voice(id);
                    }
                }
            }
            match state {
                State::Voice(id) => mixer.lock().is_playing(*id),
                State::Waiting { .. } => true,
            }
        });
    }
}

impl SoundBackend for GameSound {
    fn exists(&mut self, clip: &ClipRef) -> bool {
        self.assets.borrow_mut().find_file(&clip.bundle, &clip.path, CLIP_EXTENSION).is_some()
    }

    fn length(&mut self, clip: &ClipRef) -> f32 {
        if let Some(c) = self.clips.get(clip) {
            return c.length;
        }
        self.clip_value(clip).ok().and_then(|v| v["m_Length"].as_f64()).unwrap_or(0.0) as f32
    }

    fn play(&mut self, clip: &ClipRef, group: Group, looping: bool, volume: f32, start: f32) -> Playing {
        self.next += 1;
        let id = self.next;
        match self.slot(clip) {
            Ok(slot) => {
                if group == Group::Effect && !self.kept.iter().any(|k| Arc::ptr_eq(k, &slot)) {
                    self.kept.push(slot.clone());
                    // (Those still being decoded count for nothing yet.)
                    let size =
                        |s: &Arc<Slot>| s.get().and_then(Option::as_ref).map_or(0, |c| c.0.pcm.len() * 4);
                    let mut total: usize = self.kept.iter().map(size).sum();
                    while total > MOST_KEPT && self.kept.len() > 1 {
                        total -= size(&self.kept.remove(0));
                    }
                }
                log::debug!("sound {} ({group:?})", clip.path);
                self.sounds.insert(id, State::Waiting { slot, group, looping, volume, start });
            }
            Err(e) => log::error!("{e:#}"),
        }
        Playing(id)
    }

    fn playing(&self, p: Playing) -> bool {
        match self.sounds.get(&p.0) {
            Some(State::Voice(id)) => self.mixer.lock().is_playing(*id),
            Some(State::Waiting { .. }) => true,
            None => false,
        }
    }

    fn time(&self, p: Playing) -> f32 {
        match self.sounds.get(&p.0) {
            Some(State::Voice(id)) => self.mixer.lock().time(*id).unwrap_or(0.0) as f32,
            _ => 0.0,
        }
    }

    fn set_volume(&mut self, p: Playing, v: f32) {
        match self.sounds.get_mut(&p.0) {
            Some(State::Voice(id)) => self.mixer.lock().set_volume(*id, v),
            Some(State::Waiting { volume, .. }) => *volume = v,
            None => {}
        }
    }

    fn stop(&mut self, p: Playing) {
        if let Some(State::Voice(id)) = self.sounds.remove(&p.0) {
            self.mixer.lock().stop(id);
        }
    }
}
