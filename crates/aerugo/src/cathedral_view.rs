//! The cathedral's lists of demons, and what it adds to the status screen: whose stats are shown and the skills to
//! inherit.

use aerugo_sim::cathedral::FADED;
use aerugo_sim::facility::{List, Named, Records, Rows};
use aerugo_sim::fusion::Way;
use aerugo_sim::level_up::{Extras, Picker};
use aerugo_ui::{Color, NodeId, Sprite};

use crate::camp_view::{WESTERN, colored};
use crate::title_view::TitleScreens;

const ROWS: usize = 12;
const REGISTER_ROWS: usize = 12;
const READ_ROWS: usize = 9;
const SIGNS: [&str; 7] = [
    "comtable_oblique",
    "comtable_no",
    "comtable_ok",
    "comtable_rdown",
    "comtable_rup",
    "comtable_pwup",
    "comtable_majin",
];
/// The size of a race's letters in some languages.
const WESTERN_RACE: f32 = 30.0;
/// The colour of a row that is refused, and its numbers'.
const REFUSED: u8 = 2;
const GREY: Color = Color { r: 0.5, g: 0.5, b: 0.5, a: 1.0 };
const TABS: usize = 4;
const SKILL_ROWS: usize = 5;
const HELP_LINES: usize = 3;
/// The cursor of the skills hangs this far below their tops.
const SKILL_CURSOR: f32 = 54.0;

/// The sign of how a fusion goes (none: a demon with itself).
fn sign(way: Option<Way>) -> usize {
    match way {
        None => 0,
        Some(Way::Nothing) => 1,
        Some(Way::Lowered) => 3,
        Some(Way::Raised) => 4,
        Some(Way::Soul) => 5,
        Some(Way::Fiend) => 6,
        Some(_) => 2,
    }
}

impl TitleScreens {
    pub(crate) fn fill_cathedral(&mut self, digits: &[Sprite], root: Option<NodeId>, l: Option<&List>) {
        let chamber = l.and_then(|l| match &l.rows {
            Some(Rows::Fusion(c)) => Some((l, c)),
            _ => None,
        });
        let records = l.and_then(|l| match &l.rows {
            Some(Rows::Records(r)) => Some((l, r)),
            _ => None,
        });
        for (name, registering) in [("dlistsum", false), ("dlistrec", true)] {
            let node = self.below(root, name);
            let there = records.filter(|r| r.1.registering == registering);
            self.turn_on(node, there.is_some());
            if let Some((l, r)) = there {
                self.fill_records(digits, node, name, l, r);
            }
        }
        let menu = self.below(root, "combmenu");
        self.turn_on(menu, chamber.is_some());
        self.turn_on(self.below(root, "combgcolor"), chamber.is_some() || records.is_some());
        let Some((l, c)) = chamber else { return };
        let hero = self.below(menu, "comname");
        self.turn_on(hero, c.legend.is_none());
        self.write(self.below(hero, "Text_nameTM"), &colored(&c.hero.0, 1));
        self.counter(digits, self.below(hero, "lv_num"), c.hero.1.into());
        for (i, name) in ["comdname01", "comdname02"].into_iter().enumerate() {
            let node = self.below(menu, name);
            let demon = c.picked[i].as_ref().filter(|_| c.legend.is_none());
            self.turn_on(node, demon.is_some());
            if let Some(d) = demon {
                self.fill_named(digits, node, ["Tex_raceTM", "Text_nameTM", "lvnum"], d);
                let alpha =
                    if c.picked[1].is_some() { 1.0 } else { (FADED - c.fading) as f32 / FADED as f32 };
                if let Some(g) = node.and_then(|n| self.ui.node_mut(n).canvas_group.as_mut()) {
                    g.alpha = alpha;
                }
            }
        }
        let guide = self.below(menu, "comguide");
        self.turn_on(guide, c.legend.is_some());
        for (i, t) in c.legend.iter().flatten().enumerate() {
            self.write(self.below(guide, &format!("Text_comicon{:02}TM", i + 1)), t);
        }
        let table = if c.results { "comtable02" } else { "comtable01" };
        self.turn_on(self.below(menu, "comtable01"), !c.results);
        self.turn_on(self.below(menu, "comtable02"), c.results);
        let list = self.below(menu, table);
        let row = |v: &Self, i: usize| v.below(list, &format!("comtable_row/{table}_row{:02}", i + 1));
        for i in 0..ROWS {
            let node = row(self, i);
            self.turn_on(node, i < c.rows.len());
            let Some(r) = c.rows.get(i) else { continue };
            if c.results {
                self.fill_named(digits, node, ["Text_race01TM", "Text_name01TM", "lvnum01"], &r.unit);
                self.fill_sign(self.below(node, "comtable_icon"), r.ways.first().copied());
                for name in ["Text_race02TM", "Text_name02TM", "lvnum02", "comtable_ya"] {
                    self.turn_on(self.below(node, name), r.result.is_some());
                }
                if let Some(d) = &r.result {
                    self.fill_named(digits, node, ["Text_race02TM", "Text_name02TM", "lvnum02"], d);
                }
            } else {
                self.fill_named(digits, node, ["Text_raceTM", "Text_nameTM", "lvnum"], &r.unit);
                for k in 0..ROWS {
                    let icon = self.below(node, &format!("comtable_icon{:02}", k + 1));
                    self.fill_sign(icon, r.ways.get(k).copied());
                }
            }
        }
        let chosen = row(self, l.row).filter(|_| l.cursor);
        self.cursor_beside(self.below(menu, "menu_cursur"), chosen, 0.0);
    }

    /// Put a cursor at a row's height, or some way below its top.
    fn cursor_beside(&mut self, cursor: Option<NodeId>, row: Option<NodeId>, below: f32) {
        self.turn_on(cursor, row.is_some());
        if let Some((c, r)) = cursor.zip(row) {
            let (mut at, to) = (self.ui.position(c), self.ui.position(r));
            at[1] = to[1] - below;
            self.ui.set_position(c, at);
        }
    }

    /// The compendium's list `name`: the units to register, or the registered demons.
    fn fill_records(&mut self, digits: &[Sprite], list: Option<NodeId>, name: &str, l: &List, r: &Records) {
        let window = if r.registering { REGISTER_ROWS } else { READ_ROWS };
        let row = |v: &Self, i: usize| v.below(list, &format!("dlistsum_row/{name}_row{:02}", i + 1));
        for i in 0..window {
            let node = row(self, i);
            self.turn_on(node, i < r.rows.len());
            if i > 0 && !r.registering {
                let rule = self.below(list, &format!("{name}_rule/{name}_rule{i:02}"));
                self.turn_on(rule, r.rows.get(i).is_some_and(|b| b.begins));
            }
            let Some(b) = r.rows.get(i) else { continue };
            self.fill_named(digits, node, ["Text_raceTM", "Text_nameTM", "lvnum"], &b.unit);
            if r.registering {
                self.counter(digits, self.below(node, "hpnum"), b.most[0].into());
                self.counter(digits, self.below(node, "mpnum"), b.most[1].into());
            } else {
                self.counter(digits, self.below(node, "moneynum"), b.price.into());
                self.turn_on(self.below(node, "hatena"), false);
                self.turn_on(self.below(node, "dlisttex_summakka00"), false);
            }
        }
        let chosen = row(self, l.row).filter(|_| l.cursor);
        self.cursor_beside(self.below(list, "menu_cursur"), chosen, 0.0);
        for (part, more) in [("yau", l.more[0]), ("yad", l.more[1])] {
            for kind in ["cfgscroll", "scroll"] {
                let arrow = self.below(list, &format!("{name}scroll/{kind}_{part}"));
                if let Some(n) = arrow {
                    self.ui.set_animator_enabled(n, false);
                }
                self.turn_on(self.below(arrow, "scroll_yaon"), more);
                self.turn_on(self.below(arrow, "scroll_yaoff"), !more);
            }
        }
        if r.registering {
            return;
        }
        self.turn_on(self.below(list, &format!("{name}_rule/{name}_rule{READ_ROWS:02}")), false);
        self.counter(digits, self.below(list, "dlistsum_ratio/num_dlistratio"), r.ratio.into());
        for (i, sort) in r.sorts.iter().enumerate() {
            let node = self.below(list, &format!("dlistsumlr_base/dlistsort{:02}", i + 1));
            for part in ["Text_sortTM", "Text_sortTM/Text_sortgTM"] {
                self.write(self.below(node, part), sort);
            }
            self.animate(node, "dlistsort", ((i == 1) == r.by_level).into());
        }
    }

    /// A demon's race, name and level.
    fn fill_named(&mut self, digits: &[Sprite], node: Option<NodeId>, names: [&str; 3], d: &Named) {
        let western = WESTERN.contains(&self.language());
        let [race, name, level] = names.map(|n| self.below(node, n));
        self.write(race, &colored(&d.race, d.color));
        if let Some(n) = race.filter(|_| western) {
            self.ui.set_text_size(n, WESTERN_RACE);
        }
        self.write(name, &colored(&d.name, d.color));
        self.counter(digits, level, d.level.into());
        for slot in self.ui.links_of(level, "CounterCtr", "image") {
            self.ui.set_image_color(slot, if d.color == REFUSED { GREY } else { Color::WHITE });
        }
    }

    /// A sign (none: nobody is there to ask about).
    fn fill_sign(&mut self, node: Option<NodeId>, way: Option<Option<Way>>) {
        self.turn_on(node, way.is_some());
        if let Some((w, n)) = way.zip(node) {
            self.ui.set_animator_enabled(n, false);
            for (i, name) in SIGNS.into_iter().enumerate() {
                self.turn_on(self.below(node, name), i == sign(w));
            }
        }
    }

    pub(crate) fn fill_extras(&mut self, digits: &[Sprite], root: Option<NodeId>, e: &Extras) {
        let tabs = self.below(root, "comstatus_parts");
        self.turn_on(tabs, !e.tabs.is_empty() && e.title.is_none());
        for name in ["commoney", "comveiw", "comnote"] {
            self.turn_on(self.below(tabs, name), false);
        }
        for name in ["comlr_iconl", "comlr_iconr"] {
            self.turn_on(self.below(tabs, &format!("commode/{name}")), e.tabs.len() > 1);
        }
        for i in 0..TABS {
            let node = self.below(tabs, &format!("commode/commode_menu/commode{:02}", i + 1));
            self.turn_on(node, i < e.tabs.len());
            if let Some(t) = e.tabs.get(i) {
                self.animate(node, "commode01", (i == e.tab).into());
                for part in ["stretch_off/TextTM", "stretch_on/TextTM", "stretch_on/TextTM/Text_gTM"] {
                    self.write(self.below(node, part), t);
                }
            }
        }
        let asked = self.below(root, "skill_select_parts");
        self.turn_on(asked, e.title.is_some());
        if let Some(t) = &e.title {
            self.write(self.below(asked, "commode/TextTM"), t);
        }
        let list = self.below(root, "skill_select");
        self.turn_on(list, e.picker.is_some());
        if let Some(p) = &e.picker {
            self.fill_picker(digits, self.below(list, "menu_skill"), p);
        }
    }

    fn fill_picker(&mut self, digits: &[Sprite], list: Option<NodeId>, p: &Picker) {
        let row = |v: &Self, i: usize| {
            let name = if i == 0 { "menuskill_top".into() } else { format!("menuskill_base{:02}", i + 1) };
            v.below(list, &format!("menu_skill_window/{name}"))
        };
        for i in 0..SKILL_ROWS {
            let node = row(self, i);
            let r = p.rows.get(i);
            self.write(self.below(node, "TextTM"), &r.map_or(String::new(), |r| colored(&r.0, r.1)));
            let cost = r.and_then(|r| r.2);
            let part = self.below(node, "num_skill");
            self.turn_on(part, cost.is_some());
            if let Some((life, n)) = cost {
                self.turn_on(self.below(part, "menuitem_hp"), life);
                self.turn_on(self.below(part, "menuitem_mp"), !life);
                self.turn_on(self.below(part, "num_nouse"), false);
                self.counter(digits, self.below(part, "num"), n.into());
            }
        }
        for (name, more) in [("menu_ya_up", p.more[0]), ("menu_ya_down", p.more[1])] {
            let arrow = self.below(list, name);
            self.turn_on(self.below(arrow, "menu_ya00"), !more);
            self.turn_on(self.below(arrow, "menu_ya01"), more);
        }
        let chosen = p.row.and_then(|i| row(self, i));
        self.cursor_beside(self.below(list, "menu_cursur"), chosen, SKILL_CURSOR);
        for i in 0..HELP_LINES {
            let line = self.below(list, &format!("menu_note/Text{:02}TM", i + 1));
            self.write(line, p.help.get(i).map_or("", String::as_str));
        }
    }
}
