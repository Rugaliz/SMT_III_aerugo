//! Models: prefab hierarchies with their meshes, materials and animations, and posed instances of them.

use std::collections::HashMap;
use std::rc::Rc;

use aerugo_unity::{Archive, ObjRef, ReadOpts};
use anyhow::{Context, Result, ensure};
use serde_json::Value;

use crate::animator::{Animator, Controller, Target};
use crate::clip::{Clip, FloatCurve, crc32};
use crate::math::{Mat4, Quat, Vec3, look_rotation, quat_conj, quat_mul};
use crate::mesh::Mesh;
use crate::particles::{ParticleState, ParticleSystem};

/// A texture asset: the serialized file holding it and its id there.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TextureRef {
    pub file: String,
    pub path_id: i64,
}

/// Render queue of materials that do not set one.
const GEOMETRY_QUEUE: i32 = 2000;
/// Shader queue tags and their numbers.
const QUEUES: [(&str, i32); 2] = [("Geometry", GEOMETRY_QUEUE), ("Transparent", 3000)];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Material {
    pub name: String,
    pub queue: i32,
    pub keywords: Vec<String>,
    /// Its shadow is as dense as its image's alpha, and it has a back side that casts none.
    pub see_through: bool,
    pub cut_out: bool,
    floats: HashMap<String, f32>,
    colors: HashMap<String, [f32; 4]>,
    /// Texture, scale and offset by property.
    pub textures: HashMap<String, (TextureRef, [f32; 4])>,
    /// The shader's name (read for particle materials only).
    pub shader: String,
}

/// The kind of surface a material says it is, when it is not its shader's.
fn render_type(v: &Value) -> Option<&str> {
    let tags = v["stringTagMap"].as_array()?;
    tags.iter().find(|t| t["first"] == "RenderType")?["second"].as_str()
}

impl Material {
    pub fn float(&self, name: &str) -> Option<f32> {
        self.floats.get(name).copied()
    }

    /// The number whose name hashes to `hash` (its low bits), and its name.
    fn float_hashed(&self, hash: u32) -> Option<(&str, f32)> {
        let same = |k: &str| crc32(k.as_bytes()) & ((1 << crate::clip::MATERIAL_KIND_BITS) - 1) == hash;
        self.floats.iter().find(|(k, _)| same(k)).map(|(k, &v)| (k.as_str(), v))
    }

    pub fn set_float(&mut self, name: &str, v: f32) {
        self.floats.insert(name.to_string(), v);
    }

    pub fn color(&self, name: &str) -> Option<[f32; 4]> {
        self.colors.get(name).copied()
    }

    pub fn has_keyword(&self, k: &str) -> bool {
        self.keywords.iter().any(|x| x == k)
    }
}

/// A mesh drawn by an object.
#[derive(Clone, Debug)]
pub struct Renderer {
    pub mesh: usize,
    /// Material of each sub-mesh.
    pub materials: Vec<usize>,
    /// Bones (object indices); empty for rigid meshes.
    pub bones: Vec<Option<usize>>,
    /// Initial blend shape weights.
    pub shape_weights: Vec<f32>,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub name: String,
    pub parent: Option<usize>,
    pub active: bool,
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
    pub renderer: Option<Renderer>,
    /// Material float curves that play on their own: (property, curve).
    pub material_curves: Vec<(String, FloatCurve)>,
    /// The layer cameras pick it by.
    pub layer: u32,
    /// Textures shown one after another.
    pub flip_images: Vec<TextureRef>,
    /// A particle system it runs.
    pub particles: Option<Rc<ParticleSystem>>,
}

#[derive(Clone, Debug, Default)]
pub struct Model {
    pub name: String,
    pub nodes: Vec<Node>,
    pub meshes: Vec<Rc<Mesh>>,
    pub materials: Vec<Material>,
    /// Animators: object and controller.
    pub animators: Vec<(usize, Rc<Controller>)>,
    /// Objects a glow script keeps turned to the camera.
    pub facing: Vec<usize>,
    /// Lights that shine one way (along their object's third axis): object, colour times strength.
    pub suns: Vec<(usize, Vec3)>,
}

struct Loader<'a> {
    ar: &'a Archive,
    node: usize,
    own: File,
    /// Finds the file objects of other files are in.
    others: &'a mut Others<'a>,
    model: Model,
    /// Asset ids already loaded; materials with their file's name.
    meshes: HashMap<(String, i64), usize>,
    materials: HashMap<(String, i64), usize>,
    /// Object index by transform id.
    transforms: HashMap<i64, usize>,
    /// Skinned renderers' bone transform ids, resolved at the end.
    bones: Vec<(usize, Vec<i64>)>,
    /// Object index by game object id, and objects scripts turn to the camera (by id, resolved at the end).
    game_objects: HashMap<i64, usize>,
    facing: Vec<i64>,
}

/// The bundle a file is in and its index in it.
pub type Others<'a> = dyn FnMut(&str) -> Option<(Rc<Archive>, usize)> + 'a;

/// A file's name and those it refers to.
struct File {
    name: String,
    externals: Vec<String>,
}

impl File {
    fn of(ar: &Archive, node: usize) -> Result<Self> {
        let sf = ar.serialized(node)?;
        let name = |p: &str| p.rsplit('/').next().unwrap_or(p).to_string();
        Ok(Self {
            name: ar.bundle.nodes[node].path.clone(),
            externals: sf.externals.iter().map(|e| name(&e.path)).collect(),
        })
    }

    /// The file an object reference is into, and the object's number there.
    fn refers_to(&self, v: &Value) -> Option<(&str, i64)> {
        let id = v["m_PathID"].as_i64().filter(|&i| i != 0)?;
        let file = match v["m_FileID"].as_i64()? {
            0 => &self.name,
            n => self.externals.get(n as usize - 1)?,
        };
        Some((file, id))
    }

    fn texture(&self, v: &Value) -> Option<TextureRef> {
        self.refers_to(v).map(|(file, path_id)| TextureRef { file: file.to_string(), path_id })
    }
}

const OPTS: ReadOpts = ReadOpts { max_array: usize::MAX, max_bytes: 0, max_string: usize::MAX };

fn local(v: &Value) -> Option<i64> {
    let id = v["m_PathID"].as_i64()?;
    (id != 0 && v["m_FileID"].as_i64() == Some(0)).then_some(id)
}

fn num(v: &Value, k: &str) -> Result<f32> {
    v[k].as_f64().map(|f| f as f32).with_context(|| format!("field {k}"))
}

fn vec3(v: &Value) -> Result<Vec3> {
    Ok([num(v, "x")?, num(v, "y")?, num(v, "z")?])
}

/// A color. (Some stored ones have a component that is not a number, in properties nothing uses.)
fn rgba(v: &Value) -> Result<[f32; 4]> {
    let c = |k: &str| if v[k].is_null() && v.get(k).is_some() { Ok(f32::NAN) } else { num(v, k) };
    Ok([c("r")?, c("g")?, c("b")?, c("a")?])
}

/// Elements of a list, whichever way the reader stored it.
fn list(v: &Value) -> &[Value] {
    v.as_array().or_else(|| v["items"].as_array()).map_or(&[], Vec::as_slice)
}

impl Model {
    /// Load the prefab at asset path `path` of `ar`; `others` finds other files.
    pub fn load<'a>(ar: &'a Archive, path: &str, others: &'a mut Others<'a>) -> Result<Model> {
        let want = path.to_lowercase();
        let (_, root) = ar
            .container
            .iter()
            .find(|(p, _)| p.to_lowercase() == want)
            .with_context(|| format!("no prefab {path}"))?;
        let node = root.node;
        let mut l = Loader {
            ar,
            node,
            own: File::of(ar, node)?,
            others,
            model: Model::default(),
            meshes: HashMap::new(),
            materials: HashMap::new(),
            transforms: HashMap::new(),
            bones: Vec::new(),
            game_objects: HashMap::new(),
            facing: Vec::new(),
        };
        l.game_object(root.path_id, None)?;
        l.model.part_animated_materials();
        for (o, ids) in std::mem::take(&mut l.bones) {
            let bones: Vec<Option<usize>> = ids.iter().map(|id| l.transforms.get(id).copied()).collect();
            if let Some(r) = &mut l.model.nodes[o].renderer {
                r.bones = bones;
            }
        }
        l.model.facing = l.facing.iter().filter_map(|id| l.game_objects.get(id).copied()).collect();
        l.model.name = l.model.nodes.first().map(|n| n.name.clone()).unwrap_or_default();
        Ok(l.model)
    }

    /// Give the objects whose materials animators change copies of their own, as others may share them.
    fn part_animated_materials(&mut self) {
        let mut own: Vec<usize> = Vec::new();
        for (root, c) in &self.animators {
            let paths: Vec<u32> = c
                .clips
                .iter()
                .flat_map(|c| &c.bindings)
                .filter(|b| matches!(b.property, crate::clip::Property::MaterialFloat(_)))
                .map(|b| b.path)
                .collect();
            if !paths.is_empty() {
                let hash = |o| self.path_below(*root, o).map(|p| crc32(p.as_bytes()));
                own.extend((0..self.nodes.len()).filter(|&o| hash(o).is_some_and(|h| paths.contains(&h))));
            }
        }
        for o in own {
            let Some(r) = &mut self.nodes[o].renderer else { continue };
            for m in &mut r.materials {
                self.materials.push(self.materials[*m].clone());
                *m = self.materials.len() - 1;
            }
        }
    }

    /// The object's path below `root`, as bindings name it.
    fn path_below(&self, root: usize, mut o: usize) -> Option<String> {
        let mut parts = Vec::new();
        while o != root {
            parts.push(self.nodes[o].name.as_str());
            o = self.nodes[o].parent?;
        }
        parts.reverse();
        Some(parts.join("/"))
    }
}

impl Loader<'_> {
    fn read(&self, id: i64) -> Result<(String, Value)> {
        let (c, v, _) = self.ar.read(ObjRef { node: self.node, path_id: id }, OPTS)?;
        Ok((c, v))
    }

    fn game_object(&mut self, id: i64, parent: Option<usize>) -> Result<usize> {
        let (class, go) = self.read(id)?;
        ensure!(class == "GameObject", "object {id} is a {class}");
        let mut components = Vec::new();
        for c in list(&go["m_Component"]) {
            if let Some(cid) = local(&c["component"]) {
                components.push((cid, self.read(cid)?));
            }
        }
        let (tid, t) = components
            .iter()
            .find(|(_, (c, _))| c == "Transform")
            .map(|(i, (_, v))| (*i, v.clone()))
            .context("object without a transform")?;
        let q = &t["m_LocalRotation"];
        let at = self.model.nodes.len();
        self.transforms.insert(tid, at);
        self.game_objects.insert(id, at);
        self.model.nodes.push(Node {
            name: go["m_Name"].as_str().unwrap_or("").to_string(),
            parent,
            active: go["m_IsActive"].as_bool().unwrap_or(false) || go["m_IsActive"].as_u64() == Some(1),
            position: vec3(&t["m_LocalPosition"])?,
            rotation: [num(q, "x")?, num(q, "y")?, num(q, "z")?, num(q, "w")?],
            scale: vec3(&t["m_LocalScale"])?,
            renderer: None,
            material_curves: Vec::new(),
            layer: go["m_Layer"].as_u64().unwrap_or(0) as u32,
            flip_images: Vec::new(),
            particles: None,
        });
        let mesh_id =
            components.iter().find(|(_, (c, _))| c == "MeshFilter").map(|(_, (_, v))| v["m_Mesh"].clone());
        for (_, (class, v)) in &components {
            match class.as_str() {
                "MeshRenderer" | "SkinnedMeshRenderer" => self.renderer(at, class, v, mesh_id.as_ref())?,
                "Light" => self.light(at, v)?,
                "Animator" => self.animator(at, v)?,
                "MonoBehaviour" => {
                    self.model.nodes[at].flip_images =
                        list(&v["Images"]).iter().filter_map(|t| self.own.texture(t)).collect();
                    // A glow script: the object it names faces the camera.
                    if let Some(id) = local(&v["hikari_obj"]) {
                        self.facing.push(id);
                    }
                }
                _ => {}
            }
        }
        let component = |name: &str| components.iter().find(|(_, (c, _))| c == name).map(|(_, (_, v))| v);
        if let (Some(ps), Some(r)) = (component("ParticleSystem"), component("ParticleSystemRenderer")) {
            self.particles(at, ps, r)?;
        }
        for c in list(&t["m_Children"]) {
            let Some(child) = local(c) else { continue };
            let (_, ct) = self.read(child)?;
            if let Some(g) = local(&ct["m_GameObject"]) {
                self.game_object(g, Some(at))?;
            }
        }
        // (It may move the materials of what is below.)
        for (_, (_, v)) in components.iter().filter(|(_, (c, _))| c == "Animation") {
            self.material_animation(at, v)?;
        }
        Ok(at)
    }

    fn renderer(&mut self, at: usize, class: &str, v: &Value, filter: Option<&Value>) -> Result<()> {
        let enabled = v["m_Enabled"].as_bool().unwrap_or(false) || v["m_Enabled"].as_u64() == Some(1);
        let skinned = class == "SkinnedMeshRenderer";
        let mesh = if skinned { Some(&v["m_Mesh"]) } else { filter };
        let Some((file, id)) = mesh.and_then(|m| self.own.refers_to(m)) else { return Ok(()) };
        let key = (file.to_string(), id);
        if !enabled {
            return Ok(());
        }
        let mesh = match self.meshes.get(&key) {
            Some(&m) => m,
            None => {
                let m = if key.0 == self.own.name {
                    Mesh::load(self.ar, ObjRef { node: self.node, path_id: id })?
                } else {
                    let (ar, node) = (self.others)(&key.0)
                        .with_context(|| format!("a mesh of file {}, which is not found", key.0))?;
                    Mesh::load(&ar, ObjRef { node, path_id: id })?
                };
                self.model.meshes.push(Rc::new(m));
                self.meshes.insert(key, self.model.meshes.len() - 1);
                self.model.meshes.len() - 1
            }
        };
        let mut materials = Vec::new();
        for m in list(&v["m_Materials"]) {
            materials.push(self.material(m)?);
        }
        if skinned {
            let ids = list(&v["m_Bones"]).iter().map(|b| local(b).unwrap_or(0)).collect();
            self.bones.push((at, ids));
        }
        let shape_weights =
            list(&v["m_BlendShapeWeights"]).iter().map(|w| w.as_f64().unwrap_or(0.0) as f32).collect();
        self.model.nodes[at].renderer = Some(Renderer { mesh, materials, bones: Vec::new(), shape_weights });
        Ok(())
    }

    fn light(&mut self, at: usize, v: &Value) -> Result<()> {
        const ONE_WAY: i64 = 1;
        let on = v["m_Enabled"].as_bool().unwrap_or(false) || v["m_Enabled"].as_u64() == Some(1);
        if on && v["m_Type"].as_i64() == Some(ONE_WAY) {
            let [r, g, b, _] = rgba(&v["m_Color"])?;
            let strength = num(v, "m_Intensity")?;
            self.model.suns.push((at, [r, g, b].map(|c| c * strength)));
        }
        Ok(())
    }

    /// A particle system and its renderer (those that use what is not supported are left out, with a warning).
    fn particles(&mut self, at: usize, ps: &Value, renderer: &Value) -> Result<()> {
        if !(renderer["m_Enabled"].as_bool().unwrap_or(false) || renderer["m_Enabled"].as_u64() == Some(1)) {
            return Ok(());
        }
        let name = self.model.nodes[at].name.clone();
        let mut system = match ParticleSystem::load(ps, renderer) {
            Ok(s) => s,
            Err(e) => {
                log::warn!("particle system {name}: {e:#} is not supported");
                return Ok(());
            }
        };
        let Some(m) = list(&renderer["m_Materials"]).first() else { return Ok(()) };
        system.material = self.material(m)?;
        if let Some(id) = local(m) {
            let (_, mv) = self.read(id)?;
            if let Some(sid) = local(&mv["m_Shader"]) {
                let (_, sv) = self.read(sid)?;
                let form = &sv["m_ParsedForm"];
                let shader = form["m_Name"].as_str().unwrap_or("").to_string();
                let material = &mut self.model.materials[system.material];
                material.shader = shader;
                // A material without a queue of its own takes its shader's.
                if mv["m_CustomRenderQueue"].as_i64().unwrap_or(-1) < 0 {
                    let pass = &form["m_SubShaders"][0]["m_Passes"][0]["m_State"]["m_Tags"]["tags"];
                    let tags = list(pass).iter().chain(list(&form["m_SubShaders"][0]["m_Tags"]["tags"]));
                    let queue = tags.filter(|t| t["first"] == "QUEUE").find_map(|t| t["second"].as_str());
                    match queue.and_then(|q| QUEUES.iter().find(|n| n.0 == q)) {
                        Some(&(_, q)) => material.queue = q,
                        None => log::warn!("particle shader queue {queue:?} is not supported"),
                    }
                }
            }
        }
        self.model.nodes[at].particles = Some(Rc::new(system));
        Ok(())
    }

    /// The index of the material referred to.
    fn material(&mut self, r: &Value) -> Result<usize> {
        let key = self.own.refers_to(r).map(|(file, id)| (file.to_string(), id));
        if let Some(&m) = key.as_ref().and_then(|k| self.materials.get(k)) {
            return Ok(m);
        }
        let material = match &key {
            None => Material::default(),
            Some((_, id)) if local(r).is_some() => material(&self.read(*id)?, &self.own)?,
            Some((file, id)) => match (self.others)(file) {
                Some((ar, node)) => {
                    let (class, v, _) = ar.read(ObjRef { node, path_id: *id }, OPTS)?;
                    material(&(class, v), &File::of(&ar, node)?)?
                }
                None => {
                    log::warn!("a material of file {file}, which is not found");
                    Material::default()
                }
            },
        };
        self.model.materials.push(material);
        let i = self.model.materials.len() - 1;
        if let Some(k) = key {
            self.materials.insert(k, i);
        }
        Ok(i)
    }

    fn animator(&mut self, at: usize, v: &Value) -> Result<()> {
        let Some(id) = local(&v["m_Controller"]) else { return Ok(()) };
        let (class, controller) = self.read(id)?;
        if class != "AnimatorController" {
            log::warn!("animator controller is a {class} (not supported)");
            return Ok(());
        }
        let mut clips = Vec::new();
        for c in list(&controller["m_AnimationClips"]) {
            let id = local(c).context("clip in another file")?;
            clips.push(Clip::load(&self.read(id)?.1)?);
        }
        self.model.animators.push((at, Rc::new(Controller::load(&controller, clips)?)));
        Ok(())
    }

    /// An `Animation` component playing a clip of material floats.
    fn material_animation(&mut self, at: usize, v: &Value) -> Result<()> {
        let Some(id) = local(&v["m_Animation"]) else { return Ok(()) };
        let (_, clip) = self.read(id)?;
        for c in list(&clip["m_FloatCurves"]) {
            let Some(attr) = c["attribute"].as_str().and_then(|a| a.strip_prefix("material.")) else {
                log::warn!("animated property {} is not supported", c["attribute"]);
                continue;
            };
            let mut target = Some(at);
            for name in c["path"].as_str().unwrap_or("").split('/').filter(|n| !n.is_empty()) {
                let nodes = &self.model.nodes;
                target =
                    target.and_then(|t| nodes.iter().position(|n| n.parent == Some(t) && n.name == name));
            }
            let Some(target) = target else {
                log::debug!("animated object {} is not there", c["path"]);
                continue;
            };
            self.model.nodes[target].material_curves.push((attr.to_string(), FloatCurve::load(&c["curve"])?));
        }
        Ok(())
    }
}

/// A material stored in `file`.
fn material((class, v): &(String, Value), file: &File) -> Result<Material> {
    ensure!(class == "Material", "a material is a {class}");
    let sp = &v["m_SavedProperties"];
    let queue = v["m_CustomRenderQueue"].as_i64().unwrap_or(-1) as i32;
    let mut m = Material {
        name: v["m_Name"].as_str().unwrap_or("").to_string(),
        queue: if queue < 0 { GEOMETRY_QUEUE } else { queue },
        see_through: matches!(render_type(v), Some("Transparent" | "TransparentCutout")),
        cut_out: render_type(v) == Some("TransparentCutout"),
        keywords: v["m_ShaderKeywords"].as_str().unwrap_or("").split(' ').map(String::from).collect(),
        ..Material::default()
    };
    for f in list(&sp["m_Floats"]) {
        if let Some(n) = f["first"].as_str() {
            m.floats.insert(n.to_string(), f["second"].as_f64().unwrap_or(0.0) as f32);
        }
    }
    for c in list(&sp["m_Colors"]) {
        if let Some(n) = c["first"].as_str() {
            m.colors.insert(n.to_string(), rgba(&c["second"])?);
        }
    }
    for t in list(&sp["m_TexEnvs"]) {
        let (Some(n), Some(r)) = (t["first"].as_str(), file.texture(&t["second"]["m_Texture"])) else {
            continue;
        };
        let (s, o) = (&t["second"]["m_Scale"], &t["second"]["m_Offset"]);
        m.textures.insert(n.to_string(), (r, [num(s, "x")?, num(s, "y")?, num(o, "x")?, num(o, "y")?]));
    }
    Ok(m)
}

/// A drawn part of an instance.
#[derive(Clone, Copy, Debug)]
pub struct Surface {
    pub node: usize,
    pub mesh: usize,
    pub sub_mesh: usize,
    pub material: usize,
}

/// A model placed in the scene.
#[derive(Debug)]
pub struct ModelInstance {
    pub model: Rc<Model>,
    /// The whole instance is shown.
    pub active: bool,
    /// Object transforms (position, rotation, scale) and activity.
    pub locals: Vec<(Vec3, Quat, Vec3)>,
    pub node_active: Vec<bool>,
    /// Objects drawn see-through with an alpha (and what hangs from them).
    pub node_alpha: Vec<Option<f32>>,
    pub materials: Vec<Material>,
    /// Blend shape weights per object.
    pub shapes: Vec<Vec<f32>>,
    pub animators: Vec<(usize, Animator)>,
    /// Object index by path hash, per animator.
    paths: Vec<HashMap<u32, usize>>,
    /// Seconds the instance has been shown (for curves that play on their own).
    shown_for: f32,
    /// Placement of the whole instance; its root object's own transform when not set.
    pub root: Option<(Vec3, Quat, Vec3)>,
    /// The particles of each object that runs a particle system.
    pub particles: Vec<Option<ParticleState>>,
}

impl ModelInstance {
    pub fn new(model: Rc<Model>) -> Self {
        let animators: Vec<(usize, Animator)> =
            model.animators.iter().map(|(o, c)| (*o, Animator::new(c.clone()))).collect();
        let paths = animators
            .iter()
            .map(|(root, _)| {
                (0..model.nodes.len())
                    .filter_map(|o| Some((crc32(model.path_below(*root, o)?.as_bytes()), o)))
                    .collect()
            })
            .collect();
        Self {
            active: true,
            locals: model.nodes.iter().map(|n| (n.position, n.rotation, n.scale)).collect(),
            node_active: model.nodes.iter().map(|n| n.active).collect(),
            node_alpha: vec![None; model.nodes.len()],
            materials: model.materials.clone(),
            shapes: model
                .nodes
                .iter()
                .map(|n| {
                    let Some(r) = &n.renderer else { return Vec::new() };
                    let mut w = r.shape_weights.clone();
                    w.resize(model.meshes[r.mesh].blend_shapes.len(), 0.0);
                    w
                })
                .collect(),
            animators,
            paths,
            shown_for: 0.0,
            root: None,
            particles: model
                .nodes
                .iter()
                .map(|n| n.particles.as_ref().map(|_| ParticleState::default()))
                .collect(),
            model,
        }
    }

    /// Advance animations by `dt` seconds (only while shown).
    pub fn advance(&mut self, dt: f32) {
        if !self.active {
            return;
        }
        self.shown_for += dt;
        // Materials' own curves first: what an animator moves is the animator's.
        let model = self.model.clone();
        for n in &model.nodes {
            let Some(r) = &n.renderer else { continue };
            for (name, curve) in &n.material_curves {
                if let Some(v) = curve.at(self.shown_for) {
                    for &m in &r.materials {
                        self.materials[m].set_float(name, v);
                    }
                }
            }
        }
        for (_, a) in &mut self.animators {
            a.advance(dt);
        }
        let mut animators = std::mem::take(&mut self.animators);
        for (i, (_, a)) in animators.iter_mut().enumerate() {
            a.apply(&mut Pose { instance: self, paths: i });
        }
        self.animators = animators;
        for (i, n) in model.nodes.iter().enumerate() {
            if let (Some(s), Some(state)) = (&n.particles, &mut self.particles[i])
                && self.node_active[i]
            {
                state.step(s, dt);
            }
        }
    }

    /// Turn the objects glow scripts name to face `camera` (their forward to it, up as near `up`), as their script
    /// does every frame.
    pub fn face_camera(&mut self, camera: Vec3, up: Vec3) {
        if self.model.facing.is_empty() {
            return;
        }
        let model = self.model.clone();
        for &n in &model.facing {
            let Some(parent) = model.nodes[n].parent else { continue };
            let at = self.world()[n].point([0.0; 3]);
            let way = [camera[0] - at[0], camera[1] - at[1], camera[2] - at[2]];
            let Some(look) = look_rotation(way, up) else { continue };
            self.locals[n].1 = quat_mul(quat_conj(self.world_rotation(parent)), look);
        }
    }

    /// Set a value of the materials drawn by the first object under each object glow scripts turn (as those scripts
    /// set the glow's alpha power).
    pub fn set_facing_float(&mut self, name: &str, value: f32) {
        let model = self.model.clone();
        for &n in &model.facing {
            let Some(child) = model.nodes.iter().position(|c| c.parent == Some(n)) else { continue };
            if let Some(r) = &model.nodes[child].renderer {
                for &m in &r.materials {
                    self.materials[m].set_float(name, value);
                }
            }
        }
    }

    /// The rotation of object `n` in the world.
    fn world_rotation(&self, n: usize) -> Quat {
        let own = if n == 0 { self.root.unwrap_or(self.locals[0]).1 } else { self.locals[n].1 };
        match self.model.nodes[n].parent {
            Some(p) => quat_mul(self.world_rotation(p), own),
            None => own,
        }
    }

    /// The object named `name`: as it is, with '_' for its spaces, or with its spine or neck named in English.
    pub fn bone(&self, name: &str) -> Option<usize> {
        let find = |s: &str| self.model.nodes.iter().position(|n| n.name == s);
        let u = name.replace(' ', "_");
        find(name)
            .or_else(|| find(&u))
            .or_else(|| find(&u.replace("脊椎", "spine")))
            .or_else(|| find(&u.replace("脊椎", "Spine")))
            .or_else(|| find(&u.replace('首', "neck")))
            .or_else(|| find(&u.replace('首', "Neck")))
    }

    /// The world matrix of object `n` with the instance placed at `root`.
    pub fn world_of(&self, n: usize, root: (Vec3, Quat, Vec3)) -> Mat4 {
        let (p, q, s) = if n == 0 { root } else { self.locals[n] };
        let m = Mat4::trs(p, q, s);
        self.model.nodes[n].parent.map_or(m, |p| self.world_of(p, root).mul(&m))
    }

    /// World matrices of every object.
    pub fn world(&self) -> Vec<Mat4> {
        let mut out: Vec<Mat4> = Vec::with_capacity(self.locals.len());
        for (i, n) in self.model.nodes.iter().enumerate() {
            let (p, q, s) = if i == 0 { self.root.unwrap_or(self.locals[0]) } else { self.locals[i] };
            let m = Mat4::trs(p, q, s);
            out.push(n.parent.map_or(m, |p| out[p].mul(&m)));
        }
        out
    }

    /// The surfaces shown.
    pub fn surfaces(&self) -> Vec<Surface> {
        self.shown_surfaces().1
    }

    /// The way to the first light it has shown, and its colour.
    pub fn sun(&self) -> Option<(Vec3, Vec3)> {
        let shown = self.shown_surfaces().0;
        let &(at, color) = self.model.suns.iter().find(|s| shown.get(s.0) == Some(&true))?;
        let [x, y, z] = self.world()[at].vector([0.0, 0.0, -1.0]);
        let l = (x * x + y * y + z * z).sqrt();
        Some(([x / l, y / l, z / l], color))
    }

    /// Which objects are shown, and the surfaces of those.
    fn shown_surfaces(&self) -> (Vec<bool>, Vec<Surface>) {
        let mut out = Vec::new();
        if !self.active {
            return (Vec::new(), out);
        }
        let mut shown = vec![false; self.model.nodes.len()];
        for (i, n) in self.model.nodes.iter().enumerate() {
            shown[i] = self.node_active[i] && n.parent.is_none_or(|p| shown[p]);
            let Some(r) = n.renderer.as_ref().filter(|_| shown[i]) else { continue };
            let subs = self.model.meshes[r.mesh].sub_meshes.len();
            for (sub_mesh, &material) in r.materials.iter().enumerate().take(subs) {
                out.push(Surface { node: i, mesh: r.mesh, sub_mesh, material });
            }
        }
        (shown, out)
    }
}

/// An instance as an animator's target.
struct Pose<'a> {
    instance: &'a mut ModelInstance,
    paths: usize,
}

impl Pose<'_> {
    fn shape_index(&self, object: usize, shape: u32) -> Option<usize> {
        let m = &self.instance.model;
        let mesh = m.nodes[object].renderer.as_ref()?.mesh;
        m.meshes[mesh].blend_shapes.iter().position(|s| crc32(s.name.as_bytes()) == shape)
    }
}

impl Target for Pose<'_> {
    fn object(&self, path: u32) -> Option<usize> {
        self.instance.paths[self.paths].get(&path).copied()
    }
    fn local(&self, object: usize) -> (Vec3, Quat, Vec3) {
        self.instance.locals[object]
    }
    fn rest(&self, object: usize) -> (Vec3, Quat, Vec3) {
        let n = &self.instance.model.nodes[object];
        (n.position, n.rotation, n.scale)
    }
    fn set_local(&mut self, object: usize, pose: (Vec3, Quat, Vec3)) {
        self.instance.locals[object] = pose;
    }
    fn rest_active(&self, object: usize) -> bool {
        self.instance.model.nodes[object].active
    }
    fn set_active(&mut self, object: usize, active: bool) {
        self.instance.node_active[object] = active;
    }
    fn shape(&self, object: usize, shape: u32) -> Option<(f32, f32)> {
        let i = self.shape_index(object, shape)?;
        let r = self.instance.model.nodes[object].renderer.as_ref()?;
        Some((self.instance.shapes[object][i], r.shape_weights.get(i).copied().unwrap_or(0.0)))
    }
    fn set_shape(&mut self, object: usize, shape: u32, weight: f32) {
        if let Some(i) = self.shape_index(object, shape) {
            self.instance.shapes[object][i] = weight;
        }
    }
    fn material_float(&self, object: usize, name: u32) -> Option<(f32, f32)> {
        let model = &self.instance.model;
        let r = model.nodes[object].renderer.as_ref()?;
        r.materials.iter().find_map(|&m| {
            let (k, now) = self.instance.materials[m].float_hashed(name)?;
            Some((now, model.materials[m].float(k).unwrap_or(now)))
        })
    }
    fn set_material_float(&mut self, object: usize, name: u32, value: f32) {
        let model = self.instance.model.clone();
        for &m in model.nodes[object].renderer.iter().flat_map(|r| &r.materials) {
            let m = &mut self.instance.materials[m];
            if let Some(k) = m.float_hashed(name).map(|f| f.0.to_string()) {
                m.set_float(&k, value);
            }
        }
    }
}
