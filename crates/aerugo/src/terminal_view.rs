//! A terminal's interface: where it is, its menu, and the list of terminals to travel to.

use aerugo_sim::camp::Row;
use aerugo_sim::terminal::{ListScreen, TerminalScreen};
use aerugo_ui::NodeId;

use crate::camp_view::{WESTERN, colored, row_name};
use crate::title_view::TitleScreens;

/// The terminal's bundle with the one its pictures and animations are in.
const BUNDLE: &str = "e804+common";
const DIR: &str = "dds3data/UI/terminalUI";
const FALLBACK_DIR: &str = "dds3data/UI";
const SCREEN: &str = "terminalUI";
/// The rows the menu and the list have.
const ENTRIES: usize = 8;
const ROWS: usize = 7;

impl TitleScreens {
    pub(crate) fn draw_terminal(&mut self, screen: Option<&TerminalScreen>) {
        let Some(s) = screen else {
            if let Some(n) = self.terminal.take().flatten() {
                self.ui.destroy(n);
            }
            return;
        };
        let root = match self.terminal {
            Some(r) => r,
            None => {
                let r = self.load_terminal();
                self.terminal = Some(r);
                r
            }
        };
        let place = self.below(root, "tmnlcurrent");
        self.turn_on(place, true);
        self.write(self.below(place, "stretch/TextTM"), &s.name);
        let menu = self.below(root, "institutionUI");
        self.turn_on(menu, s.entries.is_some());
        if let Some((rows, cursor)) = &s.entries {
            self.fill_place_menu(menu, rows, *cursor);
        }
        let (list, title) = (self.below(root, "menu_tmnl"), self.below(root, "tmnltitle"));
        self.turn_on(list, s.list.is_some());
        self.turn_on(title, s.list.is_some());
        if let Some(l) = &s.list {
            self.write(self.below(title, "Text_tmnltitleTM"), &l.title);
            self.fill_terminals(list, l);
        }
    }

    /// The entries of a place's menu.
    pub(crate) fn fill_place_menu(&mut self, menu: Option<NodeId>, rows: &[Row], cursor: Option<usize>) {
        let menu = self.below(menu, "institution_menu");
        let window = self.below(menu, "insmenu_window");
        let mut at = None;
        for i in 0..ENTRIES {
            let node = self.below(window, &row_name("insmenu_top", "insmenu_base", i));
            let row = rows.get(i);
            self.turn_on(node, row.is_some());
            if let Some(r) = row {
                self.write(self.below(node, "TextTM"), &colored(&r.text, r.color));
            }
            if cursor == Some(i) {
                at = node;
            }
        }
        self.place_cursor(self.below(menu, "insmenu_cursur"), at);
    }

    /// Turn on the wider form of each of these parts, for the languages that take it.
    pub(crate) fn widen(&mut self, root: Option<NodeId>, forms: Vec<(String, String)>) {
        let western = WESTERN.contains(&self.language());
        for (parent, usual) in forms {
            let parent = if parent.is_empty() { root } else { self.below(root, &parent) };
            let wide = self.below(parent, &format!("{usual}_oubei"));
            if wide.is_some() {
                self.turn_on(self.below(parent, &usual), !western);
                self.turn_on(wide, western);
            }
        }
    }

    /// The parts of a place's menu that have a wider form.
    pub(crate) fn menu_forms() -> Vec<(String, String)> {
        let mut forms = vec![("institutionUI/institution_menu".to_string(), "insmenu_fline01".to_string())];
        for i in 0..ENTRIES {
            let row = row_name("insmenu_top", "insmenu_base", i);
            let part = if i == 0 { "insmenu_top" } else { "insmenu_base02" };
            forms.push((format!("institutionUI/institution_menu/insmenu_window/{row}"), part.into()));
        }
        forms.push((
            "institutionUI/institution_menu/insmenu_window/insmenu_bottom".into(),
            "menu_filne".into(),
        ));
        forms
    }

    fn load_terminal(&mut self) -> Option<NodeId> {
        let known = self.assets.borrow_mut().prefab(BUNDLE, DIR, SCREEN).is_ok();
        let root = self.instantiate(BUNDLE, if known { DIR } else { FALLBACK_DIR }, SCREEN);
        if let Some(n) = root {
            // Behind the messages.
            self.ui.move_first(n);
        }
        let mut forms = Self::menu_forms();
        for (parent, part) in [
            ("menu_tmnl", "tmnlmenu_bline"),
            ("menu_tmnl/tmnlmenu_window/tmnlmenu_top", "tmnlmenu_top"),
            ("menu_tmnl/tmnlmenu_window/tmnlmenu_bottom", "tmnlmenu_bottom"),
        ] {
            forms.push((parent.into(), part.into()));
        }
        for i in 1..ROWS {
            forms.push((
                format!("menu_tmnl/tmnlmenu_window/tmnlmenu_base{:02}", i + 1),
                "tmnlmenu_base".into(),
            ));
        }
        self.widen(root, forms);
        root
    }

    fn fill_terminals(&mut self, list: Option<NodeId>, l: &ListScreen) {
        let window = self.below(list, "tmnlmenu_window");
        let mut at = None;
        for i in 0..ROWS {
            let node = self.below(window, &row_name("tmnlmenu_top", "tmnlmenu_base", i));
            self.turn_on(node, true);
            let text = l.rows.get(i).map(|r| colored(&r.text, r.color)).unwrap_or_default();
            self.write(self.below(node, "tmnl_text/TextTM"), &text);
            if l.cursor == i && !l.rows.is_empty() {
                at = node;
            }
        }
        // The cursor keeps its own place across.
        let cursor = self.below(list, "menu_cursur");
        self.turn_on(cursor, at.is_some());
        if let Some((c, r)) = cursor.zip(at) {
            let (x, [_, y, z]) = (self.ui.position(c)[0], self.ui.position(r));
            self.ui.set_position(c, [x, y, z]);
        }
        for (name, more) in [("tmnlscroll_yau", l.top > 0), ("tmnlscroll_yad", l.top + ROWS < l.len)] {
            let arrow = self.below(list, &format!("tmnlscroll/{name}"));
            self.turn_on(self.below(arrow, "scroll_yaon"), more);
            self.turn_on(self.below(arrow, "scroll_yaoff"), !more);
        }
    }
}
