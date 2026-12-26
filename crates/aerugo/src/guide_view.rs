//! The button hints at the bottom of the screen: sets of pictures and what they do. With the keyboard the pictures are
//! keys with their names.

use std::collections::HashMap;

use aerugo_sim::guide::{self, Guide};
use aerugo_ui::tex_switch::controller_texture;
use aerugo_ui::{NodeId, Sprite};

use crate::config_view::{CONTROLLER, KEY_LONG, KEY_PICTURES, KEY_SHORT, KEYS_DRAWN, PAD_PICTURES};
use crate::title_view::TitleScreens;

/// The object in the game's scene, and its animator's number.
const PATH: [&str; 3] = ["Canvas_UI", "fieldUI", "buttonguide01"];
const ANIMATION: &str = "fbuttonguide";
/// The list of what each set shows.
const LIST: (&str, &str) = ("common", "dds3data/UI/ButtonGuideList.asset");
/// Sets in a hint, and pictures in a set.
const SETS: usize = 5;
const PICTURES: usize = 4;
/// A key's face with its name, short and long.
const KEY_DIR: &str = "dds3data/UI/keyboard";
const KEY_FACES: [&str; 2] = ["kb_base01", "kb_base02"];

/// A set: its pictures' numbers (0: none) and its text.
type Set = ([i32; 2], String);

#[derive(Debug, Default)]
pub(crate) struct GuideNodes {
    root: Option<NodeId>,
    sets: HashMap<String, Vec<Set>>,
    pictures: HashMap<String, Sprite>,
    drawn: Guide,
    /// Drawn for a gamepad, and with which keys.
    pad: bool,
    keys: Vec<i32>,
}

impl TitleScreens {
    /// Show the hints as they are now. `keys`: the keyboard's settings; `pad`: a gamepad is used.
    pub(crate) fn show_guide(&mut self, g: &Guide, keys: &[i32], pad: bool, text: &dyn Fn(&str) -> String) {
        if self.guide.is_none() {
            if g.animation == guide::HIDDEN {
                return;
            }
            self.guide = Some(self.load_guide());
        }
        let Some(mut w) = self.guide.take() else { return };
        if let Some(root) = w.root {
            let other =
                w.drawn.name != g.name || w.drawn.context != g.context || w.pad != pad || w.keys != keys;
            if other && g.animation != guide::HIDDEN {
                (w.pad, w.keys) = (pad, keys.to_vec());
                self.fill_guide(root, &w, g, text);
            }
            if w.drawn.animation != g.animation {
                self.ui.set_active(root, true);
                self.ui.set_animator_int(root, ANIMATION, g.animation);
            }
        }
        if g.animation != guide::HIDDEN {
            w.drawn = g.clone();
        }
        w.drawn.animation = g.animation;
        self.guide = Some(w);
    }

    fn load_guide(&mut self) -> GuideNodes {
        let mut w = GuideNodes { root: self.instantiate_scene(&PATH), ..GuideNodes::default() };
        // The object comes with its place in the scene; only the hint itself is wanted.
        w.root = w.root.and_then(|r| self.ui.child(r, PATH[2]).or(Some(r)));
        let (bundle, path) = controller_texture(PAD_PICTURES, self.language(), CONTROLLER);
        for (bundle, path) in [("common", KEY_PICTURES), (bundle.as_str(), path.as_str())] {
            for s in self.pictures(bundle, path) {
                w.pictures.insert(s.name.clone(), s);
            }
        }
        let list = self.assets.borrow_mut().object(LIST.0, LIST.1);
        match list {
            Ok(v) => {
                for g in v["_guideData"].as_array().into_iter().flatten() {
                    let sets = g["_guideSet"].as_array().into_iter().flatten().map(|s| {
                        let n = |k: &str| s[k].as_i64().unwrap_or(0) as i32;
                        ([n("button1"), n("button2")], s["text"].as_str().unwrap_or_default().to_string())
                    });
                    w.sets.insert(g["_category"].as_str().unwrap_or_default().to_string(), sets.collect());
                }
            }
            Err(e) => log::error!("button hints: {e:#}"),
        }
        w
    }

    fn fill_guide(&mut self, root: NodeId, w: &GuideNodes, g: &Guide, localize: &dyn Fn(&str) -> String) {
        let empty = Vec::new();
        let sets = w.sets.get(g.name).unwrap_or(&empty);
        for i in 0..SETS {
            let Some(node) = self.ui.find(root, &format!("guide/buttonguide_set{:02}", i + 1)) else {
                continue;
            };
            let none = ([0; 2], String::new());
            let (icons, text) = sets.get(i).unwrap_or(&none);
            self.ui.set_active(node, icons[0] > 0);
            let mut buttons: Vec<String> = icons.iter().flat_map(|&n| guide::buttons(n)).collect();
            buttons.truncate(PICTURES);
            for k in 0..PICTURES {
                let Some(p) = self.ui.find(node, &format!("button{:02}", k + 1)) else { continue };
                let shown = buttons.get(k).is_some_and(|b| self.draw_button(p, b, w, g.context));
                self.ui.set_active(p, shown);
            }
            let text = aerugo_sim::title::color_tag(&localize(text), 0);
            if let Some(t) = self.ui.find(node, "guidetext/Text_buttonTM") {
                self.ui.set_text(t, &text);
            }
        }
    }

    /// Draw a button on picture `p`; false if nothing stands for it.
    fn draw_button(&mut self, p: NodeId, button: &str, w: &GuideNodes, context: i32) -> bool {
        for face in KEY_FACES {
            if let Some(f) = self.ui.find(p, face) {
                self.ui.set_active(f, false);
            }
        }
        let picture = if w.pad {
            format!("buttonguide_{button}")
        } else {
            let name = self.key_names.get(&guide::key(button, context, &w.keys)).cloned().unwrap_or_default();
            if name.is_empty() {
                return false;
            }
            match KEYS_DRAWN.iter().find(|k| k.0 == name) {
                Some(k) => k.1.to_string(),
                None => {
                    let long = usize::from(name.chars().count() > 1);
                    if self.ui.find(p, KEY_FACES[long]).is_none() {
                        self.instantiate_at(p, "common", KEY_DIR, KEY_FACES[long]);
                    }
                    if let Some(f) = self.ui.find(p, KEY_FACES[long]) {
                        self.ui.set_active(f, true);
                        self.ui.set_text(f, &name);
                    }
                    [KEY_SHORT, KEY_LONG][long].to_string()
                }
            }
        };
        let Some(sprite) = w.pictures.get(&picture).cloned() else {
            log::debug!("button hints: no picture {picture}");
            return false;
        };
        let width = sprite.rect[2];
        self.ui.set_sprite(p, sprite);
        self.ui.set_native_size(p);
        self.ui.set_min_width(p, width);
        true
    }
}
