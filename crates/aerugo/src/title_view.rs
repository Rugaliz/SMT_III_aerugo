//! The title's screens, built from the game's UI assets.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use aerugo_sim::mode_select::{self, ModeSelectView};
use aerugo_sim::title::{MENU_ITEMS, PRESS_ANIMATOR, TITLE_SPRITES, TitleView};
use aerugo_ui::{Canvas, Color, NodeId, Prefab, Sprite, UiTree, load_sprites};

use crate::assets::Assets;

/// Name of the root UI canvas in the original scene.
pub const ROOT_CANVAS: &str = "Canvas_UI";
/// The main menu group and its parts (paths below the menu screen).
const MENU_GROUP: &str = "titlemain";
const MENU_CURSOR: &str = "titlemain/titlemain_cursur";
const MENU_NAME_WINDOW: &str = "titlemain/namechoice";
fn menu_item(n: usize) -> String {
    format!("titlemain/titlemainmenu/stretch/titlemain_item{n:02}")
}
fn menu_item_text(n: usize) -> String {
    format!("{}/slide/Text_TM", menu_item(n))
}
fn menu_note(n: usize) -> String {
    format!("titlemain/titlemain_note/Text_mainnote{n:02}TM")
}
/// Help line objects.
const MENU_NOTES: usize = 5;

/// The question before leaving, and the license information.
const MENU_QUESTION: &str = "titlemain/namechoice/talk_window/Text01TM";
const MENU_ANSWERS: &str = "titlemain/talk01_choice";
const LICENSE: &str = "license_infometion";
const LICENSE_TEXT: &str = "license_infometion/scroll/content/Text (TMP)";
const LICENSE_VIEW: &str = "license_infometion/scroll";
const LICENSE_CONTENT: &str = "license_infometion/scroll/content";
const LICENSE_HANDLE: &str = "license_infometion/Scrollbar/Sliding Area/Handle";

/// Handles into the screens once loaded.
#[derive(Debug, Clone, Copy)]
struct Loaded {
    menu: NodeId,
    atlus_root: NodeId,
    rd_root: NodeId,
    title: Option<NodeId>,
    atlus: Option<NodeId>,
    rd: Option<NodeId>,
    warning: Option<NodeId>,
    sprites: [Option<NodeId>; 7],
    press: Option<NodeId>,
    menu_group: Option<NodeId>,
    items: [Option<NodeId>; MENU_ITEMS],
    item_texts: [Option<NodeId>; MENU_ITEMS],
    notes: [Option<NodeId>; MENU_NOTES],
    cursor: Option<NodeId>,
    name_window: Option<NodeId>,
}

/// Mode select's screen: a second copy of the title screens.
const MODES_GROUP: &str = "titlemode";
fn mode_item(n: usize) -> String {
    format!("titlemode/titlemodeselect/titlemode_item{n:02}")
}
fn mode_note(n: usize) -> String {
    format!("titlemode/titlemode_note/Text_modenote{n:02}TM")
}
const MODES_BACKGROUNDS: [&str; 2] = ["titlemode/titlemode_bg", "titlemode/titlemode_bg2"];
const MODES_QUESTION: &str = "titlemode/namechoice";
const MODES_QUESTION_TEXT: &str = "titlemode/namechoice/talk_window/Text01TM";
const MODES_ANSWERS: &str = "titlemode/talk01_choice";
const MODES_YES_CURSOR: &str = "titlemode/talk01_choice/choice_answer01/choice_cursur";
const MODES_YES_TEXT: &str = "titlemode/talk01_choice/choice_answer01/answer01TM";
const MODES_NO_CURSOR: &str = "titlemode/talk01_choice/choice_answer02/choice_cursur";
const MODES_NO_TEXT: &str = "titlemode/talk01_choice/choice_answer02/answer01TM";
const MODES_FINALE: &str = "finction";

/// Handles into mode select's screen.
#[derive(Debug, Clone, Copy)]
struct Modes {
    root: NodeId,
    group: Option<NodeId>,
    items: [Option<NodeId>; 3],
    item_texts: [Option<NodeId>; 3],
    notes: [Option<NodeId>; mode_select::NOTE_LINES as usize],
    backgrounds: [Option<NodeId>; 2],
    question: Option<NodeId>,
    question_text: Option<NodeId>,
    answers: Option<NodeId>,
    yes_cursor: Option<NodeId>,
    yes_text: Option<NodeId>,
    no_cursor: Option<NodeId>,
    no_text: Option<NodeId>,
    finale: Option<NodeId>,
}

#[derive(Debug)]
pub struct TitleScreens {
    pub ui: UiTree,
    pub(crate) assets: Rc<RefCell<Assets>>,
    loaded: Option<Loaded>,
    /// The menu screen and the logo screens were removed (they go separately).
    menu_gone: bool,
    logos_gone: bool,
    modes: Option<Modes>,
    /// Language number, for the images' per-language textures.
    language: usize,
    /// The message windows, once built.
    pub(crate) talk: Option<crate::talk_view::TalkNodes>,
    /// The name entry screen, while it exists.
    pub(crate) names: Option<crate::name_view::NameNodes>,
    /// The screen of saved games, while it exists.
    pub(crate) saves: Option<crate::load_view::LoadNodes>,
    /// The credits' screen, while it exists.
    pub(crate) credits: Option<crate::credits_view::CreditsNodes>,
    /// The settings screen, while it exists.
    pub(crate) config: Option<crate::config_view::ConfigNodes>,
    /// What the keyboard's keys are called, by number.
    pub key_names: HashMap<i32, String>,
    /// The battle's interface, while there is one.
    pub(crate) battle: Option<crate::battle_view::BattleNodes>,
    /// Analyze's panel and its digits.
    pub(crate) analysis: Option<(Option<NodeId>, Vec<Sprite>)>,
    /// The party's macca beside a talk, likewise.
    pub(crate) macca: Option<(Option<NodeId>, Vec<Sprite>)>,
    pub(crate) results: Option<crate::battle_view::ResultsNodes>,
    pub(crate) levels: Option<crate::level_view::LevelNodes>,
    /// The camp menu, while it is open.
    pub(crate) camp: Option<crate::camp_view::CampNodes>,
    /// A fountain's or shop's interface, while the player is there.
    pub(crate) place: Option<crate::place_view::PlaceNodes>,
    /// A terminal's interface, while the player is at one.
    pub(crate) terminal: Option<Option<NodeId>>,
    /// The map, while it is open.
    pub(crate) map: Option<crate::map_view::MapNodes>,
    pub(crate) puzzle: Option<crate::puzzle_view::PuzzleNodes>,
    pub(crate) sums: crate::sums_view::SumNodes,
    pub(crate) picture_frame: Option<NodeId>,
    pub(crate) prompt: Option<NodeId>,
    pub(crate) location: Option<NodeId>,
    pub(crate) location_shown: bool,
    pub(crate) moon: Option<NodeId>,
    /// The button hints.
    pub(crate) guide: Option<crate::guide_view::GuideNodes>,
    /// The scripts' pictures, by number.
    pub(crate) pictures: Vec<NodeId>,
    /// Per picture: the number of images in its file, and its depth once placed.
    pub(crate) picture_images: Vec<(usize, Option<i32>)>,
    pub(crate) place_title: Option<crate::field_view::PlaceTitle>,
    /// Where the license information is scrolled to.
    license_scroll: f32,
    /// Sprites of language textures already read (bundle, container path).
    switched_sprites: HashMap<(String, String), Option<Vec<Sprite>>>,
}

impl TitleScreens {
    pub fn new(assets: Rc<RefCell<Assets>>, language: usize) -> Self {
        Self {
            language,
            switched_sprites: HashMap::new(),
            ui: UiTree::new(ROOT_CANVAS, Canvas::DESIGN),
            assets,
            loaded: None,
            menu_gone: false,
            logos_gone: false,
            modes: None,
            talk: None,
            names: None,
            saves: None,
            credits: None,
            config: None,
            key_names: HashMap::new(),
            license_scroll: 1.0,
            battle: None,
            analysis: None,
            macca: None,
            results: None,
            levels: None,
            camp: None,
            place: None,
            map: None,
            puzzle: None,
            sums: Default::default(),
            picture_frame: None,
            terminal: None,
            prompt: None,
            location: None,
            location_shown: false,
            moon: None,
            guide: None,
            pictures: Vec::new(),
            picture_images: Vec::new(),
            place_title: None,
        }
    }

    pub(crate) fn language(&self) -> usize {
        self.language
    }

    /// The logo screens' handles, while they exist.
    fn logos(&self) -> Option<Loaded> {
        self.loaded.filter(|_| !self.logos_gone)
    }

    /// The menu screen's handles, while it exists.
    fn menu(&self) -> Option<Loaded> {
        self.loaded.filter(|_| !self.menu_gone)
    }

    fn mode<T>(&self, f: impl Fn(&Modes) -> T) -> Option<T> {
        self.modes.as_ref().map(f)
    }

    fn mode_node(&self, n: i32, f: impl Fn(&Modes) -> &[Option<NodeId>]) -> Option<NodeId> {
        let i = usize::try_from(n).ok()?.checked_sub(1)?;
        self.modes.as_ref().and_then(|m| f(m).get(i).copied().flatten())
    }

    /// Put a copy of a prefab under node `parent`.
    pub(crate) fn instantiate_at(&mut self, parent: NodeId, bundle: &str, dir: &str, name: &str) {
        match self.assets.borrow_mut().prefab(bundle, dir, name) {
            Ok(p) => drop(self.ui.instantiate(&p, parent)),
            Err(e) => log::error!("{bundle}/{dir}/{name}: {e:#}"),
        }
    }

    pub(crate) fn instantiate(&mut self, bundle: &str, dir: &str, name: &str) -> Option<NodeId> {
        let prefab = self.assets.borrow_mut().prefab(bundle, dir, name);
        match prefab {
            Ok(p) => Some(self.place_prefab(&p)),
            Err(e) => {
                log::error!("{bundle}/{dir}/{name}: {e:#}");
                None
            }
        }
    }

    /// Put a copy of the scene's object at `path` (names from the canvas on) on the interface.
    pub(crate) fn instantiate_scene(&mut self, path: &[&str]) -> Option<NodeId> {
        let prefab = self.assets.borrow_mut().scene_prefab(path);
        prefab.inspect_err(|e| log::error!("{}: {e:#}", path.join("/"))).ok().map(|p| self.place_prefab(&p))
    }

    fn place_prefab(&mut self, p: &Prefab) -> NodeId {
        let root = self.ui.instantiate(p, self.ui.root());
        // Images marked for it take their language's texture as they are created.
        let (assets, cache) = (&self.assets, &mut self.switched_sprites);
        let mut load = |bundle: &str, path: &str| {
            cache
                .entry((bundle.to_string(), path.to_string()))
                .or_insert_with(|| {
                    let mut a = assets.borrow_mut();
                    a.bundle(bundle)
                        .and_then(|ar| load_sprites(ar, bundle, path))
                        .inspect_err(|e| log::error!("language texture {path}: {e:#}"))
                        .ok()
                })
                .clone()
        };
        self.ui.switch_textures(root, self.language, &mut load);
        root
    }

    fn set_shown(&mut self, node: Option<NodeId>, shown: bool) {
        if let Some(n) = node {
            self.ui.set_active(n, shown);
        }
    }

    fn menu_node(&self, path: &str) -> Option<NodeId> {
        self.ui.find(self.menu()?.menu, path)
    }

    fn set_menu_text(&mut self, path: &str, text: &str) {
        if let Some(n) = self.menu_node(path) {
            self.ui.set_text(n, text);
        }
    }

    /// Place scrolled lists, now that their sizes are known.
    pub fn place_lists(&mut self) {
        self.place_save_list();
        self.place_config_lists();
        if self.shown(self.menu_node(LICENSE)) {
            let scroll = self.license_scroll;
            let nodes = [LICENSE_VIEW, LICENSE_CONTENT, LICENSE_HANDLE].map(|p| self.menu_node(p));
            self.place_scrolled(nodes, scroll);
        }
    }

    /// Scroll `content` in `view` (1: the top) and size its bar's `handle`: as much of the bar as is seen.
    pub(crate) fn place_scrolled(&mut self, nodes: [Option<NodeId>; 3], scroll: f32) {
        let [Some(view), Some(content), Some(handle)] = nodes else { return };
        let (seen, size) = (self.ui.rect(view)[3], self.ui.rect(content)[3]);
        let hidden = (size - seen).max(0.0);
        self.ui.node_mut(content).transform.anchored_position[1] = (1.0 - scroll) * hidden;
        let length = (seen / size).clamp(0.0, 1.0);
        let bottom = scroll * (1.0 - length);
        let t = &mut self.ui.node_mut(handle).transform;
        (t.anchor_min, t.anchor_max) = ([0.0, bottom], [1.0, bottom + length]);
    }

    fn shown(&self, node: Option<NodeId>) -> bool {
        node.is_some_and(|n| self.ui.active_self(n))
    }

    /// Object `n` (1-based) of one of the menu's numbered lists.
    fn item<const N: usize>(&self, n: i32, list: impl Fn(&Loaded) -> &[Option<NodeId>; N]) -> Option<NodeId> {
        let l = self.menu()?;
        let l = &l;
        let i = usize::try_from(n).ok()?.checked_sub(1)?;
        list(l).get(i).copied().flatten()
    }
}

impl TitleView for TitleScreens {
    fn load(&mut self) {
        let (Some(menu), Some(atlus_root), Some(rd_root)) = (
            self.instantiate("common", "dds3data/UI", "titleUI"),
            self.instantiate("title", "dds3data/title", "AtlusLogoUI"),
            self.instantiate("title", "dds3data/title", "RdLogoUI"),
        ) else {
            return;
        };
        self.menu_gone = false;
        self.logos_gone = false;
        self.loaded = Some(Loaded {
            menu,
            atlus_root,
            rd_root,
            title: self.ui.find(menu, "title"),
            atlus: self.ui.find(atlus_root, "atluslogo"),
            rd: self.ui.find(rd_root, "rdlogo"),
            warning: self.ui.find(menu, "WarningState"),
            sprites: TITLE_SPRITES.map(|p| self.ui.find(menu, p)),
            press: self.ui.find(menu, PRESS_ANIMATOR),
            menu_group: self.ui.find(menu, MENU_GROUP),
            items: std::array::from_fn(|i| self.ui.find(menu, &menu_item(i + 1))),
            item_texts: std::array::from_fn(|i| self.ui.find(menu, &menu_item_text(i + 1))),
            notes: std::array::from_fn(|i| self.ui.find(menu, &menu_note(i + 1))),
            cursor: self.ui.find(menu, MENU_CURSOR),
            name_window: self.ui.find(menu, MENU_NAME_WINDOW),
        });
        if let Some(l) = self.loaded {
            let missing = [l.menu_group, l.cursor, l.name_window]
                .into_iter()
                .chain(l.items)
                .chain(l.item_texts)
                .chain(l.notes)
                .filter(Option::is_none)
                .count();
            if missing > 0 {
                log::error!("{missing} main menu objects not found");
            }
        }
        for (i, p) in TITLE_SPRITES.iter().enumerate() {
            if self.loaded.is_some_and(|l| l.sprites[i].is_none()) {
                log::error!("title sprite {p} not found");
            }
        }
    }

    fn unload(&mut self) {
        self.destroy_menu();
        self.destroy_logos();
    }

    fn menu_loaded(&self) -> bool {
        self.menu().is_some()
    }

    fn destroy_menu(&mut self) {
        if let Some(l) = self.menu() {
            self.ui.destroy(l.menu);
            self.menu_gone = true;
        }
        if self.menu_gone && self.logos_gone {
            self.loaded = None;
        }
    }

    fn destroy_logos(&mut self) {
        if let Some(l) = self.loaded.filter(|_| !self.logos_gone) {
            self.ui.destroy(l.atlus_root);
            self.ui.destroy(l.rd_root);
            self.logos_gone = true;
        }
        if self.menu_gone && self.logos_gone {
            self.loaded = None;
        }
    }

    fn set_title_shown(&mut self, shown: bool) {
        self.set_shown(self.menu().and_then(|l| l.title), shown);
    }

    fn set_title_position(&mut self, pos: [f32; 3]) {
        if let Some(n) = self.menu().and_then(|l| l.title) {
            self.ui.set_local_position(n, pos);
        }
    }

    fn atlus_logo_shown(&self) -> bool {
        self.shown(self.logos().and_then(|l| l.atlus))
    }

    fn set_atlus_logo_shown(&mut self, shown: bool) {
        self.set_shown(self.logos().and_then(|l| l.atlus), shown);
    }

    fn set_atlus_logo_color(&mut self, [r, g, b, a]: [f32; 4]) {
        if let Some(n) = self.logos().and_then(|l| l.atlus) {
            self.ui.set_image_color(n, Color::new(r, g, b, a));
        }
    }

    fn rd_logo_shown(&self) -> bool {
        self.shown(self.logos().and_then(|l| l.rd))
    }

    fn set_rd_logo_shown(&mut self, shown: bool) {
        self.set_shown(self.logos().and_then(|l| l.rd), shown);
    }

    fn warning_shown(&self) -> bool {
        self.shown(self.menu().and_then(|l| l.warning))
    }

    fn set_warning_shown(&mut self, shown: bool) {
        self.set_shown(self.menu().and_then(|l| l.warning), shown);
    }

    fn set_title_sprite_color(&mut self, index: usize, [r, g, b, a]: [f32; 4]) {
        if let Some(n) = self.menu().and_then(|l| l.sprites[index]) {
            self.ui.set_image_color(n, Color::new(r, g, b, a));
        }
    }

    fn press_anim_enabled(&self) -> bool {
        self.menu().and_then(|l| l.press).is_some_and(|n| self.ui.animator_enabled(n))
    }

    fn set_press_anim_enabled(&mut self, enabled: bool) {
        if let Some(n) = self.menu().and_then(|l| l.press) {
            self.ui.set_animator_enabled(n, enabled);
        }
    }

    fn play_press_anim(&mut self, state: &str, t: f32) {
        if let Some(n) = self.menu().and_then(|l| l.press) {
            self.ui.animator_play(n, state, t);
        }
    }

    fn menu_shown(&self) -> bool {
        self.shown(self.menu().and_then(|l| l.menu_group))
    }

    fn set_menu_shown(&mut self, shown: bool) {
        self.set_shown(self.menu().and_then(|l| l.menu_group), shown);
    }

    fn menu_item_shown(&self, n: i32) -> bool {
        self.shown(self.item(n, |l| &l.items))
    }

    fn set_menu_item_shown(&mut self, n: i32, shown: bool) {
        self.set_shown(self.item(n, |l| &l.items), shown);
    }

    fn set_menu_item_text(&mut self, n: i32, text: &str) {
        if let Some(id) = self.item(n, |l| &l.item_texts) {
            self.ui.set_text(id, text);
        }
    }

    fn menu_item_position(&self, n: i32) -> Option<[f32; 3]> {
        self.item(n, |l| &l.items).map(|id| self.ui.position(id))
    }

    fn set_menu_cursor_position(&mut self, pos: [f32; 3]) {
        if let Some(id) = self.menu().and_then(|l| l.cursor) {
            self.ui.set_position(id, pos);
        }
    }

    fn set_menu_note_text(&mut self, n: i32, text: &str) -> bool {
        match self.item(n, |l| &l.notes) {
            Some(id) => {
                self.ui.set_text(id, text);
                true
            }
            None => false,
        }
    }

    fn name_window_shown(&self) -> bool {
        self.shown(self.menu().and_then(|l| l.name_window))
    }

    fn set_name_window_shown(&mut self, shown: bool) {
        self.set_shown(self.menu().and_then(|l| l.name_window), shown);
    }

    fn set_exit_question(&mut self, text: &str) {
        self.set_menu_text(MENU_QUESTION, text);
    }

    fn exit_param(&self) -> Option<i32> {
        self.ui.animator_int(self.menu_node(MENU_ANSWERS)?, mode_select::CHOICE_PARAM)
    }

    fn set_exit_param(&mut self, v: i32) {
        if let Some(n) = self.menu_node(MENU_ANSWERS) {
            self.ui.set_animator_int(n, mode_select::CHOICE_PARAM, v);
        }
    }

    fn set_exit_answers(&mut self, texts: [&str; 2], chosen: usize) {
        for (i, text) in texts.into_iter().enumerate() {
            let answer = format!("{MENU_ANSWERS}/choice_answer{:02}", i + 1);
            self.set_menu_text(&format!("{answer}/answer01TM"), text);
            let cursor = self.menu_node(&format!("{answer}/choice_cursur"));
            if self.shown(cursor) != (i == chosen) {
                self.set_shown(cursor, i == chosen);
            }
        }
    }

    fn set_license_shown(&mut self, shown: bool) {
        let n = self.menu_node(LICENSE);
        if self.shown(n) != shown {
            self.set_shown(n, shown);
        }
    }

    fn set_license_text(&mut self, text: &str) {
        self.set_menu_text(LICENSE_TEXT, text);
    }

    fn set_license_scroll(&mut self, scroll: f32) {
        self.license_scroll = scroll;
    }
}

impl ModeSelectView for TitleScreens {
    fn load(&mut self) {
        let Some(root) = self.instantiate("common", "dds3data/UI", "titleUI") else { return };
        let find = |p: &str| self.ui.find(root, p);
        let modes = Modes {
            root,
            group: find(MODES_GROUP),
            items: std::array::from_fn(|i| find(&mode_item(i + 1))),
            item_texts: std::array::from_fn(|i| find(&format!("{}/Text_mode_g", mode_item(i + 1)))),
            notes: std::array::from_fn(|i| find(&mode_note(i + 1))),
            backgrounds: MODES_BACKGROUNDS.map(find),
            question: find(MODES_QUESTION),
            question_text: find(MODES_QUESTION_TEXT),
            answers: find(MODES_ANSWERS),
            yes_cursor: find(MODES_YES_CURSOR),
            yes_text: find(MODES_YES_TEXT),
            no_cursor: find(MODES_NO_CURSOR),
            no_text: find(MODES_NO_TEXT),
            finale: find(MODES_FINALE),
        };
        let missing = [modes.group, modes.question, modes.question_text, modes.answers, modes.finale]
            .into_iter()
            .chain([modes.yes_cursor, modes.yes_text, modes.no_cursor, modes.no_text])
            .chain(modes.items)
            .chain(modes.item_texts)
            .chain(modes.notes)
            .chain(modes.backgrounds)
            .filter(Option::is_none)
            .count();
        if missing > 0 {
            log::error!("{missing} mode select objects not found");
        }
        self.modes = Some(modes);
    }

    fn unload(&mut self) {
        if let Some(m) = self.modes.take() {
            self.ui.destroy(m.root);
        }
    }

    fn loaded(&self) -> bool {
        self.modes.is_some()
    }

    fn modes_shown(&self) -> bool {
        self.shown(self.mode(|m| m.group).flatten())
    }

    fn set_modes_shown(&mut self, shown: bool) {
        self.set_shown(self.mode(|m| m.group).flatten(), shown);
    }

    fn item_shown(&self, n: i32) -> bool {
        self.shown(self.mode_node(n, |m| &m.items))
    }

    fn set_item_shown(&mut self, n: i32, shown: bool) {
        self.set_shown(self.mode_node(n, |m| &m.items), shown);
    }

    fn item_param(&self, n: i32) -> Option<i32> {
        self.mode_node(n, |m| &m.items).and_then(|id| self.ui.animator_int(id, mode_select::ITEM_PARAM))
    }

    fn set_item_param(&mut self, n: i32, v: i32) {
        if let Some(id) = self.mode_node(n, |m| &m.items) {
            self.ui.set_animator_int(id, mode_select::ITEM_PARAM, v);
        }
    }

    fn set_item_text(&mut self, n: i32, text: &str) {
        if let Some(id) = self.mode_node(n, |m| &m.item_texts) {
            self.ui.set_text(id, text);
        }
    }

    fn set_note_text(&mut self, n: i32, text: &str) -> bool {
        match self.mode_node(n, |m| &m.notes) {
            Some(id) => {
                self.ui.set_text(id, text);
                true
            }
            None => false,
        }
    }

    fn background_shown(&self, n: i32) -> Option<bool> {
        self.mode_node(n, |m| &m.backgrounds).map(|id| self.ui.active_self(id))
    }

    fn set_background_shown(&mut self, n: i32, shown: bool) {
        self.set_shown(self.mode_node(n, |m| &m.backgrounds), shown);
    }

    fn set_question_shown(&mut self, shown: bool) {
        self.set_shown(self.mode(|m| m.question).flatten(), shown);
    }

    fn set_question_text(&mut self, text: &str) {
        if let Some(id) = self.mode(|m| m.question_text).flatten() {
            self.ui.set_text(id, text);
        }
    }

    fn set_question_line_spacing(&mut self, spacing: f32) {
        if let Some(id) = self.mode(|m| m.question_text).flatten() {
            self.ui.set_text_line_spacing(id, spacing);
        }
    }

    fn set_answers_shown(&mut self, shown: bool) {
        self.set_shown(self.mode(|m| m.answers).flatten(), shown);
    }

    fn answers_param(&self) -> Option<i32> {
        self.mode(|m| m.answers).flatten().and_then(|id| self.ui.animator_int(id, mode_select::CHOICE_PARAM))
    }

    fn set_answers_param(&mut self, v: i32) {
        if let Some(id) = self.mode(|m| m.answers).flatten() {
            self.ui.set_animator_int(id, mode_select::CHOICE_PARAM, v);
        }
    }

    fn yes_cursor_shown(&self) -> bool {
        self.shown(self.mode(|m| m.yes_cursor).flatten())
    }

    fn set_yes_cursor_shown(&mut self, shown: bool) {
        self.set_shown(self.mode(|m| m.yes_cursor).flatten(), shown);
    }

    fn no_cursor_shown(&self) -> bool {
        self.shown(self.mode(|m| m.no_cursor).flatten())
    }

    fn set_no_cursor_shown(&mut self, shown: bool) {
        self.set_shown(self.mode(|m| m.no_cursor).flatten(), shown);
    }

    fn set_yes_text(&mut self, text: &str) {
        if let Some(id) = self.mode(|m| m.yes_text).flatten() {
            self.ui.set_text(id, text);
        }
    }

    fn set_no_text(&mut self, text: &str) {
        if let Some(id) = self.mode(|m| m.no_text).flatten() {
            self.ui.set_text(id, text);
        }
    }

    fn finale_shown(&self) -> bool {
        self.shown(self.mode(|m| m.finale).flatten())
    }

    fn set_finale_shown(&mut self, shown: bool) {
        self.set_shown(self.mode(|m| m.finale).flatten(), shown);
    }
}
