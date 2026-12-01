//! The screen of saved games: its prefab and what loading changes on it.

use aerugo_sim::load_game::{LoadView, ROWS, Row};
use aerugo_sim::save::{ENDINGS, SLOTS};
use aerugo_ui::tex_switch::language_texture;
use aerugo_ui::{NodeId, Sprite, load_sprites};

use crate::title_view::TitleScreens;

const PREFAB: &str = "saveUI";
const PREFAB_BUNDLE: &str = "common";
const PREFAB_DIR: &str = "dds3data/UI";

const LIST: &str = "savelist";
const MASK: &str = "savelist/savelist_data/savefile_mask";
const CONTENT: &str = "savelist/savelist_data/savefile_mask/savefile";
const FIRST_ROW: &str = "savelist/savelist_data/savefile_mask/savefile/savefile";
const HANDLE: &str = "savelist/savelist_data/savefile_mask/Scrollbar Vertical/Sliding Area/Handle";
const TITLE: &str = "savelist/savelist_data/Text_announceTM";
const WINDOW: &str = "saveannounce";
const LINES: [&str; 4] = [
    "saveannounce/saveannounce_tex/Text_announce01TM",
    "saveannounce/saveannounce_tex/Text_announce02TM",
    "saveannounce/saveannounce_tex/Text_announce03TM",
    "saveannounce/saveannounce_tex/Text_announce04TM",
];
const ANSWERS: &str = "saveannounce/saveannounce_choice";
const ANSWER_TEXTS: [&str; 2] =
    ["saveannounce/saveannounce_choice/answer01TM", "saveannounce/saveannounce_choice/answer02TM"];
const ANSWER_CURSOR: &str = "saveannounce/saveannounce_choice/choice_cursur";

/// In a row.
const CURSOR: &str = "save_cursur";
const PARAM_ROW: &str = "savefile";
const EMPTY_TEXT: &str = "Text_newTM";
const EMPTY_NUMBER: &str = "savefile_new/filenum";
const BROKEN_NUMBER: &str = "savefile_broken/filenum";
const PLACE: &str = "savefile_data/Text_locationTM";
const NAME: &str = "savefile_data/Text_nameTM";
const DIFFICULTY: &str = "savefile_data/Text_difficultyTM";
const STORY: &str = "savefile_data/savemode";
const PARAM_STORY: &str = "savemode";
const NUMBER: &str = "savefile_data/filenum";
const LEVEL: &str = "savefile_data/lvnum";
const HOURS: &str = "savefile_data/timenum_h";
const MINUTES: &str = "savefile_data/timenum_m";
const LAPS: &str = "savefile_data/lapnum";
/// Labels not shown for a finished game to start over, and those of the laps.
const LABELS: [&str; 4] = [
    "savefile_off/savetex_lv",
    "savefile_off/savetex_area",
    "savefile_on/savetex_lv",
    "savefile_on/savetex_area",
];
const LAP_LABELS: [&str; 3] = [LAPS, "savefile_off/savetex_lap", "savefile_on/savetex_lap"];
/// The row of endings: its ends and icons.
const ENDINGS_WIDER: &str = "savefile_data/saveed_base/saveed_base_m01";
const ENDINGS_MIDDLE: &str = "savefile_data/saveed_base/saveed_base_m05/base_m";
const ENDINGS_END: &str = "savefile_data/saveed_base/saveed_base_m05/base_r";
const ENDINGS_LAST: &str = "savefile_data/saveed_base/saveed_base_r";
const PARAM_LAST: &str = "saveed_base_r";
const PARAM_ICON: &str = "saveed_icon";
/// The endings that make the row longer, and the one that changes its last icon's place.
const FIFTH_ENDING: usize = 5;
const SIXTH_ENDING: usize = 6;

/// Colors of digits, after the first.
const DIGIT_COLORS: &str = "csyrgvb";
const DIGITS_TEXTURE: &str = "Assets/AssetBundle/AssetData/dds3data/UI/tex/commonUI_num01_ja.png";

/// How numbers are shown: the objects of the digits, lowest first, and whether leading zeros are left out.
struct Digits {
    path: &'static str,
    digits: &'static [&'static str],
    blank: bool,
}

const fn digits(path: &'static str, digits: &'static [&'static str], blank: bool) -> Digits {
    Digits { path, digits, blank }
}

const FILE_DIGITS: [&str; 2] = ["num_file02", "num_file01"];
const NUMBER_DIGITS: Digits = digits(NUMBER, &FILE_DIGITS, false);
const EMPTY_DIGITS: Digits = digits(EMPTY_NUMBER, &FILE_DIGITS, false);
const BROKEN_DIGITS: Digits = digits(BROKEN_NUMBER, &FILE_DIGITS, false);
const LEVEL_DIGITS: Digits = digits(LEVEL, &["num_lv02", "num_lv01"], true);
const HOUR_DIGITS: Digits = digits(HOURS, &["num_hour03", "num_hour02", "num_hour01"], true);
const MINUTE_DIGITS: Digits = digits(MINUTES, &["num_min02", "num_min01"], false);
const LAP_DIGITS: Digits = digits(LAPS, &["num_hour02", "num_hour01"], true);

#[derive(Debug)]
pub struct LoadNodes {
    root: NodeId,
    rows: [Option<NodeId>; SLOTS],
    digits: Vec<Sprite>,
    top: i32,
}

impl TitleScreens {
    fn load_node(&self, path: &str) -> Option<NodeId> {
        self.ui.find(self.saves.as_ref()?.root, path)
    }

    fn row_node(&self, row: usize, path: &str) -> Option<NodeId> {
        let r = self.saves.as_ref()?.rows.get(row).copied().flatten()?;
        if path.is_empty() { Some(r) } else { self.ui.find(r, path) }
    }

    fn set_row_shown(&mut self, row: usize, path: &str, shown: bool) {
        if let Some(n) = self.row_node(row, path) {
            self.ui.set_active(n, shown);
        }
    }

    fn set_row_text(&mut self, row: usize, path: &str, text: &str) {
        if let Some(n) = self.row_node(row, path) {
            self.ui.set_text(n, text);
        }
    }

    fn set_row_param(&mut self, row: usize, path: &str, param: &str, v: i32) {
        if let Some(n) = self.row_node(row, path) {
            self.ui.set_animator_int(n, param, v);
        }
    }

    /// Show a number in color `color` (0: white).
    fn set_digits(&mut self, row: usize, d: &Digits, value: i32, color: usize) {
        let letter = DIGIT_COLORS.chars().nth(color).unwrap_or('c');
        let mut rest = value;
        let mut shown = true;
        for name in d.digits {
            let Some(n) = self.row_node(row, &format!("{}/{name}", d.path)) else { continue };
            if self.ui.active_self(n) != shown {
                self.ui.set_active(n, shown);
            }
            if shown {
                let sprite = format!("num_{letter}{}", rest % 10);
                let now = self.ui.node(n).image.as_ref().and_then(|i| i.sprite);
                if now.is_none_or(|i| self.ui.sprites[i].name != sprite) {
                    let found =
                        self.saves.as_ref().and_then(|s| s.digits.iter().find(|s| s.name == sprite).cloned());
                    if let Some(s) = found {
                        self.ui.set_sprite(n, s);
                    }
                }
            }
            rest /= 10;
            if d.blank && rest < 1 {
                shown = false;
            }
        }
    }

    /// Place the list for its first row, now that its size is known.
    pub fn place_save_list(&mut self) {
        let Some(top) = self.saves.as_ref().filter(|s| s.rows[0].is_some()).map(|s| s.top) else { return };
        let (Some(mask), Some(content), Some(handle)) =
            (self.load_node(MASK), self.load_node(CONTENT), self.load_node(HANDLE))
        else {
            return;
        };
        let (view, size) = (self.ui.rect(mask)[3], self.ui.rect(content)[3]);
        let hidden = (size - view).max(0.0);
        let place = top as f32 / (SLOTS as f32 - ROWS as f32);
        self.ui.node_mut(content).transform.anchored_position[1] = place * hidden;
        // The bar's handle is as much of it as is seen of the list.
        let length = (view / size).clamp(0.0, 1.0);
        let bottom = (1.0 - place) * (1.0 - length);
        let t = &mut self.ui.node_mut(handle).transform;
        (t.anchor_min, t.anchor_max) = ([0.0, bottom], [1.0, bottom + length]);
    }

    fn set_endings(&mut self, row: usize, endings: &[bool; ENDINGS]) {
        // Without the fifth ending its place is left out.
        let order: &[usize] =
            if endings[FIFTH_ENDING] { &[0, 1, 2, 3, 4, 5, 6] } else { &[0, 1, 2, 3, 4, 6] };
        self.set_row_shown(row, ENDINGS_WIDER, endings[FIFTH_ENDING]);
        let icon = |i: usize| format!("savefile_data/saveed_icon/saveed_icon{:02}", i + 1);
        if !endings[FIFTH_ENDING] {
            self.set_row_param(row, &icon(6), PARAM_ICON, 0);
        }
        self.set_row_shown(row, ENDINGS_MIDDLE, endings[SIXTH_ENDING]);
        self.set_row_shown(row, ENDINGS_END, !endings[SIXTH_ENDING]);
        self.set_row_param(row, ENDINGS_LAST, PARAM_LAST, i32::from(endings[SIXTH_ENDING]));
        for (place, &ending) in order.iter().enumerate() {
            let v = if endings[ending] { ending as i32 + 1 } else { 0 };
            self.set_row_param(row, &icon(place), PARAM_ICON, v);
        }
    }
}

impl LoadView for TitleScreens {
    fn load(&mut self) {
        let Some(root) = self.instantiate(PREFAB_BUNDLE, PREFAB_DIR, PREFAB) else { return };
        let mut sprites = Vec::new();
        if let Some((bundle, path)) = language_texture(DIGITS_TEXTURE, self.language()) {
            let mut a = self.assets.borrow_mut();
            match a.bundle(&bundle).and_then(|ar| load_sprites(ar, &bundle, &path)) {
                Ok(s) => sprites = s,
                Err(e) => log::error!("digits: {e:#}"),
            }
        }
        self.saves = Some(LoadNodes { root, rows: [None; SLOTS], digits: sprites, top: 0 });
    }

    fn unload(&mut self) {
        if let Some(l) = self.saves.take() {
            self.ui.destroy(l.root);
        }
    }

    fn set_title(&mut self, text: &str) {
        if let Some(n) = self.load_node(TITLE) {
            self.ui.set_text(n, text);
        }
    }

    fn show_list(&mut self, animations: &[i32; SLOTS]) {
        if let Some(n) = self.load_node(LIST) {
            self.ui.set_active(n, true);
        }
        let Some(first) = self.load_node(FIRST_ROW) else {
            return log::error!("the list of saves has no row");
        };
        for (i, &animation) in animations.iter().enumerate() {
            let row = if i == 0 { first } else { self.ui.duplicate(first) };
            self.ui.set_sibling_index(row, i);
            if let Some(l) = &mut self.saves {
                l.rows[i] = Some(row);
            }
            self.ui.set_active(row, true);
            self.set_row_cursor(i, false);
            self.set_row_animation(i, animation);
            self.set_digits(i, &EMPTY_DIGITS, i as i32 + 1, 0);
            self.set_digits(i, &BROKEN_DIGITS, i as i32 + 1, 0);
        }
    }

    fn scroll_to(&mut self, top: i32) {
        if let Some(l) = &mut self.saves {
            l.top = top;
        }
    }

    fn row_ready(&self, row: usize) -> bool {
        self.row_node(row, "").is_some_and(|n| self.ui.animator_finished(n))
    }

    fn set_row_animation(&mut self, row: usize, animation: i32) {
        self.set_row_param(row, "", PARAM_ROW, animation);
    }

    fn set_row_cursor(&mut self, row: usize, shown: bool) {
        self.set_row_shown(row, CURSOR, shown);
    }

    fn set_empty_row(&mut self, row: usize, text: &str, selected: bool) {
        self.set_digits(row, &NUMBER_DIGITS, row as i32 + 1, usize::from(selected));
        self.set_digits(row, &EMPTY_DIGITS, row as i32 + 1, 0);
        self.set_row_text(row, EMPTY_TEXT, text);
    }

    fn set_row(&mut self, row: usize, d: &Row, selected: bool) {
        let color = usize::from(selected);
        self.set_digits(row, &NUMBER_DIGITS, row as i32 + 1, color);
        self.set_row_text(row, PLACE, &d.place);
        self.set_row_shown(row, LEVEL, d.level.is_some());
        if let Some(level) = d.level {
            self.set_digits(row, &LEVEL_DIGITS, level, color);
        }
        self.set_digits(row, &HOUR_DIGITS, d.hours, color);
        self.set_digits(row, &MINUTE_DIGITS, d.minutes, color);
        self.set_row_text(row, DIFFICULTY, &d.difficulty);
        self.set_row_param(row, STORY, PARAM_STORY, d.story + 1);
        self.set_endings(row, &d.endings);
        for path in LAP_LABELS {
            self.set_row_shown(row, path, d.laps.is_some());
        }
        if let Some(laps) = d.laps {
            self.set_digits(row, &LAP_DIGITS, laps, color);
        }
        if let Some(name) = &d.name {
            self.set_row_text(row, NAME, name);
        }
        for path in LABELS {
            self.set_row_shown(row, path, d.level.is_some());
        }
    }

    fn set_lines(&mut self, lines: &[&str]) {
        for (i, path) in LINES.iter().enumerate() {
            if let Some(n) = self.load_node(path) {
                self.ui.set_text(n, lines.get(i).copied().unwrap_or(""));
            }
        }
    }

    fn set_first_line(&mut self, text: &str) {
        if let Some(n) = self.load_node(LINES[0]) {
            self.ui.set_text(n, text);
        }
    }

    fn set_window_shown(&mut self, shown: bool) {
        if let Some(n) = self.load_node(WINDOW)
            && self.ui.active_self(n) != shown
        {
            self.ui.set_active(n, shown);
        }
    }

    fn set_answers(&mut self, answers: Option<(&str, &str, usize)>) {
        let Some(n) = self.load_node(ANSWERS) else { return };
        if let Some((yes, no, cursor)) = answers {
            for (path, text) in ANSWER_TEXTS.into_iter().zip([yes, no]) {
                if let Some(t) = self.load_node(path) {
                    self.ui.set_text(t, text);
                }
            }
            if let (Some(c), Some(a)) = (self.load_node(ANSWER_CURSOR), self.load_node(ANSWER_TEXTS[cursor]))
            {
                self.ui.set_active(c, true);
                let p = self.ui.local_position(a);
                self.ui.set_local_position(c, p);
            }
        }
        if self.ui.active_self(n) != answers.is_some() {
            self.ui.set_active(n, answers.is_some());
        }
    }
}
