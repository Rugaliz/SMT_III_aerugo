//! The magatama's screen: each in its place, the one under the cursor told about below.

use aerugo_sim::camp_magatama::{MagatamaScreen, PLACES};
use aerugo_ui::{Color, NodeId};

use crate::camp_view::{CampNodes, WESTERN, colored};
use crate::title_view::TitleScreens;

const BUNDLE: &str = "common";
const DIR: &str = "dds3data/UI/magUI";
const FALLBACK_DIR: &str = "dds3data/UI";
const SCREEN: &str = "magUI";
const KINDS: u8 = 4;
const HELP_LINES: usize = 3;
const NAME_COLOR: u8 = 0x13;
const DIGITS: &str = "num_g";
/// A stat that gets nothing is grey.
const NOTHING: Color = Color { r: 118.0 / 255.0, g: 118.0 / 255.0, b: 134.0 / 255.0, a: 1.0 };
const WHITE: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
/// The background's looks: for one that isn't owned, and one that is.
const BACKGROUNDS: [i32; 2] = [1, 2];

impl TitleScreens {
    pub(crate) fn draw_magatama(&mut self, nodes: &mut CampNodes, s: &MagatamaScreen) {
        let root = nodes.magatama.or_else(|| self.load_magatama(nodes.background));
        nodes.magatama = root;
        self.write(self.below(root, "magtitle_window/TextTM"), &colored(&s.title, 0));
        let owned = s.adds.is_some();
        self.animate(self.below(root, "magbgcolor"), "magbgcolor", BACKGROUNDS[usize::from(owned)]);

        let places = self.below(root, "magatama");
        let mut nodes_at = [None; PLACES];
        for (i, p) in s.places.iter().enumerate() {
            let node = self.below(places, &format!("magatamaset{:02}", i + 1));
            nodes_at[i] = node;
            if i == PLACES - 1 {
                self.turn_on(node, p.owned);
            }
            let look = if !p.owned { 0 } else { 1 + i32::from(p.mastered) };
            self.animate(self.below(node, "magpedestal"), "magpedestal", look);
            let icon = self.below(node, "magatamaset");
            self.turn_on(icon, p.owned);
            if p.owned {
                self.animate(icon, "magatamaset", p.lively);
                for k in 0..KINDS {
                    self.turn_on(self.below(icon, &format!("magatama{:02}", k + 1)), k == p.kind);
                }
            }
        }
        let worn = s.worn.and_then(|w| *nodes_at.get(w)?);
        self.place_cursor(self.below(places, "magpedastal_current"), worn);
        let at = nodes_at[s.at].filter(|_| s.cursor);
        self.place_cursor(self.below(places, "magpedastal_cursur"), at);

        let name = self.below(root, "magname_base/TextTM");
        if let Some(t) = &s.name {
            self.write(name, &colored(t, NAME_COLOR));
        }
        self.shade(name, s.shade);
        for i in 0..HELP_LINES {
            let line = self.below(root, &format!("magnote/Text{:02}TM", i + 1));
            let text = s.help.get(i).filter(|t| !t.is_empty()).map(|t| colored(t, 0)).unwrap_or_default();
            self.write(line, &text);
            self.shade(line, s.shade);
        }
        self.turn_on(self.below(root, "magnote/magnote_unknown"), !owned);

        for (i, stat) in s.stats.iter().enumerate() {
            let row = self.below(root, &format!("magstatus/magstatus_item{:02}", i + 1));
            self.write(self.below(row, "TextTM"), &colored(stat, 0));
            let part = self.below(row, "magtex");
            self.turn_on(part, owned);
            let Some(n) = s.adds.map(|a| a[i]) else { continue };
            let color = if n == 0 { NOTHING } else { WHITE };
            let number = self.below(part, "num_mag");
            self.counter_in(&nodes.digits, DIGITS, number, n.into());
            for name in ["magtex_plusg", "num_mag/num_mag01", "num_mag/num_mag02"] {
                if let Some(n) = self.below(part, name) {
                    self.ui.set_image_color(n, color);
                }
            }
        }
    }

    /// How far a text is there.
    fn shade(&mut self, node: Option<NodeId>, a: f32) {
        if let Some((n, mut c)) = node.and_then(|n| Some((n, self.ui.text(n)?.style.color))) {
            c.a = a;
            self.ui.set_text_color(n, c);
        }
    }

    fn load_magatama(&mut self, background: Option<NodeId>) -> Option<NodeId> {
        let known = self.assets.borrow_mut().prefab(BUNDLE, DIR, SCREEN).is_ok();
        let root = self.instantiate(BUNDLE, if known { DIR } else { FALLBACK_DIR }, SCREEN);
        if let Some(n) = root {
            // Behind the messages, the background behind it in turn.
            self.ui.move_first(n);
        }
        if let Some(n) = background {
            self.ui.move_first(n);
        }
        // Drawn by the menu's own background.
        self.turn_on(self.below(root, "camp_bg"), false);
        let western = WESTERN.contains(&self.language());
        let title = self.below(root, "magtitle_window");
        self.turn_on(self.below(title, "magtitle_window"), !western);
        self.turn_on(self.below(title, "magtitle_window_oubei"), western);
        root
    }
}
