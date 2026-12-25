//! The screens of the healing fountains and the shops.

use aerugo_sim::battle_panel::Gauge;
use aerugo_sim::facility::{Gem, Goods, List, Offer, Patient, PlaceKind, PlaceScreen, Rows};
use aerugo_ui::{Color, NodeId, Sprite};

use crate::battle_view::DIGITS;
use crate::camp_view::{WESTERN, colored};
use crate::title_view::TitleScreens;

const DIR: &str = "dds3data/UI";
/// The bundle and the name of each screen, and what the names of its parts begin with. They use files of the common
/// bundle.
const FOUNTAIN: (&str, &str, &str) = ("e801+common", "recovUI", "rcv");
const SHOP: (&str, &str, &str) = ("e802+common", "shopUI", "shop");
const TRADE: (&str, &str, &str) = ("e803+common", "ragUI", "rag");
const CATHEDRAL: (&str, &str, &str) = ("e800+common", "combUI", "com");
/// Rows of the lists, and of the gems' one.
const ROWS: usize = 9;
const OFFERS: usize = 10;
const GEMS: usize = 3;
const HELP_LINES: usize = 3;
/// The digits of what is held already.
const HELD_DIGITS: &str = "Assets/AssetBundle/AssetData/dds3data/UI/tex/institutionUI_font01_ja.png";
const HELD_LOOK: &str = "num_ins_s";
const GEM_LOOK: &str = "num_ins_j";
const GEM_COLOR: u8 = 0x12;
/// The digits of a level above its kind's.
const RAISED_LOOK: &str = "num_y";
/// The size of the help's letters in some languages.
const WESTERN_HELP: f32 = 30.0;
const GREY: Color = Color { r: 0.5, g: 0.5, b: 0.5, a: 1.0 };
/// The colour of a row that is refused.
const REFUSED: u8 = 2;
/// How the signs of a status name what is healed: closed mouth, death, palsy, poison.
const NAMED: [(i32, i32); 4] = [(3, 1), (5, 3), (8, 4), (10, 5)];

#[derive(Debug)]
pub struct PlaceNodes {
    root: Option<NodeId>,
    kind: PlaceKind,
    digits: Vec<Sprite>,
    held_digits: Vec<Sprite>,
}

fn files(kind: PlaceKind) -> (&'static str, &'static str, &'static str) {
    match kind {
        PlaceKind::Fountain => FOUNTAIN,
        PlaceKind::Shop => SHOP,
        PlaceKind::Trade => TRADE,
        PlaceKind::Cathedral => CATHEDRAL,
    }
}

impl TitleScreens {
    pub(crate) fn draw_place(&mut self, screen: Option<&PlaceScreen>) {
        let nodes = self.place.take();
        let Some(s) = screen else {
            if let Some(n) = nodes.and_then(|n| n.root) {
                self.ui.destroy(n);
            }
            return;
        };
        let nodes = nodes.unwrap_or_else(|| self.load_place(s.kind));
        self.fill_place(&nodes, s);
        self.place = Some(nodes);
    }

    fn load_place(&mut self, kind: PlaceKind) -> PlaceNodes {
        let (bundle, name, part) = files(kind);
        let western = WESTERN.contains(&self.language());
        let name =
            if kind == PlaceKind::Cathedral && western { format!("{name}_oubei") } else { name.into() };
        let root = self.instantiate(bundle, DIR, &name);
        if let Some(n) = root {
            // Behind the messages.
            self.ui.move_first(n);
        }
        let mut forms = Self::menu_forms();
        if kind != PlaceKind::Shop {
            forms.push((format!("{part}title"), format!("{part}title_base")));
        }
        self.widen(root, forms);
        let [digits, held_digits] = [DIGITS, HELD_DIGITS].map(|t| self.load_digits(t));
        PlaceNodes { root, kind, digits, held_digits }
    }

    fn fill_place(&mut self, nodes: &PlaceNodes, s: &PlaceScreen) {
        let (root, (_, _, part)) = (nodes.root, files(nodes.kind));
        let node = |v: &Self, name: &str| v.below(root, &format!("{part}{name}"));
        self.counter(&nodes.digits, self.below(node(self, "money"), "num_money"), s.macca.into());
        let fee = node(self, "fee");
        self.counter(&nodes.digits, self.below(fee, "insfee/num_money"), s.fee.into());
        self.animate(fee, "insfee", s.fee_shown.into());

        let menu = self.below(root, "institutionUI");
        self.turn_on(menu, s.entries.is_some());
        if let Some((rows, cursor)) = &s.entries {
            self.fill_place_menu(menu, rows, *cursor);
        }
        let title = node(self, "title");
        self.turn_on(title, s.list.is_some());
        if let Some(l) = &s.list {
            self.write(self.below(title, &format!("Text_{part}titleTM")), &l.title);
        }
        let rows = s.list.as_ref().and_then(|l| Some((l, l.rows.as_ref()?)));
        if nodes.kind == PlaceKind::Cathedral {
            let money = self.below(root, "dlistsum/dlistmoney_base/num_money");
            self.counter(&nodes.digits, money, s.macca.into());
            return self.fill_cathedral(&nodes.digits, root, s.list.as_ref());
        }
        let list = if nodes.kind == PlaceKind::Trade { "itemlist" } else { "list" };
        for name in [list, "bgcolor", "base", "jewel"] {
            self.turn_on(node(self, name), rows.is_some());
        }
        let help = rows.is_some_and(|r| !matches!(r.1, Rows::Offers { help: None, .. }));
        self.turn_on(node(self, "help"), help);
        if let Some((l, rows)) = rows {
            self.fill_place_list(nodes, node(self, list), part, l, rows);
        }
    }

    fn fill_place_list(
        &mut self,
        nodes: &PlaceNodes,
        list: Option<NodeId>,
        part: &str,
        l: &List,
        rows: &Rows,
    ) {
        for (name, more) in [("yau", l.more[0]), ("yad", l.more[1])] {
            let arrow = self.below(list, &format!("{part}scroll/{part}scroll_{name}"));
            self.animate(arrow, "scrollya", more.into());
        }
        let rows_of = if nodes.kind == PlaceKind::Trade { "ragitem" } else { part };
        let row = |v: &Self, i: usize| v.below(list, &format!("{rows_of}_row/{rows_of}_row{:02}", i + 1));
        let chosen = row(self, l.row).filter(|_| l.cursor);
        self.place_cursor(self.below(list, "menu_cursur"), chosen);
        match rows {
            Rows::Fusion(_) | Rows::Records(_) => {}
            Rows::Patients(p) => {
                for i in 0..ROWS {
                    let node = row(self, i);
                    self.turn_on(node, i < p.len());
                    if let Some(p) = p.get(i) {
                        self.fill_patient(nodes, node, p);
                    }
                }
            }
            Rows::Offers { rows, help, gems } => {
                let demons = help.is_none();
                self.turn_on(self.below(list, "ragsumindex_base"), demons);
                self.turn_on(self.below(list, "ragitemindex_base"), !demons);
                for i in 0..OFFERS {
                    let node = row(self, i);
                    self.turn_on(node, i < rows.len());
                    if let Some(o) = rows.get(i) {
                        self.fill_offer(nodes, node, o);
                    }
                }
                if let Some((lines, held)) = help {
                    let node = self.below(nodes.root, "raghelp");
                    self.fill_help_lines(node, lines);
                    self.counter(&nodes.digits, self.below(node, "num_possess"), (*held).into());
                }
                self.fill_gems(nodes, gems);
            }
            Rows::Goods { rows, selling, help, held, count } => {
                for (name, on) in [("buy", !selling), ("sell", *selling)] {
                    self.turn_on(self.below(list, &format!("shopindex_base/shopindextex_{name}")), on);
                }
                for i in 0..ROWS {
                    let node = row(self, i);
                    self.turn_on(node, i < rows.len());
                    if let Some(g) = rows.get(i) {
                        self.fill_goods(nodes, node, g, count.filter(|_| i == l.row));
                    }
                }
                self.fill_help(nodes, help, *held);
            }
        }
    }

    fn fill_patient(&mut self, nodes: &PlaceNodes, node: Option<NodeId>, p: &Patient) {
        self.write(self.below(node, "Text_nameTM"), &colored(&p.name, p.color));
        for (kind, g, most) in [("hp", p.life, p.most[0]), ("mp", p.magic, p.most[1])] {
            let bar = self.below(node, &format!("rcv{kind}bar"));
            let Gauge { now, full, .. } = g;
            self.counter(&nodes.digits, self.below(bar, &format!("rcv{kind}num_current")), now.into());
            self.counter(&nodes.digits, self.below(bar, &format!("rcv{kind}num_full")), most.into());
            for part in ["color", "grey"] {
                if let Some(n) = self.below(bar, &format!("rcv{kind}bar_{part}"))
                    && let Some(i) = self.ui.node_mut(n).image.as_mut()
                {
                    i.fill_amount = full;
                }
            }
        }
        let bar = self.below(node, "rcvmpbar");
        self.turn_on(self.below(bar, "rcvmpbar_color"), !p.fallen);
        self.turn_on(self.below(bar, "rcvmpbar_grey"), p.fallen);
        self.animate(self.below(node, "steff"), "steff", p.sign);
        let named = NAMED.iter().find(|n| n.0 == p.sign).map_or(0, |n| n.1);
        self.animate(self.below(node, "rcvstatus"), "rcvstatus", named);
    }

    fn fill_goods(
        &mut self,
        nodes: &PlaceNodes,
        node: Option<NodeId>,
        g: &Goods,
        count: Option<(i32, [bool; 2])>,
    ) {
        self.write(self.below(node, "Text_nameTM"), &colored(&g.name, g.color));
        let price = self.below(node, "moneynum");
        self.turn_on(price, g.price.is_some());
        self.counter(&nodes.digits, price, g.price.unwrap_or(0).into());
        let color = if g.color == REFUSED { GREY } else { Color::WHITE };
        for i in 1..=8 {
            if let Some(n) = self.below(price, &format!("num_lv{i:02}")) {
                self.ui.set_image_color(n, color);
            }
        }
        for (name, on) in [("00", g.price.is_none()), ("01", g.price.is_some())] {
            self.turn_on(self.below(node, &format!("shoptex_makka/shoptex_makka{name}")), on);
        }
        for name in ["shopitemtex_x", "shop_numud", "num_item"] {
            self.turn_on(self.below(node, name), count.is_some());
        }
        if let Some((n, [more, fewer])) = count {
            self.counter(&nodes.digits, self.below(node, "num_item"), n.into());
            for (name, on) in [("c", true), ("u", more), ("d", fewer)] {
                self.turn_on(self.below(node, &format!("shop_numud/shop_numud_{name}")), on);
            }
        }
    }

    fn fill_offer(&mut self, nodes: &PlaceNodes, node: Option<NodeId>, o: &Offer) {
        self.write(self.below(node, "Text_nameTM"), &colored(&o.name, o.color));
        let level = self.below(node, "lvnum");
        self.turn_on(level, o.level.is_some());
        let Some((n, raised)) = o.level else { return };
        let refused = o.color == REFUSED;
        let look = if raised && !refused { RAISED_LOOK } else { "num_c" };
        self.counter_in(&nodes.digits, look, level, n.into());
        for slot in self.ui.links_of(level, "CounterCtr", "image") {
            self.ui.set_image_color(slot, if refused { GREY } else { Color::WHITE });
        }
    }

    fn fill_gems(&mut self, nodes: &PlaceNodes, gems: &[Gem]) {
        for i in 0..GEMS {
            let node = self.below(nodes.root, &format!("ragjewel/ragjewel_row{:02}", i + 1));
            self.turn_on(node, i < gems.len());
            let Some(g) = gems.get(i) else { continue };
            self.write(self.below(node, "Text_nameTM"), &colored(&g.name, GEM_COLOR));
            for (name, n) in [("num_jewel", g.takes), ("num_possess", g.held)] {
                self.counter_in(&nodes.held_digits, GEM_LOOK, self.below(node, name), n.into());
            }
        }
    }

    fn fill_help(&mut self, nodes: &PlaceNodes, lines: &[String], held: Option<i32>) {
        let help = self.below(nodes.root, "shophelp");
        self.fill_help_lines(help, lines);
        let number = self.below(help, "num_posses");
        self.turn_on(number, held.is_some());
        if let Some(n) = held {
            self.counter_in(&nodes.held_digits, HELD_LOOK, number, n.into());
        }
    }

    fn fill_help_lines(&mut self, help: Option<NodeId>, lines: &[String]) {
        let western = WESTERN.contains(&self.language());
        for i in 0..HELP_LINES {
            let line = self.below(help, &format!("Text{:02}TM", i + 1));
            self.write(line, lines.get(i).map_or("", String::as_str));
            if let Some(n) = line.filter(|_| western) {
                self.ui.set_text_size(n, WESTERN_HELP);
            }
        }
    }
}
