//! Loading UI object trees from the game's asset bundles.

use std::collections::HashMap;
use std::rc::Rc;

use aerugo_unity::{Archive, ObjRef, ReadOpts, SerializedFile, ValueReader};
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;

use crate::anim::AnimatorDef;
use crate::clip_player::{ClipPlayer, SimpleClip};
use crate::color::Color;
use crate::layout::{CanvasGroup, LayoutElement, LayoutGroup, SizeFitter};
use crate::tex_switch::{LanguagePosition, TexSwitch};
use crate::text::TextStyle;
use crate::tree::{AssetRef, Image, ImageMaterial, Levels, RectTransform, Sprite, Text};

/// A texture inside a bundle: the bundle's name and the object.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TextureRef {
    pub bundle: Rc<str>,
    pub obj: ObjRef,
}

/// One node of a loaded prefab. Indices refer to [`Prefab::nodes`].
#[derive(Clone, Debug)]
pub struct PrefabNode {
    pub name: String,
    pub active: bool,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub transform: RectTransform,
    pub image: Option<Image>,
    pub text: Option<Text>,
    pub animator: Option<Rc<AnimatorDef>>,
    /// Clips the object can play.
    pub clips: Option<ClipPlayer>,
    pub canvas_group: Option<CanvasGroup>,
    pub layout_group: Option<LayoutGroup>,
    pub layout_element: Option<LayoutElement>,
    pub size_fitter: Option<SizeFitter>,
    pub tex_switch: Option<TexSwitch>,
    pub language_position: Option<LanguagePosition>,
    /// What is below the node shows only inside its rectangle.
    pub mask: bool,
    /// Sorting order, for a nested canvas that overrides it.
    pub sorting_order: Option<i32>,
    /// What the node's scripts refer to, for scripts that only point at other nodes.
    pub links: Links,
}

/// Nodes by a script's class and field.
pub type Links = HashMap<(&'static str, String), Vec<Option<usize>>>;

/// Scripts whose references are kept.
const LINKED: [&str; 6] = ["configUI", "configMenuUI", "Slider", "ScrollRect", "Scrollbar", "CounterCtr"];

impl PrefabNode {
    pub fn new(name: &str, parent: Option<usize>, children: Vec<usize>, transform: RectTransform) -> Self {
        Self {
            name: name.to_string(),
            active: true,
            parent,
            children,
            transform,
            image: None,
            text: None,
            animator: None,
            clips: None,
            canvas_group: None,
            layout_group: None,
            layout_element: None,
            size_fitter: None,
            tex_switch: None,
            language_position: None,
            mask: false,
            sorting_order: None,
            links: Links::new(),
        }
    }
}

/// A UI object tree as stored in a bundle; node 0 is the root.
#[derive(Clone, Debug, Default)]
pub struct Prefab {
    pub nodes: Vec<PrefabNode>,
    pub sprites: Vec<Sprite>,
}

/// The shader most image materials use, and its fixed factors: color and opacity.
const GLOW_SHADER: &str = "Atlus/AtlusMat_UI";
const COMMON_GLOW_SHADER: i64 = 6_338_710_447_124_496_695;
const GLOW_COLOR_SCALE: f32 = 1.1;
const GLOW_ALPHA_SCALE: f32 = 1.25;
/// The shader of cursors behind masks (always added), and the one of glows with a color of the material's own, which
/// is counted from this.
const MASKED_SHADER: &str = "Atlus/AtlusMat_UI_MASK";
const OWN_COLOR_SHADER: &str = "Atlus/AtlusMat_UI2";
const OWN_COLOR_BASE: f32 = 0.5;
/// Blend factors of materials.
const BLEND_ZERO: i32 = 0;
const BLEND_SRC_COLOR: i32 = 3;
const BLEND_ONE: i32 = 1;
const BLEND_SRC_ALPHA: i32 = 5;
const BLEND_ONE_MINUS_SRC_ALPHA: i32 = 10;

/// Objects of one serialized file, indexed by path ID.
struct File<'a> {
    sf: SerializedFile<'a>,
    index: HashMap<i64, usize>,
    node: usize,
    /// The file's name inside its bundle.
    name: Rc<str>,
}

impl<'a> File<'a> {
    fn new(ar: &'a Archive, node: usize) -> Result<Self> {
        let sf = ar.serialized(node)?;
        let index = sf.objects.iter().enumerate().map(|(i, o)| (o.path_id, i)).collect();
        let name = Rc::from(ar.bundle.nodes[node].path.as_str());
        Ok(Self { sf, index, node, name })
    }

    /// A reference to an object of this file or of one of its external files; `None` for null.
    fn asset_ref(&self, v: &Value) -> Result<Option<AssetRef>> {
        let file = v["m_FileID"].as_i64().context("reference without m_FileID")?;
        let path_id = v["m_PathID"].as_i64().context("reference without m_PathID")?;
        if path_id == 0 {
            return Ok(None);
        }
        let file = if file == 0 {
            self.name.clone()
        } else {
            let ext = self
                .sf
                .externals
                .get(file as usize - 1)
                .with_context(|| format!("no external file {file}"))?;
            Rc::from(ext.path.rsplit('/').next().unwrap_or(&ext.path))
        };
        Ok(Some(AssetRef { file, path_id }))
    }

    /// The file (node of `ar`) and id of the object a reference names; `None` for null.
    fn resolve(&self, ar: &Archive, v: &Value) -> Result<Option<ObjRef>> {
        let Some(r) = self.asset_ref(v)? else { return Ok(None) };
        let node = if r.file == self.name {
            Some(self.node)
        } else {
            ar.bundle.nodes.iter().position(|n| n.path == *r.file)
        };
        let (file, id) = (&r.file, r.path_id);
        let node =
            node.with_context(|| format!("reference to object {id} of {file} is not supported yet"))?;
        Ok(Some(ObjRef { node, path_id: id }))
    }

    /// Class name and value of a local object.
    fn read(&self, path_id: i64) -> Result<(String, Value)> {
        let o =
            &self.sf.objects[*self.index.get(&path_id).with_context(|| format!("no object {path_id}"))?];
        let tree = self.sf.tree(o).with_context(|| format!("object {path_id} has no type tree"))?;
        let opts = ReadOpts { max_array: usize::MAX, max_bytes: 0, max_string: usize::MAX };
        let v = ValueReader::new(tree, self.sf.object_bytes(o)?, self.sf.big_endian, opts).read_root()?;
        Ok((self.sf.class_name(o), v))
    }
}

/// Path ID of a reference to an object in the same file; `None` for null; an error for other files.
fn local_ref(v: &Value) -> Result<Option<i64>> {
    let file = v["m_FileID"].as_i64().context("reference without m_FileID")?;
    let id = v["m_PathID"].as_i64().context("reference without m_PathID")?;
    match (file, id) {
        (_, 0) => Ok(None),
        (0, id) => Ok(Some(id)),
        (f, id) => bail!("reference to object {id} of external file {f} is not supported yet"),
    }
}

fn flag_of(v: &Value, k: &str) -> bool {
    v[k].as_u64().map(|x| x != 0).or_else(|| v[k].as_bool()).unwrap_or(false)
}

fn layout_group(v: &Value, vertical: bool) -> Result<LayoutGroup> {
    let p = &v["m_Padding"];
    let int = |x: &Value| x.as_i64().map(|i| i as i32).context("layout padding");
    Ok(LayoutGroup {
        enabled: flag_of(v, "m_Enabled"),
        vertical,
        padding: [int(&p["m_Left"])?, int(&p["m_Right"])?, int(&p["m_Top"])?, int(&p["m_Bottom"])?],
        spacing: f32_of(&v["m_Spacing"])?,
        child_alignment: v["m_ChildAlignment"].as_i64().context("child alignment")? as i32,
        control_size: [flag_of(v, "m_ChildControlWidth"), flag_of(v, "m_ChildControlHeight")],
        force_expand: [flag_of(v, "m_ChildForceExpandWidth"), flag_of(v, "m_ChildForceExpandHeight")],
        use_child_scale: [flag_of(v, "m_ChildScaleWidth"), flag_of(v, "m_ChildScaleHeight")],
        totals: [[0.0; 3]; 2],
    })
}

fn layout_element(v: &Value) -> Result<LayoutElement> {
    Ok(LayoutElement {
        enabled: flag_of(v, "m_Enabled"),
        ignore_layout: flag_of(v, "m_IgnoreLayout"),
        min: [f32_of(&v["m_MinWidth"])?, f32_of(&v["m_MinHeight"])?],
        preferred: [f32_of(&v["m_PreferredWidth"])?, f32_of(&v["m_PreferredHeight"])?],
        flexible: [f32_of(&v["m_FlexibleWidth"])?, f32_of(&v["m_FlexibleHeight"])?],
        priority: v["m_LayoutPriority"].as_i64().context("layout priority")? as i32,
    })
}

fn f32_of(v: &Value) -> Result<f32> {
    v.as_f64().map(|f| f as f32).with_context(|| format!("expected a number, got {v}"))
}

fn vec2(v: &Value) -> Result<[f32; 2]> {
    Ok([f32_of(&v["x"])?, f32_of(&v["y"])?])
}

fn vec3(v: &Value) -> Result<[f32; 3]> {
    Ok([f32_of(&v["x"])?, f32_of(&v["y"])?, f32_of(&v["z"])?])
}

fn quat(v: &Value) -> Result<[f32; 4]> {
    Ok([f32_of(&v["x"])?, f32_of(&v["y"])?, f32_of(&v["z"])?, f32_of(&v["w"])?])
}

fn rect(v: &Value) -> Result<[f32; 4]> {
    Ok([f32_of(&v["x"])?, f32_of(&v["y"])?, f32_of(&v["width"])?, f32_of(&v["height"])?])
}

fn transform(class: &str, v: &Value) -> Result<RectTransform> {
    let mut t = RectTransform {
        is_rect: class == "RectTransform",
        local_position: vec3(&v["m_LocalPosition"])?,
        local_rotation: quat(&v["m_LocalRotation"])?,
        local_scale: vec3(&v["m_LocalScale"])?,
        ..Default::default()
    };
    if t.is_rect {
        t.anchor_min = vec2(&v["m_AnchorMin"])?;
        t.anchor_max = vec2(&v["m_AnchorMax"])?;
        t.anchored_position = vec2(&v["m_AnchoredPosition"])?;
        t.size_delta = vec2(&v["m_SizeDelta"])?;
        t.pivot = vec2(&v["m_Pivot"])?;
    }
    Ok(t)
}

/// Where a node goes in each language.
fn language_position(v: &Value) -> LanguagePosition {
    let axis = |set: &str, name: &str| {
        flag_of(v, set).then(|| LANGUAGES.map(|l| v[format!("{l}_{name}")].as_i64().unwrap_or(0) as f32))
    };
    LanguagePosition { axes: [axis("SetX", "X"), axis("SetY", "Y")] }
}

/// The languages' names in a node's data, in their order.
const LANGUAGES: [&str; 8] = ["JA", "EN", "FR", "IT", "DE", "ES", "ZH", "KO"];

/// The sprites stored under container path `asset_path` (a texture and its sprites) in `ar`, a bundle opened
/// from a file named `bundle`.
pub fn load_sprites(ar: &Archive, bundle: &str, asset_path: &str) -> Result<Vec<Sprite>> {
    let want = asset_path.to_lowercase();
    let refs: Vec<_> = ar.container.iter().filter(|(p, _)| *p == want).map(|(_, r)| *r).collect();
    let first = refs.first().with_context(|| format!("{bundle}: no asset {asset_path}"))?;
    let mut loader = Loader::new(ar, bundle, first.node)?;
    for r in refs.iter().filter(|r| r.node == first.node) {
        if loader.file.read(r.path_id)?.0 == "Sprite" {
            loader.sprite(*r)?;
        }
    }
    Ok(loader.prefab.sprites)
}

/// A whole texture as a sprite (for textures that have none of their own).
pub fn load_texture(ar: &Archive, bundle: &str, asset_path: &str) -> Result<Sprite> {
    let want = asset_path.to_lowercase();
    let found = ar.container.iter().find(|(p, _)| *p == want).map(|(_, r)| *r);
    let r = found.with_context(|| format!("{bundle}: no asset {asset_path}"))?;
    let loader = Loader::new(ar, bundle, r.node)?;
    let (class, t) = loader.file.read(r.path_id)?;
    ensure!(class == "Texture2D", "{asset_path} is a {class}");
    let size = [f32_of(&t["m_Width"])?, f32_of(&t["m_Height"])?];
    let whole = [0.0, 0.0, size[0], size[1]];
    Ok(Sprite {
        name: t["m_Name"].as_str().unwrap_or("").to_string(),
        texture: TextureRef { bundle: bundle.into(), obj: r },
        texture_size: size,
        rect: whole,
        texture_rect: whole,
        texture_rect_offset: [0.0; 2],
        border: [0.0; 4],
        pixels_per_unit: 100.0,
        downscale: 1.0,
    })
}

impl Prefab {
    /// Load the prefab stored at `asset_path` (a container path, compared without case) in `ar`, a bundle
    /// opened from a file named `bundle`.
    pub fn load(ar: &Archive, bundle: &str, asset_path: &str) -> Result<Prefab> {
        let want = asset_path.to_lowercase();
        let root = ar
            .container
            .iter()
            .find(|(p, _)| *p == want)
            .map(|(_, r)| *r)
            .with_context(|| format!("{bundle}: no asset {asset_path}"))?;
        let mut loader = Loader::new(ar, bundle, root.node)?;
        loader.game_object(root.path_id, None)?;
        loader.link();
        Ok(loader.prefab)
    }

    /// Load the object named `path` (its parents' names first, from the canvas on) of the scene file `node` of
    /// `ar`, which was opened under the name `bundle`. Its parents below the canvas come along as plain
    /// objects.
    pub fn load_scene_object(ar: &Archive, bundle: &str, node: usize, path: &[&str]) -> Result<Prefab> {
        let mut loader = Loader::new(ar, bundle, node)?;
        let ids = loader.scene_object(path).with_context(|| format!("no object {}", path.join("/")))?;
        let (id, parents) = ids.split_last().context("empty scene path")?;
        let mut parent = None;
        for (&id, name) in parents.iter().zip(path).skip(1) {
            let transform = loader.transform(id)?;
            let index = loader.prefab.nodes.len();
            loader.prefab.nodes.push(PrefabNode::new(name, parent, Vec::new(), transform));
            loader.add_child(parent, index);
            parent = Some(index);
        }
        let index = loader.game_object(*id, parent)?;
        loader.add_child(parent, index);
        Ok(loader.prefab)
    }
}

struct Loader<'a> {
    ar: &'a Archive,
    /// The file of the objects, and the others they refer to.
    file: Rc<File<'a>>,
    files: HashMap<usize, Rc<File<'a>>>,
    bundle: Rc<str>,
    prefab: Prefab,
    sprites: HashMap<ObjRef, usize>,
    materials: HashMap<ObjRef, ImageMaterial>,
    /// The node of each object and component read, and the references to them.
    owners: HashMap<i64, usize>,
    references: Vec<(usize, &'static str, String, Vec<i64>)>,
}

impl<'a> Loader<'a> {
    fn new(ar: &'a Archive, bundle: &str, node: usize) -> Result<Self> {
        Ok(Self {
            ar,
            file: Rc::new(File::new(ar, node)?),
            files: HashMap::new(),
            bundle: Rc::from(bundle),
            prefab: Prefab::default(),
            sprites: HashMap::new(),
            materials: HashMap::new(),
            owners: HashMap::new(),
            references: Vec::new(),
        })
    }

    /// The file an object is in.
    fn file_of(&mut self, r: ObjRef) -> Result<Rc<File<'a>>> {
        if r.node == self.file.node {
            return Ok(self.file.clone());
        }
        if let Some(f) = self.files.get(&r.node) {
            return Ok(f.clone());
        }
        let f = Rc::new(File::new(self.ar, r.node)?);
        self.files.insert(r.node, f.clone());
        Ok(f)
    }

    fn add_child(&mut self, parent: Option<usize>, child: usize) {
        if let Some(p) = parent {
            self.prefab.nodes[p].children.push(child);
        }
    }

    /// A game object's transform.
    fn transform(&self, go: i64) -> Result<RectTransform> {
        let (_, v) = self.file.read(go)?;
        for c in v["m_Component"].as_array().into_iter().flatten() {
            let Some(id) = local_ref(&c["component"])? else { continue };
            let (class, v) = self.file.read(id)?;
            if class == "RectTransform" || class == "Transform" {
                return transform(&class, &v);
            }
        }
        bail!("object {go} has no transform")
    }

    /// The game objects along `path` of a scene.
    fn scene_object(&self, path: &[&str]) -> Option<Vec<i64>> {
        let transforms = self.file.sf.objects.iter().filter(|o| {
            let class = self.file.sf.class_name(o);
            class == "RectTransform" || class == "Transform"
        });
        let mut at: Vec<i64> = Vec::new();
        for o in transforms {
            let v = self.file.read(o.path_id).ok()?.1;
            if v["m_Father"]["m_PathID"].as_i64() == Some(0) {
                at.push(o.path_id);
            }
        }
        let mut found = Vec::new();
        for name in path {
            let (go, children) = at.iter().find_map(|&t| {
                let v = self.file.read(t).ok()?.1;
                let go = local_ref(&v["m_GameObject"]).ok()??;
                let named = self.file.read(go).ok()?.1["m_Name"].as_str() == Some(*name);
                let children = v["m_Children"].as_array()?.iter().filter_map(|c| local_ref(c).ok()?);
                named.then(|| (go, children.collect::<Vec<_>>()))
            })?;
            found.push(go);
            at = children;
        }
        Some(found)
    }

    fn game_object(&mut self, id: i64, parent: Option<usize>) -> Result<usize> {
        let (class, go) = self.file.read(id)?;
        if class != "GameObject" {
            bail!("object {id} is a {class}, not a GameObject");
        }
        let name = go["m_Name"].as_str().unwrap_or("").to_string();
        let index = self.prefab.nodes.len();
        self.owners.insert(id, index);
        self.prefab.nodes.push(PrefabNode {
            name: name.clone(),
            active: go["m_IsActive"]
                .as_bool()
                .or_else(|| go["m_IsActive"].as_u64().map(|v| v != 0))
                .unwrap_or(true),
            parent,
            children: Vec::new(),
            transform: RectTransform::default(),
            image: None,
            text: None,
            animator: None,
            clips: None,
            canvas_group: None,
            layout_group: None,
            layout_element: None,
            size_fitter: None,
            tex_switch: None,
            language_position: None,
            mask: false,
            sorting_order: None,
            links: Links::new(),
        });
        let mut children = Vec::new();
        let mut preview = None;
        for c in go["m_Component"].as_array().into_iter().flatten() {
            let Some(cid) = local_ref(&c["component"])? else { continue };
            self.owners.insert(cid, index);
            let (cclass, cv) = self.file.read(cid)?;
            match cclass.as_str() {
                "RectTransform" | "Transform" => {
                    self.prefab.nodes[index].transform = transform(&cclass, &cv)?;
                    for ch in cv["m_Children"].as_array().into_iter().flatten() {
                        if let Some(t) = local_ref(ch)? {
                            children.push(t);
                        }
                    }
                }
                "CanvasGroup" => {
                    let flag =
                        |k: &str| cv[k].as_u64().map(|x| x != 0).or_else(|| cv[k].as_bool()).unwrap_or(false);
                    self.prefab.nodes[index].canvas_group = Some(CanvasGroup {
                        enabled: flag("m_Enabled"),
                        alpha: f32_of(&cv["m_Alpha"])?,
                        ignore_parent_groups: flag("m_IgnoreParentGroups"),
                    });
                }
                "Canvas" => {
                    // A nested canvas that does not override sorting draws in its place.
                    if flag_of(&cv, "m_Enabled") && flag_of(&cv, "m_OverrideSorting") {
                        self.prefab.nodes[index].sorting_order =
                            cv["m_SortingOrder"].as_i64().map(|v| v as i32);
                    }
                }
                "Animator" => match self.animator(&cv) {
                    Ok(def) => self.prefab.nodes[index].animator = Some(Rc::new(def)),
                    // Animations of other properties than image colors are not supported yet.
                    Err(e) => log::debug!("{}: animator of {name} skipped: {e:#}", self.bundle),
                },
                "Animation" => {
                    let mut player = ClipPlayer::default();
                    for c in cv["m_Animations"].as_array().into_iter().flatten() {
                        if let Some(r) = self.file.resolve(self.ar, c)? {
                            let (_, clip) = self.file_of(r)?.read(r.path_id)?;
                            player.clips.push(SimpleClip::load(&clip)?);
                        }
                    }
                    self.prefab.nodes[index].clips = Some(player);
                }
                "MonoBehaviour" => match self.script_name(&cv)?.as_deref() {
                    Some("Image") => {
                        let img = self.image(&cv).with_context(|| format!("image of {name}"))?;
                        self.prefab.nodes[index].image = Some(img);
                    }
                    Some("TextMeshProUGUI") => {
                        let change_font =
                            self.prefab.nodes[index].text.as_ref().is_some_and(|t| t.change_font);
                        let mut t = self.text(&cv).with_context(|| format!("text of {name}"))?;
                        t.change_font |= change_font;
                        self.prefab.nodes[index].text = Some(t);
                    }
                    Some(kind @ ("VerticalLayoutGroup" | "HorizontalLayoutGroup")) => {
                        let g = layout_group(&cv, kind == "VerticalLayoutGroup")
                            .with_context(|| format!("layout group of {name}"))?;
                        self.prefab.nodes[index].layout_group = Some(g);
                    }
                    Some("LayoutElement") => {
                        let e = layout_element(&cv).with_context(|| format!("layout element of {name}"))?;
                        self.prefab.nodes[index].layout_element = Some(e);
                    }
                    Some("ContentSizeFitter") => {
                        self.prefab.nodes[index].size_fitter = Some(SizeFitter {
                            enabled: flag_of(&cv, "m_Enabled"),
                            fit: [
                                cv["m_HorizontalFit"].as_i64().unwrap_or(0) as i32,
                                cv["m_VerticalFit"].as_i64().unwrap_or(0) as i32,
                            ],
                        });
                    }
                    Some("UiHDConfig") => preview = cv["mType"].as_i64(),
                    Some("RectMask2D" | "Mask") => self.prefab.nodes[index].mask = flag_of(&cv, "m_Enabled"),
                    Some("LanguagePosition") => {
                        self.prefab.nodes[index].language_position = Some(language_position(&cv));
                    }
                    Some("ChangeTex") => {
                        let flag = |k: &str| flag_of(&cv, k);
                        self.prefab.nodes[index].tex_switch = Some(TexSwitch {
                            tex_path: cv["texPath"].as_str().unwrap_or("").to_string(),
                            per_controller: flag("GroupCheck"),
                            button_icon: flag("ButtonChg"),
                            no_keyboard: flag("NoKeyboard"),
                        });
                    }
                    Some("ChangeFont") => match &mut self.prefab.nodes[index].text {
                        Some(t) => t.change_font = true,
                        // Seen before the text component: remembered on a placeholder.
                        None => {
                            self.prefab.nodes[index].text = Some(Text {
                                enabled: false,
                                text: String::new(),
                                style: TextStyle::default(),
                                font: None,
                                material: None,
                                change_font: true,
                            })
                        }
                    },
                    Some(class) => {
                        if let Some(&class) = LINKED.iter().find(|&&c| c == class) {
                            self.reference(index, class, &cv);
                        }
                    }
                    None => {}
                },
                _ => {}
            }
        }
        if let (Some(img), Some(kind)) = (&mut self.prefab.nodes[index].image, preview) {
            img.material.levels = if kind == 0 { Levels::Brightness } else { Levels::Contrast };
        }
        for t in children {
            let (_, tv) = self.file.read(t)?;
            let go_id = local_ref(&tv["m_GameObject"])?.context("transform without game object")?;
            let child = self.game_object(go_id, Some(index))?;
            self.prefab.nodes[index].children.push(child);
        }
        Ok(index)
    }

    /// Remember what a script refers to.
    fn reference(&mut self, index: usize, class: &'static str, v: &Value) {
        let id = |v: &Value| v["m_FileID"].as_i64().filter(|&f| f == 0).and(v["m_PathID"].as_i64());
        for (field, v) in v.as_object().into_iter().flatten() {
            let ids = match v.as_array() {
                Some(a) => a.iter().map(id).collect(),
                None => id(v).map(|i| vec![i]),
            };
            if let Some(ids) = ids {
                self.references.push((index, class, field.clone(), ids));
            }
        }
    }

    /// Set the links, now that all nodes are read.
    fn link(&mut self) {
        for (index, class, field, ids) in self.references.drain(..) {
            let nodes = ids.iter().map(|i| self.owners.get(i).copied()).collect();
            self.prefab.nodes[index].links.insert((class, field), nodes);
        }
    }

    /// An animator component with its controller and clips.
    fn animator(&mut self, v: &Value) -> Result<AnimatorDef> {
        let r = self.file.resolve(self.ar, &v["m_Controller"])?.context("animator without controller")?;
        let file = self.file_of(r)?;
        let (class, controller) = file.read(r.path_id)?;
        if class != "AnimatorController" {
            bail!("controller {} is a {class}", r.path_id);
        }
        let mut clips = Vec::new();
        for c in controller["m_AnimationClips"].as_array().into_iter().flatten() {
            let r = file.resolve(self.ar, c)?.context("null animation clip")?;
            let (class, clip) = self.file_of(r)?.read(r.path_id)?;
            if class != "AnimationClip" {
                bail!("clip {} is a {class}", r.path_id);
            }
            clips.push(clip);
        }
        AnimatorDef::load(v, &controller, &clips)
    }

    /// Class name of a component's script, if the script's file is open.
    fn script_name(&mut self, v: &Value) -> Result<Option<String>> {
        let Ok(Some(r)) = self.file.resolve(self.ar, &v["m_Script"]) else { return Ok(None) };
        let (_, sv) = self.file_of(r)?.read(r.path_id)?;
        Ok(sv["m_ClassName"].as_str().map(str::to_string))
    }

    fn image(&mut self, v: &Value) -> Result<Image> {
        let c = &v["m_Color"];
        // Sprites of other bundles are not read yet; their images are left out.
        let (sprite, found) = match self.file.resolve(self.ar, &v["m_Sprite"]) {
            Ok(Some(r)) => (Some(self.sprite(r)?), true),
            Ok(None) => (None, true),
            Err(e) => {
                log::debug!("{}: {e:#}", self.bundle);
                (None, false)
            }
        };
        let flag = |k: &str| v[k].as_u64().map(|x| x != 0).or_else(|| v[k].as_bool()).unwrap_or(false);
        Ok(Image {
            enabled: flag("m_Enabled") && found,
            color: Color::new(f32_of(&c["r"])?, f32_of(&c["g"])?, f32_of(&c["b"])?, f32_of(&c["a"])?),
            sprite,
            kind: v["m_Type"].as_i64().unwrap_or(0) as i32,
            // (Other ways to fill are drawn whole.)
            fill_amount: match (v["m_FillMethod"].as_i64(), v["m_FillOrigin"].as_i64()) {
                (Some(0), Some(0)) => v["m_FillAmount"].as_f64().map_or(1.0, |x| x as f32),
                _ => 1.0,
            },
            preserve_aspect: flag("m_PreserveAspect"),
            use_sprite_mesh: flag("m_UseSpriteMesh"),
            fill_center: flag("m_FillCenter"),
            pixels_per_unit_multiplier: v["m_PixelsPerUnitMultiplier"].as_f64().map_or(1.0, |x| x as f32),
            // Likewise, materials of other bundles draw like the default one.
            material: match self.file.resolve(self.ar, &v["m_Material"]) {
                Ok(Some(r)) => self.material(r)?,
                Ok(None) => ImageMaterial::default(),
                Err(e) => {
                    log::debug!("{}: {e:#}", self.bundle);
                    ImageMaterial::default()
                }
            },
        })
    }

    /// What an image's material changes. Materials of shaders not ported yet draw like the default one.
    fn material(&mut self, r: ObjRef) -> Result<ImageMaterial> {
        if let Some(&m) = self.materials.get(&r) {
            return Ok(m);
        }
        let file = self.file_of(r)?;
        let (_, v) = file.read(r.path_id)?;
        let name = v["m_Name"].as_str().unwrap_or_default();
        let shader = match file.resolve(self.ar, &v["m_Shader"]) {
            Ok(Some(s)) => {
                let (_, v) = self.file_of(s)?.read(s.path_id)?;
                v["m_ParsedForm"]["m_Name"].as_str().unwrap_or_default().to_string()
            }
            Ok(None) => String::new(),
            // (Other bundles' images use the common one's shader.)
            Err(_) if v["m_Shader"]["m_PathID"].as_i64() == Some(COMMON_GLOW_SHADER) => {
                GLOW_SHADER.to_string()
            }
            Err(e) => return Err(e),
        };
        let mut out = ImageMaterial::default();
        let float = |k: &str| -> Result<f32> {
            let all = v["m_SavedProperties"]["m_Floats"].as_array().context("material floats")?;
            let e = all.iter().find(|e| e["first"].as_str() == Some(k));
            f32_of(&e.with_context(|| format!("material {name} has no {k}"))?["second"])
        };
        let blended = |out: &mut ImageMaterial| -> Result<()> {
            match (float("_SrcBlend")? as i32, float("_DstBlend")? as i32) {
                (BLEND_SRC_ALPHA, BLEND_ONE) => out.additive = true,
                (BLEND_SRC_ALPHA, BLEND_ONE_MINUS_SRC_ALPHA) => {}
                (BLEND_ZERO, BLEND_SRC_COLOR) => out.multiplied = true,
                (s, d) => log::warn!("image material {name}: blend {s}, {d} is not drawn yet"),
            }
            Ok(())
        };
        if shader == GLOW_SHADER {
            out.color_scale = GLOW_COLOR_SCALE * float("_RGB_Power")?;
            out.alpha_scale = GLOW_ALPHA_SCALE * float("_BlendPower")? * 0.01;
            blended(&mut out)?;
        } else if shader == MASKED_SHADER {
            out.additive = true;
        } else if shader == OWN_COLOR_SHADER && float("_AlfMaskOn").unwrap_or(0.0) == 0.0 {
            let colors = v["m_SavedProperties"]["m_Colors"].as_array().context("material colors")?;
            let own = colors.iter().find(|e| e["first"].as_str() == Some("_MainColor"));
            let own = f32_of(&own.with_context(|| format!("material {name} has no color"))?["second"]["r"])?;
            out.color_scale = (own + OWN_COLOR_BASE) * float("_Adj_Bright").unwrap_or(1.0);
            out.alpha_scale = float("_BlendPower")? * 0.01 * float("_AlfPower").unwrap_or(1.0);
            out.plain = true;
            blended(&mut out)?;
        } else {
            log::debug!("image material {name}: shader {shader} is not drawn yet");
        }
        self.materials.insert(r, out);
        Ok(out)
    }

    /// A text component's string, settings and font / material references.
    fn text(&self, v: &Value) -> Result<Text> {
        let flag = |k: &str| v[k].as_u64().map(|x| x != 0).or_else(|| v[k].as_bool()).unwrap_or(false);
        let num = |k: &str| v[k].as_f64().map(|x| x as f32).with_context(|| format!("text field {k}"));
        let color = |c: &Value| -> Result<Color> {
            Ok(Color::new(f32_of(&c["r"])?, f32_of(&c["g"])?, f32_of(&c["b"])?, f32_of(&c["a"])?))
        };
        let m = &v["m_margin"];
        let g = &v["m_fontColorGradient"];
        let style = TextStyle {
            font_size: num("m_fontSize")?,
            alignment: v["m_textAlignment"].as_u64().context("text alignment")? as u32,
            word_wrapping: flag("m_enableWordWrapping"),
            overflow: v["m_overflowMode"].as_i64().unwrap_or(0) as i32,
            margin: [f32_of(&m["x"])?, f32_of(&m["y"])?, f32_of(&m["z"])?, f32_of(&m["w"])?],
            color: color(&v["m_fontColor"])?,
            override_colors: flag("m_overrideHtmlColors"),
            kerning: flag("m_enableKerning"),
            rich_text: flag("m_isRichText"),
            parse_control_characters: flag("m_parseCtrlCharacters"),
            character_spacing: num("m_characterSpacing")?,
            word_spacing: num("m_wordSpacing")?,
            line_spacing: num("m_lineSpacing")?,
            paragraph_spacing: num("m_paragraphSpacing")?,
            vertex_gradient: if flag("m_enableVertexGradient") {
                Some([
                    color(&g["topLeft"])?,
                    color(&g["topRight"])?,
                    color(&g["bottomLeft"])?,
                    color(&g["bottomRight"])?,
                ])
            } else {
                None
            },
            extra_padding: flag("m_enableExtraPadding"),
            font_style: v["m_fontStyle"].as_u64().unwrap_or(0) as u32,
            right_to_left: flag("m_isRightToLeft"),
        };
        Ok(Text {
            enabled: flag("m_Enabled"),
            text: v["m_text"].as_str().unwrap_or("").to_string(),
            style,
            font: self.file.asset_ref(&v["m_fontAsset"])?,
            material: self.file.asset_ref(&v["m_sharedMaterial"])?,
            change_font: false,
        })
    }

    fn sprite(&mut self, r: ObjRef) -> Result<usize> {
        if let Some(&i) = self.sprites.get(&r) {
            return Ok(i);
        }
        let (file, id) = (self.file_of(r)?, r.path_id);
        let (class, s) = file.read(id)?;
        if class != "Sprite" {
            bail!("object {id} is a {class}, not a Sprite");
        }
        let rd = &s["m_RD"];
        let settings = rd["settingsRaw"].as_u64().unwrap_or(0);
        // Bit 0: packed into an atlas; bits 2..5: packing rotation.
        if settings & 1 != 0 && (settings >> 2) & 0xF != 0 {
            bail!("sprite {id}: rotated atlas packing is not supported yet");
        }
        let tex_id = local_ref(&rd["texture"])?.with_context(|| format!("sprite {id} has no texture"))?;
        let (tclass, t) = file.read(tex_id)?;
        if tclass != "Texture2D" {
            bail!("sprite {id}: texture is a {tclass}");
        }
        let sprite = Sprite {
            name: s["m_Name"].as_str().unwrap_or("").to_string(),
            texture: TextureRef {
                bundle: self.bundle.clone(),
                obj: ObjRef { node: file.node, path_id: tex_id },
            },
            texture_size: [f32_of(&t["m_Width"])?, f32_of(&t["m_Height"])?],
            rect: rect(&s["m_Rect"])?,
            texture_rect: rect(&rd["textureRect"])?,
            texture_rect_offset: vec2(&rd["textureRectOffset"])?,
            border: {
                let b = &s["m_Border"];
                [f32_of(&b["x"])?, f32_of(&b["y"])?, f32_of(&b["z"])?, f32_of(&b["w"])?]
            },
            pixels_per_unit: f32_of(&s["m_PixelsToUnits"])?,
            downscale: rd["downscaleMultiplier"].as_f64().map_or(1.0, |x| x as f32),
        };
        let i = self.prefab.sprites.len();
        self.prefab.sprites.push(sprite);
        self.sprites.insert(r, i);
        Ok(i)
    }
}
