//! The map on the interface: the field's flat map model seen from straight above, marks on it, and the frame with the
//! names around it.

use std::rc::Rc;

use aerugo_scene::Model;
use aerugo_sim::map_screen::MapShown;
use aerugo_sim::title::color_tag;
use aerugo_ui::{Affine, Color, NodeId, Triangle};

use crate::camp_view::WESTERN;
use crate::title_view::TitleScreens;

const PATH: [&str; 2] = ["Canvas_UI", "automapUI"];
const FRAMES: [&str; 2] = ["autm_frame", "autm_frame_oubei"];
const MARKS_DIR: &str = "dds3data/UI/automapUI";
/// Map units (of the model) to those of the field.
const FIELD_UNITS: f32 = 100.0;
/// The arrows, north first.
const ARROWS: [&str; 4] = ["autmnorth", "autmsouth", "autmwest", "autmeast"];
const FLOORS: &str = "autmupdown";
/// How the layer of the other floors shows, and the light of their ground.
const OTHERS: f32 = 0.502;
const OTHERS_COLOR: [f32; 3] = [0.5, 0.5, 0.5];
const GROUND: &str = "am_black_material";

/// A kind of mark: its picture, and what the name of the part of the model it stands on holds.
fn mark(kind: u32) -> Option<(&'static str, &'static [&'static str])> {
    Some(match kind {
        1 => ("autmark_elevator", &["ev"]),
        2 => ("autmark_up", &["up"]),
        3 => ("autmark_down", &["dn"]),
        4 => ("autmark_terminal", &["sv"]),
        5 => ("autmark_exit", &["ex"]),
        6 => ("autmark_recov", &["kf"]),
        7 => ("autmark_shop", &[]),
        8 => ("autmark_rag", &["rg"]),
        9 => ("autmark_comb", &["jk"]),
        10 => ("autmark_event", &["im", "xx"]),
        12 => ("autmark_pit", &["zz"]),
        _ => return None,
    })
}

/// A triangle of the model from above: its height, corners, colour, and whether it is ground.
#[derive(Debug)]
struct Piece {
    height: f32,
    corners: [[f32; 2]; 3],
    color: [f32; 3],
    ground: bool,
}

/// A block of the model: its triangles, and its parts' names and places.
#[derive(Debug, Default)]
struct Block {
    pieces: Vec<Piece>,
    parts: Vec<(String, [f32; 2])>,
}

#[derive(Debug, Default)]
pub(crate) struct MapNodes {
    root: Option<NodeId>,
    of: (i32, &'static str),
    /// The model's blocks, by area.
    areas: Vec<Vec<Block>>,
    marked: Vec<(usize, usize, u32)>,
    /// The marks' nodes and places.
    marks: Vec<(NodeId, [f32; 2])>,
}

/// The model's blocks: the root holds the areas, those the blocks, and those their parts.
fn blocks(m: &Model) -> Vec<Vec<Block>> {
    let mut world: Vec<Affine> = Vec::with_capacity(m.nodes.len());
    for n in &m.nodes {
        let own = Affine::trs(n.position, n.rotation, n.scale);
        world.push(n.parent.map_or(own, |p| world[p].mul(&own)));
    }
    let below = |i: usize| (0..m.nodes.len()).filter(move |&k| m.nodes[k].parent == Some(i));
    let block = |b: usize| {
        let mut out = Block::default();
        for part in below(b) {
            let [x, _, z] = world[part].t;
            out.parts.push((m.nodes[part].name.clone(), [x, z]));
            let Some(r) = &m.nodes[part].renderer else { continue };
            let mesh = &m.meshes[r.mesh];
            for (s, &mat) in mesh.sub_meshes.iter().zip(&r.materials) {
                let mat = &m.materials[mat];
                let [red, green, blue, _] = mat.color("_Color").unwrap_or([1.0; 4]);
                let from = s.first_index as usize;
                let Some(indices) = mesh.indices.get(from..from + s.index_count as usize) else { continue };
                for t in indices.chunks_exact(3) {
                    let at = [t[0], t[1], t[2]].map(|i| {
                        let v = (i64::from(i) + i64::from(s.base_vertex)) as usize;
                        world[part].apply(mesh.vertices[v].position)
                    });
                    out.pieces.push(Piece {
                        height: at[0][1],
                        corners: at.map(|p| [p[0], p[2]]),
                        color: [red, green, blue],
                        ground: mat.name.contains(GROUND),
                    });
                }
            }
        }
        out
    };
    below(0).map(|a| below(a).map(block).collect()).collect()
}

/// Where a point of the model is on the picture.
#[derive(Clone, Copy)]
struct View {
    middle: [f32; 2],
    scale: f32,
}

impl View {
    /// The model lies turned half around: its axes run west and south.
    fn at(&self, p: [f32; 2]) -> [f32; 2] {
        [0, 1].map(|k| (-self.middle[k] - p[k]) * self.scale)
    }
}

impl TitleScreens {
    pub(crate) fn draw_map(&mut self, shown: Option<&MapShown>) {
        let old = self.map.take();
        let Some(s) = shown else {
            if let Some(n) = old.and_then(|o| o.root) {
                self.ui.destroy(n);
            }
            return;
        };
        let mut nodes = match old {
            Some(o) if o.of == (s.field, s.part) => o,
            _ => self.load_map(s),
        };
        self.fill_map(&mut nodes, s);
        self.map = Some(nodes);
    }

    fn load_map(&mut self, s: &MapShown) -> MapNodes {
        let placed = self.instantiate_scene(&PATH);
        let root = placed.map(|r| self.ui.child(r, PATH[1]).unwrap_or(r));
        if let Some(n) = root {
            self.ui.set_active(n, true);
            self.ui.move_first(placed.unwrap_or(n));
        }
        let western = WESTERN.contains(&self.language());
        for (i, f) in FRAMES.iter().enumerate() {
            self.turn_on(self.below(root, f), western == (i == 1));
        }
        let key = format!("f{:03}", s.field);
        let path =
            format!("Assets/AssetBundle/AssetData/dds3data/fld/f/automap/{key}/{key}{}_am.prefab", s.part);
        let model = (|| {
            let mut assets = self.assets.borrow_mut();
            let ar = assets.shared_bundle(&key)?;
            let mut others = |file: &str| {
                let (bundle, node) = assets.bundle_of(file)?;
                Some((assets.shared_bundle(&bundle).ok()?, node))
            };
            Model::load(&ar, &path, &mut others).map(Rc::new)
        })();
        let model = model.inspect_err(|e| log::error!("map {path}: {e:#}")).ok();
        let areas = model.map(|m| blocks(&m)).unwrap_or_default();
        MapNodes { root, of: (s.field, s.part), areas, ..MapNodes::default() }
    }

    fn fill_map(&mut self, nodes: &mut MapNodes, s: &MapShown) {
        let root = nodes.root;
        let half = self.ui.canvas.height * 0.5;
        // The picture's middle is on whole units of the model.
        let middle = s.middle.map(|v| (v / FIELD_UNITS as i32) as f32);
        let view = View { middle, scale: half / s.half_height };
        for (name, list, others) in [("autm_mapReal", &s.blocks, false), ("autm_mapHalf", &s.others, true)] {
            let Some(n) = self.below(root, name) else { continue };
            let found = list.iter().filter_map(|&(a, o)| nodes.areas.get(a)?.get(o));
            let mut pieces: Vec<&Piece> =
                found.flat_map(|b| &b.pieces).filter(|p| !others || p.ground).collect();
            pieces.sort_by(|a, b| a.height.total_cmp(&b.height));
            let triangles = pieces.iter().map(|p| {
                let ([r, g, b], a) = if others { (OTHERS_COLOR, OTHERS) } else { (p.color, 1.0) };
                Triangle { corners: p.corners.map(|c| view.at(c)), color: Color { r, g, b, a } }
            });
            let triangles = triangles.collect();
            self.ui.set_triangles(n, triangles);
        }
        self.place_marks(nodes, s, view);

        let me = self.below(root, "autmmark_selfveiw");
        let [this, sight] = ["self", "view"].map(|n| self.below(me, n));
        let cover = self.below(me, "darkzone");
        for n in [this, sight] {
            self.turn_on(n, s.player.is_some());
        }
        self.turn_on(cover, s.dark && s.player.is_some());
        if let Some((p, heading, camera)) = s.player {
            let [x, y] = view.at(p.map(|v| -v / FIELD_UNITS));
            if let Some(n) = cover {
                self.ui.set_local_position(n, [x, y, 0.0]);
            }
            for (n, turn) in [(this, (heading + 180.0) % 360.0), (sight, -((camera + 180.0) % 360.0))] {
                if let Some(n) = n {
                    self.ui.set_local_position(n, [x, y, 0.0]);
                    self.ui.set_turn(n, turn);
                }
            }
        }

        let frame = self.below(root, FRAMES[usize::from(WESTERN.contains(&self.language()))]);
        for (arrow, &on) in ARROWS.iter().zip(&s.ways) {
            self.turn_on(self.below(frame, &format!("{arrow}/autmya")), on);
        }
        self.write(self.below(frame, "autmlocation/Text_locationTM"), &color_tag(&s.title, 0));
        for (n, (name, far, opaque)) in ["Text_floor_uTM", "Text_floorTM"].iter().zip(&s.names) {
            let n = self.below(frame, &format!("autmlocation/floor_mask/autm_floor/{n}"));
            self.write(n, &color_tag(name, 0));
            if let Some(n) = n {
                let [x, _, z] = self.ui.local_position(n);
                self.ui.set_local_position(n, [x, *far as f32, z]);
                let color = self.ui.text(n).map(|t| t.style.color);
                if let Some(c) = color {
                    self.ui.set_text_color(n, Color { a: *opaque, ..c });
                }
            }
        }
        for (i, way) in ["up", "down"].iter().enumerate() {
            let n = self.below(frame, &format!("{FLOORS}/{FLOORS}_{way}"));
            self.animate(n, FLOORS, i32::from(s.floors[i]));
            for form in ["stretch_off", "stretch_on"] {
                self.write(self.below(n, &format!("{form}/TextTM")), &color_tag(&s.floor_help[i], 0));
            }
        }
    }

    /// The marks: each on the first part of its block named for it that has none yet, or else on the first part.
    fn place_marks(&mut self, nodes: &mut MapNodes, s: &MapShown, view: View) {
        let Some(base) = self.below(nodes.root, "autom_icon") else { return };
        if nodes.marked != s.marks {
            for (n, _) in std::mem::take(&mut nodes.marks) {
                self.ui.destroy(n);
            }
            let mut taken: Vec<(usize, usize, usize)> = Vec::new();
            for &(a, o, kind) in &s.marks {
                let Some((picture, names)) = mark(kind) else { continue };
                let Some(b) = nodes.areas.get(a).and_then(|x| x.get(o)) else { continue };
                let found = b.parts.iter().enumerate().position(|(i, (name, _))| {
                    names.iter().any(|w| name.contains(w)) && !taken.contains(&(a, o, i))
                });
                let part = found.unwrap_or(0);
                let Some(&(_, at)) = b.parts.get(part) else { continue };
                taken.push((a, o, part));
                self.instantiate_at(base, "common", MARKS_DIR, picture);
                if let Some(&n) = self.ui.node(base).children.last() {
                    nodes.marks.push((n, at));
                }
            }
            nodes.marked.clone_from(&s.marks);
        }
        for &(n, at) in &nodes.marks {
            let [x, y] = view.at(at);
            self.ui.set_local_position(n, [x, y, 0.0]);
            self.ui.set_local_scale(n, s.mark_size);
        }
    }
}
