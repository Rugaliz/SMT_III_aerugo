//! The game context shared by every process, and the boot sequence.

use aerugo_sim::config::{self, Config, ConfigHost, ConfigView};
use aerugo_sim::credits::{self, Credits, CreditsHost, CreditsView};
use aerugo_sim::event::{self, EventHost, EventState};
use aerugo_sim::field::{self, FieldHost, FieldState, FieldView};
use aerugo_sim::global::{GlobalHost, GlobalWork};
use aerugo_sim::guide::{Guide, GuideOp};
use aerugo_sim::input::{self, Check, Keyboard, PadState};
use aerugo_sim::load_game::{self, LoadGame, LoadHost, LoadView};
use aerugo_sim::message::{
    self, MessageEnv, MessageHost, MessageInput, MessageManager, MessageVoices, Notice,
};
use aerugo_sim::message_text::{self, TextContext};
use aerugo_sim::mode_select::{self, GameStateOp, ModeSelect, ModeSelectHost, ModeSelectView};
use aerugo_sim::movie::{MovieBackend, MovieHost, MovieManager};
use aerugo_sim::name_entry::{NameEntry, NameEntryHost, NameEntryView};
use aerugo_sim::names::{NameKind, Names};
use aerugo_sim::save::{Place, SaveFile, Slot};
use aerugo_sim::scene::{SceneHost, SceneState, SceneView};
use aerugo_sim::screen_effects;
use aerugo_sim::script_process::ScriptProcessHost;
use aerugo_sim::sequence::{self, SequenceHooks, SequenceHost};
use aerugo_sim::settings::{self, Settings};
use aerugo_sim::sound::{self, SoundBackend, Sounds};
use aerugo_sim::title::{self, NoticeFile, NoticeOp, Title, TitleHost, TitleView};
use aerugo_sim::walk::WalkInput;
use aerugo_sim::{Fade, FadeHost, Kernel, KernelHost, ProcessHost, Rng};

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;

use aerugo_ui::localize::Localize;
use anyhow::Context;

use crate::assets::Assets;
use crate::fixed_texts::FixedTexts;
use crate::game_sound::{GameSound, load_sounds};
use crate::input::KeyFrame;
use crate::messages;
use crate::movie::MoviePlayer;
use crate::saves_file;
use crate::scene_view::SceneScreen;
use crate::settings_file;
use crate::text_render::TextRenderer;
use crate::title_view::TitleScreens;

/// Seed of the game's random generator at boot.
const BOOT_SEED: u32 = 0x1234_5678;
/// The setting holding the difficulty.
const DIFFICULTY_NUMBER: u32 = 9;
/// Where terminals, treasure boxes and people are.
const TERMINALS_BUNDLE: &str = "f_bin";
/// The names of fields.
const FIELD_NAMES: &str = "dds3data/fld/f/bin/fldnamedata_ja.asset";
/// Places and areas whose names a field has (the place table has room for more), and the table rows searched.
const PLACE_NAMES: usize = 0x18;
const PLACE_NAME_SLOTS: usize = 0x20;
const AREA_NAMES: usize = 0x29;
const PLACE_NAME_ROWS: usize = 0x14F;
const AREA_NAME_ROWS: usize = 399;
const TERMINALS: &str = "dds3data/fld/f/bin/fldhitdata.asset";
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
    /// Development: the tick the script to try was begun.
    script_tried: u32,
    /// Whether the process running now may read the player's input.
    pub input_enabled: bool,
    pub rng: Rng,
    pub fade: Fade,
    pub title: Title,
    pub mode_select: ModeSelect,
    pub load_game: LoadGame,
    pub credits: Credits,
    pub config: Config,
    pub settings: Settings,
    /// The button hints, and whether a gamepad was used last.
    guide: Guide,
    pad_used: bool,
    /// Where the settings are kept.
    pub settings_path: Option<PathBuf>,
    /// The screens and the sizes each can have.
    pub displays: Vec<Vec<(i32, i32)>>,
    /// The player leaves the game.
    pub exit_requested: bool,
    /// Texts that are not in the message tables, once asked for.
    fixed_texts: Option<Option<FixedTexts>>,
    /// Downloadable contents whose message was shown, and the menus' message window.
    pub contents_seen: Vec<i32>,
    notice: Notice,
    /// The player wants to see the store.
    pub store_requested: bool,
    /// The saved games.
    pub saves: Option<Rc<SaveFile>>,
    /// The port's own file of saved games, and the slot the game went on from.
    pub saves_path: Option<PathBuf>,
    pub loaded_slot: Option<Slot>,
    /// The suspended game is the one in that file.
    pub suspended_own: bool,
    /// The field's scene while the camp menu has another.
    scene_aside: Option<Box<(SceneState, SceneScreen)>>,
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
            script_tried: 0,
            input_enabled: false,
            rng: Rng::default(),
            fade: Fade::new(),
            title: Title::default(),
            mode_select: ModeSelect::default(),
            load_game: LoadGame::default(),
            credits: Credits::default(),
            config: Config::default(),
            settings: Settings::new(english),
            guide: Guide::default(),
            pad_used: false,
            settings_path: None,
            displays: Vec::new(),
            exit_requested: false,
            fixed_texts: None,
            contents_seen: Vec::new(),
            notice: Notice::default(),
            store_requested: false,
            saves: None,
            saves_path: None,
            loaded_slot: None,
            suspended_own: false,
            scene_aside: None,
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
            scene: seeded_scene(),
            scene_screen: SceneScreen::new(assets.clone()),
            unported_commands: HashSet::new(),
            text_renderer,
            wrap_text: None,
            assets,
        }
    }

    /// Something of the texts that are not in the message tables.
    fn fixed<T>(&mut self, f: impl FnOnce(&FixedTexts) -> anyhow::Result<T>) -> Option<T> {
        let texts = self.fixed_texts.get_or_insert_with(|| {
            let game = self.assets.borrow().game().to_path_buf();
            FixedTexts::open(&game).inspect_err(|e| log::error!("{e:#}")).ok()
        });
        f(texts.as_ref()?).inspect_err(|e| log::error!("{e:#}")).ok()
    }

    /// Keep the settings and what else outlasts a run.
    fn store_kept(&self) {
        if let Some(path) = &self.settings_path
            && let Err(e) = settings_file::store(path, &self.settings, &self.contents_seen)
        {
            log::error!("settings: {e:#}");
        }
    }

    /// The button hints follow the player and the device used.
    fn update_guide(&mut self) {
        let moves = |id| {
            input::pad_check(
                Some(&self.pad),
                &self.settings,
                &self.keyboard,
                &self.keys,
                (id, 0),
                Check::Press,
            )
        };
        let now = self.global.play_time;
        if self.field.pad && (4..8).any(moves) {
            self.guide.ask(GuideOp::Moved, now);
        }
        self.guide.tick(now, self.field.pad);
        if self.pad.any() {
            self.pad_used = true;
        } else if input::Keys::any_key(&self.keys) {
            self.pad_used = false;
        }
        let messages = &self.messages;
        let keys = &self.settings.kept[settings::KEYBOARD];
        self.screens.show_guide(&self.guide, keys, self.pad_used, &|id| messages.text(id));
    }

    /// The names a game begins with.
    fn new_names(&self) -> Names {
        Names::new(self.language as usize, &|id| self.messages.text(id))
    }

    /// The game as it is, as a slot.
    fn slot_now(&self) -> Slot {
        Slot::new(&self.global, self.loaded_slot.as_ref(), &self.settings.kept, saves_file::now())
    }

    /// Change the port's own file of saved games.
    fn change_saves(&self, change: impl FnOnce(&mut SaveFile)) -> anyhow::Result<()> {
        let path = self.saves_path.as_deref().context("no place for saved games")?;
        saves_file::change(path, change)
    }

    /// The keyboard's answer for `button` in the camera's context.
    fn key_held(&self, button: u32) -> bool {
        self.keyboard.pad_map(&self.keys, button, 1, Check::Press).0 != 0
    }

    fn pad(&self, button: u32, check: Check) -> bool {
        // The gamepad counts only for processes allowed to read the pad; the keyboard is read directly.
        let pad = self.input_enabled.then_some(&self.pad);
        input::pad_check(pad, &self.settings, &self.keyboard, &self.keys, (button, 0), check)
    }

    /// Load the slot to start from instead of the title, for development: `AERUGO_SLOT=<number from 1>`. Its
    /// terminal.
    fn start_slot(&mut self) -> Option<(bool, i32)> {
        let n: usize = std::env::var("AERUGO_SLOT").ok()?.parse().ok()?;
        let saves = self.saves.clone()?;
        let slot = saves.slot(n.checked_sub(1)?)?;
        slot.restore(&mut self.global);
        self.loaded_slot = Some(slot.clone());
        Some(slot.terminal())
    }

    /// Start the system processes, seed the random generator and enter the first sequence.
    pub fn boot(&mut self, kernel: &mut Kernel<Game>) {
        let s = &mut kernel.scheduler;
        aerugo_sim::quake::start_process(s);
        aerugo_sim::fade::start_draw_process(s);
        self.screens.load_talk_windows();
        self.message_manager.init_windows(&mut self.screens, self.language as usize);
        self.wrap_text = self.screens.wrap_text();
        message::start_processes(s);
        self.rng.seed(BOOT_SEED);
        let names = self.new_names();
        self.global.begin(names);
        sequence::init(s);
        field::start_moon(self, s);
        // Development: start with a battle (`AERUGO_BATTLE=<encounter>[,<pack>]`). With a place or a slot to start from, the
        // field leaves for it as soon as it runs and is rebuilt after it.
        let mut battle = None;
        if let &[encounter, ref pack @ ..] = numbers("AERUGO_BATTLE").as_slice() {
            let call = aerugo_sim::battle::Call { pack: pack.first().copied().unwrap_or(0), encounter };
            if start_place().is_none() && std::env::var("AERUGO_SLOT").is_err() {
                sequence::call(s, aerugo_sim::battle::SEQUENCE, Some(std::rc::Rc::new(call)), 0, false);
                return;
            }
            battle = Some(call);
        }
        match (start_place(), numbers("AERUGO_EVENT").as_slice(), self.start_slot()) {
            (Some(entry), ..) => field::call(s, entry),
            (_, &[event, field], _) => {
                self.field.next = (field, event);
                field::call_event(s, event);
            }
            (.., Some((small, terminal))) => field::call_terminal(self, s, small, terminal),
            _ => sequence::call(s, BOOT_SEQUENCE, None, 0, false),
        }
        for flag in numbers("AERUGO_FLAGS") {
            if flag < 0 { self.global.clear_flag(-flag) } else { self.global.set_flag(flag) }
        }
        // `AERUGO_SKILLS=<skill>,...`: what the hero knows, to look at skills.
        let skills = numbers("AERUGO_SKILLS");
        if let Some(hero) = self.global.party.iter_mut().find(|u| u.id == 0).filter(|_| !skills.is_empty()) {
            hero.skills = skills;
        }
        // `AERUGO_SCRIPT=<procedure>`: one of the field's scripts to try.
        self.field.tried_script = std::env::var("AERUGO_SCRIPT").ok();
        if battle.is_some() {
            self.field.battle = battle;
        }
    }
}

/// The numbers in an environment variable, for development: `AERUGO_FLAGS=<flag>,...` sets event flags
/// (clears those given as negative),
/// `AERUGO_EVENT=<event>,<field to go on in>` starts with an event.
fn numbers(variable: &str) -> Vec<i32> {
    let v = std::env::var(variable).unwrap_or_default();
    v.split(',').filter_map(|n| n.trim().parse().ok()).collect()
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

impl Game {
    pub fn field_in_control(&self) -> bool {
        self.field.in_control()
    }

    /// How long ago (ticks) the script to try was begun.
    pub fn script_tried_for(&mut self, now: u32) -> u32 {
        if self.field.tried_script.is_some() || self.field.field == 0 {
            self.script_tried = now;
        }
        now - self.script_tried
    }

    /// Where the player stands, for a program that plays: field, area, place, the camera's way, in control
    /// or not, in battle or not, and whether a prompt is up.
    pub fn place_line(&self) -> String {
        let f = &self.field;
        let ([x, y, z], camera) = f.place();
        let [control, battle, prompt] = [f.in_control(), f.in_battle(), f.prompts()].map(u8::from);
        format!("{} {} {x:.1} {y:.1} {z:.1} {camera:.4} {control} {battle} {prompt}", f.field, f.area)
    }

    /// Where the game stands, for the log.
    pub fn standing(&self) -> String {
        let f = &self.field;
        let who = if f.in_control() { "the player is in control" } else { "the player is NOT in control" };
        format!("field {} area {}, {who}", f.field, f.area)
    }
}

impl ProcessHost for Game {
    fn process_input(&mut self, enabled: bool) {
        self.input_enabled = enabled;
    }
    fn guide(&mut self, op: GuideOp) {
        self.guide.ask(op, self.global.play_time);
    }
}

impl KernelHost for Game {
    fn tick_end(&mut self) {
        self.global.play_time = self.global.play_time.saturating_add(1);
        self.update_guide();
        // The message windows' own fades (once per frame in the original; the port runs them after each tick).
        self.message_manager.update_windows(&mut self.screens);
        // The sound system's fades likewise.
        let speaking = self.message_manager.is_speaking(self.sounds.voice_playing());
        self.sounds.update(&mut self.game_sound, speaking);
        self.game_sound.update();
        let english = self.sounds.english();
        for e in std::mem::take(&mut self.message_manager.lip_events) {
            self.scene.lip_event(&e, english, &mut self.scene_screen);
        }
        self.scene.speech = self.message_manager.speech(self.sounds.voice_playing());
        let before = [screen_effects::MET_FLAG, screen_effects::CHOSEN_FLAG].map(|f| self.global.flag(f));
        [self.scene.effects.met_before, self.scene.effects.chosen_before] = before;
        let [r, g, b, a] = self.fade.layer().map(|v| (f32::from(v) / 128.0).min(1.0));
        self.scene.effects.fade = (a, (r + g + b) / 3.0);
        self.scene.effects.framed = self.field.pictures > 0;
        self.scene.tick(&mut self.scene_screen);
        // The encounter blur runs every tick, with a scene or without.
        self.scene.effects.tick_encounter();
        for n in std::mem::take(&mut self.scene.sounds) {
            if let Some(n) = sound::event_sound(self.scene.event, n) {
                self.sounds.play_effect(&mut self.game_sound, n);
            }
        }
        if !self.scene.picture_stopped() {
            self.scene_screen.tick(&self.scene);
        }
    }
}

impl FieldHost for Game {
    fn battle_view(&mut self) -> &mut dyn aerugo_sim::battle_panel::BattleView {
        &mut self.screens
    }
    fn field_view(&mut self) -> &mut dyn FieldView {
        &mut self.screens
    }
    fn field(&mut self) -> &mut FieldState {
        &mut self.field
    }
    fn text_language(&self) -> usize {
        self.language as usize
    }
    fn terminal(&mut self, small: bool, terminal: i32) -> Option<(i32, i32)> {
        let data = self.assets.borrow_mut().object(TERMINALS_BUNDLE, TERMINALS);
        let data = data.inspect_err(|e| log::error!("terminals: {e:#}")).ok()?;
        let list = &data[if small { "_fldSaveSml" } else { "_fldSaveNml" }];
        let t = list.get(usize::try_from(terminal).ok()?)?;
        let int = |k: &str| t[k].as_i64().and_then(|v| i32::try_from(v).ok());
        Some((int("_fld")?, int(if small { "_jmp" } else { "_flg" })?))
    }
    fn person_kind(&mut self, n: u32) -> Option<aerugo_sim::people::PersonKind> {
        let data = self.assets.borrow_mut().object(TERMINALS_BUNDLE, TERMINALS);
        let data = data.inspect_err(|e| log::error!("people: {e:#}")).ok()?;
        let k = data["_fldNpcTable"].get(usize::try_from(n).ok()?)?;
        let int = |f: &str| k[f].as_i64().and_then(|v| i32::try_from(v).ok()).unwrap_or(0);
        Some(aerugo_sim::people::PersonKind {
            body: int("_type"),
            model_kind: int("_model_id1"),
            model: int("_model_id2"),
            motion: int("_model_mot"),
            size: int("_hit_size"),
            camera: int("_camera"),
            flag: int("_flag"),
        })
    }
    fn person_here(&mut self, field: i32, area: i32, name: &str) -> Option<aerugo_sim::people::PersonKind> {
        let data = self.assets.borrow_mut().object(TERMINALS_BUNDLE, TERMINALS);
        let data = data.inspect_err(|e| log::error!("people: {e:#}")).ok()?;
        let int =
            |k: &serde_json::Value, f: &str| k[f].as_i64().and_then(|v| i32::try_from(v).ok()).unwrap_or(0);
        let k = data["_fldNpcUp"].as_array()?.iter().find(|k| {
            int(k, "_field") == field && int(k, "_area") == area && k["_name"].as_str() == Some(name)
        })?;
        Some(aerugo_sim::people::PersonKind {
            body: 0,
            model_kind: int(k, "_model_id1"),
            model: int(k, "_model_id2"),
            motion: int(k, "_model_mot"),
            size: int(k, "_hit_size"),
            camera: int(k, "_camera"),
            flag: int(k, "_flag"),
        })
    }
    fn localized(&self, id: &str) -> String {
        self.messages.text(id)
    }
    fn has_content(&self, n: i32) -> bool {
        self.assets.borrow().downloaded(n)
    }
    fn item_box(&mut self, n: u32) -> Option<aerugo_sim::treasure::ItemBox> {
        let data = self.assets.borrow_mut().object(TERMINALS_BUNDLE, TERMINALS);
        let data = data.inspect_err(|e| log::error!("treasure boxes: {e:#}")).ok()?;
        let b = data["_fldItemBoxTbl"].get(usize::try_from(n).ok()?)?;
        let int = |k: &str| b[k].as_i64().and_then(|v| i32::try_from(v).ok()).unwrap_or(0);
        Some(aerugo_sim::treasure::ItemBox {
            kind: int("_Type"),
            item: int("_ItemID"),
            count: int("_ItemNum"),
            trap: int("_Trap"),
            param: int("_Param"),
        })
    }
    fn name_of_field(&self, bank: i32) -> String {
        let id = LoadHost::field_name(self, bank).unwrap_or_default();
        if id.is_empty() { id } else { self.messages.text(&id) }
    }
    fn name_lengths(&mut self, bank: i32) -> (Vec<usize>, Vec<usize>) {
        let names = self.assets.borrow_mut().object(TERMINALS_BUNDLE, FIELD_NAMES);
        let Some(names) = names.inspect_err(|e| log::error!("field names: {e:#}")).ok() else {
            return (Vec::new(), Vec::new());
        };
        // The first entry (after entry 0) for the bank and number, up to a limit; else entry 0.
        let lengths = |table: &str, key: &str, last: usize, count: usize| {
            let rows = names[table].as_array().cloned().unwrap_or_default();
            let length =
                |row: &serde_json::Value| row["_name"].as_str().map_or(0, |n| n.encode_utf16().count());
            (0..count)
                .map(|n| {
                    let found = rows.iter().take(last + 1).skip(1).find(|r| {
                        r["_fld"].as_i64() == Some(i64::from(bank)) && r[key].as_i64() == Some(n as i64)
                    });
                    found.or(rows.first()).map_or(0, length)
                })
                .collect::<Vec<_>>()
        };
        let mut places = lengths("_fldBasyoNameTbl", "_basyo", PLACE_NAME_ROWS, PLACE_NAMES);
        places.resize(PLACE_NAME_SLOTS, 0);
        (places, lengths("_fldAreaNameTbl", "_area", AREA_NAME_ROWS, AREA_NAMES))
    }
    fn walk_input(&self) -> WalkInput {
        use input::button;
        let pad = self.input_enabled.then_some(&self.pad);
        let check = |id, context, c| {
            input::pad_check(pad, &self.settings, &self.keyboard, &self.keys, (id, context), c)
        };
        let held = |id, context| check(id, context, Check::Press);
        let analog = pad.map_or([[0x80; 2]; 2], |p| p.analog);
        // The keys standing for the right stick count while it is centred.
        let keys = |axis: usize, low, high| match analog[1][axis] {
            0x80 if self.key_held(low) => 0,
            0x80 if self.key_held(high) => 0xFF,
            v => v,
        };
        // Settings turn the camera the other way.
        let inverted = |at| self.settings.get(settings::GAME, at) != 0;
        let other = |v: u8| 0xFF - v.saturating_sub(1);
        let mut look_keys = [keys(0, button::L, button::R), keys(1, button::D, button::U)];
        let mut turn = [held(button::L1, 1), held(button::R1, 1)];
        let mut turn_now = [button::L1, button::R1].map(|b| check(b, 1, Check::Trigger));
        if inverted(settings::CAMERA_HORIZONTAL) {
            look_keys[0] = other(look_keys[0]);
            turn.reverse();
            turn_now.reverse();
        }
        if inverted(settings::CAMERA_VERTICAL) {
            look_keys[1] = other(look_keys[1]);
        }
        WalkInput {
            stick: analog[0],
            look: analog[1],
            look_keys,
            up: held(button::U, 0),
            down: held(button::D, 0),
            right: held(button::R, 0),
            left: held(button::L, 0),
            careful: held(button::RD, 1) || held(button::L1, 1) && held(button::R1, 1),
            steady: held(button::RD, 0),
            turn,
            turn_now,
            shown: self.ui_shown,
            margin: self.settings.analog_zone(),
            turn_speed: self.settings.analog_camera(),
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
        let mut guide = None;
        let mut env = MessageEnv {
            view: &mut self.screens,
            text: &text,
            language: self.language as usize,
            sounds: &mut sounds,
            guide: &mut guide,
            voices: &mut Voices { sounds: &mut self.sounds, backend: &mut self.game_sound },
        };
        let r = f(&mut self.message_manager, &mut env);
        if let Some(op) = guide {
            self.guide.ask(op, self.global.play_time);
        }
        for id in sounds {
            self.play_se(id);
        }
        r
    }
    fn message_input(&self) -> MessageInput {
        let pad = self.input_enabled.then_some(&self.pad);
        let check =
            |id, cip, c| input::pad_check(pad, &self.settings, &self.keyboard, &self.keys, (id, cip), c);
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
        input::pad_check(pad, &self.settings, &self.keyboard, &self.keys, (button, context), check)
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
    fn config_value(&self, n: u32) -> i32 {
        self.settings.asked(n)
    }
    fn random(&mut self, limit: u32) -> u32 {
        self.rng.below(limit)
    }
    fn generator(&mut self) -> &mut aerugo_sim::rng::Rng {
        &mut self.rng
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
    fn enemy_scripts(&mut self, second: bool) -> Option<Vec<u8>> {
        self.fixed(|t| t.enemy_scripts(usize::from(second)))
    }
    fn message_file(&mut self, n: usize) -> Option<Vec<u8>> {
        self.fixed(|t| t.message_file(n))
    }
    fn set_scene_aside(&mut self, aside: bool) {
        // The generators run on from scene to scene.
        if aside && self.scene_aside.is_none() {
            let mut scene = SceneState::default();
            scene.take_generators(&self.scene);
            let screen = SceneScreen::new(self.assets.clone());
            let old = (
                std::mem::replace(&mut self.scene, scene),
                std::mem::replace(&mut self.scene_screen, screen),
            );
            self.scene_aside = Some(Box::new(old));
        } else if !aside && let Some(old) = self.scene_aside.take() {
            let mut old = *old;
            old.0.take_generators(&self.scene);
            (self.scene, self.scene_screen) = old;
        }
    }
    fn suspend_game(&mut self, place: Place) -> bool {
        let slot = self.slot_now();
        let mut saves = self.saves.as_deref().cloned().unwrap_or_else(SaveFile::empty);
        saves.suspend(Some((slot.clone(), place.clone())));
        match self.change_saves(|f| f.suspend(Some((slot, place)))) {
            Ok(()) => {
                (self.saves, self.suspended_own) = (Some(Rc::new(saves)), true);
                true
            }
            Err(e) => {
                log::error!("the game can't be suspended: {e:#}");
                false
            }
        }
    }
    fn load_enemy_texts(&mut self, edition: bool) {
        let (name, other) = if edition { ("AI_MSGD", "AI_MSG") } else { ("AI_MSG", "AI_MSGD") };
        self.messages.remove(other);
        let mut assets = self.assets.borrow_mut();
        messages::load(&mut assets, &mut self.messages, "battle", name, self.language as usize);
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
            credits::SEQUENCE => Some(credits::hooks()),
            aerugo_sim::puzzle_game::SEQUENCE => Some(aerugo_sim::puzzle_game::hooks()),
            aerugo_sim::pipe_game::SEQUENCE => Some(aerugo_sim::pipe_game::hooks()),
            config::SEQUENCE => Some(config::hooks()),
            load_game::SEQUENCE => Some(load_game::hooks()),
            aerugo_sim::fountain::SEQUENCE => Some(aerugo_sim::fountain::hooks()),
            aerugo_sim::shop::SEQUENCE => Some(aerugo_sim::shop::hooks()),
            aerugo_sim::cathedral::SEQUENCE => Some(aerugo_sim::cathedral::hooks()),
            aerugo_sim::trade::SEQUENCE => Some(aerugo_sim::trade::hooks()),
            aerugo_sim::terminal::SEQUENCE => Some(aerugo_sim::terminal::hooks()),
            load_game::SEQUENCE_SUSPENDED => Some(load_game::suspended_hooks()),
            load_game::SEQUENCE_ENDING => Some(load_game::ending_hooks()),
            load_game::SEQUENCE_NOWHERE => Some(load_game::nowhere_hooks()),
            mode_select::SEQUENCE => Some(mode_select::hooks()),
            event::SEQUENCE => Some(event::hooks()),
            field::SEQUENCE => Some(field::hooks()),
            aerugo_sim::battle::SEQUENCE => Some(aerugo_sim::battle::hooks()),
            aerugo_sim::level_up::SEQUENCE => Some(aerugo_sim::level_up::hooks()),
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
        self.assets.borrow().downloaded(2)
    }
    fn dlc9_installed(&self) -> bool {
        self.assets.borrow().downloaded(9)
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
        self.saves.as_ref().is_some_and(|s| s.suspended().is_some())
    }
    fn fixed_text(&mut self, n: usize) -> String {
        self.fixed(|t| t.get(n)).unwrap_or_default()
    }
    fn request_exit(&mut self) {
        self.exit_requested = true;
    }
    fn content_installed(&self, n: i32) -> bool {
        self.assets.borrow().downloaded(n)
    }
    fn content_seen(&self, n: i32) -> bool {
        self.contents_seen.contains(&n) || self.saves.as_ref().is_some_and(|s| s.contents.contains(&n))
    }
    fn set_content_seen(&mut self, n: i32) {
        self.contents_seen.push(n);
    }
    fn store_content_seen(&mut self) {
        self.store_kept();
    }
    fn notice(&mut self, op: NoticeOp) -> Option<i32> {
        let mut notice = self.notice;
        let done = match op {
            NoticeOp::Open(file) => {
                let label = match file {
                    NoticeFile::Content => "msg_dlc_difficulty",
                    NoticeFile::Load => "msg_load_error1",
                    NoticeFile::Continue => "msg_suspend_error1",
                };
                let data = self.fixed(|t| t.messages(label)).unwrap_or_default();
                notice.open(data, &mut self.message_manager);
                Some(0)
            }
            op => self.with_messages(|m, env| {
                match op {
                    NoticeOp::Start(n) => notice.start(n, m, env),
                    NoticeOp::Ask(n, selection, sound) => notice.ask(n, selection, Some(sound), m, env),
                    NoticeOp::Update => return notice.update(m, env),
                    NoticeOp::Close => notice.close(m, env),
                    _ => notice.end(m, env),
                }
                Some(0)
            }),
        };
        self.notice = notice;
        done
    }
    fn open_store(&mut self) {
        self.store_requested = true;
    }
    fn play_menu_music(&mut self, name: &str) {
        self.play_bgm(name);
    }
}

impl ConfigHost for Game {
    fn config(&mut self) -> &mut Config {
        &mut self.config
    }
    fn config_view(&mut self) -> &mut dyn ConfigView {
        &mut self.screens
    }
    fn settings(&mut self) -> &mut Settings {
        &mut self.settings
    }
    fn store_settings(&mut self) {
        self.store_kept();
    }
    fn config_pad(&self, button: u32, context: i32, check: Check) -> bool {
        let pad = self.input_enabled.then_some(&self.pad);
        input::pad_check(pad, &self.settings, &self.keyboard, &self.keys, (button, context), check)
    }
    fn pressed_keys(&self) -> Vec<i32> {
        self.keys.pressed_numbers()
    }
    fn common_key(&self, index: usize) -> bool {
        self.keyboard.common_pressed(index)
    }
    fn pressed_pad(&self) -> u64 {
        self.pad.pressed()
    }
    fn downloaded_content(&self, n: i32) -> bool {
        self.assets.borrow().downloaded(n)
    }
    fn western(&self) -> bool {
        self.language.group() == 1
    }
    fn displays(&self) -> Vec<Vec<(i32, i32)>> {
        self.displays.clone()
    }
    fn set_event_flag(&mut self, flag: i32, on: bool) {
        if on {
            self.global.set_flag(flag);
        } else {
            self.global.clear_flag(flag);
        }
    }
}

impl CreditsHost for Game {
    fn credits(&mut self) -> &mut Credits {
        &mut self.credits
    }
    fn credits_view(&mut self) -> &mut dyn CreditsView {
        &mut self.screens
    }
    fn load_credits_sounds(&mut self, group: i32, key: &str) {
        self.load_sound_keys(group, key);
    }
    fn play_music(&mut self, name: &str) {
        self.play_bgm(name);
    }
    fn stop_music(&mut self, name: &str) {
        self.sounds.stop_music_named(&mut self.game_sound, name);
    }
}

impl LoadHost for Game {
    fn load_game(&mut self) -> &mut LoadGame {
        &mut self.load_game
    }
    fn load_view(&mut self) -> &mut dyn LoadView {
        &mut self.screens
    }
    fn saves(&self) -> Option<Rc<SaveFile>> {
        self.saves.clone()
    }
    fn downloaded(&self, n: i32) -> bool {
        self.assets.borrow().downloaded(n)
    }
    fn language(&self) -> usize {
        self.language as usize
    }
    fn field_name(&self, field: i32) -> Option<String> {
        let names = self.assets.borrow_mut().object(TERMINALS_BUNDLE, FIELD_NAMES);
        let names = names.inspect_err(|e| log::error!("field names: {e:#}")).ok()?;
        names["_fldFieldNameTbl"].get(usize::try_from(field).ok()?)?.as_str().map(str::to_string)
    }
    fn save_game(&mut self, i: usize) -> bool {
        let slot = self.slot_now();
        if let Err(e) = self.change_saves(|f| f.save(i, slot.clone())) {
            log::error!("the game can't be saved: {e:#}");
            return false;
        }
        let saves = self.saves.get_or_insert_with(|| Rc::new(SaveFile::empty()));
        Rc::make_mut(saves).save(i, slot.clone());
        self.loaded_slot = Some(slot);
        true
    }
    fn loaded(&mut self, slot: Slot, suspended: bool) {
        // The sound's and the game's settings come with it; the picture's and the controls' stay this computer's.
        if let Some(values) = slot.settings() {
            self.settings.take_from(&values);
        }
        self.settings.set_difficulty(slot.header.difficulty);
        self.loaded_slot = Some(slot);
        if suspended {
            if let Some(saves) = &mut self.saves {
                Rc::make_mut(saves).suspend(None);
            }
            if self.suspended_own
                && let Err(e) = self.change_saves(|f| f.suspend(None))
            {
                log::error!("saved games: {e:#}");
            }
        }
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
        self.assets.borrow().downloaded(1)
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
            GameStateOp::CreateGameData => {
                let names = self.new_names();
                self.global.clear(names);
            }
            GameStateOp::SetConfigBit { bit: DIFFICULTY_NUMBER, value } => {
                self.settings.set_difficulty(value)
            }
            GameStateOp::InitUserWork => {
                let names = self.new_names();
                self.global.begin(names);
                self.loaded_slot = None;
                self.field.reset();
            }
            GameStateOp::MarkNewFile => self.global.cleared = true,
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
    fn sky_filter_delete(&mut self) {
        self.scene.remove_sky_filter();
    }
}

/// The scene, its effects' and default random numbers seeded from the local clock as the original does.
fn seeded_scene() -> SceneState {
    let mut s = SceneState::default();
    if let Some([year, month, day, hour, minute, second]) = aerugo_platform::local_time() {
        s.seed_random(&aerugo_sim::LocalTime { year, month, day, hour, minute, second });
    }
    s
}
