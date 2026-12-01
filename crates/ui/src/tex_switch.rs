//! Per-language textures on interface images: an image marked with a texture path takes, when created, the
//! sprite of the same name from that texture's version for the current language.

use crate::tree::{NodeId, Sprite, UiTree};

/// An image's texture switch, as set up on the object.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TexSwitch {
    /// Container path of the texture in its default (Japanese) version.
    pub tex_path: String,
    /// The texture also differs per controller.
    pub per_controller: bool,
    /// The image shows a controller button icon.
    pub button_icon: bool,
    pub no_keyboard: bool,
}

/// Language suffixes, by language number (other numbers use English).
const LANGUAGE_SUFFIXES: [&str; 8] = ["_ja", "_en", "_fr", "_it", "_de", "_es", "_zh", "_ko"];
/// Bundle name prefix of the interface textures.
const BUNDLE_PREFIX: &str = "ui_tex";
/// The folder and file suffix of the default version, replaced by the language's.
const DEFAULT_FOLDER: &str = "tex/";
const DEFAULT_SUFFIX: &str = "_ja.";
/// Minimum width given to a laid-out image after its sprite is replaced.
const SWITCHED_MIN_WIDTH: f32 = 48.0;

/// A node's local position on each axis by language, where it depends on it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LanguagePosition {
    pub axes: [Option<[f32; 8]>; 2],
}

/// The bundle and container path of `tex_path`'s version for language `lang` (without controller variants).
pub fn language_texture(tex_path: &str, lang: usize) -> Option<(String, String)> {
    if tex_path.is_empty() {
        return None;
    }
    let suffix = LANGUAGE_SUFFIXES.get(lang).copied().unwrap_or("_en");
    let bundle = format!("{BUNDLE_PREFIX}{suffix}");
    let path = tex_path
        .replace(DEFAULT_FOLDER, &format!("tex{suffix}/"))
        .replace(DEFAULT_SUFFIX, &format!("{suffix}."));
    Some((bundle, path))
}

/// Likewise, for a controller whose pictures go by `controller`.
pub fn controller_texture(tex_path: &str, lang: usize, controller: &str) -> (String, String) {
    let suffix = LANGUAGE_SUFFIXES.get(lang).copied().unwrap_or("_en");
    let bundle = format!("{BUNDLE_PREFIX}_{controller}{suffix}");
    let path = tex_path
        .replace(DEFAULT_FOLDER, &format!("tex{suffix}/{controller}/"))
        .replace(DEFAULT_SUFFIX, &format!("{suffix}_{controller}."));
    (bundle, path)
}

impl UiTree {
    /// Apply the texture switches and positions of the objects below `root` for language `lang`; `load` gives the sprites of
    /// a texture (bundle, container path).
    pub fn switch_textures(
        &mut self,
        root: NodeId,
        lang: usize,
        load: &mut dyn FnMut(&str, &str) -> Option<Vec<Sprite>>,
    ) {
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            stack.extend(self.node(id).children.iter().copied());
            if let Some(l) = self.node(id).language_position.clone() {
                let mut p = self.local_position(id);
                for (p, axis) in p.iter_mut().zip(&l.axes) {
                    if let Some(&v) = axis.as_ref().and_then(|a| a.get(lang)) {
                        *p = v;
                    }
                }
                self.set_local_position(id, p);
            }
            let Some(sw) = self.node(id).tex_switch.clone() else { continue };
            if sw.button_icon || sw.per_controller {
                log::debug!("{}: controller-specific textures are not supported yet", self.node(id).name);
                continue;
            }
            let Some((bundle, path)) = language_texture(&sw.tex_path, lang) else { continue };
            let Some(sprites) = load(&bundle, &path) else { continue };
            if sw.no_keyboard || sprites.is_empty() {
                continue;
            }
            let Some(img) = self.node(id).image.as_ref() else { continue };
            // The current sprite's name picks the replacement; an image without a sprite takes the first.
            let replacement = match img.sprite {
                Some(si) => {
                    let name = &self.sprites[si].name;
                    sprites.iter().find(|s| &s.name == name).cloned()
                }
                None => sprites.first().cloned(),
            };
            let Some(sprite) = replacement else { continue };
            let si = self.sprites.len();
            self.sprites.push(sprite);
            let n = self.node_mut(id);
            if let Some(img) = &mut n.image {
                img.sprite = Some(si);
            }
            if let Some(le) = &mut n.layout_element {
                le.min[0] = SWITCHED_MIN_WIDTH;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_paths() {
        let p = "Assets/AssetBundle/AssetData/dds3data/UI/tex/fiction_ja.png";
        assert_eq!(
            language_texture(p, 1),
            Some((
                "ui_tex_en".to_string(),
                "Assets/AssetBundle/AssetData/dds3data/UI/tex_en/fiction_en.png".to_string()
            ))
        );
        assert_eq!(
            language_texture(p, 0).unwrap().1,
            "Assets/AssetBundle/AssetData/dds3data/UI/tex_ja/fiction_ja.png"
        );
        assert_eq!(language_texture("", 1), None);
    }
}
