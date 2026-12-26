//! Turning the visible part of a [`UiTree`] into textured quads.

use crate::color::{Color, Color32};
use crate::math::Affine;
use crate::prefab::TextureRef;
use crate::tree::{Image, ImageMaterial, NodeId, ROOT_SORTING_ORDER, UiTree};

/// A text component to draw: the node, its rectangle in its local space, its transform to canvas units and
/// its scale relative to the canvas (the product of the local y scales below the canvas).
#[derive(Clone, Debug, PartialEq)]
pub struct UiText {
    pub node: NodeId,
    pub rect: [f32; 4],
    pub to_canvas: Affine,
    pub scale_ratio: f32,
    /// Alpha from the canvas groups above the text.
    pub alpha: f32,
    /// Where it shows, in its local space (left, bottom, right, top).
    pub clip: Option<[f32; 4]>,
}

/// One drawing step of the tree, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum UiDraw {
    Quad(UiQuad),
    Text(UiText),
    /// The scene, its middle at this point of the canvas (from the canvas's own middle).
    Scene([f32; 2]),
}

/// The root canvas size in canvas units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Canvas {
    pub width: f32,
    pub height: f32,
}

impl Canvas {
    /// The size the original's screens are designed for.
    pub const DESIGN: Canvas = Canvas { width: 1920.0, height: 1080.0 };
}

/// One quad in canvas units (origin at the canvas center, y up). Corners are in triangle-strip order.
#[derive(Clone, Debug, PartialEq)]
pub struct UiQuad {
    /// `None`: untextured (a plain white texture).
    pub texture: Option<TextureRef>,
    pub pos: [[f32; 2]; 4],
    /// Texture coordinates with v up (row 0 of the stored texture is v = 0).
    pub uv: [[f32; 2]; 4],
    pub color: Color32,
    pub material: ImageMaterial,
}

impl UiTree {
    /// Every shown, enabled image and text, in drawing order: canvases by sorting order, inside one canvas (and
    /// among canvases of the same order) parents before children and siblings in order.
    pub fn draw_list(&self) -> Vec<UiDraw> {
        let mut out = Vec::new();
        let above = Above {
            to_canvas: Affine::IDENTITY,
            scale: 1.0,
            alpha: 1.0,
            order: ROOT_SORTING_ORDER,
            clip: None,
        };
        self.visit(self.root(), &above, &mut out);
        out.sort_by_key(|(order, _)| *order);
        out.into_iter().map(|(_, d)| d).collect()
    }

    /// Only the image quads of [`draw_list`](Self::draw_list).
    pub fn quads(&self) -> Vec<UiQuad> {
        self.draw_list()
            .into_iter()
            .filter_map(|d| match d {
                UiDraw::Quad(q) => Some(q),
                UiDraw::Text(_) | UiDraw::Scene(_) => None,
            })
            .collect()
    }

    fn visit(&self, id: NodeId, above: &Above, out: &mut Vec<(i32, UiDraw)>) {
        let n = self.node(id);
        if !n.active_self {
            return;
        }
        let order = n.sorting_order.unwrap_or(above.order);
        // Canvas groups multiply the alpha of everything below them (one ignoring its parents starts over).
        let alpha = match &n.canvas_group {
            Some(g) if g.enabled && g.ignore_parent_groups => g.alpha,
            Some(g) if g.enabled => above.alpha * g.alpha,
            _ => above.alpha,
        };
        let (rect, to_parent) = self.layout(id);
        let m = above.to_canvas.mul(&to_parent);
        // The root is the canvas: its own scale is the canvas scale, not part of the ratio.
        let scale = if id == self.root() { 1.0 } else { above.scale * n.transform.local_scale[1] };
        let clip = if n.mask {
            let [x, y, w, h] = rect;
            let (a, b) = (m.apply([x, y, 0.0]), m.apply([x + w, y + h, 0.0]));
            let own = [a[0], a[1], b[0], b[1]];
            Some(above.clip.map_or(own, |c| intersection(c, own)))
        } else {
            above.clip
        };
        if n.scene {
            let [x, y, w, h] = rect;
            let p = m.apply([x + w * 0.5, y + h * 0.5, 0.0]);
            out.push((order, UiDraw::Scene([p[0], p[1]])));
        }
        if let Some(img) = &n.image
            && img.enabled
        {
            for mut q in self.image_quads(img, rect, n.transform.pivot, &m) {
                if img.material.plain {
                    q.color = Color32::from(Color::new(1.0, 1.0, 1.0, 1.0));
                } else if alpha != 1.0 {
                    q.color =
                        Color32::from(Color::new(img.color.r, img.color.g, img.color.b, img.color.a * alpha));
                }
                if clip.is_none_or(|c| clip_quad(&mut q.pos, &mut q.uv, c)) {
                    out.push((order, UiDraw::Quad(q)));
                }
            }
        }
        for t in &n.triangles {
            // The last corner twice: a quad of one triangle.
            let [a, b, c] = t.corners.map(|[x, y]| {
                let p = m.apply([x, y, 0.0]);
                [p[0], p[1]]
            });
            let color = Color32::from(Color { a: t.color.a * alpha, ..t.color });
            let quad = UiQuad {
                texture: None,
                pos: [a, b, c, c],
                uv: [[0.0; 2]; 4],
                color,
                material: ImageMaterial::default(),
            };
            out.push((order, UiDraw::Quad(quad)));
        }
        if let Some(t) = &n.text
            && t.enabled
            && !t.text.is_empty()
        {
            let clip = clip.map(|c| local_rect(&m, c));
            let text = UiText { node: id, rect, to_canvas: m, scale_ratio: scale, alpha, clip };
            out.push((order, UiDraw::Text(text)));
        }
        let below = Above { to_canvas: m, scale, alpha, order, clip };
        for &c in &n.children {
            self.visit(c, &below, out);
        }
    }

    /// Mesh of an image: simple (one quad) or sliced (up to nine).
    fn image_quads(&self, img: &Image, rect: [f32; 4], pivot: [f32; 2], m: &Affine) -> Vec<UiQuad> {
        match (img.kind, img.sprite) {
            (IMAGE_SLICED, Some(si)) if !img.use_sprite_mesh => {
                if self.sprites[si].has_border() {
                    self.sliced_quads(img, si, rect, m)
                } else {
                    // Without borders a sliced image draws as a simple one, its aspect ratio not kept.
                    let simple = Image { preserve_aspect: false, kind: IMAGE_SIMPLE, ..img.clone() };
                    self.image_quad(&simple, rect, pivot, m).into_iter().collect()
                }
            }
            (IMAGE_FILLED, Some(_)) => {
                let share = img.fill_amount.clamp(0.0, 1.0);
                let whole = Image { kind: IMAGE_SIMPLE, ..img.clone() };
                let quad = self.image_quad(&whole, rect, pivot, m).filter(|_| share > 0.0);
                quad.into_iter().map(|q| filled(q, share)).collect()
            }
            _ => self.image_quad(img, rect, pivot, m).into_iter().collect(),
        }
    }

    /// Nine-slice mesh: corners keep their size, edges stretch along one axis, the middle along both.
    fn sliced_quads(&self, img: &Image, si: usize, rect: [f32; 4], m: &Affine) -> Vec<UiQuad> {
        let s = &self.sprites[si];
        let color = Color32::from(img.color);
        let ppu = s.pixels_per_unit / REFERENCE_PIXELS_PER_UNIT * img.pixels_per_unit_multiplier;
        let [x, y, w, h] = rect;
        let border = adjusted_borders(s.border.map(|b| b / ppu), [w, h]);
        let pad = s.padding().map(|p| p / ppu);
        let xs = [pad[0], border[0], w - border[2], w - pad[2]].map(|v| v + x);
        let ys = [pad[1], border[1], h - border[3], h - pad[3]].map(|v| v + y);
        let (outer, inner) = (s.outer_uv(), s.inner_uv());
        let us = [outer[0], inner[0], inner[2], outer[2]];
        let vs = [outer[1], inner[1], inner[3], outer[3]];
        let corner = |x: f32, y: f32| {
            let p = m.apply([x, y, 0.0]);
            [p[0], p[1]]
        };
        let mut out = Vec::with_capacity(9);
        for i in 0..3 {
            for j in 0..3 {
                if !img.fill_center && i == 1 && j == 1 {
                    continue;
                }
                let (x0, x1, y0, y1) = (xs[i], xs[i + 1], ys[j], ys[j + 1]);
                let (u0, u1, v0, v1) = (us[i], us[i + 1], vs[j], vs[j + 1]);
                out.push(UiQuad {
                    texture: Some(s.texture.clone()),
                    pos: [corner(x0, y0), corner(x0, y1), corner(x1, y0), corner(x1, y1)],
                    uv: [[u0, v0], [u0, v1], [u1, v0], [u1, v1]],
                    color,
                    material: img.material,
                });
            }
        }
        out
    }

    /// Mesh of a simple image: the node rectangle (shrunk by the sprite's transparent padding, optionally
    /// fitted to the sprite's aspect ratio) textured with the sprite's stored rectangle.
    fn image_quad(&self, img: &Image, rect: [f32; 4], pivot: [f32; 2], m: &Affine) -> Option<UiQuad> {
        let color = Color32::from(img.color);
        let corner = |x: f32, y: f32| {
            let p = m.apply([x, y, 0.0]);
            [p[0], p[1]]
        };
        let Some(si) = img.sprite else {
            // No sprite: the plain rectangle, texture coordinates 0..1.
            let [x, y, w, h] = rect;
            return Some(UiQuad {
                texture: None,
                pos: [corner(x, y), corner(x, y + h), corner(x + w, y), corner(x + w, y + h)],
                uv: [[0.0, 0.0], [0.0, 1.0], [1.0, 0.0], [1.0, 1.0]],
                color,
                material: img.material,
            });
        };
        if img.kind != IMAGE_SIMPLE || img.use_sprite_mesh {
            static REPORTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !REPORTED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                log::warn!("image kind {} (sprite mesh {}) is not drawn yet", img.kind, img.use_sprite_mesh);
            }
            return None;
        }
        let s = &self.sprites[si];
        let pad = s.padding();
        let size = [s.rect[2], s.rect[3]];
        let (sw, sh) = (size[0].round_ties_even(), size[1].round_ties_even());
        let v = [pad[0] / sw, pad[1] / sh, (sw - pad[2]) / sw, (sh - pad[3]) / sh];
        let mut r = rect;
        if img.preserve_aspect && size[0] * size[0] + size[1] * size[1] > 0.0 {
            preserve_aspect(&mut r, size, pivot);
        }
        let d = [r[0] + r[2] * v[0], r[1] + r[3] * v[1], r[0] + r[2] * v[2], r[1] + r[3] * v[3]];
        let uv = s.outer_uv();
        Some(UiQuad {
            texture: Some(s.texture.clone()),
            pos: [corner(d[0], d[1]), corner(d[0], d[3]), corner(d[2], d[1]), corner(d[2], d[3])],
            uv: [[uv[0], uv[1]], [uv[0], uv[3]], [uv[2], uv[1]], [uv[2], uv[3]]],
            color,
            material: img.material,
        })
    }
}

/// What a node gets from those above it.
struct Above {
    to_canvas: Affine,
    scale: f32,
    alpha: f32,
    order: i32,
    /// Where it shows on the canvas (left, bottom, right, top).
    clip: Option<[f32; 4]>,
}

fn intersection(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]
}

/// A canvas rectangle in the local space of a node that is neither turned nor mirrored.
fn local_rect(m: &Affine, r: [f32; 4]) -> [f32; 4] {
    let x = |v: f32| (v - m.t[0]) / m.m[0][0];
    let y = |v: f32| (v - m.t[1]) / m.m[1][1];
    [x(r[0]), y(r[1]), x(r[2]), y(r[3])]
}

/// The left `share` of a quad.
fn filled(mut q: UiQuad, share: f32) -> UiQuad {
    for (left, right) in [(0, 2), (1, 3)] {
        for a in 0..2 {
            q.pos[right][a] = q.pos[left][a] + (q.pos[right][a] - q.pos[left][a]) * share;
            q.uv[right][a] = q.uv[left][a] + (q.uv[right][a] - q.uv[left][a]) * share;
        }
    }
    q
}

/// Cut an upright quad (corners: bottom left, top left, then those on the right) to `clip`. False if nothing is
/// left.
pub fn clip_quad(pos: &mut [[f32; 2]; 4], uv: &mut [[f32; 2]; 4], clip: [f32; 4]) -> bool {
    for (axis, (low, high)) in [(0, ([0, 1], [2, 3])), (1, ([0, 2], [1, 3]))] {
        for (l, h) in low.into_iter().zip(high) {
            // Mirrored quads run the other way.
            let (l, h) = if pos[l][axis] > pos[h][axis] { (h, l) } else { (l, h) };
            let (a, b) = (pos[l][axis], pos[h][axis]);
            let (ua, ub) = (uv[l], uv[h]);
            let (to_a, to_b) = (a.max(clip[axis]), b.min(clip[axis + 2]));
            if to_a >= to_b {
                return false;
            }
            let at = |v: f32| {
                let f = (v - a) / (b - a);
                [ua[0] + (ub[0] - ua[0]) * f, ua[1] + (ub[1] - ua[1]) * f]
            };
            if to_a != a {
                (pos[l][axis], uv[l]) = (to_a, at(to_a));
            }
            if to_b != b {
                (pos[h][axis], uv[h]) = (to_b, at(to_b));
            }
        }
    }
    true
}

/// Image kinds.
const IMAGE_SIMPLE: i32 = 0;
const IMAGE_SLICED: i32 = 1;
const IMAGE_FILLED: i32 = 3;
/// Sprite pixels per canvas unit of the root canvas.
pub const REFERENCE_PIXELS_PER_UNIT: f32 = 100.0;

/// Borders (left, bottom, right, top) scaled down on an axis where the two together exceed the size. (They
/// are also scaled by the drawn rectangle over the node rectangle, which are the same on a canvas that is not
/// pixel-perfect.)
fn adjusted_borders(mut border: [f32; 4], size: [f32; 2]) -> [f32; 4] {
    for axis in 0..2 {
        let combined = border[axis] + border[axis + 2];
        if size[axis] < combined && combined != 0.0 {
            let ratio = size[axis] / combined;
            border[axis] *= ratio;
            border[axis + 2] *= ratio;
        }
    }
    border
}

/// Shrink `r` to the sprite's aspect ratio, keeping the pivot point in place.
fn preserve_aspect(r: &mut [f32; 4], sprite_size: [f32; 2], pivot: [f32; 2]) {
    let ratio = sprite_size[0] / sprite_size[1];
    if r[2] / r[3] < ratio {
        let old_h = r[3];
        r[3] = r[2] * (1.0 / ratio);
        r[1] += (old_h - r[3]) * pivot[1];
    } else {
        let old_w = r[2];
        r[2] = r[3] * ratio;
        r[0] += (old_w - r[2]) * pivot[0];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Color;
    use crate::prefab::{Prefab, PrefabNode};
    use crate::tree::{RectTransform, Sprite};
    use aerugo_unity::ObjRef;

    fn logo_prefab() -> Prefab {
        let rt = RectTransform { size_delta: [1920.0, 1080.0], ..Default::default() };
        let mut root = PrefabNode::new("logo_root", None, vec![1], rt);
        root.active = true;
        let mut img = PrefabNode::new("logo", Some(0), vec![], rt);
        img.active = false;
        img.image = Some(Image {
            enabled: true,
            color: Color::WHITE,
            sprite: Some(0),
            fill_amount: 1.0,
            kind: 0,
            preserve_aspect: false,
            use_sprite_mesh: false,
            fill_center: true,
            pixels_per_unit_multiplier: 1.0,
            material: ImageMaterial::default(),
        });
        let sprite = Sprite {
            name: "logo".into(),
            texture: TextureRef { bundle: "b".into(), obj: ObjRef { node: 0, path_id: 7 } },
            texture_size: [1920.0, 1080.0],
            rect: [0.0, 0.0, 1920.0, 1080.0],
            texture_rect: [0.0, 0.0, 1920.0, 1080.0],
            texture_rect_offset: [0.0, 0.0],
            border: [0.0; 4],
            pixels_per_unit: 100.0,
            downscale: 1.0,
        };
        Prefab { nodes: vec![root, img], sprites: vec![sprite] }
    }

    #[test]
    fn full_screen_logo_covers_the_canvas() {
        let mut ui = UiTree::new("canvas", Canvas::DESIGN);
        let root = ui.instantiate(&logo_prefab(), ui.root());
        assert!(ui.quads().is_empty(), "the logo starts hidden");
        let logo = ui.find(root, "logo").unwrap();
        ui.set_active(logo, true);
        ui.set_image_color(logo, Color::new(255.0, 255.0, 255.0, 0.5));
        let q = ui.quads();
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].pos, [[-960.0, -540.0], [-960.0, 540.0], [960.0, -540.0], [960.0, 540.0]]);
        assert_eq!(q[0].uv, [[0.0, 0.0], [0.0, 1.0], [1.0, 0.0], [1.0, 1.0]]);
        assert_eq!(q[0].color, Color32([255, 255, 255, 128]));
    }

    #[test]
    fn aspect_is_preserved_around_the_pivot() {
        let mut r = [-100.0, -100.0, 200.0, 200.0];
        preserve_aspect(&mut r, [2.0, 1.0], [0.5, 0.5]);
        assert_eq!(r, [-100.0, -50.0, 200.0, 100.0]);
        let mut r = [0.0, 0.0, 200.0, 100.0];
        preserve_aspect(&mut r, [1.0, 1.0], [0.0, 0.0]);
        assert_eq!(r, [0.0, 0.0, 100.0, 100.0]);
    }

    #[test]
    fn sliced_image_keeps_its_corners() {
        // A 40x40 sprite with 10-pixel borders, trimmed by 2 pixels on the left, stretched over 200x100.
        let mut p = logo_prefab();
        p.nodes[1].transform.size_delta = [200.0, 100.0];
        p.nodes[1].image.as_mut().unwrap().kind = IMAGE_SLICED;
        p.sprites[0] = Sprite {
            name: "frame".into(),
            texture: TextureRef { bundle: "b".into(), obj: ObjRef { node: 0, path_id: 7 } },
            texture_size: [100.0, 100.0],
            rect: [10.0, 10.0, 40.0, 40.0],
            texture_rect: [12.0, 10.0, 38.0, 40.0],
            texture_rect_offset: [2.0, 0.0],
            border: [10.0, 10.0, 10.0, 10.0],
            pixels_per_unit: 100.0,
            downscale: 1.0,
        };
        let mut ui = UiTree::new("canvas", Canvas::DESIGN);
        let root = ui.instantiate(&p, ui.root());
        let logo = ui.find(root, "logo").unwrap();
        ui.set_active(logo, true);
        let q = ui.quads();
        assert_eq!(q.len(), 9);
        // Bottom-left corner: from the trimmed edge (2 in) to the border (10 in), its texture cell likewise.
        assert_eq!(q[0].pos[0], [-98.0, -50.0]);
        assert_eq!(q[0].pos[3], [-90.0, -40.0]);
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6;
        assert!(near(q[0].uv[0], [0.12, 0.1]), "{:?}", q[0].uv[0]);
        assert!(near(q[0].uv[3], [0.2, 0.2]), "{:?}", q[0].uv[3]);
        // The middle cell stretches between the borders.
        assert_eq!(q[4].pos[0], [-90.0, -40.0]);
        assert_eq!(q[4].pos[3], [90.0, 40.0]);
        assert!(near(q[4].uv[3], [0.4, 0.4]), "{:?}", q[4].uv[3]);
    }

    #[test]
    fn nested_canvases_draw_by_sorting_order() {
        let mut ui = UiTree::new("canvas", Canvas::DESIGN);
        let first = ui.instantiate(&logo_prefab(), ui.root());
        let second = ui.instantiate(&logo_prefab(), ui.root());
        let colors = |ui: &UiTree| ui.quads().iter().map(|q| q.color).collect::<Vec<_>>();
        for (id, c) in [(first, Color::new(1.0, 0.0, 0.0, 1.0)), (second, Color::new(0.0, 1.0, 0.0, 1.0))] {
            let mut stack = vec![id];
            while let Some(n) = stack.pop() {
                ui.set_image_color(n, c);
                stack.extend(ui.node(n).children.clone());
            }
        }
        let order = colors(&ui);
        ui.node_mut(first).sorting_order = Some(11);
        let mut expected = order.clone();
        expected.rotate_left(order.len() / 2);
        assert_eq!(colors(&ui), expected);
    }

    #[test]
    fn filled_images_show_their_left_share() {
        let q = UiQuad {
            texture: None,
            pos: [[0.0, 0.0], [0.0, 10.0], [100.0, 0.0], [100.0, 10.0]],
            uv: [[0.0, 0.0], [0.0, 1.0], [1.0, 0.0], [1.0, 1.0]],
            color: Color32([255; 4]),
            material: ImageMaterial::default(),
        };
        let q = filled(q, 0.25);
        assert_eq!((q.pos[2], q.pos[3]), ([25.0, 0.0], [25.0, 10.0]));
        assert_eq!((q.uv[2], q.uv[0]), ([0.25, 0.0], [0.0, 0.0]));
    }
}
