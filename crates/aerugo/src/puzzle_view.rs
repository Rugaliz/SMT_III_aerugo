//! The block puzzle's interface: the stage's number, the menu and the sign of a solved stage.

use aerugo_sim::puzzle_game::{HELP, PuzzleScreen};
use aerugo_ui::{NodeId, Sprite};

use crate::camp_view::colored;
use crate::title_view::TitleScreens;

const PREFAB: (&str, &str, &str) = ("common", "dds3data/UI", "pzlUI");
const DIGITS: &str = "Assets/AssetBundle/AssetData/dds3data/UI/tex/pzlUI_font01_ja.png";
const DIGIT: &str = "num_pzl";
/// The entries' colours: the menu's, and the chosen one's.
const ENTRY: u8 = 0x16;
/// The arrows of looking round: up, right, down, left.
const ARROWS: [&str; 4] = ["puzlscroll_yau", "puzlscroll_yar", "puzlscroll_yad", "puzlscroll_yal"];

#[derive(Debug, Default)]
pub(crate) struct PuzzleNodes {
    root: Option<NodeId>,
    digits: Vec<Sprite>,
    /// Whether the arrows of looking round were up.
    looks: bool,
}

impl TitleScreens {
    pub(crate) fn draw_puzzle(&mut self, screen: Option<&PuzzleScreen>) {
        let nodes = self.puzzle.take();
        let Some(s) = screen else {
            if let Some(n) = nodes.and_then(|n| n.root) {
                self.ui.destroy(n);
            }
            return;
        };
        let mut nodes = nodes.unwrap_or_else(|| {
            let root = self.instantiate(PREFAB.0, PREFAB.1, PREFAB.2);
            if let Some(n) = root {
                self.ui.set_active(n, true);
                self.ui.move_first(n);
            }
            let digits = self.load_digits(DIGITS);
            PuzzleNodes { root, digits, looks: false }
        });
        let root = nodes.root;
        let number = self.below(root, "pzlstage/pzlstage_num");
        self.counter_in(&nodes.digits, DIGIT, number, s.stage as i64);
        // (The digits' images are empty, and so off, until they are given one.)
        for slot in number
            .map_or(Vec::new(), |n| self.ui.links(n, "CounterCtr", "image").to_vec())
            .into_iter()
            .flatten()
        {
            if let Some(i) = &mut self.ui.node_mut(slot).image {
                i.enabled = true;
            }
        }
        self.turn_on(self.below(root, "pzlclear"), s.clear);
        let menu = self.below(root, "pzlmenu");
        self.turn_on(menu, s.menu.is_some());
        if let Some((at, entries)) = &s.menu {
            for (i, e) in entries.iter().enumerate() {
                self.write(self.below(menu, &format!("Text_pzlmenu0{}TM", i + 1)), &colored(e, ENTRY));
            }
            let row = self.below(menu, &format!("Text_pzlmenu0{}TM", at + 1));
            self.place_cursor(self.below(menu, "pzlmenu_cursur"), row);
        }
        let help = self.below(root, "pzlhelp");
        self.turn_on(help, s.help.is_some());
        for ((name, _, color), text) in HELP.iter().zip(s.help.iter().flatten()) {
            self.write(self.below(help, name), &colored(text, *color));
        }
        let scroll = self.below(root, "pzlscroll");
        self.turn_on(scroll, s.look.is_some());
        if let (Some(n), Some(ways)) = (scroll, s.look) {
            if !self.ui.clip_playing(n) && !nodes.looks {
                self.ui.play_clip(n, "pzlscroll");
            }
            for (name, on) in ARROWS.into_iter().zip(ways) {
                self.turn_on(self.below(scroll, name), on);
            }
        }
        nodes.looks = s.look.is_some();
        self.puzzle = Some(nodes);
    }
}
