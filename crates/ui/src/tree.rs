//! The UI object tree: what exists, what is shown, and where.

use std::collections::HashMap;

use crate::anim::{AnimatorState, Binding, ColorChannel, Property, crc32};
use crate::clip_player::ClipPlayer;
use crate::color::Color;
use crate::draw::Canvas;
use crate::layout::{CanvasGroup, LayoutElement, LayoutGroup, SizeFitter};
use crate::math::Affine;
use crate::prefab::{Prefab, PrefabNode, TextureRef};
use crate::text::TextStyle;

/// Handle to a node of a [`UiTree`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeId(pub(crate) u32);

/// Placement of a node relative to its parent.
///
/// Rect nodes are laid out from anchors: the node's size is `size_delta` plus the span between its two anchor
/// points in the parent's rectangle, and its pivot sits at `anchored_position` from the point between the
/// anchors selected by the pivot. Plain nodes have no rectangle and sit at `local_position`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RectTransform {
    pub is_rect: bool,
    pub anchor_min: [f32; 2],
    pub anchor_max: [f32; 2],
    pub anchored_position: [f32; 2],
    pub size_delta: [f32; 2],
    pub pivot: [f32; 2],
    /// Full local position. For rect nodes only `z` is used; x and y follow from the anchors.
    pub local_position: [f32; 3],
    /// Unit quaternion x, y, z, w.
    pub local_rotation: [f32; 4],
    pub local_scale: [f32; 3],
}

impl Default for RectTransform {
    fn default() -> Self {
        Self {
            is_rect: true,
            anchor_min: [0.5; 2],
            anchor_max: [0.5; 2],
            anchored_position: [0.0; 2],
            size_delta: [100.0; 2],
            pivot: [0.5; 2],
            local_position: [0.0; 3],
            local_rotation: [0.0, 0.0, 0.0, 1.0],
            local_scale: [1.0; 3],
        }
    }
}

/// The angles (degrees) of a rotation about z, then x, then y.
fn angles([x, y, z, w]: [f32; 4]) -> [f32; 3] {
    [
        (2.0 * (w * x - y * z)).clamp(-1.0, 1.0).asin(),
        (2.0 * (x * z + w * y)).atan2(1.0 - 2.0 * (x * x + y * y)),
        (2.0 * (x * y + w * z)).atan2(1.0 - 2.0 * (x * x + z * z)),
    ]
    .map(f32::to_degrees)
}

/// The rotation by angles (degrees): about z, then x, then y.
fn rotation(a: [f32; 3]) -> [f32; 4] {
    let [(sx, cx), (sy, cy), (sz, cz)] = a.map(|v| (v.to_radians() * 0.5).sin_cos());
    [
        cy * sx * cz + sy * cx * sz,
        sy * cx * cz - cy * sx * sz,
        cy * cx * sz - sy * sx * cz,
        cy * cx * cz + sy * sx * sz,
    ]
}

/// An image region of a texture.
#[derive(Clone, Debug, PartialEq)]
pub struct Sprite {
    pub name: String,
    pub texture: TextureRef,
    /// Texture size in pixels.
    pub texture_size: [f32; 2],
    /// The sprite's full rectangle (x, y, width, height) in texture pixels, origin bottom-left.
    pub rect: [f32; 4],
    /// The part of the texture actually stored for the sprite.
    pub texture_rect: [f32; 4],
    /// Offset of `texture_rect` inside `rect`.
    pub texture_rect_offset: [f32; 2],
    /// Nine-slice borders in sprite pixels: left, bottom, right, top.
    pub border: [f32; 4],
    pub pixels_per_unit: f32,
    /// Scale of the stored texture relative to the sprite's pixels.
    pub downscale: f32,
}

impl Sprite {
    /// Texture coordinates of the stored rectangle: u0, v0, u1, v1 (v up).
    pub fn outer_uv(&self) -> [f32; 4] {
        let [x, y, w, h] = self.texture_rect;
        let [tw, th] = self.texture_size;
        [x / tw, y / th, (x + w) / tw, (y + h) / th]
    }

    /// Texture coordinates of the area inside the borders: u0, v0, u1, v1 (v up). The borders are measured
    /// from the sprite's full rectangle, placed in the texture through the stored rectangle and its offset.
    pub fn inner_uv(&self) -> [f32; 4] {
        let [tx, ty, _, _] = self.texture_rect;
        let [ox, oy] = self.texture_rect_offset;
        let [l, b, r, t] = self.border;
        let (x0, y0) = (tx - ox, ty - oy);
        let su = self.downscale / self.texture_size[0];
        let sv = self.downscale / self.texture_size[1];
        [(x0 + l) * su, (y0 + b) * sv, (x0 + self.rect[2] - r) * su, (y0 + self.rect[3] - t) * sv]
    }

    pub fn has_border(&self) -> bool {
        self.border.iter().map(|b| b * b).sum::<f32>() > 0.0
    }

    /// Transparent margins between `rect` and the stored rectangle: left, bottom, right, top.
    pub fn padding(&self) -> [f32; 4] {
        let [ox, oy] = self.texture_rect_offset;
        let (rw, rh, tw, th) = (self.rect[2], self.rect[3], self.texture_rect[2], self.texture_rect[3]);
        [ox, oy, rw - tw - ox, rh - th - oy]
    }
}

/// An object of a serialized file, named by the file (its node name inside its bundle).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AssetRef {
    pub file: std::rc::Rc<str>,
    pub path_id: i64,
}

/// A text component.
#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    pub enabled: bool,
    pub text: String,
    pub style: TextStyle,
    pub font: Option<AssetRef>,
    pub material: Option<AssetRef>,
    /// The object takes the current language's font when created.
    pub change_font: bool,
}

/// A drawable image component.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub enabled: bool,
    pub color: Color,
    /// Index into the tree's sprites; `None` draws a plain colored rectangle.
    pub sprite: Option<usize>,
    /// 0 simple, 1 sliced, 2 tiled, 3 filled.
    pub kind: i32,
    /// Filled: how much of it is drawn, from the left.
    pub fill_amount: f32,
    pub preserve_aspect: bool,
    pub use_sprite_mesh: bool,
    /// Sliced: draw the middle cell.
    pub fill_center: bool,
    pub pixels_per_unit_multiplier: f32,
    pub material: ImageMaterial,
}

/// How an image's material draws its quads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageMaterial {
    /// Multiplies the color.
    pub color_scale: f32,
    /// Multiplies the opacity.
    pub alpha_scale: f32,
    /// Add to the screen instead of blending over it.
    pub additive: bool,
    /// Multiply the screen by the image instead (its opacity does not count).
    pub multiplied: bool,
    /// The image's own color (and what fades it) does not count.
    pub plain: bool,
    /// Which brightness and contrast it is drawn with.
    pub levels: Levels,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Levels {
    /// The screen's.
    #[default]
    Screen,
    /// As it is.
    None,
    /// The brightness, or the contrast, being chosen.
    Brightness,
    Contrast,
}

impl Default for ImageMaterial {
    /// Images without a material of their own.
    fn default() -> Self {
        Self {
            color_scale: 1.0,
            alpha_scale: 1.0,
            additive: false,
            multiplied: false,
            plain: false,
            levels: Levels::Screen,
        }
    }
}

/// Three corners (in a node's own space) and what they are filled with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Triangle {
    pub corners: [[f32; 2]; 3],
    pub color: Color,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub name: String,
    pub active_self: bool,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub transform: RectTransform,
    pub image: Option<Image>,
    /// Triangles drawn on it, in order.
    pub triangles: Vec<Triangle>,
    pub text: Option<Text>,
    pub animator: Option<AnimatorState>,
    pub clips: Option<ClipPlayer>,
    pub canvas_group: Option<CanvasGroup>,
    pub layout_group: Option<LayoutGroup>,
    pub layout_element: Option<LayoutElement>,
    pub size_fitter: Option<SizeFitter>,
    pub tex_switch: Option<crate::tex_switch::TexSwitch>,
    pub language_position: Option<crate::tex_switch::LanguagePosition>,
    /// The scene is shown here (the node's own picture is not drawn).
    pub scene: bool,
    /// What is below the node shows only inside its rectangle.
    pub mask: bool,
    /// The node is a canvas of its own with this sorting order: it and what is below it is drawn with the other
    /// canvases by order, not in the place of the tree.
    pub sorting_order: Option<i32>,
    /// Nodes the node's scripts refer to.
    pub links: HashMap<(&'static str, String), Vec<Option<NodeId>>>,
    alive: bool,
}

/// Sorting order of the root canvas.
pub const ROOT_SORTING_ORDER: i32 = 10;

fn channel(c: Color, ch: ColorChannel) -> f32 {
    match ch {
        ColorChannel::R => c.r,
        ColorChannel::G => c.g,
        ColorChannel::B => c.b,
        ColorChannel::A => c.a,
    }
}

fn set_channel(c: &mut Color, ch: ColorChannel, v: f32) {
    match ch {
        ColorChannel::R => c.r = v,
        ColorChannel::G => c.g = v,
        ColorChannel::B => c.b = v,
        ColorChannel::A => c.a = v,
    }
}

/// A tree of UI nodes under a root canvas.
#[derive(Debug)]
pub struct UiTree {
    nodes: Vec<Node>,
    pub sprites: Vec<Sprite>,
    pub canvas: Canvas,
    /// Preferred widths of the text nodes that automatic layouts read (measured by the text renderer, which
    /// has the fonts; see [`UiTree::layout_text_nodes`]).
    pub text_preferred: HashMap<NodeId, f32>,
    /// Likewise their heights.
    pub text_heights: HashMap<NodeId, f32>,
}

impl UiTree {
    /// A tree holding only the root canvas node, named `root_name`.
    pub fn new(root_name: &str, canvas: Canvas) -> Self {
        let root = Node {
            name: root_name.to_string(),
            active_self: true,
            parent: None,
            children: Vec::new(),
            transform: RectTransform::default(),
            image: None,
            triangles: Vec::new(),
            text: None,
            animator: None,
            clips: None,
            canvas_group: None,
            layout_group: None,
            layout_element: None,
            size_fitter: None,
            tex_switch: None,
            language_position: None,
            scene: false,
            mask: false,
            sorting_order: Some(ROOT_SORTING_ORDER),
            links: HashMap::new(),
            alive: true,
        };
        Self {
            nodes: vec![root],
            sprites: Vec::new(),
            canvas,
            text_preferred: Default::default(),
            text_heights: Default::default(),
        }
    }

    pub fn root(&self) -> NodeId {
        NodeId(0)
    }

    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id.0 as usize]
    }

    pub fn node_mut(&mut self, id: NodeId) -> &mut Node {
        &mut self.nodes[id.0 as usize]
    }

    /// Copy a prefab under `parent` (as its last child), keeping the prefab's local placement.
    pub fn instantiate(&mut self, prefab: &Prefab, parent: NodeId) -> NodeId {
        let base = self.nodes.len() as u32;
        let sprite_base = self.sprites.len();
        self.sprites.extend(prefab.sprites.iter().cloned());
        for (i, n) in prefab.nodes.iter().enumerate() {
            let mut image = n.image.clone();
            if let Some(img) = &mut image {
                img.sprite = img.sprite.map(|s| s + sprite_base);
            }
            self.nodes.push(Node {
                name: n.name.clone(),
                active_self: n.active,
                parent: Some(match n.parent {
                    Some(p) => NodeId(base + p as u32),
                    None => parent,
                }),
                children: n.children.iter().map(|&c| NodeId(base + c as u32)).collect(),
                transform: n.transform,
                image,
                triangles: Vec::new(),
                text: n.text.clone(),
                tex_switch: n.tex_switch.clone(),
                language_position: n.language_position.clone(),
                scene: false,
                mask: n.mask,
                animator: n.animator.clone().map(AnimatorState::new),
                clips: n.clips.clone(),
                canvas_group: n.canvas_group,
                layout_group: n.layout_group.clone(),
                layout_element: n.layout_element.clone(),
                size_fitter: n.size_fitter.clone(),
                sorting_order: n.sorting_order,
                links: n
                    .links
                    .iter()
                    .map(|(k, v)| (k.clone(), v.iter().map(|n| n.map(|i| NodeId(base + i as u32))).collect()))
                    .collect(),
                alive: true,
            });
            debug_assert_eq!(self.nodes.len() as u32, base + i as u32 + 1);
        }
        let root = NodeId(base);
        self.nodes[parent.0 as usize].children.push(root);
        root
    }

    /// Add an image of `sprite`, as large as it, in the middle of `parent`.
    pub fn add_image(&mut self, name: &str, parent: NodeId, sprite: Sprite) -> NodeId {
        let transform = RectTransform {
            anchor_min: [0.5; 2],
            anchor_max: [0.5; 2],
            pivot: [0.5; 2],
            ..RectTransform::default()
        };
        let mut node = PrefabNode::new(name, None, Vec::new(), transform);
        node.active = true;
        node.image = Some(Image {
            enabled: true,
            color: Color::new(1.0, 1.0, 1.0, 1.0),
            sprite: Some(0),
            kind: 0,
            fill_amount: 1.0,
            preserve_aspect: false,
            use_sprite_mesh: false,
            fill_center: true,
            pixels_per_unit_multiplier: 1.0,
            material: ImageMaterial::default(),
        });
        let id = self.instantiate(&Prefab { nodes: vec![node], sprites: vec![sprite] }, parent);
        self.set_native_size(id);
        id
    }

    /// Copy a node and what is below it, after the last of its siblings. Its animators start over.
    pub fn duplicate(&mut self, id: NodeId) -> NodeId {
        let parent = self.node(id).parent;
        let copy = self.duplicate_below(id, parent);
        if let Some(p) = parent {
            self.node_mut(p).children.push(copy);
        }
        copy
    }

    fn duplicate_below(&mut self, id: NodeId, parent: Option<NodeId>) -> NodeId {
        let mut node = self.node(id).clone();
        let children = std::mem::take(&mut node.children);
        node.parent = parent;
        node.animator = node.animator.map(|a| AnimatorState::new(a.def));
        let copy = NodeId(self.nodes.len() as u32);
        self.nodes.push(node);
        let children = children.into_iter().map(|c| self.duplicate_below(c, Some(copy))).collect();
        self.node_mut(copy).children = children;
        copy
    }

    /// The same without those missing, for a node that may be missing itself.
    pub fn links_of(&self, id: Option<NodeId>, class: &'static str, field: &str) -> Vec<NodeId> {
        id.map(|n| self.links(n, class, field).iter().copied().flatten().collect()).unwrap_or_default()
    }

    /// The nodes a script of `id` refers to in a field.
    pub fn links(&self, id: NodeId, class: &'static str, field: &str) -> &[Option<NodeId>] {
        self.node(id).links.get(&(class, field.to_string())).map_or(&[], Vec::as_slice)
    }

    /// Place a node among its siblings (0: first).
    pub fn set_sibling_index(&mut self, id: NodeId, index: usize) {
        if let Some(p) = self.node(id).parent {
            let children = &mut self.node_mut(p).children;
            children.retain(|&c| c != id);
            let index = index.min(children.len());
            children.insert(index, id);
        }
    }

    /// Draw a node before its siblings.
    pub fn move_first(&mut self, id: NodeId) {
        self.set_sibling_index(id, 0);
    }

    /// Remove a node and everything below it.
    pub fn destroy(&mut self, id: NodeId) {
        if let Some(p) = self.node(id).parent {
            self.node_mut(p).children.retain(|&c| c != id);
        }
        let mut stack = vec![id];
        while let Some(n) = stack.pop() {
            let node = self.node_mut(n);
            node.alive = false;
            stack.extend(std::mem::take(&mut node.children));
        }
    }

    pub fn is_alive(&self, id: NodeId) -> bool {
        self.node(id).alive
    }

    /// The first direct child named `name`.
    pub fn child(&self, id: NodeId, name: &str) -> Option<NodeId> {
        self.node(id).children.iter().copied().find(|&c| self.node(c).name == name)
    }

    /// Follow a `/`-separated path of child names from `id`. Hidden nodes are found too.
    pub fn find(&self, id: NodeId, path: &str) -> Option<NodeId> {
        path.split('/').try_fold(id, |n, part| self.child(n, part))
    }

    /// The first node named `name` anywhere below the root (depth first).
    pub fn find_anywhere(&self, name: &str) -> Option<NodeId> {
        let mut stack = vec![self.root()];
        while let Some(n) = stack.pop() {
            if self.node(n).name == name {
                return Some(n);
            }
            stack.extend(self.node(n).children.iter().rev());
        }
        None
    }

    /// Show or hide a node. Animators that become active start their default state over unless they keep
    /// their state (as when the original enables an animator's object).
    pub fn set_active(&mut self, id: NodeId, active: bool) {
        let was = self.active_in_hierarchy(id);
        self.node_mut(id).active_self = active;
        if active && !was && self.active_in_hierarchy(id) {
            let mut stack = vec![id];
            while let Some(n) = stack.pop() {
                if !self.node(n).active_self {
                    continue;
                }
                if let Some(a) = &mut self.node_mut(n).animator
                    && !a.def.keep_state_on_disable
                {
                    a.reset();
                }
                stack.extend(self.node(n).children.iter().copied());
            }
        }
    }

    pub fn active_self(&self, id: NodeId) -> bool {
        self.node(id).active_self
    }

    /// Shown: the node and all its ancestors are active.
    pub fn active_in_hierarchy(&self, id: NodeId) -> bool {
        let mut cur = Some(id);
        while let Some(n) = cur {
            if !self.node(n).active_self {
                return false;
            }
            cur = self.node(n).parent;
        }
        true
    }

    /// The local position: for rect nodes the pivot's position in the parent's space.
    pub fn local_position(&self, id: NodeId) -> [f32; 3] {
        let t = &self.node(id).transform;
        match self.node(id).parent {
            Some(parent) if t.is_rect => {
                let r = anchor_reference(t, self.rect(parent));
                [t.anchored_position[0] + r[0], t.anchored_position[1] + r[1], t.local_position[2]]
            }
            _ => t.local_position,
        }
    }

    /// Set the local position. For rect nodes this moves the anchored position so that the pivot lands
    /// on `p` in the parent's space.
    pub fn set_local_position(&mut self, id: NodeId, p: [f32; 3]) {
        let reference = match self.node(id).parent {
            Some(parent) if self.node(id).transform.is_rect => {
                let pr = self.rect(parent);
                anchor_reference(&self.node(id).transform, pr)
            }
            _ => [0.0, 0.0],
        };
        let t = &mut self.node_mut(id).transform;
        t.local_position = p;
        t.anchored_position = [p[0] - reference[0], p[1] - reference[1]];
    }

    /// Turn the node about its pivot (degrees, against the clock) and size it.
    pub fn set_turn(&mut self, id: NodeId, degrees: f32) {
        let half = degrees.to_radians() * 0.5;
        self.node_mut(id).transform.local_rotation = [0.0, 0.0, half.sin(), half.cos()];
    }

    pub fn set_local_scale(&mut self, id: NodeId, scale: f32) {
        self.node_mut(id).transform.local_scale = [scale, scale, 1.0];
    }

    pub fn set_triangles(&mut self, id: NodeId, triangles: Vec<Triangle>) {
        self.node_mut(id).triangles = triangles;
    }

    pub fn animator_enabled(&self, id: NodeId) -> bool {
        self.node(id).animator.as_ref().is_some_and(|a| a.enabled)
    }

    pub fn set_animator_enabled(&mut self, id: NodeId, enabled: bool) {
        if let Some(a) = &mut self.node_mut(id).animator {
            a.set_enabled(enabled);
        }
    }

    /// Play the animator's state `state` from normalized time `t`.
    pub fn animator_play(&mut self, id: NodeId, state: &str, t: f32) {
        if let Some(a) = &mut self.node_mut(id).animator {
            a.play(crc32(state.as_bytes()), t);
        }
    }

    /// The animator's integer parameter `name`.
    /// The animator's current state has been played to its end.
    pub fn animator_finished(&self, id: NodeId) -> bool {
        self.node(id).animator.as_ref().is_some_and(|a| a.normalized_time() >= 1.0)
    }

    pub fn animator_int(&self, id: NodeId, name: &str) -> Option<i32> {
        self.node(id).animator.as_ref().and_then(|a| a.int(crc32(name.as_bytes())))
    }

    pub fn set_animator_int(&mut self, id: NodeId, name: &str, v: i32) {
        if let Some(a) = &mut self.node_mut(id).animator {
            a.set_int(crc32(name.as_bytes()), v);
        }
    }

    /// Current value of an animatable property (`None` when the node lacks the component).
    fn property(&self, id: NodeId, p: Property) -> Option<f32> {
        let n = self.node(id);
        Some(match p {
            Property::ImageColor(ch) => channel(n.image.as_ref()?.color, ch),
            Property::TextColor(ch) => channel(n.text.as_ref()?.style.color, ch),
            Property::Scale(axis) => n.transform.local_scale[usize::from(axis)],
            Property::Turn(axis) => angles(n.transform.local_rotation)[usize::from(axis)],
            Property::AnchoredX => n.transform.anchored_position[0],
            Property::AnchoredY => n.transform.anchored_position[1],
            Property::Width => n.transform.size_delta[0],
            Property::Height => n.transform.size_delta[1],
            Property::GroupAlpha => n.canvas_group.as_ref()?.alpha,
            Property::Active => f32::from(u8::from(n.active_self)),
        })
    }

    pub(crate) fn nodes_with_clips(&self) -> Vec<NodeId> {
        let ids = 0..self.nodes.len() as u32;
        ids.map(NodeId).filter(|id| self.node(*id).alive && self.node(*id).clips.is_some()).collect()
    }

    /// Give an image another sprite.
    pub fn set_sprite(&mut self, id: NodeId, sprite: Sprite) {
        let known = self.sprites.iter().position(|s| *s == sprite);
        let i = known.unwrap_or(self.sprites.len());
        if let Some(img) = &mut self.node_mut(id).image {
            img.sprite = Some(i);
            if known.is_none() {
                self.sprites.push(sprite);
            }
        }
    }

    /// Size an image's node as its sprite.
    pub fn set_native_size(&mut self, id: NodeId) {
        let Some(s) = self.node(id).image.as_ref().and_then(|i| i.sprite).map(|i| &self.sprites[i]) else {
            return;
        };
        let ppu = s.pixels_per_unit / crate::draw::REFERENCE_PIXELS_PER_UNIT;
        let size = [s.rect[2] / ppu, s.rect[3] / ppu];
        let t = &mut self.node_mut(id).transform;
        t.anchor_max = t.anchor_min;
        t.size_delta = size;
    }

    /// Ask for at least this width in a row.
    pub fn set_min_width(&mut self, id: NodeId, width: f32) {
        if let Some(e) = &mut self.node_mut(id).layout_element {
            e.min[0] = width;
        }
    }

    pub(crate) fn set_property(&mut self, id: NodeId, p: Property, v: f32) {
        let node = self.node_mut(id);
        match p {
            Property::ImageColor(channel) => {
                if let Some(img) = &mut node.image {
                    set_channel(&mut img.color, channel, v);
                }
            }
            Property::TextColor(channel) => {
                if let Some(t) = &mut node.text {
                    set_channel(&mut t.style.color, channel, v);
                }
            }
            Property::Scale(axis) => node.transform.local_scale[usize::from(axis)] = v,
            Property::Turn(axis) => {
                let mut a = angles(node.transform.local_rotation);
                a[usize::from(axis)] = v;
                node.transform.local_rotation = rotation(a);
            }
            Property::AnchoredX => node.transform.anchored_position[0] = v,
            Property::AnchoredY => node.transform.anchored_position[1] = v,
            Property::Width => node.transform.size_delta[0] = v,
            Property::Height => node.transform.size_delta[1] = v,
            Property::GroupAlpha => {
                if let Some(g) = &mut node.canvas_group {
                    g.alpha = v;
                }
            }
            // Boolean curves hold 0 or 1.
            Property::Active => node.active_self = v > 0.5,
        }
    }

    /// Advance every enabled, active animator by `dt` seconds and write its values to the properties it drives.
    pub fn advance_animators(&mut self, dt: f32) {
        let ids: Vec<NodeId> = (0..self.nodes.len() as u32)
            .map(NodeId)
            .filter(|&id| self.nodes[id.0 as usize].alive && self.nodes[id.0 as usize].animator.is_some())
            .collect();
        for id in ids {
            if !self.active_in_hierarchy(id) {
                continue;
            }
            let Some(mut a) = self.node_mut(id).animator.take() else { continue };
            if a.enabled {
                self.advance_layer(id, &mut a, dt);
            }
            self.node_mut(id).animator = Some(a);
        }
    }

    /// Advance a layer of the animator of `id` and those above it, each writing over the one before.
    fn advance_layer(&mut self, id: NodeId, a: &mut AnimatorState, dt: f32) {
        let def = a.def.clone();
        let targets: Vec<Option<NodeId>> =
            def.bindings.iter().map(|b| self.find_by_path_hash(id, b.path)).collect();
        if a.defaults.is_none() {
            // Values from before the animator first runs: what states with "write defaults" restore.
            let own = |(b, t): (&Binding, &Option<NodeId>)| t.and_then(|t| self.property(t, b.property));
            a.defaults = Some(def.bindings.iter().zip(&targets).map(|x| own(x).unwrap_or(0.0)).collect());
        }
        a.advance(dt);
        for ((b, t), v) in def.bindings.iter().zip(targets).zip(a.sample()) {
            if let (Some(t), Some(v)) = (t, v) {
                self.set_property(t, b.property, v);
            }
        }
        for l in &mut a.above {
            self.advance_layer(id, l, dt);
        }
    }

    /// The node at the path relative to `id` ("child/grandchild"; empty: `id` itself) that hashes to `hash`.
    fn find_by_path_hash(&self, id: NodeId, hash: u32) -> Option<NodeId> {
        if crc32(b"") == hash {
            return Some(id);
        }
        let mut stack: Vec<(NodeId, String)> =
            self.node(id).children.iter().map(|&c| (c, self.node(c).name.clone())).collect();
        while let Some((n, path)) = stack.pop() {
            if crc32(path.as_bytes()) == hash {
                return Some(n);
            }
            for &c in &self.node(n).children {
                stack.push((c, format!("{path}/{}", self.node(c).name)));
            }
        }
        None
    }

    /// Replace a text component's string (no effect on nodes without text).
    pub fn set_text(&mut self, id: NodeId, s: &str) {
        if let Some(t) = &mut self.nodes[id.0 as usize].text
            && t.text != s
        {
            t.text = s.to_string();
        }
    }

    /// Set the size of a text component's letters.
    pub fn set_text_size(&mut self, id: NodeId, size: f32) {
        if let Some(t) = &mut self.node_mut(id).text {
            t.style.font_size = size;
        }
    }

    /// Set a text component's color.
    pub fn set_text_color(&mut self, id: NodeId, c: Color) {
        if let Some(t) = &mut self.node_mut(id).text {
            t.style.color = c;
        }
    }

    /// Set a text component's extra line spacing.
    pub fn set_text_line_spacing(&mut self, id: NodeId, spacing: f32) {
        if let Some(t) = &mut self.nodes[id.0 as usize].text {
            t.style.line_spacing = spacing;
        }
    }

    pub fn text(&self, id: NodeId) -> Option<&Text> {
        self.nodes[id.0 as usize].text.as_ref()
    }

    pub fn set_image_color(&mut self, id: NodeId, c: Color) {
        if let Some(img) = &mut self.node_mut(id).image {
            img.color = c;
        }
    }

    /// Transform from a node's own space to the canvas.
    pub fn to_canvas(&self, id: NodeId) -> Affine {
        let mut chain = vec![id];
        while let Some(p) = self.node(*chain.last().unwrap_or(&id)).parent {
            chain.push(p);
        }
        chain.iter().rev().fold(Affine::IDENTITY, |m, &n| m.mul(&self.layout(n).1))
    }

    /// The node's pivot in canvas space (the original's world position on this canvas).
    pub fn position(&self, id: NodeId) -> [f32; 3] {
        self.to_canvas(id).apply([0.0; 3])
    }

    /// Move the node's pivot to `p` in canvas space.
    pub fn set_position(&mut self, id: NodeId, p: [f32; 3]) {
        let local = match self.node(id).parent {
            Some(parent) => self.to_canvas(parent).inverse().apply(p),
            None => p,
        };
        self.set_local_position(id, local);
    }

    /// The node's rectangle in its own space: x, y (bottom-left corner relative to the pivot), width, height.
    pub fn rect(&self, id: NodeId) -> [f32; 4] {
        self.layout(id).0
    }

    /// Rectangle in own space and transform to the parent's space.
    pub(crate) fn layout(&self, id: NodeId) -> ([f32; 4], Affine) {
        let n = self.node(id);
        let t = &n.transform;
        let Some(parent) = n.parent else {
            let [w, h] = [self.canvas.width, self.canvas.height];
            return ([-w * 0.5, -h * 0.5, w, h], Affine::IDENTITY);
        };
        if !t.is_rect {
            return ([0.0; 4], Affine::trs(t.local_position, t.local_rotation, t.local_scale));
        }
        let pr = self.rect(parent);
        let size = [
            pr[2] * (t.anchor_max[0] - t.anchor_min[0]) + t.size_delta[0],
            pr[3] * (t.anchor_max[1] - t.anchor_min[1]) + t.size_delta[1],
        ];
        let r = anchor_reference(t, pr);
        let pos = [r[0] + t.anchored_position[0], r[1] + t.anchored_position[1], t.local_position[2]];
        let rect = [-t.pivot[0] * size[0], -t.pivot[1] * size[1], size[0], size[1]];
        (rect, Affine::trs(pos, t.local_rotation, t.local_scale))
    }
}

/// The point in the parent's rectangle `pr` that the anchored position is measured from.
fn anchor_reference(t: &RectTransform, pr: [f32; 4]) -> [f32; 2] {
    let lerp = |a: f32, b: f32, s: f32| a + (b - a) * s;
    [
        pr[0] + pr[2] * lerp(t.anchor_min[0], t.anchor_max[0], t.pivot[0]),
        pr[1] + pr[3] * lerp(t.anchor_min[1], t.anchor_max[1], t.pivot[1]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefab::PrefabNode;

    fn rt(
        anchor_min: [f32; 2],
        anchor_max: [f32; 2],
        pos: [f32; 2],
        size: [f32; 2],
        pivot: [f32; 2],
    ) -> RectTransform {
        RectTransform {
            anchor_min,
            anchor_max,
            anchored_position: pos,
            size_delta: size,
            pivot,
            ..Default::default()
        }
    }

    fn prefab(nodes: Vec<PrefabNode>) -> Prefab {
        Prefab { nodes, sprites: Vec::new() }
    }

    #[test]
    fn anchors_place_and_size_children() {
        let mut ui = UiTree::new("canvas", Canvas::DESIGN);
        let p = prefab(vec![
            PrefabNode::new(
                "stretch",
                None,
                vec![1],
                rt([0.0; 2], [1.0; 2], [0.0; 2], [-20.0, -40.0], [0.5; 2]),
            ),
            PrefabNode::new(
                "corner",
                Some(0),
                vec![],
                rt([1.0; 2], [1.0; 2], [-5.0, -5.0], [10.0, 10.0], [1.0; 2]),
            ),
        ]);
        let root = ui.instantiate(&p, ui.root());
        assert_eq!(ui.rect(root), [-950.0, -520.0, 1900.0, 1040.0]);
        let corner = ui.find(root, "corner").unwrap();
        let (rect, to_parent) = ui.layout(corner);
        assert_eq!(rect, [-10.0, -10.0, 10.0, 10.0]);
        // Pivot at the top-right anchor of a 1900x1040 rect, pulled in by 5.
        assert_eq!(to_parent.apply([0.0; 3]), [945.0, 515.0, 0.0]);
    }

    #[test]
    fn setting_the_local_position_updates_the_anchored_position() {
        let mut ui = UiTree::new("canvas", Canvas::DESIGN);
        let p = prefab(vec![PrefabNode::new(
            "n",
            None,
            vec![],
            rt([0.0, 1.0], [0.0, 1.0], [0.0; 2], [100.0, 100.0], [0.0, 1.0]),
        )]);
        let n = ui.instantiate(&p, ui.root());
        ui.set_local_position(n, [0.0, 2160.0, 0.0]);
        // Anchor at the canvas top-left (-960, 540).
        assert_eq!(ui.node(n).transform.anchored_position, [960.0, 1620.0]);
        assert_eq!(ui.layout(n).1.apply([0.0; 3]), [0.0, 2160.0, 0.0]);
    }

    #[test]
    fn find_follows_paths_and_sees_hidden_nodes() {
        let mut ui = UiTree::new("canvas", Canvas::DESIGN);
        let mut a = PrefabNode::new("a", None, vec![1], RectTransform::default());
        a.active = true;
        let mut b = PrefabNode::new("b", Some(0), vec![], RectTransform::default());
        b.active = false;
        let root = ui.instantiate(&prefab(vec![a, b]), ui.root());
        let b = ui.find(ui.root(), "a/b").unwrap();
        assert!(!ui.active_in_hierarchy(b));
        ui.set_active(b, true);
        assert!(ui.active_in_hierarchy(b));
        ui.set_active(root, false);
        assert!(!ui.active_in_hierarchy(b));
        assert_eq!(ui.find_anywhere("b"), Some(b));
        ui.destroy(root);
        assert_eq!(ui.find(ui.root(), "a"), None);
        assert!(!ui.is_alive(b));
    }

    #[test]
    fn angles_come_back_from_rotations() {
        for a in [[0.0, 0.0, 90.0], [0.0, 0.0, -135.0], [20.0, 40.0, 60.0]] {
            for (x, y) in angles(rotation(a)).into_iter().zip(a) {
                assert!((x - y).abs() < 1e-3, "{a:?}");
            }
        }
    }
}
