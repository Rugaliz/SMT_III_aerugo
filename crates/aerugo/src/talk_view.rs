//! The message windows: the talk window prefab and what the message system changes on it.

use aerugo_sim::message::{ANSWER_SLOTS, LINES_PER_WINDOW, MessageView, WINDOW_COUNT};
use aerugo_ui::NodeId;

use crate::title_view::TitleScreens;

/// The talk window prefab: western languages and the others.
const PREFAB_WESTERN: &str = "talkUI_oubei";
const PREFAB_OTHER: &str = "talkUI";
const PREFAB_BUNDLE: &str = "common";
const PREFAB_DIR: &str = "dds3data/UI";
/// Speaker window local x: western languages, others.
const SPEAKER_X_WESTERN: f32 = 183.0;
const SPEAKER_X_OTHER: f32 = 526.0;
/// Speaker name layout: child alignment of its row (middle left for western languages, middle centre
/// otherwise) and its pivot.
const SPEAKER_ALIGN_WESTERN: i32 = 3;
const SPEAKER_ALIGN_OTHER: i32 = 4;
const SPEAKER_PIVOT: [f32; 2] = [0.0, 0.5];
/// Text line alignment for western languages: middle left.
const LINE_ALIGN_WESTERN: u32 = 0x201;
/// Text line width and x offset by language (Japanese, English, French, Italian, German, Spanish, Chinese,
/// Korean).
pub const LINE_WIDTH: [f32; 8] = [1747.0, 1494.0, 1494.0, 1494.0, 1494.0, 1494.0, 1747.0, 1747.0];
pub const LINE_X_OFFSET: [f32; 8] = [0.0; 8];

/// Handles of the talk window objects.
#[derive(Clone, Debug, Default)]
pub struct TalkNodes {
    owner: Option<NodeId>,
    windows: [Option<NodeId>; WINDOW_COUNT],
    /// Text lines of the two talk windows.
    lines: [[Option<NodeId>; LINES_PER_WINDOW]; 2],
    ok: [Option<NodeId>; 2],
    speaker: Option<NodeId>,
    /// Answer objects of the two choice windows.
    answers: [[Option<NodeId>; ANSWER_SLOTS]; 2],
}

/// Answer object names: western languages and the others.
fn answer_name(western: bool, slot: usize) -> String {
    if western {
        format!("choice_answer_oubei{:02}", slot + 1)
    } else {
        format!("choice_answer{:02}", slot + 1)
    }
}

fn western(language: usize) -> bool {
    (1..=5).contains(&language)
}

impl TitleScreens {
    /// Build the message windows (at boot).
    pub fn load_talk_windows(&mut self) {
        let lang = self.language();
        let prefab = if western(lang) { PREFAB_WESTERN } else { PREFAB_OTHER };
        let Some(owner) = self.instantiate(PREFAB_BUNDLE, PREFAB_DIR, prefab) else {
            return;
        };
        let ui = &mut self.ui;
        ui.node_mut(owner).name = "talkUI".to_string();
        let mut t = TalkNodes { owner: Some(owner), ..Default::default() };
        let children = ui.node(owner).children.clone();
        for (i, &c) in children.iter().enumerate().take(WINDOW_COUNT) {
            t.windows[i] = Some(c);
            if i % 3 == 0 {
                for line in 0..LINES_PER_WINDOW {
                    t.lines[i / 3][line] = ui.find(c, &format!("talk_window/Text{:02}TM", line + 1));
                }
                t.ok[i / 3] = ui.find(c, "ok");
            }
            if i % 3 == 2 {
                for slot in 0..ANSWER_SLOTS {
                    t.answers[i / 3][slot] = ui.child(c, &answer_name(western(lang), slot));
                }
            }
        }
        if children.len() < WINDOW_COUNT {
            log::error!("talk window prefab has {} windows, not {WINDOW_COUNT}", children.len());
        }
        // The speaker name of the first window pair.
        let speaker_window = t.windows[1];
        t.speaker = speaker_window.and_then(|w| ui.find(w, "name_window/TextTM"));
        // Layout set-up of the original's line breaking (the parts known so far).
        if let Some(w) = speaker_window {
            let p = ui.local_position(w);
            let x = if western(lang) { SPEAKER_X_WESTERN } else { SPEAKER_X_OTHER };
            ui.set_local_position(w, [x, p[1], p[2]]);
            if let Some(name) = ui.find(w, "name_window") {
                let n = ui.node_mut(name);
                n.transform.pivot = SPEAKER_PIVOT;
                if let Some(g) = n.layout_group.as_mut() {
                    g.child_alignment =
                        if western(lang) { SPEAKER_ALIGN_WESTERN } else { SPEAKER_ALIGN_OTHER };
                }
            }
        }
        let (width, dx) = (LINE_WIDTH.get(lang).copied(), LINE_X_OFFSET.get(lang).copied());
        for id in t.lines.iter().flatten().flatten() {
            if western(lang)
                && let Some(text) = ui.node_mut(*id).text.as_mut()
            {
                text.style.alignment = LINE_ALIGN_WESTERN;
            }
            if let (Some(w), Some(dx)) = (width, dx) {
                let p = ui.local_position(*id);
                ui.set_local_position(*id, [p[0] + dx, p[1], p[2]]);
                ui.node_mut(*id).transform.size_delta[0] = w;
            }
        }
        self.talk = Some(t);
    }

    /// The text component the message line breaking measures with: the first line of the first window.
    pub fn wrap_text(&self) -> Option<aerugo_ui::Text> {
        self.talk_node(|t| t.lines[0][0]).and_then(|n| self.ui.text(n).cloned())
    }

    fn answer(&self, i: usize, slot: usize) -> Option<NodeId> {
        self.talk_node(|t| t.answers.get(i / 3).and_then(|a| a.get(slot)).copied().flatten())
    }

    /// The first active text below (or at) `id`, in hierarchy order.
    fn first_text(&self, id: NodeId) -> Option<NodeId> {
        if !self.ui.active_self(id) {
            return None;
        }
        if self.ui.text(id).is_some_and(|t| t.enabled) {
            return Some(id);
        }
        self.ui.node(id).children.iter().find_map(|&c| self.first_text(c))
    }

    /// The answer's text: the first active text below it; while the answer itself is inactive (being set up),
    /// its `answer01TM` text.
    fn first_text_or_named(&self, answer: NodeId) -> Option<NodeId> {
        if self.ui.active_self(answer) {
            self.first_text(answer)
        } else {
            self.ui.child(answer, "answer01TM")
        }
    }

    fn talk_node(&self, f: impl Fn(&TalkNodes) -> Option<NodeId>) -> Option<NodeId> {
        self.talk.as_ref().and_then(f)
    }
}

/// Where the talk windows' panels are, and where the screen's top is for those that scripts place.
const PANEL_Y: f32 = -352.0;
const PANEL_TOP: f32 = 380.0;

impl MessageView for TitleScreens {
    fn owner_active(&self) -> bool {
        self.talk_node(|t| t.owner).is_some_and(|n| self.ui.active_self(n))
    }

    fn set_owner_active(&mut self, active: bool) {
        if let Some(n) = self.talk_node(|t| t.owner) {
            self.ui.set_active(n, active);
        }
    }

    fn window_active(&self, i: usize) -> bool {
        self.talk_node(|t| t.windows.get(i).copied().flatten()).is_some_and(|n| self.ui.active_self(n))
    }

    fn set_window_active(&mut self, i: usize, active: bool) {
        if let Some(n) = self.talk_node(|t| t.windows.get(i).copied().flatten()) {
            self.ui.set_active(n, active);
        }
    }

    fn window_alpha(&self, i: usize) -> f32 {
        self.talk_node(|t| t.windows.get(i).copied().flatten())
            .and_then(|n| self.ui.node(n).canvas_group.as_ref().map(|g| g.alpha))
            .unwrap_or(1.0)
    }

    fn set_window_alpha(&mut self, i: usize, alpha: f32) {
        if let Some(n) = self.talk_node(|t| t.windows.get(i).copied().flatten())
            && let Some(g) = self.ui.node_mut(n).canvas_group.as_mut()
        {
            g.alpha = alpha;
        }
    }

    fn set_ok(&mut self, i: usize, shown: bool, x: f32) {
        let Some(n) = self.talk_node(|t| t.ok.get(i).copied().flatten()) else {
            return;
        };
        self.ui.set_active(n, shown);
        if shown {
            let p = self.ui.local_position(n);
            self.ui.set_local_position(n, [x, p[1], p[2]]);
        }
    }

    fn set_line(&mut self, i: usize, line: usize, text: &str) {
        if let Some(n) = self.talk_node(|t| t.lines.get(i).and_then(|l| l.get(line)).copied().flatten()) {
            self.ui.set_text(n, text);
        }
    }

    fn set_speaker_text(&mut self, text: &str) {
        if let Some(n) = self.talk_node(|t| t.speaker) {
            self.ui.set_text(n, text);
        }
    }

    fn place_window(&mut self, i: usize, down: Option<f32>) {
        let window = self.talk_node(|t| t.windows.get(i).copied().flatten());
        let Some(n) = window.and_then(|n| self.ui.node(n).children.first().copied()) else { return };
        let height = self.ui.node(n).transform.size_delta[1];
        let p = self.ui.local_position(n);
        let y = down.map_or(PANEL_Y, |y| PANEL_TOP - (y + height * 0.5));
        self.ui.set_local_position(n, [p[0], y, p[2]]);
        if let Some(picture) = &mut self.ui.node_mut(n).image {
            picture.enabled = down.is_none();
        }
    }

    fn set_window_position(&mut self, i: usize, pos: [f32; 2]) {
        if let Some(n) = self.talk_node(|t| t.windows.get(i).copied().flatten()) {
            self.ui.node_mut(n).transform.anchored_position = pos;
        }
    }

    fn answer_exists(&self, i: usize, slot: usize) -> bool {
        self.answer(i, slot).is_some()
    }

    fn answer_active(&self, i: usize, slot: usize) -> bool {
        self.answer(i, slot).is_some_and(|n| self.ui.active_self(n))
    }

    fn set_answer_active(&mut self, i: usize, slot: usize, active: bool) {
        if let Some(n) = self.answer(i, slot) {
            self.ui.set_active(n, active);
        }
    }

    fn answer_text(&self, i: usize, slot: usize) -> String {
        self.answer(i, slot)
            .and_then(|n| self.first_text_or_named(n))
            .and_then(|n| self.ui.text(n).map(|t| t.text.clone()))
            .unwrap_or_default()
    }

    fn set_answer_text(&mut self, i: usize, slot: usize, text: &str) {
        if let Some(n) = self.answer(i, slot).and_then(|n| self.first_text_or_named(n)) {
            self.ui.set_text(n, text);
        }
    }

    fn set_answer_cursor(&mut self, i: usize, slot: usize, on: bool, western: bool) {
        let Some(a) = self.answer(i, slot) else { return };
        if western && let Some(c) = self.ui.child(a, "cursur") {
            self.ui.set_active(c, on);
        }
        if let Some(c) = self.ui.child(a, "choice_cursur") {
            self.ui.set_active(c, on);
        }
    }
}
