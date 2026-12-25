//! The level ups' screen, made of the game's own status screen, with the unit's model from the scene.

use aerugo_sim::battle_panel::Gauge;
use aerugo_sim::level_up::{CELLS, LevelScreen, Lit};
use aerugo_ui::{NodeId, Sprite};

use crate::battle_view::DIGITS;
use crate::title_view::TitleScreens;

const BUNDLE: &str = "common";
const DIR: &str = "dds3data/UI/statusUI";
const FALLBACK_DIR: &str = "dds3data/UI";
const SCREEN: &str = "statusUI";
const ROWS: usize = 5;
const SKILLS: usize = 8;
/// Languages laid out with a race's name of their own node.
const WESTERN: std::ops::RangeInclusive<usize> = 1..=5;
/// The skills' animation: at rest, lit up.
const SKILL_RESTS: i32 = 0;
const SKILL_LIT: i32 = 2;
/// The sign of a level above the hero's.
const TOO_STRONG: i32 = 3;
/// The points' glow: under ten left, none, ten or more.
const GLOW_ON: i32 = 0;
const GLOW_NONE: i32 = 1;
const GLOW_LONG: i32 = 5;
/// The least a bar shows of being neither empty nor full.
const BAR_LEAST: f32 = 0.03;

#[derive(Debug)]
pub struct LevelNodes {
    root: Option<NodeId>,
    background: Option<NodeId>,
    digits: Vec<Sprite>,
}

impl TitleScreens {
    pub(crate) fn draw_level_up(&mut self, screen: Option<&LevelScreen>) {
        let Some(s) = screen else {
            let nodes = self.levels.take();
            for n in nodes.into_iter().flat_map(|n| [n.root, n.background]).flatten() {
                self.ui.destroy(n);
            }
            return;
        };
        let nodes = self.levels.take().unwrap_or_else(|| self.load_level_up());
        self.fill_level_up(&nodes, s);
        self.levels = Some(nodes);
    }

    fn load_level_up(&mut self) -> LevelNodes {
        let known = self.assets.borrow_mut().prefab(BUNDLE, DIR, SCREEN).is_ok();
        let root = self.instantiate(BUNDLE, if known { DIR } else { FALLBACK_DIR }, SCREEN);
        let background = self.instantiate_scene(&crate::config_view::BACKGROUND);
        self.turn_on(self.below(background, "camp_bg"), true);
        // Behind the messages, the background last of all.
        for n in [root, background].into_iter().flatten() {
            self.ui.move_first(n);
        }
        for path in ["title_window", "sstatus/sstatusbar_cursur"] {
            self.turn_on(self.below(root, path), false);
        }
        if let Some(n) = self.below(root, "statusChara") {
            self.ui.node_mut(n).scene = true;
        }
        LevelNodes { root, background, digits: self.load_digits(DIGITS) }
    }

    /// Life or magic: the number now, the most, and the bar.
    fn status_gauge(&mut self, nodes: &LevelNodes, kind: &str, (g, most): (Gauge, i32)) {
        let bar = self.below(nodes.root, &format!("sinfo_basic/s{kind}bar"));
        self.counter(&nodes.digits, self.below(bar, &format!("s{kind}num_current")), g.now.into());
        self.counter(&nodes.digits, self.below(bar, &format!("s{kind}num_full")), most.into());
        let full = if most > 0 { g.now as f32 / most as f32 } else { 0.0 };
        if let Some(n) = self.below(bar, &format!("s{kind}bar_color"))
            && let Some(i) = self.ui.node_mut(n).image.as_mut()
        {
            i.fill_amount = full.clamp(BAR_LEAST, 1.0 - BAR_LEAST);
        }
    }

    fn fill_level_up(&mut self, nodes: &LevelNodes, s: &LevelScreen) {
        let root = nodes.root;
        self.turn_on(self.below(root, "statusChara"), s.model);
        let info = self.below(root, "sinfo_basic");
        // Lower under the tabs.
        self.animate(info, "sinfo", s.extras.tabs.is_empty().into());
        let western = WESTERN.contains(&self.language());
        self.turn_on(self.below(info, "Text_raceTM"), !western);
        self.turn_on(self.below(info, "Text_raceTM_oubei"), western);
        let race = if western { "Text_raceTM_oubei" } else { "Text_raceTM" };
        self.write(self.below(info, race), &s.race);
        self.write(self.below(info, "sstatusname/Text_nameTM"), &s.name);
        self.animate(self.below(info, "sstatusname/steff"), "steff", s.sign);
        self.counter(&nodes.digits, self.below(info, "slvnum"), s.level.min(99).into());
        self.counter(&nodes.digits, self.below(info, "sexpnum"), s.next);
        self.status_gauge(nodes, "hp", s.life);
        self.status_gauge(nodes, "mp", s.magic);

        let points = self.below(root, "slvup");
        self.turn_on(points, s.points.is_some());
        if let Some(n) = s.points {
            self.counter(&nodes.digits, self.below(points, "slvup_num"), n.into());
            let glow = match n {
                0 => GLOW_NONE,
                1..=9 => GLOW_ON,
                _ => GLOW_LONG,
            };
            self.animate(self.below(points, "slvup_numglow"), "slvup_numglow", glow);
        }

        let stats = self.below(root, "sstatus");
        for r in 0..ROWS {
            let n = r + 1;
            self.write(self.below(stats, &format!("Text_stat0{n}TM")), &s.stat_names[r]);
            let (value, cells) = &s.stats[r];
            self.counter(&nodes.digits, self.below(stats, &format!("sstatusnum0{n}")), (*value).into());
            let bar = self.below(stats, &format!("sstatusbar0{n}"));
            for (c, &look) in cells.iter().enumerate().take(CELLS) {
                let cell = self.below(bar, &format!("sstatusbar_color{:02}", c + 1));
                self.animate(cell, "sstatusbar_color", look);
            }
        }
        let cursor = self.below(stats, "sstatusbar_cursur");
        self.turn_on(cursor, s.row.is_some());
        if let Some((c, r)) = cursor.zip(s.row)
            && let Some(bar) = self.below(stats, &format!("sstatusbar0{}", r + 1))
        {
            let at = self.ui.local_position(bar);
            self.ui.set_local_position(c, at);
        }

        let feature = self.below(root, "sfeature");
        self.write(self.below(feature, "help_mask/TextTM"), &s.feature);
        self.turn_on(self.below(feature, "skillhelp_mask"), s.help.is_some());
        if let Some(n) = feature {
            self.ui.set_animator_int(n, "sfeature_full", i32::from(s.help.is_some()));
        }
        if let Some(help) = &s.help {
            self.write(self.below(feature, "skillhelp_mask/TextTM_full"), help);
        }

        let skills = self.below(root, "sskill");
        for i in 0..SKILLS {
            let n = i + 1;
            let held = self.below(skills, &format!("sskill_obtained0{n}"));
            let text = |t: Option<&(String, u8)>| match t {
                Some((t, c)) => format!("<material=\"TMC{c:02}\">{t}"),
                None => String::new(),
            };
            self.write(self.below(held, "TextTM"), &text(s.held.get(i)));
            self.turn_on(self.below(held, "sskill_cursor"), s.cursor == Some(i));
            self.animate(held, "sskill", if s.lit == Some(Lit::Held(i)) { SKILL_LIT } else { SKILL_RESTS });
            let there = s.coming.get(i);
            self.turn_on(self.below(skills, &format!("sskill_await0{n}")), there.is_some());
            let next = self.below(skills, &format!("sskill_await2_0{n}"));
            self.turn_on(next, there.is_some());
            if there.is_some() {
                self.write(self.below(next, "TextTM"), &text(there));
                self.turn_on(self.below(next, "sskill_cursor"), i == 0 && s.cursor == Some(SKILLS));
                let lit = i == 0 && s.lit == Some(Lit::Coming);
                self.animate(next, "sskill", if lit { SKILL_LIT } else { SKILL_RESTS });
            }
        }
        for i in 0..SKILLS {
            let mark = self.below(skills, &format!("sskill_base/sskill_base0{}/skill_select_waku", i + 1));
            self.turn_on(mark, s.extras.marked.get(i).copied().unwrap_or(false));
        }
        self.fill_extras(&nodes.digits, root, &s.extras);
        let curse = if s.extras.too_strong { TOO_STRONG } else { i32::from(s.cursed) };
        self.animate(self.below(root, "sstatusbad"), "sstatusbad", curse);
    }
}
