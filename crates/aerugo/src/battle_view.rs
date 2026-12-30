//! The battle's interface: the command menu, the party's panel, the press-turn icons and the target cursors, made of
//! the game's own screens.

use aerugo_sim::battle_panel::{
    Analysis, BattleScreen, BattleView, Cost, Gauge, HitMark, Icons, Look, Member, MenuScreen, ROWS,
    ResultsScreen, SIGNS, StockRow,
};
use aerugo_ui::localize::LANGUAGE_TAGS;
use aerugo_ui::tex_switch::language_texture;
use aerugo_ui::{Color, NodeId, Sprite, load_sprites};

use crate::title_view::TitleScreens;

const BUNDLE: &str = "common";
const DIR: &str = "dds3data/UI/battleUI";
const MENU: &str = "bmenuset";
const PARTY: &str = "bparty";
const TURNS: &str = "bturnset";
const CURSOR: &str = "bcursur_chara";
const BANNER: &str = "bannounce";
const HIT: &str = "bhit_ef";
const RESULTS_DIR: &str = "dds3data/UI";
const RESULTS: &str = "resultUI";
/// The results screen's rows and items.
const RESULT_ROWS: usize = 4;
const RESULT_ITEMS: usize = 3;
/// The texture of the damage digits, and the digits' nodes from the units on.
const HIT_DIGITS: &str = "Assets/AssetBundle/AssetData/dds3data/UI/tex/bui01_ja.png";
const WORDS: [&str; 5] = ["talk", "weakpoint", "critical", "miss", "block"];
pub(crate) const DIGITS: &str = "Assets/AssetBundle/AssetData/dds3data/UI/tex/commonUI_num01_ja.png";
/// The digits' colours: white, yellow, red.
const DIGIT_COLORS: [char; 3] = ['c', 'y', 'r'];
/// Tabs, titles and dots of the menu; its cursor's height over the first row, and the rows' gap.
const TABS: usize = 5;
const TITLES: usize = 6;
const CURSOR_TOP: f32 = -66.0;
const ROW_GAP: f32 = 50.0;
/// The summon tab's rows, their gap, and the second half of its cursor under the first.
const STOCK_ROWS: usize = 3;
const STOCK_GAP: f32 = 100.0;
const STOCK_HALF: f32 = 48.0;
/// How bright a refused skill's cost is.
const REFUSED_COST: f32 = 0.5;
const MEMBERS: usize = 4;

/// Icons at most; the ticks icons wait when the side changes, and how long they take to come and to go.
const ICONS: usize = 8;
const SIDE_WAIT: u32 = 12;
const COMING_TICKS: i32 = 13;
const GOING_TICKS: u32 = 10;
/// The icons' animation: there, blinking, used up, lost; the banners': there, going.
const PARAM_ICON: &str = "bpressturn";
const ICON_THERE: i32 = 1;
const ICON_BLINKS: i32 = 2;
const ICON_USED: i32 = 3;
const ICON_LOST: i32 = 4;
/// The party's macca beside a talk.
const MACCA: &str = "bmoney";
/// Analyze's panel, and its window's animation (a number: 1 comes in).
const ANALYSIS: &str = "banalyze";
const ANALYSIS_WINDOW: &str = "banalyze_window";
const BLINKING: &str = "bpressturn_charge";
const PARAM_BANNER: &str = "bturn";
const BANNER_THERE: i32 = 1;
const BANNER_GOES: i32 = 2;

/// The screens while a battle shows them.
#[derive(Debug)]
pub struct BattleNodes {
    menu: Option<NodeId>,
    party: Option<NodeId>,
    turns: Option<NodeId>,
    cursors: Vec<(usize, NodeId)>,
    banner: Option<NodeId>,
    /// The numbers' and words' nodes, by place and copy.
    hits: Vec<((usize, usize), NodeId)>,
    hit_digits: Vec<Sprite>,
    digits: Vec<Sprite>,
    gauge: IconGauge,
}

/// The results screen's nodes.
#[derive(Debug)]
pub struct ResultsNodes {
    root: Option<NodeId>,
    digits: Vec<Sprite>,
}

/// How the icons shown follow the side's.
#[derive(Clone, Copy, Debug, Default)]
struct IconGauge {
    started: bool,
    /// The side shown, and the side whose turn it was last tick.
    enemy: bool,
    last: bool,
    /// The icons counted so far and those aimed for (all, full).
    shown: i32,
    goal: (i32, i32),
    frame: u32,
    wait: u32,
    /// The icon looked at this tick, and whether icons may come.
    at: usize,
    coming: bool,
    blinking: i32,
}

fn icon_set(enemy: bool) -> (&'static str, &'static str, &'static str) {
    if enemy {
        ("bturn_enemy", "bpturn_en", "bpturn_en0")
    } else {
        ("bturn_player", "bpturn_pl", "bpturn_pl0")
    }
}

impl TitleScreens {
    pub(crate) fn below(&self, root: Option<NodeId>, path: &str) -> Option<NodeId> {
        self.ui.find(root?, path)
    }

    pub(crate) fn turn_on(&mut self, node: Option<NodeId>, on: bool) {
        if let Some(n) = node.filter(|&n| self.ui.active_self(n) != on) {
            self.ui.set_active(n, on);
        }
    }

    /// Set an animation's number when it changes.
    pub(crate) fn animate(&mut self, node: Option<NodeId>, param: &str, v: i32) {
        if let Some(n) = node.filter(|&n| self.ui.animator_int(n, param) != Some(v)) {
            self.ui.set_animator_int(n, param, v);
        }
    }

    pub(crate) fn write(&mut self, node: Option<NodeId>, text: &str) {
        if let Some(n) = node.filter(|&n| self.ui.text(n).is_some_and(|t| t.text != text)) {
            self.ui.set_text(n, text);
        }
    }

    /// The sprites of a texture.
    pub(crate) fn sprites_of(&self, bundle: &str, path: &str) -> Vec<Sprite> {
        let mut a = self.assets.borrow_mut();
        let sprites = a.bundle(bundle).and_then(|ar| load_sprites(ar, bundle, path));
        sprites.inspect_err(|e| log::error!("{path}: {e:#}")).unwrap_or_default()
    }

    pub(crate) fn load_digits(&self, texture: &str) -> Vec<Sprite> {
        let Some((bundle, path)) = language_texture(texture, self.language()) else { return Vec::new() };
        let mut a = self.assets.borrow_mut();
        let sprites = a.bundle(&bundle).and_then(|ar| load_sprites(ar, &bundle, &path));
        sprites.inspect_err(|e| log::error!("digits: {e:#}")).unwrap_or_default()
    }

    fn load_battle(&mut self) -> BattleNodes {
        let [digits, hit_digits] = [DIGITS, HIT_DIGITS].map(|texture| self.load_digits(texture));
        let [banner, turns, party, menu] = [BANNER, TURNS, PARTY, MENU].map(|name| {
            let n = self.instantiate(BUNDLE, DIR, name);
            if let Some(n) = n {
                // Behind the messages.
                self.ui.move_first(n);
                self.ui.set_active(n, false);
            }
            n
        });
        for path in ["bturn_player", "bturn_enemy", "bpturn_pl", "bpturn_en"] {
            self.turn_on(self.below(turns, path), false);
        }
        log::debug!("battle interface made ({})", LANGUAGE_TAGS[self.language()]);
        BattleNodes {
            menu,
            party,
            turns,
            cursors: Vec::new(),
            banner,
            hits: Vec::new(),
            hit_digits,
            digits,
            gauge: IconGauge::default(),
        }
    }

    /// A number over the nodes `names` of `root` (the last digit first), without leading zeros.
    fn number(
        &mut self,
        digits: &[Sprite],
        root: Option<NodeId>,
        names: [&str; 3],
        value: i32,
        color: usize,
        light: f32,
    ) {
        let mut rest = value.max(0);
        for (i, name) in names.into_iter().enumerate() {
            let node = self.below(root, name);
            let shown = i == 0 || rest > 0;
            self.turn_on(node, shown);
            let Some(n) = node.filter(|_| shown) else { continue };
            let sprite = format!("num_{}{}", DIGIT_COLORS[color.min(2)], rest % 10);
            let now = self.ui.node(n).image.as_ref().and_then(|i| i.sprite);
            if now.is_none_or(|i| self.ui.sprites[i].name != sprite)
                && let Some(s) = digits.iter().find(|s| s.name == sprite)
            {
                self.ui.set_sprite(n, s.clone());
            }
            self.ui.set_image_color(n, Color::new(light, light, light, 1.0));
            rest /= 10;
        }
    }

    fn draw_menu(&mut self, nodes: &BattleNodes, screen: Option<&MenuScreen>) {
        let set = nodes.menu;
        self.turn_on(set, screen.is_some());
        let Some(m) = screen else { return };
        let menu = self.below(set, "bmenu");
        for j in 0..TABS {
            self.turn_on(self.below(menu, &format!("bmenu_tab/bmenu_tab0{}", j + 1)), j == m.before);
            self.turn_on(self.below(menu, &format!("bmenu_tabpt/bmenu_tabpt0{}", j + 1)), j < m.tabs);
        }
        for j in 0..TITLES {
            self.turn_on(self.below(menu, &format!("bmenu_title/bmenu_title0{}", j + 1)), j == m.tab);
        }
        self.turn_on(self.below(menu, "bmenu_scroll_up/bmenu_scroll_on"), m.above);
        self.turn_on(self.below(menu, "bmenu_scroll_down/bmenu_scroll_on"), m.below);
        // The summon list has rows of its own, and no help line.
        self.animate(menu, "bmenu", m.look);
        self.turn_on(self.below(menu, "summon_command"), m.stock.is_some());
        let commands = self.below(menu, "normal_command");
        self.turn_on(commands, m.stock.is_none());
        self.turn_on(self.below(set, "bhelp_window"), m.stock.is_none());
        if let Some((rows, grown)) = &m.stock {
            let list = self.below(menu, "summon_command");
            for r in 0..STOCK_ROWS {
                let row = self.below(list, &format!("bmenu_command/bmenu_command_s0{}", r + 1));
                self.turn_on(row, rows.get(r).is_some());
                if let Some(s) = rows.get(r) {
                    self.draw_stock(nodes, row, s);
                }
            }
            if let Some(r) = m.cursor {
                let top = if *grown { STOCK_GAP } else { 0.0 } - STOCK_GAP * r as f32;
                for (name, y) in [("bmenu_cursur01", top), ("bmenu_cursur02", top - STOCK_HALF)] {
                    if let Some(n) = self.below(list, &format!("bmenu_cursur/{name}")) {
                        let [x, _, z] = self.ui.local_position(n);
                        self.ui.set_local_position(n, [x, y, z]);
                    }
                }
            }
            return;
        }
        for r in 0..ROWS {
            let row = self.below(commands, &format!("bmenu_command/bmenu_command0{}", r + 1));
            let shown = m.rows.get(r);
            self.turn_on(row, shown.is_some());
            let Some(c) = shown else { continue };
            self.turn_on(self.below(row, "bmenu_multiply"), c.count.is_some());
            let counts = ["num_item_count01", "num_item_count02"].map(|name| self.below(row, name));
            for (i, node) in counts.into_iter().enumerate() {
                // Tens, then units.
                let digit = c.count.map(|n| if i == 0 { n / 10 } else { n % 10 });
                let digit = digit.filter(|&d| i == 1 || d > 0);
                self.turn_on(node, digit.is_some());
                if let Some((n, d)) = node.zip(digit)
                    && let Some(s) = nodes.digits.iter().find(|s| s.name == format!("num_c{}", d % 10))
                {
                    self.ui.set_sprite(n, s.clone());
                }
            }
            let color = match c.look {
                Look::Plain => 0,
                Look::Chosen => 1,
                Look::Refused => 2,
            };
            let text = format!("<material=\"TMC{color:02}\">{}", c.text);
            self.write(self.below(row, "bmenu_text01TM"), &text);
            self.turn_on(self.below(row, "bmenu_hp"), matches!(c.cost, Some(Cost::Life(_))));
            self.turn_on(self.below(row, "bmenu_mp"), matches!(c.cost, Some(Cost::Magic(_))));
            let light = if c.look == Look::Refused { REFUSED_COST } else { 1.0 };
            match c.cost {
                Some(Cost::Life(n) | Cost::Magic(n)) => {
                    self.number(&nodes.digits, row, ["num_hp03", "num_hp02", "num_hp01"], n, 0, light);
                }
                None => {
                    for name in ["num_hp01", "num_hp02", "num_hp03"] {
                        self.turn_on(self.below(row, name), false);
                    }
                }
            }
        }
        if let (Some(n), Some(r)) = (self.below(commands, "bmenu_cursur"), m.cursor) {
            let [x, _, z] = self.ui.local_position(n);
            self.ui.set_local_position(n, [x, CURSOR_TOP - ROW_GAP * r as f32, z]);
        }
        self.write(self.below(set, "bhelp_window/text_mask/TextTM"), &m.help);
    }

    fn draw_stock(&mut self, nodes: &BattleNodes, row: Option<NodeId>, s: &StockRow) {
        let color = match s.look {
            Look::Plain => 0,
            Look::Chosen => 1,
            Look::Refused => 2,
        };
        self.write(self.below(row, "bmenu_text01TM"), &format!("<material=\"TMC{color:02}\">{}", s.name));
        self.number(
            &nodes.digits,
            row,
            ["num_lv03", "num_lv02", "num_lv01"],
            s.level,
            usize::from(s.fell),
            1.0,
        );
        self.draw_gauge(&nodes.digits, row, "hp", s.life);
        self.draw_gauge(&nodes.digits, row, "mp", s.magic);
        // The signs are set by hand, so their animation rests.
        let signs = self.below(row, "steff");
        if let Some(n) = signs.filter(|&n| self.ui.animator_enabled(n)) {
            self.ui.set_animator_enabled(n, false);
        }
        for (_, name) in SIGNS {
            self.turn_on(self.below(signs, &format!("steff_{name}")), s.status == Some(name));
        }
    }

    /// A number over the digits a counter names (units first), without leading zeros.
    pub(crate) fn counter(&mut self, digits: &[Sprite], node: Option<NodeId>, value: i64) {
        self.counter_in(digits, "num_c", node, value);
    }

    /// The same in the digits of one look.
    pub(crate) fn counter_in(&mut self, digits: &[Sprite], look: &str, node: Option<NodeId>, value: i64) {
        let Some(node) = node else { return };
        let mut rest = value.max(0);
        for (i, slot) in self.ui.links(node, "CounterCtr", "image").to_vec().into_iter().enumerate() {
            let shown = i == 0 || rest > 0;
            self.turn_on(slot, shown);
            if let Some(n) = slot.filter(|_| shown) {
                let sprite = format!("{look}{}", rest % 10);
                let now = self.ui.node(n).image.as_ref().and_then(|i| i.sprite);
                if now.is_none_or(|i| self.ui.sprites[i].name != sprite)
                    && let Some(s) = digits.iter().find(|s| s.name == sprite)
                {
                    self.ui.set_sprite(n, s.clone());
                }
            }
            rest /= 10;
        }
    }

    fn draw_results(&mut self, nodes: &ResultsNodes, s: &ResultsScreen) {
        let root = nodes.root;
        let won = self.below(root, "brgetexp");
        self.animate(won, "brgetexp", 1);
        for (name, n) in [("brget_exp", s.exp), ("brget_makka", s.macca)] {
            self.counter(&nodes.digits, self.below(won, &format!("{name}/britem_base/num_exp")), n.into());
        }
        let items = self.below(root, "brgetitem");
        self.turn_on(items, !s.items.is_empty());
        if !s.items.is_empty() {
            self.animate(items, "brgetitem", 1);
            for i in 0..RESULT_ITEMS {
                let row = self.below(items, &format!("brget_item0{}", i + 1));
                self.turn_on(row, s.items.get(i).is_some());
                if let Some((name, n)) = s.items.get(i) {
                    self.write(self.below(row, "TextTM"), name);
                    self.counter(&nodes.digits, self.below(row, "num_exp"), i64::from(*n));
                }
            }
        }
        for j in 0..RESULT_ROWS {
            let node = self.below(root, &format!("brparty/brchara0{}", j + 1));
            self.turn_on(node, s.rows.get(j).is_some());
            let Some((r, name)) = s.rows.get(j) else { continue };
            self.animate(node, "brchara", r.anim);
            if let (Some(n), Some(clip)) = (node, r.play) {
                self.ui.animator_play(n, clip, 0.0);
            }
            let Some(v) = r.numbers else { continue };
            self.write(self.below(node, "TextTM"), name);
            self.counter(&nodes.digits, self.below(node, "num_lv"), v.level.into());
            self.counter(&nodes.digits, self.below(node, "num_nextexp"), v.next.into());
            if let Some(n) = self.below(node, "brexpbar/brexpbar_color")
                && let Some(i) = self.ui.node_mut(n).image.as_mut()
            {
                i.fill_amount = v.bar;
            }
        }
    }

    fn draw_gauge(&mut self, digits: &[Sprite], row: Option<NodeId>, kind: &str, g: Gauge) {
        let bar = self.below(row, &format!("bar{kind}"));
        if let Some(n) = self.below(bar, &format!("bar{kind}_color"))
            && let Some(i) = self.ui.node_mut(n).image.as_mut()
        {
            i.fill_amount = g.full;
        }
        let names = [3, 2, 1].map(|d| format!("num_{kind}0{d}"));
        self.number(digits, bar, names.each_ref().map(String::as_str), g.now, g.color, 1.0);
    }

    fn draw_member(&mut self, nodes: &BattleNodes, i: usize, m: &Member) {
        let row = self.below(nodes.party, &format!("bparty_window0{}", i + 1));
        self.animate(row, "bparty_window", m.window);
        self.write(self.below(row, "bparty_text01TM"), &m.name);
        self.animate(self.below(row, "steff"), "steff", m.status);
        for n in 0..MEMBERS {
            let badge = self.below(row, &format!("bparty_pc_num/bparty_pc_num{}", n + 1));
            self.turn_on(badge, m.order == Some(n));
        }
        self.draw_gauge(&nodes.digits, row, "hp", m.life);
        self.draw_gauge(&nodes.digits, row, "mp", m.magic);
        self.turn_on(self.below(row, "barmp/barmp_graycolor"), false);
    }

    /// One tick of the icons: a side's banner and icons come as its turn starts, and icons used up go one by one.
    fn draw_icons(&mut self, turns: Option<NodeId>, g: &mut IconGauge, now: Icons) {
        if g.frame == 0 {
            g.goal = (now.total, now.full);
        }
        if g.started && now.enemy != g.last {
            g.wait = SIDE_WAIT;
        }
        g.last = now.enemy;
        // The banners.
        if !g.started {
            (g.started, g.enemy) = (now.total != 0, now.enemy);
            if !g.started {
                return;
            }
        }
        let banner = |s: &Self, enemy| s.below(turns, icon_set(enemy).0);
        let (mine, other) = (banner(self, g.enemy), banner(self, !g.enemy));
        if let Some(n) = other.filter(|&n| self.ui.active_self(n)) {
            let sign = self.ui.find(n, "bturn");
            let going = sign.and_then(|s| self.ui.animator_int(s, PARAM_BANNER)) == Some(BANNER_GOES);
            if going && sign.is_none_or(|s| self.ui.animator_finished(s)) {
                self.ui.set_active(n, false);
            }
            self.animate(sign, PARAM_BANNER, BANNER_GOES);
        }
        if mine.is_some_and(|n| !self.ui.active_self(n)) {
            self.turn_on(mine, true);
            self.animate(self.below(mine, "bturn"), PARAM_BANNER, BANNER_THERE);
        }
        // The icons.
        let (_, set, icon) = icon_set(g.enemy);
        let set = self.below(turns, set);
        self.turn_on(set, true);
        self.turn_on(self.below(turns, icon_set(!g.enemy).1), false);
        let icons: [Option<NodeId>; ICONS] =
            std::array::from_fn(|i| self.below(set, &format!("{icon}{}", i + 1)));
        let on = |s: &Self, i: usize| icons[i].is_some_and(|n| s.ui.active_self(n));
        let (total, full) = g.goal;
        if g.shown == 0 {
            if total > 0 {
                for n in icons {
                    self.turn_on(n, false);
                }
            }
            if g.at == 0 && !on(self, 0) {
                g.coming = false;
            }
        }
        if g.coming {
            if (g.at as i32) < g.shown {
                self.turn_on(icons[g.at], true);
            }
            for (i, n) in icons.into_iter().enumerate().skip(g.shown.max(0) as usize) {
                let gone = n.filter(|_| on(self, i)).is_some_and(|n| {
                    matches!(self.ui.animator_int(n, PARAM_ICON), Some(ICON_USED | ICON_LOST))
                        && self.ui.animator_finished(n)
                });
                if gone {
                    self.turn_on(n, false);
                }
            }
        }
        g.at += 1;
        if g.at >= ICONS {
            (g.at, g.coming) = (0, true);
        }
        if g.shown < total {
            if g.wait > 0 {
                g.wait -= 1;
                if g.wait == 0 {
                    g.enemy = now.enemy;
                }
            } else {
                g.frame += 1;
                if g.frame as i32 >= (total - g.shown) * 2 + COMING_TICKS {
                    (g.shown, g.frame) = (total, 0);
                }
            }
            return;
        }
        for (i, n) in icons.into_iter().enumerate().take(total.max(0) as usize) {
            let n = n.filter(|_| on(self, i));
            if (i as i32) < full {
                self.animate(n, PARAM_ICON, ICON_THERE);
            } else {
                self.animate(n, PARAM_ICON, ICON_BLINKS);
                // Together, whenever another starts.
                if let Some(n) = n.filter(|_| g.blinking != total - full) {
                    self.ui.animator_play(n, BLINKING, 0.0);
                }
            }
        }
        g.blinking = total - full;
        if g.shown > total {
            g.frame += 1;
            let was = g.shown;
            if g.frame >= GOING_TICKS {
                (g.shown, g.frame) = (total, 0);
            }
            for i in total..was {
                let v = if now.lost && was != 1 { ICON_LOST } else { ICON_USED };
                let n = icons[i as usize].filter(|_| on(self, i as usize));
                self.animate(n, PARAM_ICON, v);
            }
        } else if g.wait > 0 {
            // A side without icons to come yet.
            g.wait -= 1;
            if g.wait == 0 {
                g.enemy = now.enemy;
            }
        }
    }

    fn draw_banner(&mut self, banner: Option<NodeId>, text: Option<&str>) {
        self.turn_on(banner, text.is_some());
        if let Some(t) = text {
            self.write(self.below(banner, "stretch/TextTM"), t);
        }
    }

    fn draw_hits(&mut self, nodes: &mut BattleNodes, hits: &[HitMark]) {
        for h in hits {
            let key = (h.place, h.copy);
            if !nodes.hits.iter().any(|n| n.0 == key)
                && let Some(n) = self.instantiate(BUNDLE, DIR, HIT)
            {
                self.ui.move_first(n);
                self.ui.set_active(n, false);
                nodes.hits.push((key, n));
            }
        }
        for &(key, n) in &nodes.hits {
            let hit = hits.iter().find(|h| (h.place, h.copy) == key);
            self.turn_on(Some(n), hit.is_some());
            let Some(h) = hit else { continue };
            self.ui.set_local_position(n, [h.at[0], h.at[1], 0.0]);
            for (i, word) in WORDS.into_iter().enumerate() {
                let node = self.ui.child(n, word);
                let shown = h.words.iter().find(|w| w.0 == i as i32);
                self.turn_on(node, shown.is_some());
                if let (Some(node), Some(&(_, alpha))) = (node, shown) {
                    self.ui.set_image_color(node, Color::new(1.0, 1.0, 1.0, alpha));
                }
            }
            let number = self.ui.child(n, "num_damage");
            self.turn_on(number, h.number.is_some());
            if let (Some(node), Some((value, [r, g, b], alpha))) = (number, h.number) {
                let slots = self.ui.links(node, "CounterCtr", "image").to_vec();
                let mut rest = value;
                for (i, slot) in slots.into_iter().enumerate() {
                    let shown = i == 0 || rest > 0;
                    self.turn_on(slot, shown);
                    let Some(slot) = slot.filter(|_| shown) else { continue };
                    let name = format!("num_damage{}", rest % 10);
                    if let Some(s) = nodes.hit_digits.iter().find(|s| s.name == name) {
                        self.ui.set_sprite(slot, s.clone());
                    }
                    self.ui.set_image_color(slot, Color::new(r, g, b, alpha));
                    rest /= 10;
                }
            }
        }
    }

    fn draw_cursors(&mut self, nodes: &mut BattleNodes, at: &[(usize, [f32; 2])]) {
        for &(place, _) in at {
            if !nodes.cursors.iter().any(|c| c.0 == place)
                && let Some(n) = self.instantiate(BUNDLE, DIR, CURSOR)
            {
                self.ui.move_first(n);
                self.ui.set_active(n, false);
                nodes.cursors.push((place, n));
            }
        }
        for &(place, n) in &nodes.cursors {
            let there = at.iter().find(|c| c.0 == place);
            let was = self.ui.active_self(n);
            self.turn_on(Some(n), there.is_some());
            if let Some(&(_, [x, y])) = there {
                self.ui.set_local_position(n, [x, y, 0.0]);
                if !was || !self.ui.clip_playing(n) {
                    self.ui.play_clip(n, CURSOR);
                }
            }
        }
    }
}

impl BattleView for TitleScreens {
    fn show_battle(&mut self, screen: Option<&BattleScreen>, banner: Option<&str>) {
        let mut nodes = match self.battle.take() {
            Some(n) => n,
            None if screen.is_none() && banner.is_none() => return,
            None => self.load_battle(),
        };
        self.draw_menu(&nodes, screen.and_then(|s| s.menu.as_ref()));
        self.turn_on(nodes.party, screen.is_some());
        self.turn_on(nodes.turns, screen.is_some_and(|s| s.icons.is_some()));
        if let Some(s) = screen {
            for (i, m) in s.party.iter().enumerate().take(MEMBERS) {
                self.draw_member(&nodes, i, m);
            }
            self.turn_on(self.below(nodes.turns, "bauto/auto_off"), !s.auto);
            self.turn_on(self.below(nodes.turns, "bauto/auto_on"), s.auto);
            let mut gauge = nodes.gauge;
            if let Some(icons) = s.icons {
                self.draw_icons(nodes.turns, &mut gauge, icons);
            }
            nodes.gauge = gauge;
        }
        self.draw_banner(nodes.banner, banner);
        self.draw_hits(&mut nodes, screen.map_or(&[], |s| s.hits.as_slice()));
        self.draw_cursors(&mut nodes, screen.map_or(&[], |s| s.cursors.as_slice()));
        self.battle = Some(nodes);
    }

    fn show_macca(&mut self, macca: Option<i32>) {
        let Some(n) = macca else {
            if let Some((Some(root), _)) = self.macca.take() {
                self.ui.destroy(root);
            }
            return;
        };
        let (root, digits) = self.macca.take().unwrap_or_else(|| {
            let root = self.instantiate(BUNDLE, DIR, MACCA);
            if let Some(n) = root {
                self.ui.move_first(n);
            }
            (root, self.load_digits(DIGITS))
        });
        self.counter(&digits, self.below(root, "num_money"), n.into());
        self.macca = Some((root, digits));
    }

    fn show_analysis(&mut self, screen: Option<&Analysis>) {
        let Some(s) = screen else {
            if let Some((root, _)) = self.analysis.take()
                && let Some(n) = root
            {
                self.ui.destroy(n);
            }
            return;
        };
        if self.analysis.is_none() {
            // European languages have a panel of their own.
            let western = !matches!(LANGUAGE_TAGS[self.language()], "jp" | "cht" | "chs" | "kr");
            let name = if western { format!("{ANALYSIS}_oubei") } else { ANALYSIS.to_owned() };
            let root = self.instantiate(BUNDLE, DIR, &name);
            if let Some(n) = root {
                self.ui.move_first(n);
            }
            self.animate(self.below(root, ANALYSIS_WINDOW), ANALYSIS_WINDOW, 1);
            self.analysis = Some((root, self.load_digits(DIGITS)));
        }
        let Some((root, digits)) = self.analysis.take() else { return };
        let title = self.below(root, "banalyze_name");
        self.turn_on(self.below(title, "banalyze_lv_known"), s.level.is_some());
        self.turn_on(self.below(title, "banalyze_lv_unknown"), s.level.is_none());
        self.counter(&digits, title.filter(|_| s.level.is_some()), s.level.unwrap_or(0).into());
        let names = self.below(title, "banalyze_devil_name").or(title);
        self.write(self.below(names, "banalyze_race_textTM"), &s.race);
        self.write(self.below(names, "banalyze_name_textTM"), &s.name);
        for (kind, value) in [("hp", s.life), ("mp", s.magic)] {
            let part = self.below(root, &format!("banalyze_{kind}"));
            let known = self.below(part, &format!("banalyze_{kind}_known"));
            self.turn_on(known, value.is_some());
            self.turn_on(self.below(part, &format!("banalyze_{kind}_unknown")), value.is_none());
            let Some((now, most)) = value else { continue };
            self.counter(&digits, self.below(known, &format!("num_{kind}01")), now.into());
            self.counter(&digits, self.below(known, &format!("num_{kind}full01")), most.into());
            if let Some(n) = self.below(known, &format!("banalyze_{kind}base/banalyze_{kind}bar"))
                && let Some(i) = self.ui.node_mut(n).image.as_mut()
            {
                i.fill_amount = Gauge::new(now, most).full;
            }
        }
        for i in 0..9 {
            let node = self.below(root, &format!("banalyze_skill/banalyze_skill0{}/banalyze_textTM", i + 1));
            self.write(node, s.skills.get(i).map_or("", String::as_str));
        }
        self.write(self.below(root, "banalyze_attribute/banalyze_attribute_textTM"), &s.feature);
        self.analysis = Some((root, digits));
    }

    fn show_results(&mut self, screen: Option<&ResultsScreen>) {
        match (self.results.take(), screen) {
            (None, None) => {}
            (Some(n), None) => {
                if let Some(root) = n.root {
                    self.ui.destroy(root);
                }
            }
            (n, Some(s)) => {
                let nodes = n.unwrap_or_else(|| ResultsNodes {
                    root: self.instantiate(BUNDLE, RESULTS_DIR, RESULTS),
                    digits: self.load_digits(DIGITS),
                });
                self.draw_results(&nodes, s);
                self.results = Some(nodes);
            }
        }
    }

    fn show_level_up(&mut self, screen: Option<&aerugo_sim::level_up::LevelScreen>) {
        self.draw_level_up(screen);
    }

    fn end_battle(&mut self) {
        self.show_results(None);
        self.show_analysis(None);
        self.show_macca(None);
        let Some(n) = self.battle.take() else { return };
        let more = n.cursors.into_iter().map(|c| c.1).chain(n.hits.into_iter().map(|h| h.1));
        for id in [n.menu, n.party, n.turns, n.banner].into_iter().flatten().chain(more) {
            self.ui.destroy(id);
        }
    }
}
