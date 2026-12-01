//! The credits' screen.

use aerugo_sim::credits::{CreditsView, KINDS, TEXTS};
use aerugo_ui::{AssetRef, NodeId};

use crate::title_view::TitleScreens;

const PREFAB: &str = "staffUI";
const PREFAB_BUNDLE: &str = "staff";
const PREFAB_DIR: &str = "dds3data/staff";
/// The texts' objects: their folder and name by kind.
const OBJECTS: [(&str, &str); KINDS] =
    [("JobNameTM", "job_name"), ("StaffNameTM", "staff_name"), ("CenterNameTM", "center_name")];
const LOGO: &str = "HWZLogo";
const OTHER_LOGO: &str = "CapcomLogo";
/// A choice of endings, not shown.
const CHOICE: &str = "debugMenu";
/// Their font, for western languages and Chinese, and for others.
const FONTS: [&str; 2] = ["font-en", "font-ja"];
const FONT: &str = "EndCredit/FOT-TelopMinPro-B SDF";
const WESTERN: std::ops::RangeInclusive<usize> = 1..=6;

#[derive(Debug)]
pub struct CreditsNodes {
    root: NodeId,
    texts: [Vec<Option<NodeId>>; KINDS],
}

impl TitleScreens {
    fn credits_text(&self, kind: usize, index: usize) -> Option<NodeId> {
        self.credits.as_ref()?.texts[kind].get(index).copied().flatten()
    }

    fn credits_font(&self) -> Option<AssetRef> {
        let bundle = FONTS[usize::from(!WESTERN.contains(&self.language()))];
        let want = format!("assets/assetbundle/assetdata/{bundle}/{FONT}.asset").to_lowercase();
        let mut assets = self.assets.borrow_mut();
        let ar = assets.bundle(bundle).inspect_err(|e| log::error!("{e:#}")).ok()?;
        let mut refs = ar.container.iter().filter(|(p, _)| p.to_lowercase() == want).map(|(_, r)| *r);
        let r = refs.find(|r| {
            let Ok(sf) = ar.serialized(r.node) else { return false };
            sf.objects.iter().any(|o| o.path_id == r.path_id && sf.class_name(o) == "MonoBehaviour")
        })?;
        Some(AssetRef { file: ar.bundle.nodes[r.node].path.as_str().into(), path_id: r.path_id })
    }
}

impl CreditsView for TitleScreens {
    fn load(&mut self) {
        let Some(root) = self.instantiate(PREFAB_BUNDLE, PREFAB_DIR, PREFAB) else { return };
        let font = self.credits_font();
        if font.is_none() {
            log::error!("the credits' font is not found");
        }
        let texts = std::array::from_fn(|kind| {
            let (folder, name) = OBJECTS[kind];
            (0..TEXTS[kind]).map(|i| self.ui.find(root, &format!("{folder}/{name}{i}"))).collect()
        });
        for &n in texts.iter().flat_map(|t: &Vec<Option<NodeId>>| t.iter().flatten()) {
            if let (Some(t), Some(font)) = (&mut self.ui.node_mut(n).text, &font) {
                (t.font, t.material, t.change_font) = (Some(font.clone()), None, false);
            }
        }
        for (object, shown) in [(LOGO, true), (OTHER_LOGO, false), (CHOICE, false)] {
            if let Some(n) = self.ui.find(root, object) {
                self.ui.set_active(n, shown);
            }
        }
        self.credits = Some(CreditsNodes { root, texts });
    }

    fn unload(&mut self) {
        if let Some(c) = self.credits.take() {
            self.ui.destroy(c.root);
        }
    }

    fn set_text(&mut self, kind: usize, index: usize, text: &str, pos: [f32; 2]) {
        if let Some(n) = self.credits_text(kind, index) {
            self.ui.set_text(n, text);
        }
        self.place_text(kind, index, pos);
    }

    fn place_text(&mut self, kind: usize, index: usize, [x, y]: [f32; 2]) {
        if let Some(n) = self.credits_text(kind, index) {
            let z = self.ui.local_position(n)[2];
            self.ui.set_local_position(n, [x, y, z]);
        }
    }

    fn place_logo(&mut self, [x, y]: [f32; 2]) {
        if let Some(n) = self.credits.as_ref().and_then(|c| self.ui.find(c.root, LOGO)) {
            let z = self.ui.local_position(n)[2];
            self.ui.set_local_position(n, [x, y, z]);
        }
    }
}
