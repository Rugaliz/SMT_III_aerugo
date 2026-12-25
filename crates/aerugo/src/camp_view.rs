//! The camp menu's screen: its entries, the lists of items and skills with their help, the macca, and the party's and
//! the stock's panels.

use aerugo_sim::battle_panel::Gauge;
use aerugo_sim::camp::{CampScreen, ListScreen, Number, Row, Shown, UnitRow};
use aerugo_ui::{NodeId, Sprite};

use crate::battle_view::DIGITS;
use crate::title_view::TitleScreens;

const BUNDLE: &str = "common";
const DIR: &str = "dds3data/UI/campUI";
const FALLBACK_DIR: &str = "dds3data/UI";
const SCREEN: &str = "campUI";
/// Languages laid out with wider windows.
pub(crate) const WESTERN: std::ops::RangeInclusive<usize> = 1..=5;
const ROWS: usize = 8;
const HELP_LINES: usize = 3;
/// Rows of the party's panel and of the stock's.
const OUT: usize = 4;
const STOCK: usize = 12;

#[derive(Debug)]
pub struct CampNodes {
    root: Option<NodeId>,
    pub(crate) background: Option<NodeId>,
    pub(crate) digits: Vec<Sprite>,
    /// The magatama's screen, while it is open.
    pub(crate) magatama: Option<NodeId>,
}

pub(crate) fn row_name(first: &str, rest: &str, i: usize) -> String {
    if i == 0 { first.to_string() } else { format!("{rest}{:02}", i + 1) }
}

pub(crate) fn colored(text: &str, color: u8) -> String {
    format!("<material=\"TMC{color:02}\">{text}")
}

impl TitleScreens {
    pub(crate) fn draw_camp(&mut self, shown: Option<Shown>) {
        let Some(shown) = shown else {
            self.draw_level_up(None);
            let nodes = self.camp.take();
            for n in nodes.into_iter().flat_map(|n| [n.root, n.background, n.magatama]).flatten() {
                self.ui.destroy(n);
            }
            return;
        };
        let mut nodes = self.camp.take().unwrap_or_else(|| self.load_camp());
        let menu = matches!(shown, Shown::Menu(_));
        let magatama = matches!(shown, Shown::Magatama(_));
        self.turn_on(nodes.root, menu);
        self.turn_on(self.below(nodes.background, "camp_bg"), menu || magatama);
        self.turn_on(nodes.magatama, magatama);
        if menu && let Some(n) = nodes.magatama.take() {
            self.ui.destroy(n);
        }
        match shown {
            Shown::Menu(s) => {
                self.draw_level_up(None);
                self.fill_camp(&nodes, s);
            }
            Shown::Status(s) => self.draw_level_up(Some(s)),
            Shown::Magatama(s) => {
                self.draw_level_up(None);
                self.draw_magatama(&mut nodes, s);
            }
            Shown::Nothing => self.draw_level_up(None),
        }
        self.camp = Some(nodes);
    }

    fn load_camp(&mut self) -> CampNodes {
        let known = self.assets.borrow_mut().prefab(BUNDLE, DIR, SCREEN).is_ok();
        let root = self.instantiate(BUNDLE, if known { DIR } else { FALLBACK_DIR }, SCREEN);
        let background = self.instantiate_scene(&crate::config_view::BACKGROUND);
        // Behind the messages, the background last of all.
        for n in [root, background].into_iter().flatten() {
            self.ui.move_first(n);
        }
        let western = WESTERN.contains(&self.language());
        // Each part that has a wider form for some languages.
        let mut forms = vec![
            ("title_window", "title_window", "title_window_oubei"),
            ("menu", "menu_fline01", "menu_fline01_oubei"),
            ("menu/menu_window/menu_top", "menu_top", "menu_top_oubei"),
            ("menu/menu_window/menu_bottom", "menu_filne", "menu_filne_oubei"),
            ("menu_itemskill", "menu_fline01", "menu_fline01_oubei"),
            ("menu_itemskill/menu_item_window/menuitem_bottom", "menu_filne", "menu_filne_oubei"),
        ]
        .into_iter()
        .map(|(a, b, c)| (a.to_string(), b, c))
        .collect::<Vec<_>>();
        for i in 0..ROWS {
            if i > 0 {
                forms.push((
                    format!("menu/menu_window/menu_base{:02}", i + 1),
                    "menu_base",
                    "menu_base_oubei",
                ));
            }
            let row = row_name("menuitem_top", "menuitem_base", i);
            forms.push((
                format!("menu_itemskill/menu_item_window/{row}"),
                "menu_window",
                "menu_window_oubei",
            ));
        }
        for (parent, usual, wide) in forms {
            let parent = self.below(root, &parent);
            if self.below(parent, wide).is_some() {
                self.turn_on(self.below(parent, usual), !western);
                self.turn_on(self.below(parent, wide), western);
            }
        }
        CampNodes { root, background, digits: self.load_digits(DIGITS), magatama: None }
    }

    fn fill_camp(&mut self, nodes: &CampNodes, s: &CampScreen) {
        let root = nodes.root;
        let western = WESTERN.contains(&self.language());
        let title = if western {
            "title_window/title_window_oubei/TextTM"
        } else {
            "title_window/title_window/TextTM"
        };
        self.write(self.below(root, title), &colored(&s.title, 0));

        let menu = self.below(root, "menu");
        self.turn_on(menu, s.list.is_none());
        let list = self.below(root, "menu_itemskill");
        self.turn_on(list, s.list.is_some());
        match &s.list {
            None => self.fill_entries(menu, &s.entries, s.cursor),
            Some(l) => self.fill_list(nodes, list, l, s.cursor),
        }
        self.counter(&nodes.digits, self.below(root, "money"), s.macca.into());

        let party = self.below(root, "party");
        for (kind, rows, places, first) in [("party", &s.out, OUT, 0), ("stock", &s.stock, STOCK, OUT)] {
            for i in 0..places {
                let node = self.below(party, &format!("party_status/{kind}_status{:02}", i + 1));
                let cursor = self.below(party, &format!("party_cursur/party_cursur{:02}", first + i + 1));
                let row = rows.get(i);
                self.turn_on(node, row.is_some());
                self.turn_on(cursor, row.is_some_and(|r| r.chosen));
                if let Some((c, n)) = cursor.zip(node) {
                    let at = self.ui.local_position(n);
                    self.ui.set_local_position(c, at);
                }
                if let Some(r) = row {
                    self.fill_unit(nodes, node, r);
                }
            }
        }
    }

    fn fill_entries(&mut self, menu: Option<NodeId>, entries: &[Row], cursor: Option<usize>) {
        let window = self.below(menu, "menu_window");
        let mut at = None;
        for i in 0..ROWS {
            let node = self.below(window, &row_name("menu_top", "menu_base", i));
            let row = entries.get(i);
            self.turn_on(node, row.is_some());
            if let Some(r) = row {
                self.write(self.below(node, "TextTM"), &colored(&r.text, r.color));
            }
            if cursor == Some(i) {
                at = node;
            }
        }
        self.place_cursor(self.below(menu, "menu_cursur"), at);
    }

    /// Put a cursor on a row, or away.
    pub(crate) fn place_cursor(&mut self, cursor: Option<NodeId>, row: Option<NodeId>) {
        self.turn_on(cursor, row.is_some());
        if let Some((c, r)) = cursor.zip(row) {
            let at = self.ui.position(r);
            self.ui.set_position(c, at);
        }
    }

    fn fill_list(&mut self, nodes: &CampNodes, list: Option<NodeId>, l: &ListScreen, cursor: Option<usize>) {
        let window = self.below(list, "menu_item_window");
        let mut at = None;
        for i in 0..ROWS {
            let node = self.below(window, &row_name("menuitem_top", "menuitem_base", i));
            self.turn_on(node, true);
            let row = l.rows.get(i);
            let text = row.map(|r| colored(&r.text, r.color)).unwrap_or_default();
            self.write(self.below(node, "TextTM"), &text);
            let number = row.and_then(|r| r.number);
            for (name, cost) in [("num_item", false), ("num_skill", true)] {
                let part = self.below(node, name);
                let shown = number.filter(|n| cost == (n.1 != Number::Count));
                self.turn_on(part, shown.is_some());
                if let Some((n, kind)) = shown {
                    let num = self.below(part, "num");
                    self.turn_on(num, kind != Number::ByItself);
                    self.counter(&nodes.digits, num, n.into());
                    self.turn_on(self.below(part, "menuitem_hp"), kind == Number::Life);
                    self.turn_on(self.below(part, "menuitem_mp"), kind == Number::Magic);
                    self.turn_on(self.below(part, "num_nouse"), kind == Number::ByItself);
                }
            }
            if cursor == Some(i) {
                at = node;
            }
        }
        self.place_cursor(self.below(list, "menu_cursur"), at);
        self.turn_on(self.below(list, "menu_noitem"), l.rows.is_empty());
        for (name, more) in ["menu_ya_up", "menu_ya_down"].into_iter().zip(l.more) {
            self.turn_on(self.below(list, name), more);
        }
        for i in 0..HELP_LINES {
            let line = l.help.get(i).filter(|t| !t.is_empty()).map(|t| colored(t, 0)).unwrap_or_default();
            self.write(self.below(list, &format!("menu_note/Text{:02}TM", i + 1)), &line);
        }
    }

    fn fill_unit(&mut self, nodes: &CampNodes, node: Option<NodeId>, r: &UnitRow) {
        self.write(self.below(node, "Text_nameTM"), &colored(&r.name, r.color));
        let out = r.out.as_ref().map(|t| colored(t, 2)).unwrap_or_default();
        self.write(self.below(node, "Tex_summonedTM"), &out);
        for name in ["barhp", "barmp", "num_lv"] {
            self.turn_on(self.below(node, name), r.out.is_none());
        }
        self.animate(self.below(node, "steff"), "steff", r.sign);
        if r.out.is_some() {
            return;
        }
        self.camp_gauge(nodes, node, "hp", r.life);
        self.camp_gauge(nodes, node, "mp", r.magic);
        self.turn_on(self.below(node, "barmp/barmp_grey"), r.fallen && r.magic.now != 0);
        self.counter(&nodes.digits, self.below(node, "num_lv"), r.level.min(99).into());
    }

    fn camp_gauge(&mut self, nodes: &CampNodes, node: Option<NodeId>, kind: &str, g: Gauge) {
        let bar = self.below(node, &format!("bar{kind}"));
        self.counter(&nodes.digits, bar, g.now.into());
        for part in ["color", "grey"] {
            if let Some(n) = self.below(bar, &format!("bar{kind}_{part}"))
                && let Some(i) = self.ui.node_mut(n).image.as_mut()
            {
                i.fill_amount = g.full;
            }
        }
    }
}
