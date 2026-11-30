//! The game context shared by every process, and the boot sequence.

use aerugo_sim::event::{self, EventHost, EventState};
use aerugo_sim::field::{self, FieldHost, FieldState, FieldView};
use aerugo_sim::global::{GlobalHost, GlobalWork};
use aerugo_sim::input::{self, Check, Keyboard, PadState};
use aerugo_sim::message::{self, MessageEnv, MessageHost, MessageInput, MessageManager, MessageVoices};
use aerugo_sim::message_text::{self, TextContext};
use aerugo_sim::mode_select::{self, GameStateOp, ModeSelect, ModeSelectHost, ModeSelectView};
use aerugo_sim::movie::{MovieBackend, MovieHost, MovieManager};
use aerugo_sim::name_entry::{NameEntry, NameEntryHost, NameEntryView};
use aerugo_sim::names::{NameKind, Names};
use aerugo_sim::scene::{SceneHost, SceneState, SceneView};
use aerugo_sim::script_process::ScriptProcessHost;
use aerugo_sim::sequence::{self, SequenceHooks, SequenceHost};
use aerugo_sim::sound::{SoundBackend, Sounds};
use aerugo_sim::title::{self, Title, TitleHost, TitleView};
use aerugo_sim::walk::WalkInput;
use aerugo_sim::{Fade, FadeHost, Kernel, KernelHost, ProcessHost, Rng};

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use aerugo_ui::localize::Localize;

use crate::assets::Assets;
use crate::game_sound::{GameSound, load_sounds};
use crate::input::KeyFrame;
use crate::messages;
use crate::movie::MoviePlayer;
use crate::scene_view::SceneScreen;
use crate::text_render::TextRenderer;
use crate::title_view::TitleScreens;

/// Seed of the game's random generator at boot.
const BOOT_SEED: u32 = 0x1234_5678;
/// The sequence entered at boot.
const BOOT_SEQUENCE: i32 = 2;

/// Languages, numbered as the original numbers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Japanese = 0,
    English = 1,
    French = 2,
    Italian = 3,
    German = 4,
    Spanish = 5,
    Chinese = 6,
    Korean = 7,
}

impl Language {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "ja" => Self::Japanese,
            "en" => Self::English,
            "fr" => Self::French,
            "it" => Self::Italian,
            "de" => Self::German,
            "es" => Self::Spanish,
            "zh" => Self::Chinese,
            "ko" => Self::Korean,
            _ => return None,
        })
    }

    /// The language group some screens branch on.
    pub fn group(self) -> i32 {
        match self {
            Self::Japanese => 2,
            Self::Chinese => 4,
            Self::Korean => 3,
            _ => 1,
        }
    }
}

/// State shared by every game process.
#[derive(Debug)]
pub struct Game {
    /// Whether the process running now may read the player's input.
    pub input_enabled: bool,
    pub rng: Rng,
    pub fade: Fade,
    pub title: Title,
    pub mode_select: ModeSelect,
    pub screens: TitleScreens,
    pub movie: MovieManager,
    pub movies: MoviePlayer,
    pub language: Language,
    /// The keyboard's configuration and bound-key states.
    pub keyboard: Keyboard,
    /// The gamepad's button states.
    pub pad: PadState,
    /// The keys held this tick.
    pub keys: KeyFrame,
    /// The interface is displayed (the original's UI display flag; starts set).
    pub ui_shown: bool,
    /// The loaded message tables.
    pub messages: Localize,
    /// Bundles a sequence asked to keep loaded.
    pub held_bundles: Vec<String>,
    /// Script variables and event flags.
    pub global: GlobalWork,
    pub message_manager: MessageManager,
    pub event: EventState,
    pub name_entry: NameEntry,
    pub sounds: Sounds,
    pub game_sound: GameSound,
    pub field: FieldState,
    /// The 3D scene and what shows it.
    pub scene: SceneState,
    pub scene_screen: SceneScreen,
    /// Script commands already reported as not ported.
    pub unported_commands: HashSet<u16>,
    /// Text measuring (shared with the renderer) and the message window's text settings it measures with.
    text_renderer: Rc<RefCell<TextRenderer>>,
    wrap_text: Option<aerugo_ui::Text>,
    assets: Rc<RefCell<Assets>>,
}

impl Game {
    pub fn new(
        assets: Rc<RefCell<Assets>>,
        screens: TitleScreens,
        movies: MoviePlayer,
        language: Language,
        keys: KeyFrame,
        text_renderer: Rc<RefCell<TextRenderer>>,
        game_sound: GameSound,
    ) -> Self {
        let messages = messages::load_default(&mut assets.borrow_mut(), language as usize);
        // Western languages start with the English voices.
        let english = language.group() == 1;
        let sounds = load_sounds(&mut assets.borrow_mut(), english).unwrap_or_else(|e| {
            log::error!("sounds: {e:#}");
            Sounds::default()
        });
        let global = GlobalWork {
            names: Names::new(language as usize, &|id| messages.text(id)),
            ..GlobalWork::default()
        };
        Self {
            input_enabled: false,
            rng: Rng::default(),
            fade: Fade::new(),
            title: Title::default(),
            mode_select: ModeSelect::default(),
            screens,
            movie: MovieManager::new(),
            movies,
            language,
            keyboard: Keyboard::new(),
            pad: PadState::default(),
            keys,
            ui_shown: true,
            messages,
            held_bundles: Vec::new(),
            global,
            message_manager: MessageManager::default(),
            event: EventState::default(),
            name_entry: NameEntry::default(),
            sounds,
            game_sound,
            field: FieldState::default(),
            scene: SceneState::default(),
            scene_screen: SceneScreen::new(assets.clone()),
            unported_commands: HashSet::new(),
            text_renderer,
            wrap_text: None,
            assets,
        }
    }

    /// The keyboard's answer for `button` in the camera's context.
    fn key_held(&self, button: u32) -> bool {
        self.keyboard.pad_map(&self.keys, button, 1, Check::Press).0 != 0
    }

    fn pad(&self, button: u32, check: Check) -> bool {
        // The gamepad counts only for processes allowed to read the pad; the keyboard is read directly.
        let pad = self.input_enabled.then_some(&self.pad);
        input::pad_check(pad, &self.keyboard, &self.keys, button, 0, check)
    }

    /// Start the system processes, seed the random generator and enter the first sequence.
    pub fn boot(&mut self, kernel: &mut Kernel<Game>) {
        let s = &mut kernel.scheduler;
        aerugo_sim::fade::start_draw_process(s);
        self.screens.load_talk_windows();
        self.message_manager.init_windows(&mut self.screens, self.language as usize);
        self.wrap_text = self.screens.wrap_text();
        message::start_processes(s);
        self.rng.seed(BOOT_SEED);
        sequence::init(s);
        match start_place() {
            Some(entry) => field::call(s, entry),
            None => sequence::call(s, BOOT_SEQUENCE, None, 0, false),
        }
    }
}

/// Where to start instead of the title, for development: `AERUGO_FIELD=<field>,<area>,<point>`.
fn start_place() -> Option<field::Entry> {
    let v = std::env::var("AERUGO_FIELD").ok()?;
    let mut parts = v.split(',');
    let entry = field::Entry {
        field: parts.next()?.parse().ok()?,
        area: parts.next()?.parse().ok()?,
        point: parts.next()?.to_string(),
        ..field::Entry::default()
    };
    Some(entry)
}

impl ProcessHost for Game {
    fn process_input(&mut self, enabled: bool) {
        self.input_enabled = enabled;
    }
}

impl KernelHost for Game {
    fn tick_end(&mut self) {
        // The message windows' own fades (once per frame in the original; the port runs them after each tick).
        self.message_manager.update_windows(&mut self.screens);
        // The sound system's fades likewise.
        let speaking = self.message_manager.is_speaking(self.sounds.voice_playing());
        self.sounds.update(&mut self.game_sound, speaking);
        self.game_sound.update();
        self.scene.tick(&mut self.scene_screen);
        self.scene_screen.tick(&self.scene);
    }
}

impl FieldHost for Game {
    fn field_view(&mut self) -> &mut dyn FieldView {
        &mut self.screens
    }
    fn field(&mut self) -> &mut FieldState {
        &mut self.field
    }
    fn walk_input(&self) -> WalkInput {
        use input::button;
        let pad = self.input_enabled.then_some(&self.pad);
        let check = |id, context, c| input::pad_check(pad, &self.keyboard, &self.keys, id, context, c);
        let held = |id, context| check(id, context, Check::Press);
        let analog = pad.map_or([[0x80; 2]; 2], |p| p.analog);
        // The keys standing for the right stick count while it is centred.
        let keys = |axis: usize, low, high| match analog[1][axis] {
            0x80 if self.key_held(low) => 0,
            0x80 if self.key_held(high) => 0xFF,
            v => v,
        };
        WalkInput {
            stick: analog[0],
            look: analog[1],
            look_keys: [keys(0, button::L, button::R), keys(1, button::D, button::U)],
            up: held(button::U, 0),
            down: held(button::D, 0),
            right: held(button::R, 0),
            left: held(button::L, 0),
            careful: held(button::RD, 1) || held(button::L1, 1) && held(button::R1, 1),
            steady: held(button::RD, 0),
            turn: [held(button::L1, 1), held(button::R1, 1)],
            turn_now: [check(button::L1, 1, Check::Trigger), check(button::R1, 1, Check::Trigger)],
            shown: self.ui_shown,
        }
    }
}

impl SceneHost for Game {
    fn scene(&mut self) -> &mut SceneState {
        &mut self.scene
    }
    fn scene_view(&mut self) -> (&mut SceneState, &mut dyn SceneView) {
        (&mut self.scene, &mut self.scene_screen)
    }
    fn scene_file(&mut self, bundle: &str, path: &str) -> Option<Vec<u8>> {
        self.assets.borrow_mut().file_bytes(bundle, path).inspect_err(|e| log::error!("{e:#}")).ok()
    }
}

/// The voices of messages.
struct Voices<'a> {
    sounds: &'a mut Sounds,
    backend: &'a mut GameSound,
}

impl MessageVoices for Voices<'_> {
    fn play(&mut self, id: &str) -> bool {
        self.sounds.play_message_voice(self.backend, id)
    }
    fn stop(&mut self) {
        self.sounds.stop_voices(self.backend);
    }
    fn on(&self) -> bool {
        self.sounds.voices_on()
    }
    fn playing(&self) -> bool {
        self.sounds.voice_playing()
    }
}

/// The game's side of message text.
struct GameText<'a> {
    messages: &'a Localize,
    language: Language,
    names: &'a Names,
    field: i32,
    /// Preferred width of a text in the message window.
    measure: &'a dyn Fn(&str) -> f32,
}

impl TextContext for GameText<'_> {
    fn localize(&self, id: &str) -> String {
        self.messages.text(id)
    }
    fn western(&self) -> bool {
        (1..=5).contains(&(self.language as usize))
    }
    fn chinese_or_korean(&self) -> bool {
        matches!(self.language, Language::Chinese | Language::Korean)
    }
    fn in_facility(&self) -> bool {
        // The field is not ported yet: never inside a facility.
        false
    }
    fn field_id(&self) -> i32 {
        self.field
    }
    fn western_speed_scale(&self) -> f32 {
        message_text::WESTERN_SPEED_SCALE
    }
    fn name(&self, kind: NameKind, who: i32) -> String {
        let who = usize::try_from(who).unwrap_or(usize::MAX);
        self.names.text(kind, who, self.language as usize, &|id| self.messages.text(id))
    }
    fn word_wrap(&self, text: String, spaces: bool) -> String {
        aerugo_sim::word_wrap::convert(&text, spaces, self.language as usize, &mut |s| (self.measure)(s))
    }
}

impl MessageHost for Game {
    fn with_messages<R>(&mut self, f: impl FnOnce(&mut MessageManager, &mut MessageEnv) -> R) -> R {
        let (renderer, assets, wrap, lang) =
            (&self.text_renderer, &self.assets, &self.wrap_text, self.language);
        let measure = |s: &str| -> f32 {
            let w = wrap.as_ref().and_then(|t| {
                renderer.borrow_mut().preferred_width(&mut assets.borrow_mut(), None, t, s, lang as usize)
            });
            w.unwrap_or_else(|| {
                log::warn!("message text cannot be measured: no message window text");
                0.0
            })
        };
        let text = GameText {
            messages: &self.messages,
            language: self.language,
            names: &self.global.names,
            field: self.field.field,
            measure: &measure,
        };
        let mut sounds = Vec::new();
        let mut env = MessageEnv {
            view: &mut self.screens,
            text: &text,
            language: self.language as usize,
            sounds: &mut sounds,
            voices: &mut Voices { sounds: &mut self.sounds, backend: &mut self.game_sound },
        };
        let r = f(&mut self.message_manager, &mut env);
        for id in sounds {
            self.play_se(id);
        }
        r
    }
    fn message_input(&self) -> MessageInput {
        let pad = self.input_enabled.then_some(&self.pad);
        let check = |id, cip, c| input::pad_check(pad, &self.keyboard, &self.keys, id, cip, c);
        MessageInput {
            ok: check(message::PAD_OK, 0, Check::Trigger),
            cancel: check(message::PAD_CANCEL, 0, Check::Trigger),
            skip: check(message::PAD_SKIP, message::SKIP_CONTEXT, Check::Press),
            up: check(message::PAD_UP, 0, Check::Trigger),
            up_repeat: check(message::PAD_UP, 0, Check::Repeat),
            down: check(message::PAD_DOWN, 0, Check::Trigger),
            down_repeat: check(message::PAD_DOWN, 0, Check::Repeat),
        }
    }
    fn play_message_sound(&mut self, id: u32) {
        self.play_se(id);
    }
}

impl GlobalHost for Game {
    fn global(&mut self) -> &mut GlobalWork {
        &mut self.global
    }
}

impl NameEntryHost for Game {
    fn name_entry(&mut self) -> &mut NameEntry {
        &mut self.name_entry
    }
    fn name_entry_view(&mut self) -> &mut dyn NameEntryView {
        &mut self.screens
    }
    fn name_pad(&self, button: u32, context: i32, check: Check) -> bool {
        let pad = self.input_enabled.then_some(&self.pad);
        input::pad_check(pad, &self.keyboard, &self.keys, button, context, check)
    }
    fn name_text(&self, id: &str) -> String {
        self.messages.text(id)
    }
    fn play_name_sound(&mut self, id: u32) {
        self.play_se(id);
    }
    fn name_language(&self) -> usize {
        self.language as usize
    }
}

impl ScriptProcessHost for Game {
    fn sounds(&mut self) -> (&mut Sounds, &mut dyn SoundBackend) {
        (&mut self.sounds, &mut self.game_sound)
    }
    fn config_bit(&self, bit: u32) -> bool {
        // The game configuration is not ported yet: all bits clear.
        log::debug!("configuration bit {bit} read: configuration is not ported yet");
        false
    }
    fn random(&mut self, limit: u32) -> u32 {
        self.rng.below(limit)
    }
    fn unported_commands(&mut self) -> &mut HashSet<u16> {
        &mut self.unported_commands
    }
}

impl EventHost for Game {
    fn event(&mut self) -> &mut EventState {
        &mut self.event
    }
    fn language_appendix(&self) -> String {
        format!("_{}", aerugo_ui::localize::LANGUAGE_TAGS[self.language as usize].to_lowercase())
    }
    fn event_bundle_loaded(&self, key: &str) -> bool {
        self.held_bundles.iter().any(|b| b == key)
    }
    fn load_event_bundle(&mut self, key: &str) {
        match self.assets.borrow_mut().bundle(key) {
            Ok(_) => {
                if !self.held_bundles.iter().any(|b| b == key) {
                    self.held_bundles.push(key.to_string());
                }
            }
            Err(e) => log::error!("event bundle {key}: {e:#}"),
        }
    }
    fn event_file(&mut self, key: &str, path: &str) -> Option<Vec<u8>> {
        self.assets.borrow_mut().file_bytes(key, path).inspect_err(|e| log::error!("{e:#}")).ok()
    }
    fn load_more_text(&mut self, key: &str, name: &str) {
        let mut assets = self.assets.borrow_mut();
        if messages::exists(&mut assets, key, name, self.language as usize) {
            messages::load(&mut assets, &mut self.messages, key, name, self.language as usize);
        }
    }
    fn load_event_text(&mut self, key: &str, name: &str) {
        messages::load(&mut self.assets.borrow_mut(), &mut self.messages, key, name, self.language as usize);
        // The event's effects and voices.
        let akey = key.strip_suffix(&self.language_appendix()).unwrap_or(key).to_string();
        self.sounds.load_effects(&akey);
        let ids = self.messages.ids(name);
        self.sounds.load_event_voices(&mut self.game_sound, &akey, ids.iter().map(String::as_str));
    }
}

impl SequenceHost for Game {
    fn sequence(&self, number: i32) -> Option<SequenceHooks<Self>> {
        match number {
            2 => Some(title::hooks()),
            mode_select::SEQUENCE => Some(mode_select::hooks()),
            event::SEQUENCE => Some(event::hooks()),
            field::SEQUENCE => Some(field::hooks()),
            _ => None,
        }
    }
}

impl FadeHost for Game {
    fn fade(&mut self) -> &mut Fade {
        &mut self.fade
    }
}

impl TitleHost for Game {
    fn title(&mut self) -> &mut Title {
        &mut self.title
    }
    fn title_view(&mut self) -> &mut dyn TitleView {
        &mut self.screens
    }
    fn pad_press(&self, button: u32) -> bool {
        self.pad(button, Check::Press)
    }
    fn pad_trigger(&self, button: u32) -> bool {
        self.pad(button, Check::Trigger)
    }
    fn pad_repeat(&self, button: u32) -> bool {
        self.pad(button, Check::Repeat)
    }
    fn localize(&self, id: &str) -> String {
        self.messages.text(id)
    }
    fn load_messages(&mut self, key: &str, filename: &str) {
        messages::load(
            &mut self.assets.borrow_mut(),
            &mut self.messages,
            key,
            filename,
            self.language as usize,
        );
    }
    fn remove_messages(&mut self, name: &str) {
        self.messages.remove(name);
    }
    fn language_group(&self) -> i32 {
        self.language.group()
    }
    fn dlc2_installed(&self) -> bool {
        // Downloadable content detection is not implemented: none is installed.
        false
    }
    fn dlc9_installed(&self) -> bool {
        false
    }
    fn sound_fade_out(&mut self, id: u32) {
        self.sounds.fade_out_music(&mut self.game_sound, id as i32);
    }
    fn play_se(&mut self, id: u32) {
        self.sounds.play_effect(&mut self.game_sound, id as i32);
    }
    fn ui_shown(&self, _layer: i32) -> bool {
        // The interface is shown unless hidden with its toggle (the toggle is not ported yet).
        self.ui_shown
    }
    fn suspend_data_exists(&self) -> bool {
        // Saved games are not read yet.
        false
    }
    fn dlc_message_pending(&mut self) -> bool {
        // Downloadable content detection is not implemented: none is installed.
        false
    }
}

impl ModeSelectHost for Game {
    fn mode_select(&mut self) -> &mut ModeSelect {
        &mut self.mode_select
    }
    fn mode_select_view(&mut self) -> &mut dyn ModeSelectView {
        &mut self.screens
    }
    fn dlc1_installed(&self) -> bool {
        // Downloadable content detection is not implemented: none is installed.
        false
    }
    fn load_bundle(&mut self, name: &str) {
        // The bundle serves the opening event, which is not ported: only remember the request.
        if !self.held_bundles.iter().any(|b| b == name) {
            self.held_bundles.push(name.to_string());
        }
    }
    fn bundle_loaded(&self, name: &str) -> bool {
        self.held_bundles.iter().any(|b| b == name)
    }
    fn unload_bundle(&mut self, name: &str) {
        self.held_bundles.retain(|b| b != name);
    }
    fn load_sound_keys(&mut self, group: i32, key: &str) {
        // Music is found when played; effects count as loaded from here on.
        if matches!(group, 3 | 4) {
            self.sounds.load_effects(key);
        }
    }
    fn remove_sound_keys(&mut self, group: i32, key: &str) {
        log::debug!("remove sound keys {key} (group {group}): kept");
    }
    fn play_bgm(&mut self, name: &str) {
        self.sounds.play_music_named(&mut self.game_sound, name);
    }
    fn game_state(&mut self, op: GameStateOp) {
        match op {
            GameStateOp::EventFlag { id, on } => {
                if on {
                    self.global.set_flag(id as i32);
                } else {
                    self.global.clear_flag(id as i32);
                }
            }
            GameStateOp::FieldNext { step, event } => self.field.next = (step, event),
            op => log::info!("game state is not ported yet: {op:?}"),
        }
    }
}

impl MovieHost for Game {
    fn movie(&mut self) -> &mut MovieManager {
        &mut self.movie
    }
    fn movie_backend(&mut self) -> &mut dyn MovieBackend {
        &mut self.movies
    }
    fn language_id(&self) -> usize {
        self.language as usize
    }
}
