//! The sums that rise when magatsuhi is won in an Amala pipe.

use aerugo_sim::pipe_game::Sum;
use aerugo_ui::{NodeId, Sprite};

use crate::title_view::TitleScreens;

const PREFAB: (&str, &str, &str) = ("pipe_common", "charactor/e/pipedata/makamark", "makamark");
/// The numbers of small sums and of great ones: the digits' names, and the parts that show them.
const SMALL: (&str, [&str; 2]) = ("kek_no01_hd_", ["makka_red", "makka_red2"]);
const GREAT: (&str, [&str; 2]) = ("kek_no02_hd_", ["makka_blue", "makka_blue2"]);
const FOLDER: &str = "Assets/AssetBundle/AssetData/charactor/e/pipedata/makamark";

#[derive(Debug, Default)]
pub(crate) struct SumNodes {
    digits: Vec<Sprite>,
    shown: Vec<(u32, NodeId)>,
}

impl TitleScreens {
    pub(crate) fn draw_sums(&mut self, sums: Option<&[Sum]>) {
        let sums = sums.unwrap_or_default();
        let mut nodes = std::mem::take(&mut self.sums);
        nodes.shown.retain(|(id, n)| {
            let on = sums.iter().any(|s| s.id == *id);
            if !on {
                self.ui.destroy(*n);
            }
            on
        });
        if !sums.is_empty() && nodes.digits.is_empty() {
            for picture in ["kek_no01_hd", "kek_no02_hd"] {
                nodes.digits.extend(self.sprites_of(PREFAB.0, &format!("{FOLDER}/{picture}.tga")));
            }
        }
        for s in sums {
            if nodes.shown.iter().any(|(id, _)| *id == s.id) {
                continue;
            }
            let Some(root) = self.instantiate(PREFAB.0, PREFAB.1, PREFAB.2) else { continue };
            self.ui.set_active(root, true);
            let (digits, parts) = if s.great { GREAT } else { SMALL };
            let anim = if !s.great {
                1
            } else if s.again {
                3
            } else {
                2
            };
            self.animate(Some(root), "anim", anim);
            for part in parts {
                let node = self.below(Some(root), part);
                self.counter_in(&nodes.digits, digits, node, i64::from(s.value));
            }
            // (Nothing shows before its motion begins.)
            for part in SMALL.1.into_iter().chain(GREAT.1) {
                self.turn_on(self.below(Some(root), part), false);
            }
            nodes.shown.push((s.id, root));
        }
        self.sums = nodes;
    }
}
