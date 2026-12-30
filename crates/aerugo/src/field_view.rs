//! What the field shows on the interface: the title of a place on entering it.

use aerugo_sim::camp::Shown;
use aerugo_sim::facility::PlaceScreen;
use aerugo_sim::field::FieldView;
use aerugo_sim::picture::PicturePlace;
use aerugo_sim::terminal::TerminalScreen;
use aerugo_ui::Color;
use aerugo_ui::NodeId;
use aerugo_ui::localize::LANGUAGE_TAGS;
use aerugo_ui::{load_sprites, load_texture};

use crate::title_view::TitleScreens;

const BUNDLE: &str = "common";
const DIR: &str = "dds3data/UI";
const PREFAB: &str = "fldName";
/// The card for places entered for the first time, and the one for a few fields of their own.
const FIRST: &str = "fareain_1st";
const FIRST_SPECIAL: &str = "fareain_1st_amara";
const CARDS: [&str; 3] = ["fareain_2nd", FIRST, FIRST_SPECIAL];
/// The images that show the name.
const NAMES: [&str; 2] = ["areaname", "areaname_g"];

/// The place title's objects.
#[derive(Clone, Copy, Debug)]
pub struct PlaceTitle {
    root: NodeId,
    card: Option<NodeId>,
}

/// The prompt in the game's scene, and its text.
const PROMPT: [&str; 3] = ["Canvas_UI", "fieldUI", "fannounce"];
/// The panel telling where the player is, and its text.
const LOCATION: [&str; 3] = ["Canvas_UI", "fieldUI", "flocation"];
const LOCATION_TEXT: &str = "stretch/TextTM";
/// Where the place panel stands before it slides.
const LOCATION_AT: [f32; 2] = [1920.0, -46.0];
/// The moon panel, where it stands before it slides, and its animator's phase.
const MOON: [&str; 3] = ["Canvas_UI", "fieldUI", "moon"];
const MOON_AT: [f32; 2] = [40.0, -36.0];
const MOON_PHASE: &str = "moon";
const PROMPT_TEXT: &str = "guidetext/TextTM";

fn picture_node(pictures: &[NodeId], picture: i32) -> Option<NodeId> {
    usize::try_from(picture).ok()?.checked_sub(1).and_then(|i| pictures.get(i)).copied()
}

/// The frame some events' pictures stand in.
const FRAME: (&str, &str) =
    ("common", "Assets/AssetBundle/AssetData/dds3data/UI/event_frame/event_frame.png");

impl FieldView for TitleScreens {
    fn show_camp(&mut self, shown: Option<Shown>) {
        self.draw_camp(shown);
    }

    fn show_map(&mut self, map: Option<&aerugo_sim::map_screen::MapShown>) {
        self.draw_map(map);
    }

    fn show_terminal(&mut self, screen: Option<&TerminalScreen>) {
        self.draw_terminal(screen);
    }

    fn show_picture_frame(&mut self, shown: bool) {
        if !shown {
            if let Some(n) = self.picture_frame.take() {
                self.ui.destroy(n);
            }
        } else if self.picture_frame.is_none() {
            let sprite = {
                let mut a = self.assets.borrow_mut();
                a.bundle(FRAME.0).and_then(|ar| load_texture(ar, FRAME.0, FRAME.1))
            };
            match sprite {
                Ok(sprite) => {
                    let root = self.ui.root();
                    let n = self.ui.add_image("frame", root, sprite);
                    self.ui.move_first(n);
                    self.picture_frame = Some(n);
                }
                Err(e) => log::error!("the pictures' frame: {e:#}"),
            }
        }
    }

    fn show_sums(&mut self, sums: Option<&[aerugo_sim::pipe_game::Sum]>) {
        self.draw_sums(sums);
    }

    fn show_puzzle(&mut self, screen: Option<&aerugo_sim::puzzle_game::PuzzleScreen>) {
        self.draw_puzzle(screen);
    }

    fn show_place(&mut self, screen: Option<&PlaceScreen>) {
        self.draw_place(screen);
    }

    fn show_prompt(&mut self, text: &str) {
        if self.prompt.is_none() {
            let root = self.instantiate_scene(&PROMPT);
            self.prompt = root.and_then(|r| self.ui.child(r, PROMPT[2]));
        }
        let Some(p) = self.prompt else { return };
        self.ui.set_active(p, true);
        if let Some(t) = self.ui.find(p, PROMPT_TEXT) {
            self.ui.set_text(t, text);
        }
    }

    fn hide_prompt(&mut self) {
        if let Some(p) = self.prompt {
            self.ui.set_active(p, false);
        }
    }

    fn show_location(&mut self, text: Option<&str>, [x, y]: [i32; 2]) {
        if self.location.is_none() && text.is_some() {
            let root = self.instantiate_scene(&LOCATION);
            self.location = root.and_then(|r| self.ui.child(r, LOCATION[2]));
        }
        let Some(p) = self.location else { return };
        if self.location_shown != text.is_some() {
            self.location_shown = text.is_some();
            self.ui.set_active(p, self.location_shown);
        }
        if let Some(text) = text {
            let [bx, by] = LOCATION_AT;
            self.ui.set_local_position(p, [bx + x as f32, by + y as f32, 0.0]);
            if let Some(t) = self.ui.find(p, LOCATION_TEXT) {
                self.ui.set_text(t, text);
            }
        }
    }

    fn show_moon(&mut self, at: Option<([i32; 2], i32)>) {
        if self.moon.is_none() && at.is_some() {
            let root = self.instantiate_scene(&MOON);
            self.moon = root.and_then(|r| self.ui.child(r, MOON[2]));
        }
        let Some(m) = self.moon else { return };
        self.ui.set_active(m, at.is_some());
        if let Some(([x, y], phase)) = at {
            let [bx, by] = MOON_AT;
            self.ui.set_local_position(m, [bx + x as f32, by + y as f32, 0.0]);
            self.ui.set_animator_int(m, MOON_PHASE, phase);
        }
    }

    fn load_picture(&mut self, bundle: &str, path: &str) -> i32 {
        let asset = format!("Assets/AssetBundle/AssetData/{path}.png");
        let sprites = {
            let mut a = self.assets.borrow_mut();
            a.bundle(bundle).and_then(|ar| load_sprites(ar, bundle, &asset))
        };
        let sprites = sprites.map(|s| {
            let count = s.len();
            (count, s.into_iter().next())
        });
        let (count, sprite) = match sprites {
            Ok((count, Some(s))) => (count, s),
            Ok((_, None)) => {
                log::error!("picture {path} has no image");
                return 0;
            }
            Err(e) => {
                log::error!("picture {path}: {e:#}");
                return 0;
            }
        };
        let root = self.ui.root();
        let node = self.ui.add_image("picture", root, sprite);
        // Behind the rest of the interface.
        self.ui.move_first(node);
        self.ui.set_active(node, false);
        self.pictures.push(node);
        self.picture_images.push((count, None));
        self.pictures.len() as i32
    }

    fn picture_size(&self, picture: i32) -> Option<(usize, [f32; 2])> {
        let n = picture_node(&self.pictures, picture).filter(|&n| self.ui.is_alive(n))?;
        let count = usize::try_from(picture - 1).ok().and_then(|i| self.picture_images.get(i))?.0;
        Some((count, self.ui.node(n).transform.size_delta))
    }

    fn place_picture(&mut self, picture: i32, at: PicturePlace) {
        let Some(n) = picture_node(&self.pictures, picture).filter(|&n| self.ui.is_alive(n)) else { return };
        // Anchored and turned about its top left corner, from the screen's top left.
        let t = &mut self.ui.node_mut(n).transform;
        (t.anchor_min, t.anchor_max, t.pivot) = ([0.0, 1.0], [0.0, 1.0], [0.0, 1.0]);
        t.anchored_position = [at.top_left[0], -at.top_left[1]];
        t.local_scale = [at.scale, at.scale, 1.0];
        self.ui.set_image_color(n, Color::new(1.0, 1.0, 1.0, at.alpha));
        // Deeper pictures over shallower ones, all behind the rest of the interface.
        let i = (picture - 1) as usize;
        if self.picture_images[i].1 != Some(at.depth) {
            self.picture_images[i].1 = Some(at.depth);
            let mut order: Vec<(i32, NodeId)> = (0..self.pictures.len())
                .filter(|&k| self.ui.is_alive(self.pictures[k]))
                .map(|k| (self.picture_images[k].1.unwrap_or(0), self.pictures[k]))
                .collect();
            order.sort_by_key(|o| std::cmp::Reverse(o.0));
            for (_, node) in order {
                self.ui.move_first(node);
            }
        }
    }

    fn show_picture(&mut self, picture: i32, shown: bool) {
        if let Some(n) = picture_node(&self.pictures, picture).filter(|&n| self.ui.is_alive(n)) {
            self.ui.set_active(n, shown);
        }
    }

    fn remove_picture(&mut self, picture: i32) {
        if let Some(n) = picture_node(&self.pictures, picture).filter(|&n| self.ui.is_alive(n)) {
            self.ui.destroy(n);
        }
    }

    fn remove_pictures(&mut self) {
        for i in 1..=self.pictures.len() as i32 {
            self.remove_picture(i);
        }
        self.pictures.clear();
        self.picture_images.clear();
    }

    fn create_place_title(&mut self) -> bool {
        self.destroy_place_title();
        let Some(root) = self.instantiate(BUNDLE, DIR, PREFAB) else { return false };
        for name in CARDS {
            if let Some(n) = self.ui.child(root, name) {
                self.ui.set_active(n, false);
            }
        }
        self.place_title = Some(PlaceTitle { root, card: None });
        true
    }

    fn set_place_title(&mut self, place: i32, special: bool) {
        let Some(t) = self.place_title else { return };
        let card = self.ui.child(t.root, if special { FIRST_SPECIAL } else { FIRST });
        self.place_title = Some(PlaceTitle { card, ..t });
        let tag = LANGUAGE_TAGS[self.language()].to_lowercase();
        let bundle = format!("ui_tex_{tag}");
        let path =
            format!("Assets/AssetBundle/AssetData/dds3data/UI/tex_{tag}/areain/areain1st_{place:03}.png");
        let sprites = {
            let mut a = self.assets.borrow_mut();
            a.bundle(&bundle).and_then(|ar| load_sprites(ar, &bundle, &path))
        };
        let sprite = match sprites.map(|s| s.into_iter().next()) {
            Ok(Some(s)) => s,
            Ok(None) => return log::warn!("place title {place} has no picture"),
            Err(e) => return log::warn!("place title {place}: {e:#}"),
        };
        for name in NAMES {
            if let Some(n) = card.and_then(|c| self.ui.child(c, name)) {
                self.ui.set_sprite(n, sprite.clone());
                self.ui.set_native_size(n);
            }
        }
    }

    fn play_place_title(&mut self) {
        if let Some(card) = self.place_title.and_then(|t| t.card) {
            self.ui.set_active(card, true);
            self.ui.play_clip(card, FIRST);
        }
    }

    fn place_title_playing(&self) -> bool {
        self.place_title.and_then(|t| t.card).is_some_and(|c| self.ui.clip_playing(c))
    }

    fn destroy_place_title(&mut self) {
        if let Some(t) = self.place_title.take() {
            self.ui.destroy(t.root);
        }
    }
}
