//! The name entry screen: its prefab and what name entry changes on it.

use std::collections::HashMap;

use aerugo_sim::name_entry::{Anim, BUTTONS, FULL_LETTERS, Label, NAME_LETTERS, NameEntryView, Object};
use aerugo_sim::name_entry_tables::{COLUMNS, ROWS};
use aerugo_ui::{Color, NodeId};

use crate::title_view::TitleScreens;

const PREFAB: &str = "nameUI_oubei";
const PREFAB_BUNDLE: &str = "common";
const PREFAB_DIR: &str = "dds3data/UI";
/// Function buttons, in their order.
const BUTTON_NAMES: [&str; BUTTONS] = ["r", "l", "del", "end"];

/// Animator parameters.
const PARAM_PORTRAIT: &str = "namechara";
const PARAM_TAB: &str = "namemode";
const PARAM_NAMES: &str = "nameimput";
const PARAM_BUTTON: &str = "namebutton";
const PARAM_ANSWERS: &str = "talk_choice";

/// A chosen and another tab's title color.
const TAB_CHOSEN: Color = Color::WHITE;
const TAB_OTHER: Color = Color { r: 0.5, g: 0.5, b: 0.5, a: 1.0 };

#[derive(Debug)]
pub struct NameNodes {
    root: NodeId,
    /// Paths already looked up.
    paths: HashMap<String, Option<NodeId>>,
}

fn object_path(o: Object) -> String {
    match o {
        Object::Panel => "namelist".into(),
        Object::PanelCursor => "namelist/namelist_cursur".into(),
        Object::Buttons => "namelist_button".into(),
        Object::Names => "nameinput".into(),
        Object::Nickname => "nameinput/namenick".into(),
        Object::Underline(i) => {
            format!("nameinput/namefull/stretch/nameinput_letter{:02}/nameinput_cursur", i + 1)
        }
        Object::NickUnderline(i) => {
            format!("nameinput/namenick/stretch/nameinput_letter{:02}/nameinput_cursur", i + 1)
        }
        Object::Question => "namechoice".into(),
        Object::Answers => "talk01_choice".into(),
        Object::YesCursor => "talk01_choice/choice_answer01/choice_cursur".into(),
        Object::NoCursor => "talk01_choice/choice_answer02/choice_cursur".into(),
        Object::ConfirmNickLabel => "nameinput/nameconfirm/Text_nickTM".into(),
    }
}

fn anim_path(a: Anim) -> (String, &'static str) {
    match a {
        Anim::Portrait => ("namechara".into(), PARAM_PORTRAIT),
        Anim::Tab(i) => (format!("namemode/namelr_menu/namemode{:02}", i + 1), PARAM_TAB),
        Anim::Names => ("nameinput".into(), PARAM_NAMES),
        Anim::Button(i) => (format!("namelist_button/namebutton_{}", BUTTON_NAMES[i]), PARAM_BUTTON),
        Anim::Answers => ("talk01_choice".into(), PARAM_ANSWERS),
    }
}

fn label_path(l: Label) -> String {
    match l {
        Label::Letter(column, row) => format!(
            "namelist/name_alpabet/name_alphabet_box/namelist_box{:02}/Text_letter{:02}TM",
            column + 1,
            row + 1
        ),
        Label::TabOn(i) => format!("namemode/namelr_menu/namemode{:02}/stretch_on/Text", i + 1),
        Label::TabOff(i) => format!("namemode/namelr_menu/namemode{:02}/stretch_off/Text", i + 1),
        Label::Full(i) => format!("nameinput/namefull/stretch/nameinput_letter{:02}/TextTM", i + 1),
        Label::Nick(i) => format!("nameinput/namenick/stretch/nameinput_letter{:02}/TextTM", i + 1),
        Label::ConfirmFull(i) => {
            format!("nameinput/nameconfirm/namefull/stretch/nameinput_letter{:02}/TextTM", i + 1)
        }
        Label::ConfirmNick(i) => {
            format!("nameinput/nameconfirm/namenick/stretch/nameinput_letter{:02}/TextTM", i + 1)
        }
        Label::Announce => "nameinput/nameannounce/stretch/TextTM".into(),
        Label::LastName => "nameinput/namefull/stretch/stretch_sur/TextTM".into(),
        Label::GivenName => "nameinput/namefull/stretch/stretch_name/TextTM".into(),
        Label::ConfirmFullLabel => "nameinput/nameconfirm/Text_fullTM".into(),
        Label::ConfirmNickLabel => "nameinput/nameconfirm/Text_nickTM".into(),
        Label::ConfirmLastName => "nameinput/nameconfirm/namefull/stretch/stretch_sur/TextTM".into(),
        Label::ConfirmGivenName => "nameinput/nameconfirm/namefull/stretch/stretch_name/TextTM".into(),
        Label::Question => "namechoice/talk_window/Text01TM".into(),
        Label::Yes => "talk01_choice/choice_answer01/answer01TM".into(),
        Label::No => "talk01_choice/choice_answer02/answer01TM".into(),
    }
}

/// Every object, animator and text the screen uses.
fn all_paths() -> Vec<String> {
    use {Anim as A, Label as L, Object as O};
    let objects = [
        O::Panel,
        O::PanelCursor,
        O::Buttons,
        O::Names,
        O::Nickname,
        O::Question,
        O::Answers,
        O::YesCursor,
        O::NoCursor,
        O::ConfirmNickLabel,
    ];
    let anims = [A::Portrait, A::Names, A::Answers];
    let labels = [
        L::Announce,
        L::LastName,
        L::GivenName,
        L::ConfirmFullLabel,
        L::ConfirmNickLabel,
        L::ConfirmLastName,
        L::ConfirmGivenName,
        L::Question,
        L::Yes,
        L::No,
    ];
    let mut out: Vec<String> = objects
        .into_iter()
        .chain((0..FULL_LETTERS).map(O::Underline))
        .chain((0..NAME_LETTERS).map(O::NickUnderline))
        .map(object_path)
        .collect();
    out.extend(
        anims
            .into_iter()
            .chain((0..3).map(A::Tab))
            .chain((0..BUTTONS).map(A::Button))
            .map(|a| anim_path(a).0),
    );
    out.extend(
        labels
            .into_iter()
            .chain((0..3).flat_map(|i| [L::TabOn(i), L::TabOff(i)]))
            .chain((0..FULL_LETTERS).flat_map(|i| [L::Full(i), L::ConfirmFull(i)]))
            .chain((0..NAME_LETTERS).flat_map(|i| [L::Nick(i), L::ConfirmNick(i)]))
            .chain((0..COLUMNS).flat_map(|c| (0..ROWS).map(move |r| L::Letter(c, r))))
            .map(label_path),
    );
    out
}

impl TitleScreens {
    fn name_node(&self, path: &str) -> Option<NodeId> {
        self.names.as_ref()?.paths.get(path).copied().flatten()
    }
}

impl NameEntryView for TitleScreens {
    fn load(&mut self) {
        let Some(root) = self.instantiate(PREFAB_BUNDLE, PREFAB_DIR, PREFAB) else {
            return;
        };
        let paths: HashMap<_, _> = all_paths()
            .into_iter()
            .map(|p| {
                let n = self.ui.find(root, &p);
                if n.is_none() {
                    log::error!("name entry object {p} not found");
                }
                (p, n)
            })
            .collect();
        self.names = Some(NameNodes { root, paths });
    }

    fn unload(&mut self) {
        if let Some(n) = self.names.take() {
            self.ui.destroy(n.root);
        }
    }

    fn shown(&self, o: Object) -> bool {
        self.name_node(&object_path(o)).is_some_and(|n| self.ui.active_self(n))
    }

    fn set_shown(&mut self, o: Object, shown: bool) {
        if let Some(n) = self.name_node(&object_path(o)) {
            self.ui.set_active(n, shown);
        }
    }

    fn param(&self, a: Anim) -> Option<i32> {
        let (path, param) = anim_path(a);
        self.name_node(&path).and_then(|n| self.ui.animator_int(n, param))
    }

    fn set_param(&mut self, a: Anim, v: i32) {
        let (path, param) = anim_path(a);
        if let Some(n) = self.name_node(&path) {
            self.ui.set_animator_int(n, param, v);
        }
    }

    fn text(&self, l: Label) -> String {
        self.name_node(&label_path(l))
            .and_then(|n| self.ui.text(n).map(|t| t.text.clone()))
            .unwrap_or_default()
    }

    fn set_text(&mut self, l: Label, text: &str) {
        if let Some(n) = self.name_node(&label_path(l)) {
            self.ui.set_text(n, text);
        }
    }

    fn set_tab_color(&mut self, l: Label, chosen: bool) {
        if let Some(n) = self.name_node(&label_path(l)) {
            self.ui.set_text_color(n, if chosen { TAB_CHOSEN } else { TAB_OTHER });
        }
    }

    fn place_panel_cursor(&mut self, column: usize, row: usize) {
        if let (Some(letter), Some(cursor)) = (
            self.name_node(&label_path(Label::Letter(column, row))),
            self.name_node(&object_path(Object::PanelCursor)),
        ) {
            let p = self.ui.position(letter);
            self.ui.set_position(cursor, p);
        }
    }

    fn enable_answers_anim(&mut self) {
        if let Some(n) = self.name_node(&object_path(Object::Answers)) {
            self.ui.set_animator_enabled(n, true);
        }
    }
}
