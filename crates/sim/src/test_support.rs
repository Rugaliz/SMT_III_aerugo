//! Test doubles shared by the title and mode select tests: a game context with recording views and a movie
//! player that never decodes.

use crate::fade::{Fade, FadeHost};
use crate::mode_select::{self, GameStateOp, ModeSelect, ModeSelectHost, ModeSelectView};
use crate::movie::MovieHost;
use crate::process::ProcessHost;
use crate::sequence::{SequenceHooks, SequenceHost};
use crate::title::{self, MENU_ITEMS, Title, TitleHost, TitleView};

#[derive(Default)]
pub(crate) struct View {
    pub(crate) loaded: bool,
    pub(crate) title_shown: bool,
    pub(crate) title_pos: [f32; 3],
    pub(crate) atlus: bool,
    pub(crate) atlus_color: [f32; 4],
    pub(crate) rd: bool,
    pub(crate) warning: bool,
    pub(crate) sprite_colors: [[f32; 4]; 7],
    pub(crate) press_anim: bool,
    pub(crate) press_played: Vec<String>,
    pub(crate) menu: bool,
    pub(crate) items: [bool; MENU_ITEMS],
    pub(crate) item_text: [String; MENU_ITEMS],
    pub(crate) notes: [String; 5],
    pub(crate) cursor: [f32; 3],
    pub(crate) name_window: bool,
    pub(crate) menu_destroyed: bool,
    pub(crate) exit_question: String,
    pub(crate) exit_param: i32,
    pub(crate) exit_chosen: usize,
    pub(crate) license: bool,
    pub(crate) license_scroll: f32,
}

impl TitleView for View {
    fn load(&mut self) {
        self.loaded = true;
    }
    fn unload(&mut self) {
        self.loaded = false;
    }
    fn menu_loaded(&self) -> bool {
        self.loaded
    }
    fn set_title_shown(&mut self, shown: bool) {
        self.title_shown = shown;
    }
    fn set_title_position(&mut self, pos: [f32; 3]) {
        self.title_pos = pos;
    }
    fn atlus_logo_shown(&self) -> bool {
        self.atlus
    }
    fn set_atlus_logo_shown(&mut self, shown: bool) {
        self.atlus = shown;
    }
    fn set_atlus_logo_color(&mut self, rgba: [f32; 4]) {
        self.atlus_color = rgba;
    }
    fn rd_logo_shown(&self) -> bool {
        self.rd
    }
    fn set_rd_logo_shown(&mut self, shown: bool) {
        self.rd = shown;
    }
    fn warning_shown(&self) -> bool {
        self.warning
    }
    fn set_warning_shown(&mut self, shown: bool) {
        self.warning = shown;
    }
    fn set_title_sprite_color(&mut self, index: usize, rgba: [f32; 4]) {
        self.sprite_colors[index] = rgba;
    }
    fn press_anim_enabled(&self) -> bool {
        self.press_anim
    }
    fn set_press_anim_enabled(&mut self, enabled: bool) {
        self.press_anim = enabled;
    }
    fn play_press_anim(&mut self, state: &str, _: f32) {
        self.press_played.push(state.to_string());
    }
    fn menu_shown(&self) -> bool {
        self.menu
    }
    fn set_menu_shown(&mut self, shown: bool) {
        self.menu = shown;
    }
    fn menu_item_shown(&self, n: i32) -> bool {
        self.items[n as usize - 1]
    }
    fn set_menu_item_shown(&mut self, n: i32, shown: bool) {
        self.items[n as usize - 1] = shown;
    }
    fn set_menu_item_text(&mut self, n: i32, text: &str) {
        self.item_text[n as usize - 1] = text.to_string();
    }
    fn menu_item_position(&self, n: i32) -> Option<[f32; 3]> {
        Some([0.0, -70.0 * n as f32, 0.0])
    }
    fn set_menu_cursor_position(&mut self, pos: [f32; 3]) {
        self.cursor = pos;
    }
    fn set_menu_note_text(&mut self, n: i32, text: &str) -> bool {
        self.notes[n as usize - 1] = text.to_string();
        true
    }
    fn name_window_shown(&self) -> bool {
        self.name_window
    }
    fn set_name_window_shown(&mut self, shown: bool) {
        self.name_window = shown;
    }
    fn set_exit_question(&mut self, text: &str) {
        self.exit_question = text.to_string();
    }
    fn exit_param(&self) -> Option<i32> {
        Some(self.exit_param)
    }
    fn set_exit_param(&mut self, v: i32) {
        self.exit_param = v;
    }
    fn set_exit_answers(&mut self, _: [&str; 2], chosen: usize) {
        self.exit_chosen = chosen;
    }
    fn set_license_shown(&mut self, shown: bool) {
        self.license = shown;
    }
    fn set_license_text(&mut self, _: &str) {}
    fn set_license_scroll(&mut self, scroll: f32) {
        self.license_scroll = scroll;
    }
    fn destroy_menu(&mut self) {
        self.menu_destroyed = true;
        self.loaded = false;
    }
    fn destroy_logos(&mut self) {}
}

#[derive(Default)]
pub(crate) struct Player {
    pub(crate) played: Vec<i32>,
    pub(crate) playing: bool,
    pub(crate) frame: Option<i64>,
}

impl crate::movie::MovieBackend for Player {
    fn load_bundle(&mut self, _: &str) {}
    fn bundle_loaded(&self, _: &str) -> bool {
        true
    }
    fn unload_bundle(&mut self, _: &str) {}
    fn create(&mut self, req: &crate::movie::MovieRequest) {
        self.played.push(req.id);
        self.playing = true;
    }
    fn is_prepared(&self) -> bool {
        true
    }
    fn is_playing(&self) -> bool {
        self.playing
    }
    fn frame(&self) -> Option<i64> {
        self.frame
    }
    fn release(&mut self) {
        self.playing = false;
    }
}

#[derive(Default)]
pub(crate) struct Ctx {
    pub(crate) title: Title,
    pub(crate) fade: Fade,
    pub(crate) view: View,
    pub(crate) movies: Player,
    pub(crate) movie: crate::movie::MovieManager,
    pub(crate) language: i32,
    pub(crate) pressed: bool,
    /// Buttons pressed this tick (trigger and repeat).
    pub(crate) triggered: Vec<u32>,
    pub(crate) mode_select: ModeSelect,
    pub(crate) modes: ModesView,
    pub(crate) bundles: Vec<String>,
    pub(crate) exit_requested: bool,
    pub(crate) game_state: Vec<GameStateOp>,
    pub(crate) bgm: Vec<String>,
}

/// The mode select screen, recorded.
#[derive(Default)]
pub(crate) struct ModesView {
    pub(crate) loaded: bool,
    pub(crate) shown: bool,
    pub(crate) items: [bool; 3],
    pub(crate) item_params: [i32; 3],
    pub(crate) item_text: [String; 3],
    pub(crate) notes: [String; 3],
    pub(crate) backgrounds: [bool; 2],
    pub(crate) question: bool,
    pub(crate) question_text: String,
    pub(crate) answers: bool,
    pub(crate) answers_param: i32,
    pub(crate) yes_cursor: bool,
    pub(crate) no_cursor: bool,
    pub(crate) yes_text: String,
    pub(crate) no_text: String,
    pub(crate) finale: bool,
}

impl ModeSelectView for ModesView {
    fn load(&mut self) {
        self.loaded = true;
        self.items = [true; 3];
    }
    fn unload(&mut self) {
        self.loaded = false;
    }
    fn loaded(&self) -> bool {
        self.loaded
    }
    fn modes_shown(&self) -> bool {
        self.shown
    }
    fn set_modes_shown(&mut self, shown: bool) {
        self.shown = shown;
    }
    fn item_shown(&self, n: i32) -> bool {
        self.items[n as usize - 1]
    }
    fn set_item_shown(&mut self, n: i32, shown: bool) {
        self.items[n as usize - 1] = shown;
    }
    fn item_param(&self, n: i32) -> Option<i32> {
        Some(self.item_params[n as usize - 1])
    }
    fn set_item_param(&mut self, n: i32, v: i32) {
        self.item_params[n as usize - 1] = v;
    }
    fn set_item_text(&mut self, n: i32, text: &str) {
        self.item_text[n as usize - 1] = text.to_string();
    }
    fn set_note_text(&mut self, n: i32, text: &str) -> bool {
        self.notes[n as usize - 1] = text.to_string();
        true
    }
    fn background_shown(&self, n: i32) -> Option<bool> {
        Some(self.backgrounds[n as usize - 1])
    }
    fn set_background_shown(&mut self, n: i32, shown: bool) {
        self.backgrounds[n as usize - 1] = shown;
    }
    fn set_question_shown(&mut self, shown: bool) {
        self.question = shown;
    }
    fn set_question_text(&mut self, text: &str) {
        self.question_text = text.to_string();
    }
    fn set_question_line_spacing(&mut self, _: f32) {}
    fn set_answers_shown(&mut self, shown: bool) {
        self.answers = shown;
    }
    fn answers_param(&self) -> Option<i32> {
        Some(self.answers_param)
    }
    fn set_answers_param(&mut self, v: i32) {
        self.answers_param = v;
    }
    fn yes_cursor_shown(&self) -> bool {
        self.yes_cursor
    }
    fn set_yes_cursor_shown(&mut self, shown: bool) {
        self.yes_cursor = shown;
    }
    fn no_cursor_shown(&self) -> bool {
        self.no_cursor
    }
    fn set_no_cursor_shown(&mut self, shown: bool) {
        self.no_cursor = shown;
    }
    fn set_yes_text(&mut self, text: &str) {
        self.yes_text = text.to_string();
    }
    fn set_no_text(&mut self, text: &str) {
        self.no_text = text.to_string();
    }
    fn finale_shown(&self) -> bool {
        self.finale
    }
    fn set_finale_shown(&mut self, shown: bool) {
        self.finale = shown;
    }
}

impl ModeSelectHost for Ctx {
    fn mode_select(&mut self) -> &mut ModeSelect {
        &mut self.mode_select
    }
    fn mode_select_view(&mut self) -> &mut dyn ModeSelectView {
        &mut self.modes
    }
    fn dlc1_installed(&self) -> bool {
        false
    }
    fn load_bundle(&mut self, name: &str) {
        self.bundles.push(name.to_string());
    }
    fn bundle_loaded(&self, name: &str) -> bool {
        self.bundles.iter().any(|b| b == name)
    }
    fn unload_bundle(&mut self, name: &str) {
        self.bundles.retain(|b| b != name);
    }
    fn load_sound_keys(&mut self, _: i32, _: &str) {}
    fn remove_sound_keys(&mut self, _: i32, _: &str) {}
    fn play_bgm(&mut self, name: &str) {
        self.bgm.push(name.to_string());
    }
    fn game_state(&mut self, op: GameStateOp) {
        self.game_state.push(op);
    }
}

impl SequenceHost for Ctx {
    fn sequence(&self, number: i32) -> Option<SequenceHooks<Self>> {
        match number {
            2 => Some(title::hooks()),
            mode_select::SEQUENCE => Some(mode_select::hooks()),
            _ => None,
        }
    }
}

impl crate::kernel::KernelHost for Ctx {}

impl ProcessHost for Ctx {
    fn process_input(&mut self, _: bool) {}
}

impl FadeHost for Ctx {
    fn fade(&mut self) -> &mut Fade {
        &mut self.fade
    }
}

impl TitleHost for Ctx {
    fn title(&mut self) -> &mut Title {
        &mut self.title
    }
    fn title_view(&mut self) -> &mut dyn TitleView {
        &mut self.view
    }
    fn pad_press(&self, _: u32) -> bool {
        self.pressed
    }
    fn pad_trigger(&self, button: u32) -> bool {
        self.triggered.contains(&button)
    }
    fn pad_repeat(&self, button: u32) -> bool {
        self.triggered.contains(&button)
    }
    fn localize(&self, id: &str) -> String {
        match id {
            "TSELHELP_L0004" => "line one\nline two".to_string(),
            _ => id.to_string(),
        }
    }
    fn dlc9_installed(&self) -> bool {
        false
    }
    fn load_messages(&mut self, _: &str, _: &str) {}
    fn remove_messages(&mut self, _: &str) {}
    fn language_group(&self) -> i32 {
        self.language
    }
    fn dlc2_installed(&self) -> bool {
        false
    }
    fn sound_fade_out(&mut self, _: u32) {}
    fn play_se(&mut self, _: u32) {}
    fn ui_shown(&self, _: i32) -> bool {
        true
    }
    fn suspend_data_exists(&self) -> bool {
        false
    }
    fn fixed_text(&mut self, n: usize) -> String {
        n.to_string()
    }
    fn request_exit(&mut self) {
        self.exit_requested = true;
    }
    fn content_installed(&self, _: i32) -> bool {
        false
    }
    fn content_seen(&self, _: i32) -> bool {
        false
    }
    fn set_content_seen(&mut self, _: i32) {}
    fn store_content_seen(&mut self) {}
    fn notice(&mut self, _: crate::title::NoticeOp) -> Option<i32> {
        Some(0)
    }
    fn open_store(&mut self) {}
    fn play_menu_music(&mut self, _: &str) {}
}

impl MovieHost for Ctx {
    fn movie(&mut self) -> &mut crate::movie::MovieManager {
        &mut self.movie
    }
    fn movie_backend(&mut self) -> &mut dyn crate::movie::MovieBackend {
        &mut self.movies
    }
    fn language_id(&self) -> usize {
        1
    }
}
