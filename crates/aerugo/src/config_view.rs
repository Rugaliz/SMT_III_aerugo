//! The settings screen: its prefab, and what the settings change on it.

use std::collections::HashMap;

use aerugo_sim::config::{CATEGORIES, ConfigView, Row, RowValue};
use aerugo_sim::settings::GROUPS;
use aerugo_ui::tex_switch::controller_texture;
use aerugo_ui::{NodeId, Sprite, load_sprites};

use crate::title_view::TitleScreens;

const PREFAB: &str = "configUI_steam";
const PREFAB_BUNDLE: &str = "common";
const PREFAB_DIR: &str = "dds3data/UI";
/// The menus' background, an object of the scene.
pub(crate) const BACKGROUND: [&str; 3] = ["Canvas_UI", "campUIBase", "camp_bg"];

/// Scripts of the prefab, and what they point at.
const SCREEN: &str = "configUI";
const ENTRY: &str = "configMenuUI";
const SLIDER: &str = "Slider";
const TABS_ON: &str = "_tabOn";
const TABS_OFF: &str = "_tabOff";
const LISTS: &str = "_scrollView";
const ROWS: &str = "ConfigCursor";
const CONTENT: &str = "_scrollcontent";
const CATEGORY_NAMES: &str = "_categoryName";
const TITLE: &str = "titleText";
const NOTE: &str = "menuText";
const CHOICE: &str = "SelText";
const DEVICE: &str = "KMstr";
const CURSOR: &str = "menuCursor";
const MARKS: &str = "selObj";
const OTHER_MARKS: &str = "noselObj";
const BARS: &str = "volumeObj";
const BAR_ANIMATORS: &str = "soundVol";
const PARAM_BAR: &str = "cfgsoundbar_nosel";
const SLIDERS: &str = "slideObj";
const KEYS: &str = "ImageKey";
const HANDLE: &str = "m_HandleRect";
const LIST: &str = "ScrollRect";
const LIST_BAR: &str = "m_VerticalScrollbar";
const SCROLL_BAR: &str = "Scrollbar";

const TAB_NAMES: [&str; GROUPS] =
    ["tab_audio", "tab_game", "tab_graphics", "tab_display", "tab_gamepad", "tab_keyboard"];
const WINDOW: &str = "talk_window";
const WINDOW_TEXT: &str = "talk_window/Text01TM";
/// The answers' box, and where it is put.
const ANSWER_BOX: &str = "ChoiceKernel";
const ANSWER_PLACE: [f32; 2] = [-906.0, -322.0];
const ANSWERS: &str = "ChoiceKernel/talk01_choice";
const PARAM_ANSWERS: &str = "talk_choice";
const ANSWER_CURSORS: [&str; 2] = [
    "ChoiceKernel/talk01_choice/choice_answer01/choice_cursur",
    "ChoiceKernel/talk01_choice/choice_answer02/choice_cursur",
];
const PARAM_ANSWER: &str = "choice_cursur";
const ANSWER_TEXTS: [&str; 2] = [
    "ChoiceKernel/talk01_choice/choice_answer01/answer01TM",
    "ChoiceKernel/talk01_choice/choice_answer02/answer01TM",
];

pub(crate) const KEY_PICTURES: &str = "Assets/AssetBundle/AssetData/dds3data/UI/tex/buttonUI01_keyboard.png";
pub(crate) const PAD_PICTURES: &str = "Assets/AssetBundle/AssetData/dds3data/UI/tex/buttonUI01_ja.png";
/// Port design: which controller's pictures are shown.
pub(crate) const CONTROLLER: &str = "xboxone";
/// Keys drawn with a picture of their own.
pub(crate) const KEYS_DRAWN: [(&str, &str); 5] = [
    ("Space", "buttonUI01_keyboard_space"),
    ("LeftShift", "buttonUI01_keyboard_shift_l"),
    ("RightShift", "buttonUI01_keyboard_shift_r"),
    ("BackSpace", "buttonUI01_keyboard_bs"),
    ("Enter", "buttonUI01_keyboard_enter"),
];
pub(crate) const KEY_SHORT: &str = "buttonUI01_keyboard_1";
pub(crate) const KEY_LONG: &str = "buttonUI01_keyboard_2";
const PAD_DRAWN: [(i32, &str); 24] = [
    (1, "buttonguide_4_u"),
    (2, "buttonguide_4_d"),
    (3, "buttonguide_4_l"),
    (4, "buttonguide_4_r"),
    (5, "buttonguide_stk_r_u"),
    (6, "buttonguide_stk_r_d"),
    (7, "buttonguide_stk_r_l"),
    (8, "buttonguide_stk_r_r"),
    (9, "buttonguide_b"),
    (10, "buttonguide_a"),
    (11, "buttonguide_y"),
    (12, "buttonguide_x"),
    (13, "buttonguide_l"),
    (14, "buttonguide_zl"),
    (15, "buttonguide_r"),
    (16, "buttonguide_zr"),
    (17, "buttonguide_spush_l"),
    (18, "buttonguide_spush_r"),
    (21, "buttonguide_stk_l_u"),
    (22, "buttonguide_stk_l_d"),
    (23, "buttonguide_stk_l_l"),
    (24, "buttonguide_stk_l_r"),
    (25, "buttonguide_cap"),
    (26, "buttonguide_pls"),
];
/// Pictures of mouse buttons by number, and how many there are.
const MOUSE_DRAWN: &str = "buttonUI01_mouse";
const MOUSE_KINDS: i32 = 26;
/// Of a row of keys: the picture between two keys, and the one of a single key.
const KEY_OBJECTS: [usize; 2] = [1, 2];
const PAD_OBJECT: usize = 4;
const MOUSE_OBJECT: usize = 0;

#[derive(Debug)]
pub struct ConfigNodes {
    root: NodeId,
    background: Option<NodeId>,
    rows: [Vec<Option<NodeId>>; GROUPS],
    /// The list and what is in it.
    lists: [[Option<NodeId>; 2]; GROUPS],
    scrolls: [f32; GROUPS],
    pictures: HashMap<String, Sprite>,
    /// What each row shows now.
    drawn: HashMap<(usize, usize), Row>,
}

impl TitleScreens {
    fn config_node(&self, path: &str) -> Option<NodeId> {
        self.ui.find(self.config.as_ref()?.root, path)
    }

    pub(crate) fn pictures(&self, bundle: &str, path: &str) -> Vec<Sprite> {
        let mut assets = self.assets.borrow_mut();
        let found = assets.bundle(bundle).and_then(|ar| load_sprites(ar, bundle, path));
        found.inspect_err(|e| log::error!("{path}: {e:#}")).unwrap_or_default()
    }

    fn set_shown_all(&mut self, nodes: &[Option<NodeId>], shown: bool) {
        for &n in nodes.iter().flatten() {
            if self.ui.active_self(n) != shown {
                self.ui.set_active(n, shown);
            }
        }
    }

    fn entry(&self, row: NodeId, field: &str) -> Vec<Option<NodeId>> {
        self.ui.links(row, ENTRY, field).to_vec()
    }

    fn set_entry_text(&mut self, row: NodeId, field: &str, text: &str) {
        if let Some(n) = self.entry(row, field).first().copied().flatten() {
            self.ui.set_text(n, text);
        }
    }

    fn set_picture(&mut self, node: Option<NodeId>, name: &str) -> Option<NodeId> {
        let sprite = self.config.as_ref()?.pictures.get(name)?.clone();
        self.ui.set_sprite(node?, sprite);
        node
    }

    fn set_key(&mut self, node: Option<NodeId>, number: i32) {
        let Some(n) = node else { return };
        let name = self.key_names.get(&number).cloned().unwrap_or_default();
        let drawn = KEYS_DRAWN.iter().find(|k| k.0 == name);
        if let Some(text) = self.ui.node(n).children.first().copied() {
            self.ui.set_text(text, if drawn.is_some() { "" } else { &name });
        }
        let short = if name.chars().count() <= 1 { KEY_SHORT } else { KEY_LONG };
        self.set_picture(node, drawn.map_or(short, |k| k.1));
        self.ui.set_native_size(n);
    }

    fn set_value(&mut self, row: NodeId, data: &Row) {
        match data.value {
            RowValue::None => {}
            RowValue::Bar(v) => {
                let bars = self.entry(row, BARS);
                let shown = usize::from(!data.cursor);
                for (i, &bar) in bars.iter().enumerate() {
                    self.set_shown_all(&[bar], i == shown);
                }
                if let Some(a) = self.entry(row, BAR_ANIMATORS).get(shown).copied().flatten() {
                    self.ui.set_animator_int(a, PARAM_BAR, v + 1);
                }
            }
            RowValue::Slider(v) => {
                let slider = self.entry(row, SLIDERS).get(usize::from(!data.cursor)).copied().flatten();
                let handle = slider.and_then(|s| self.ui.links(s, SLIDER, HANDLE).first().copied().flatten());
                if let Some(h) = handle {
                    let t = &mut self.ui.node_mut(h).transform;
                    (t.anchor_min, t.anchor_max) = ([v, 0.0], [v, 1.0]);
                }
            }
            RowValue::PadKey(key) => {
                let keys = self.entry(row, KEYS);
                self.set_shown_all(&keys, false);
                let name = PAD_DRAWN.iter().find(|k| k.0 == key).map(|k| k.1);
                let node = keys.get(PAD_OBJECT).copied().flatten();
                if let Some(n) = name.and_then(|name| self.set_picture(node, name)) {
                    self.ui.set_active(n, true);
                }
            }
            RowValue::Keys(numbers) => {
                let keys = self.entry(row, KEYS);
                for (object, number) in KEY_OBJECTS.into_iter().zip(numbers) {
                    self.set_key(keys.get(object).copied().flatten(), number);
                }
            }
            RowValue::Mouse(v) => {
                let node = self.entry(row, KEYS).get(MOUSE_OBJECT).copied().flatten();
                if (1..=MOUSE_KINDS).contains(&v) {
                    self.set_picture(node, &format!("{MOUSE_DRAWN}{v:02}"));
                }
            }
        }
    }

    /// Place the lists, now that their sizes are known.
    pub fn place_config_lists(&mut self) {
        let Some(c) = &self.config else { return };
        let (lists, scrolls) = (c.lists, c.scrolls);
        for (lists, scroll) in lists.into_iter().zip(scrolls) {
            if let [Some(view), Some(content)] = lists {
                let (seen, size) = (self.ui.rect(view)[3], self.ui.rect(content)[3]);
                let y = self.config_top(content, view) + (1.0 - scroll) * (size - seen).max(0.0);
                self.ui.node_mut(content).transform.anchored_position[1] = y;
                let first =
                    |n: NodeId, class, field| self.ui.links(n, class, field).first().copied().flatten();
                let bar = first(view, LIST, LIST_BAR);
                if let Some(handle) = bar.and_then(|b| first(b, SCROLL_BAR, HANDLE)) {
                    let length = (seen / size).clamp(0.0, 1.0);
                    let bottom = scroll * (1.0 - length);
                    let t = &mut self.ui.node_mut(handle).transform;
                    (t.anchor_min, t.anchor_max) = ([0.0, bottom], [1.0, bottom + length]);
                }
            }
        }
    }

    /// Where a list is when it is not scrolled: its top at its frame's.
    fn config_top(&self, content: NodeId, view: NodeId) -> f32 {
        let t = &self.ui.node(content).transform;
        let frame = self.ui.rect(view)[3];
        let anchor = (t.anchor_min[1] + t.anchor_max[1]) / 2.0;
        (1.0 - anchor) * frame - (1.0 - t.pivot[1]) * self.ui.rect(content)[3]
    }
}

impl ConfigView for TitleScreens {
    fn load(&mut self) {
        let background = self.instantiate_scene(&BACKGROUND);
        if let Some(n) = background.and_then(|b| self.ui.find(b, "camp_bg")) {
            self.ui.set_active(n, true);
        }
        let Some(root) = self.instantiate(PREFAB_BUNDLE, PREFAB_DIR, PREFAB) else { return };
        self.ui.set_active(root, false);
        if let Some(n) = self.ui.find(root, ANSWER_BOX) {
            self.ui.node_mut(n).transform.anchored_position = ANSWER_PLACE;
        }
        let found = self.ui.links(root, SCREEN, LISTS).to_vec();
        let list = |tab: usize| found.get(tab).copied().flatten();
        let field = |tab: usize, name: &str| {
            list(tab).map_or(Vec::new(), |l| self.ui.links(l, SCREEN, name).to_vec())
        };
        let rows = std::array::from_fn(|tab| field(tab, ROWS));
        let lists = std::array::from_fn(|tab| [list(tab), field(tab, CONTENT).first().copied().flatten()]);
        let mut pictures = self.pictures(PREFAB_BUNDLE, KEY_PICTURES);
        let (bundle, path) = controller_texture(PAD_PICTURES, self.language(), CONTROLLER);
        pictures.extend(self.pictures(&bundle, &path));
        self.config = Some(ConfigNodes {
            root,
            background,
            rows,
            lists,
            scrolls: [1.0; GROUPS],
            pictures: pictures.into_iter().map(|s| (s.name.clone(), s)).collect(),
            drawn: HashMap::new(),
        });
    }

    fn unload(&mut self) {
        if let Some(c) = self.config.take() {
            self.ui.destroy(c.root);
            if let Some(b) = c.background {
                self.ui.destroy(b);
            }
        }
    }

    fn show(&mut self, tab: usize) {
        if let Some(c) = &self.config {
            self.ui.set_active(c.root, true);
        }
        self.set_tab(tab);
    }

    fn set_tab(&mut self, tab: usize) {
        let Some(root) = self.config.as_ref().map(|c| c.root) else { return };
        for (field, shown) in [(TABS_ON, true), (TABS_OFF, false), (LISTS, true)] {
            let nodes = self.ui.links(root, SCREEN, field).to_vec();
            for (i, n) in nodes.into_iter().enumerate() {
                self.set_shown_all(&[n], (i == tab) == shown);
            }
        }
    }

    fn set_tab_text(&mut self, tab: usize, text: &str) {
        if let Some(n) = self.config_node(&format!("tab/tab_button/{}/Text (TMP)", TAB_NAMES[tab])) {
            self.ui.set_text(n, text);
        }
    }

    fn set_category(&mut self, n: usize, text: &str) {
        let Some(list) = self.config.as_ref().and_then(|c| c.lists[GROUPS - 1][0]) else { return };
        let nodes = self.ui.links(list, SCREEN, CATEGORY_NAMES);
        debug_assert!(nodes.len() <= CATEGORIES);
        if let Some(n) = nodes.get(n).copied().flatten() {
            self.ui.set_text(n, text);
        }
    }

    fn set_row(&mut self, tab: usize, row: usize, data: &Row) {
        let Some(c) = &mut self.config else { return };
        let Some(node) = c.rows[tab].get(row).copied().flatten() else { return };
        if c.drawn.get(&(tab, row)) == Some(data) {
            // The bars' animations start over when their tab comes back.
            if matches!(data.value, RowValue::Bar(_)) {
                self.set_value(node, data);
            }
            return;
        }
        c.drawn.insert((tab, row), data.clone());
        for (field, shown) in [(CURSOR, data.cursor), (MARKS, data.marked), (OTHER_MARKS, data.unmarked)] {
            let nodes = self.entry(node, field);
            self.set_shown_all(&nodes, shown);
        }
        if let Some(mark) = data.mark {
            for (i, n) in self.entry(node, MARKS).into_iter().enumerate() {
                self.set_shown_all(&[n], i == mark);
            }
        }
        self.set_entry_text(node, TITLE, &data.title);
        for (field, text) in [(NOTE, &data.note), (CHOICE, &data.choice), (DEVICE, &data.device)] {
            if let Some(text) = text {
                self.set_entry_text(node, field, text);
            }
        }
        self.set_value(node, data);
    }

    fn row_shown(&self, tab: usize, row: usize) -> bool {
        let node = self.config.as_ref().and_then(|c| c.rows[tab].get(row).copied().flatten());
        node.is_some_and(|n| self.ui.active_self(n))
    }

    fn row_height(&self, tab: usize, place: usize) -> f32 {
        let content = self.config.as_ref().and_then(|c| c.lists[tab][1]);
        let entry = content.and_then(|c| self.ui.node(c).children.get(place).copied());
        entry.map_or(0.0, |e| self.ui.rect(e)[3])
    }

    fn hidden_height(&self, tab: usize) -> f32 {
        match self.config.as_ref().map(|c| c.lists[tab]) {
            Some([Some(view), Some(content)]) => self.ui.rect(content)[3] - self.ui.rect(view)[3],
            _ => 1.0,
        }
    }

    fn scroll(&mut self, tab: usize, place: f32) {
        if let Some(c) = &mut self.config {
            c.scrolls[tab] = place;
        }
    }

    fn set_message(&mut self, text: Option<&str>) {
        if let (Some(n), Some(text)) = (self.config_node(WINDOW_TEXT), text) {
            self.ui.set_text(n, text);
        }
        let window = self.config_node(WINDOW);
        self.set_shown_all(&[window], text.is_some());
    }

    fn set_answers(&mut self, answers: Option<(&str, &str, usize)>) {
        let Some(n) = self.config_node(ANSWERS) else { return };
        if let Some((yes, no, at)) = answers {
            self.set_shown_all(&[Some(n)], true);
            for (i, text) in [yes, no].into_iter().enumerate() {
                if let Some(t) = self.config_node(ANSWER_TEXTS[i]) {
                    self.ui.set_text(t, text);
                }
                let cursor = self.config_node(ANSWER_CURSORS[i]);
                self.set_shown_all(&[cursor], i == at);
                if let Some(c) = cursor {
                    self.ui.set_animator_int(c, PARAM_ANSWER, i32::from(i == at));
                }
            }
        }
        self.ui.set_animator_int(n, PARAM_ANSWERS, i32::from(answers.is_some()));
    }
}
