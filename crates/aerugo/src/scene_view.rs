//! The 3D scene on the screen: the field's and units' models, their animation, and the list of surfaces and
//! effects the renderer draws.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use aerugo_gfx::{
    Bloom, Caster, DepthOfField, Gfx, HoldFilter, Laid, RipplePass, Sampling, SceneFrame, SceneVertex,
    ScreenBlur, SkyFilter, SurfaceDraw, SurfaceParams, SurfaceState, TextureId,
};
use aerugo_scene::generated::{
    DISTORTION_SIZE, RIPPLE_WAVE_WIDTH, TOON_SIZE, distortion_texture, ripple_wave_texture, toon_texture,
};
use aerugo_scene::math::{Mat4, quat_conj, quat_euler, quat_mul, quat_nlerp, quat_y};
use aerugo_scene::model::TextureRef;
use aerugo_scene::{Material, Model, ModelInstance};
use aerugo_sim::GAME_TICK_HZ;
use aerugo_sim::field_fog::On;
use aerugo_sim::particles::{Picture, SpriteFrame};
use aerugo_sim::scene::{self, Casts, FieldModel, SceneState, SceneView, Shadow, Unit};
use aerugo_sim::sky::{self, FilterColors};
use aerugo_unity::{ObjRef, Texture2D, TextureFormat};
use anyhow::{Context, Result};

use crate::assets::Assets;

/// The layer only the overview's second camera draws, flat and over all else: half the height it shows, its near
/// and far plane, the part of the depth range it gets here and how much later it is drawn.
/// Textures not drawn for this many frames are let go while all take more than this (bytes).
const FRAMES_KEPT: u64 = 600;
const MOST_TEXTURES: u64 = 512 << 20;
const OVER_LAYER: u32 = 19;
const OVER_HALF_HEIGHT: f32 = 8.4;
const OVER_NEAR: f32 = 0.16;
const OVER_FAR: f32 = 800.0;
const OVER_DEPTH: f32 = 0.5;
const OVER_QUEUE: i32 = 100_000;
/// How demons' models are named.
const DEMON: &str = "devil_";
/// The scene camera's near and far plane.
const NEAR: f32 = 0.16;
const FAR: f32 = 800.0;
/// Model units per scene unit.
const UNIT: f32 = 100.0;
/// Render queue of blended surfaces; queues up to this are opaque.
const OPAQUE_LIMIT: i32 = 2500;
const BLENDED_QUEUE: i32 = 3000;
/// Fog never starts nearer than this.
const FOG_NEAR_LIMIT: f32 = 255.0;
/// Color bytes count from 128 in light and fog.
const BYTE_ONE: f32 = 128.0;
/// Bloom settings no event changes.
const BLOOM_CLAMP: f32 = 65472.0;
const BLOOM_DIFFUSION: f32 = 7.0;
/// The depth-of-field kernel (medium).
const DOF_KERNEL: u32 = 1;
/// Rim ramp of characters.
const RIM_RAMP: f32 = 31.0;
/// Sky filters: their file, record size, rows and columns.
const SKY_BUNDLE: &str = "f_bin";
const SKY_FILE: &str = "dds3data/fld/f/bin/filter.fld.bytes";
const SKY_RECORD: usize = 0x124;
/// Screen height over a filter row's height.
const SKY_ROWS_PER_SCREEN: f32 = 1080.0 / 155.0;
/// The filter's colors are brightened when drawn, and again when shown.
const SKY_BRIGHTEN: f32 = 1.1;
const SKY_COLOR_SCALE: f32 = (0.501_960_8 + 0.5) * 1.5;
/// Where shadows begin, and how far over the ground they reach before they fade.
const SHADOW_NEAR: f32 = 0.2;
/// How many waves of a rippling model pass each second.
const RIPPLE_SPEED: f32 = 0.5;
const GROUND: f32 = 0.5;
/// The part of a unit's name of its skin.
const SKIN: &str = "_skin";

#[derive(Debug)]
struct UnitModel {
    prefab: String,
    instance: ModelInstance,
    /// Ticks its picture sequence has run.
    flip_ticks: usize,
    /// Its animations are held.
    held: bool,
    /// Its motion stands still.
    stopped: bool,
    /// How fast its motions play.
    speed: f32,
}

/// The scene's models and textures.
#[derive(Debug)]
pub struct SceneScreen {
    assets: Rc<RefCell<Assets>>,
    field: Option<ModelInstance>,
    units: HashMap<i32, UnitModel>,
    /// The textures uploaded, and the frame each was last asked for in.
    textures: HashMap<TextureRef, (Option<TextureId>, u64)>,
    frames: u64,
    toon: Option<TextureId>,
    distortion: Option<TextureId>,
    ripple_wave: Option<TextureId>,
    /// The general sprite pictures by number: texture and size.
    pictures: HashMap<Picture, Option<(TextureId, [u32; 2])>>,
    /// The sky filter rows loaded last.
    /// The sky filters' colours, read once.
    sky: Option<Vec<FilterColors>>,
    /// What surrounds the scene has been given to the renderer.
    surrounded: bool,
    /// The models of effects, by effect and part (None: not to be had).
    effect_models: HashMap<(u32, usize), Option<ModelInstance>>,
    /// Field of view of the last two ticks, and the camera they are of.
    fovy: [f32; 2],
    fovy_camera: String,
}

/// Where a list of surfaces is being built.
struct Builder<'a> {
    frame: SceneFrame,
    /// Queue, distance and order of each draw.
    order: Vec<(i32, f32, usize)>,
    view: Mat4,
    view_proj: Mat4,
    /// For surfaces drawn flat over the others (the overview's).
    over: Option<Mat4>,
    camera: [f32; 3],
    /// Where the player stands.
    player: [f32; 3],
    /// The camera's rotation as drawn, and its field of view (radians).
    camera_rot: [f32; 4],
    fovy: f32,
    shadow: Option<(Shadow, Mat4)>,
    /// The enemies' in battle.
    second: Option<(Shadow, Mat4)>,
    /// Seconds the game has run.
    time: f32,
    scene: &'a SceneState,
}

/// Lighting of a model.
#[derive(Clone, Copy)]
struct Lighting {
    color: [f32; 3],
    dir: [f32; 3],
    ambient: [f32; 3],
    ramp: f32,
    start: f32,
    /// What it lies on, for the fog: on scenery, black fog counts as nearly black.
    on: On,
    /// Lights an effect's model: other rules, no fog, no shadow.
    effect: bool,
}

/// How the settings want the picture.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub brightness: f32,
    /// 0: as it is.
    pub contrast: f32,
    pub shadows: bool,
    /// Seconds the game has run.
    pub time: f32,
}

impl SceneScreen {
    pub fn new(assets: Rc<RefCell<Assets>>) -> Self {
        Self {
            assets,
            field: None,
            units: HashMap::new(),
            textures: HashMap::new(),
            frames: 0,
            toon: None,
            distortion: None,
            ripple_wave: None,
            pictures: HashMap::new(),
            sky: None,
            surrounded: false,
            effect_models: HashMap::new(),
            fovy: [0.0; 2],
            fovy_camera: String::new(),
        }
    }

    fn load(&self, bundle: &str, dir: &str, prefab: &str) -> Result<ModelInstance> {
        let slash = if dir.is_empty() { "" } else { "/" };
        let path = format!("Assets/AssetBundle/AssetData/{dir}{slash}{prefab}.prefab");
        let mut assets = self.assets.borrow_mut();
        let ar = assets.shared_bundle(bundle)?;
        let mut others = |file: &str| {
            let (bundle, node) = assets.bundle_of(file)?;
            Some((assets.shared_bundle(&bundle).ok()?, node))
        };
        let model = Model::load(&ar, &path, &mut others)?;
        Ok(ModelInstance::new(Rc::new(model)))
    }

    /// After each tick.
    pub fn tick(&mut self, scene: &SceneState) {
        self.step_effect_models(scene);
        if !scene.active() {
            self.field = None;
            self.units.clear();
            return;
        }
        for u in &scene.units {
            if let Some(m) = self.units.get_mut(&u.id)
                && u.shown
            {
                m.flip_ticks += 1;
            }
        }
        if let Some(c) = scene.camera() {
            let last = if c.name == self.fovy_camera { self.fovy[1] } else { c.fovy };
            self.fovy = [last, c.fovy];
            self.fovy_camera = c.name;
        }
    }

    /// Effects' models move by a tick each time they are drawn, and go with their effect.
    fn step_effect_models(&mut self, scene: &SceneState) {
        self.effect_models.retain(|k, _| scene.effect_models.iter().any(|m| m.key == *k));
        for e in &scene.effect_models {
            if !self.effect_models.contains_key(&e.key) {
                let m = self
                    .load(EFFECT_MODELS, "", &e.prefab)
                    .inspect_err(|err| log::error!("effect model {}: {err:#}", e.prefab))
                    .ok();
                let other = |m: &ModelInstance| {
                    m.materials.iter().any(|m| m.float("_ModeOp").is_none() && !is_shiny(m))
                };
                if m.as_ref().is_some_and(other) {
                    log::warn!("effect model {}: a surface's shader is not ported", e.prefab);
                }
                self.effect_models.insert(e.key, m);
            }
            if let Some(Some(m)) = self.effect_models.get_mut(&e.key) {
                m.advance(1.0 / GAME_TICK_HZ as f32);
                m.root = Some((place(e.pos), effect_turn(e.rot), [e.scale; 3]));
            }
        }
    }

    /// Animations run in real time, between and across ticks.
    pub fn advance(&mut self, dt: f32) {
        if let Some(f) = &mut self.field {
            f.advance(dt);
        }
        for u in self.units.values_mut().filter(|u| !u.held && !u.stopped) {
            u.instance.advance(dt * u.speed);
        }
    }

    fn texture(&mut self, gfx: &mut Gfx, r: &TextureRef) -> Option<TextureId> {
        if let Some((t, used)) = self.textures.get_mut(r) {
            *used = self.frames;
            return *t;
        }
        let t = self
            .read_texture(r)
            .and_then(|t| gfx.upload_scene_texture(&t, Sampling { wrap: t.wrap, point: t.point }))
            .inspect_err(|e| log::error!("texture {} of {}: {e:#}", r.path_id, r.file))
            .ok();
        self.textures.insert(r.clone(), (t, self.frames));
        t
    }

    /// Let go of textures not drawn for long when there are too many.
    fn release_old_textures(&mut self, gfx: &mut Gfx) {
        self.frames += 1;
        if !self.frames.is_multiple_of(FRAMES_KEPT) {
            return;
        }
        let bytes = |t: TextureId| gfx.texture_bytes(t);
        let mut total: u64 = self.textures.values().filter_map(|t| t.0).map(bytes).sum();
        let mut old: Vec<(u64, TextureRef, TextureId)> = self
            .textures
            .iter()
            .filter(|t| t.1.1 + FRAMES_KEPT <= self.frames)
            .filter_map(|(r, &(t, used))| Some((used, r.clone(), t?)))
            .collect();
        old.sort_by_key(|t| t.0);
        let mut gone = Vec::new();
        for (_, r, t) in old {
            if total <= MOST_TEXTURES {
                break;
            }
            total -= bytes(t);
            self.textures.remove(&r);
            gone.push(t);
        }
        if !gone.is_empty() {
            log::debug!("{} textures released, {} MB kept", gone.len(), total >> 20);
        }
        if let Err(e) = gfx.release_textures(&gone) {
            log::error!("textures: {e:#}");
        }
    }

    fn read_texture(&self, r: &TextureRef) -> Result<Texture2D> {
        let mut assets = self.assets.borrow_mut();
        let (bundle, node) =
            assets.bundle_of(&r.file).with_context(|| format!("file {} is not open", r.file))?;
        assets.bundle(&bundle)?.texture2d(ObjRef { node, path_id: r.path_id })
    }

    /// A texture the game generates.
    fn generated(
        gfx: &mut Gfx,
        name: &str,
        (width, height): (usize, usize),
        data: Vec<u8>,
        sampling: Sampling,
    ) -> Option<TextureId> {
        let t = Texture2D {
            name: name.to_string(),
            width: width as u32,
            height: height as u32,
            format: TextureFormat::Rgba32,
            mip_count: 1,
            wrap: sampling.wrap,
            point: sampling.point,
            data,
        };
        gfx.upload_scene_texture(&t, sampling).inspect_err(|e| log::error!("{name}: {e:#}")).ok()
    }

    /// The sky filter's rows as drawn.
    fn sky_colors(&mut self) -> Option<&[FilterColors]> {
        if self.sky.is_none() {
            let data = self
                .assets
                .borrow_mut()
                .file_bytes(SKY_BUNDLE, SKY_FILE)
                .inspect_err(|e| log::error!("sky filters: {e:#}"))
                .ok()?;
            // Each record: its mode, then the colours.
            let filters = data
                .chunks_exact(SKY_RECORD)
                .map(|r| {
                    std::array::from_fn(|i| {
                        u32::from_le_bytes(r[4 + 4 * i..8 + 4 * i].try_into().unwrap_or_default())
                    })
                })
                .collect();
            self.sky = Some(filters);
        }
        self.sky.as_deref()
    }

    /// The scene of this frame. `alpha` is how far the frame lies between the last two ticks; `ticked` whether a
    /// tick has passed since the last frame.
    pub fn frame(
        &mut self,
        gfx: &mut Gfx,
        scene: &SceneState,
        alpha: f32,
        ticked: bool,
        look: Look,
    ) -> Option<SceneFrame> {
        self.release_old_textures(gfx);
        // An encounter's blur goes on drawing the held image between scenes.
        let encounter = scene.effects.encounter.on;
        if !scene.active() && !encounter {
            return None;
        }
        let mut frame = SceneFrame {
            depth_range: [NEAR, FAR],
            brightness: look.brightness,
            contrast: look.contrast,
            accumulate: ticked,
            hold: true,
            laid: match scene.in_screen {
                None => Laid::Alone,
                Some(false) => Laid::Over,
                Some(true) => Laid::Added,
            },
            ..SceneFrame::default()
        };
        if !scene.active() {
            frame.hold = false;
            frame.blur = screen_blur(scene, gfx.extent());
            return Some(frame);
        }
        let Some(camera) = scene.camera_at(alpha).filter(|_| !scene.hold) else {
            return (!scene.blank).then_some(frame);
        };
        frame.hold = false;
        if self.toon.is_none() {
            let clamp = Sampling { wrap: [1, 1], point: true };
            self.toon = Self::generated(gfx, "toon ramps", (TOON_SIZE, TOON_SIZE), toon_texture(), clamp);
            let repeat = Sampling { wrap: [0, 0], point: false };
            self.distortion = Self::generated(
                gfx,
                "distortion",
                (DISTORTION_SIZE, DISTORTION_SIZE),
                distortion_texture(),
                repeat,
            );
        }
        frame.distortion_texture = self.distortion;
        let ripple = scene.effects.drawn().ripple;
        if ripple.drops.iter().any(|d| d[3] > 0.0) {
            if self.ripple_wave.is_none() {
                let clamp = Sampling { wrap: [1, 1], point: false };
                let size = (RIPPLE_WAVE_WIDTH, 1);
                self.ripple_wave = Self::generated(gfx, "ripple wave", size, ripple_wave_texture(), clamp);
            }
            let (w, h) = gfx.extent();
            let aside = ripple.aside * h as f32 / w as f32;
            let drops = ripple.drops.map(|d| [d[0] + aside, d[1], d[2], d[3]]);
            frame.ripple = self.ripple_wave.map(|wave| RipplePass { drops, power: ripple.power, wave });
        }
        let (w, h) = gfx.extent();
        let fovy = self.fovy[0] + (self.fovy[1] - self.fovy[0]) * alpha;
        let pos = place(camera.pos);
        let view = Mat4::view(pos, turn(camera.rot));
        let proj = Mat4::perspective(fovy, w as f32 / h as f32, NEAR, FAR);
        let over = scene.overview.then(|| {
            let aspect = w as f32 / h as f32;
            let mut m = Mat4::orthographic(OVER_HALF_HEIGHT, aspect, OVER_NEAR, OVER_FAR).mul(&view);
            // In front of all else: the original clears the depth before these.
            for c in &mut m.c {
                c[2] *= OVER_DEPTH;
            }
            m
        });
        let shadow = scene.shadow(alpha).filter(|_| look.shadows && gfx.draws_shadows());
        let shadow = shadow.map(|s| (s, shadow_view_proj(&s)));
        let second = scene.second_shadow().filter(|_| shadow.is_some()).map(|s| (s, shadow_view_proj(&s)));
        frame.shadow_view_proj = shadow.map(|s| s.1.c);
        frame.second_view_proj = second.map(|s| s.1.c);
        let view_proj = proj.mul(&view);
        let camera_rot = turn(camera.rot);
        if !self.surrounded && !scene.effect_models.is_empty() {
            self.surrounded = true;
            let cube = self.assets.borrow_mut().surroundings().and_then(|c| gfx.set_surroundings(&c));
            if let Err(e) = cube {
                log::warn!("the scene's surroundings: {e:#}");
            }
        }
        let player = scene.units.iter().find(|u| Some(u.id) == scene.player);
        let player =
            player.map_or([0.0; 3], |u| place(u.controlled.map_or(u.place.pos, |c| c.place(alpha).0)));
        let mut b = Builder {
            frame,
            order: Vec::new(),
            view,
            view_proj,
            over,
            camera: pos,
            player,
            camera_rot,
            fovy,
            shadow,
            second,
            time: look.time,
            scene,
        };
        let (light, dir, ambient) = (scene.light_color.now, scene.light_dir.now, scene.ambient.now);
        // (A picture may hide the field's map.)
        if !scene.map_hidden
            && let Some(mut f) = self.field.take()
        {
            let color = light.map(|v| v * scene::field_light(scene.event).0);
            let l = Lighting { color, dir, ambient, ramp: 0.0, start: 0.0, on: On::Scenery, effect: false };
            move_parts(&mut f, scene, alpha);
            self.add_model(gfx, &mut b, &mut f, l, UnitLook::default(), None);
            self.field = Some(f);
        }
        for u in &scene.units {
            let Some(mut m) = self.units.remove(&u.id) else { continue };
            if u.shown {
                let (p, r) = u.controlled.map_or((u.place.pos, u.place.rot), |c| c.place(alpha));
                let mark = u.controlled.and_then(|c| c.mark);
                m.instance.root = Some(match mark {
                    Some(k) => {
                        let size = k.size.last + (k.size.now - k.size.last) * alpha;
                        {
                            let lean = |i: usize| k.lean.last[i] + (k.lean.now[i] - k.lean.last[i]) * alpha;
                            (place(p), quat_euler([lean(0), 0.0, lean(1)], 0), [size; 3])
                        }
                    }
                    None => unit_root(u, p, r),
                });
                let t = scene::unit_light(&m.prefab).unwrap_or(scene::UnitLight {
                    ramp: 0.0,
                    start: 0.0,
                    light: 1.0,
                    ambient: 1.0,
                    dir: None,
                });
                let o = scene.unit_lighting(u, centre(&m.instance, u.place.pos));
                let mut l = Lighting {
                    color: o.color.map(|v| v * t.light),
                    dir: t.dir.unwrap_or(o.dir),
                    ambient: o.ambient.map(|v| v * t.ambient),
                    ramp: t.ramp + o.ramp,
                    start: t.start + o.start,
                    on: if scene.chests.contains(&u.id) { On::Chest } else { On::Character },
                    effect: false,
                };
                if let Some(o) = u.light {
                    (l.color, l.dir, l.ambient, l.ramp) = (o.color, o.dir, o.ambient, o.ramp);
                }
                let look = UnitLook {
                    transparency: u.transparency,
                    color: u.color,
                    ripple: u.ripple,
                    casts: u.casts,
                    ..UnitLook::default()
                };
                self.add_model(gfx, &mut b, &mut m.instance, l, look, Some(m.flip_ticks));
            }
            self.units.insert(u.id, m);
        }
        // The light the models bring along, for their shiny surfaces.
        let sun = scene.effect_models.iter().find_map(|e| self.effect_models.get(&e.key)?.as_ref()?.sun());
        for e in &scene.effect_models {
            let Some(Some(mut m)) = self.effect_models.remove(&e.key) else { continue };
            let l = Lighting {
                color: light,
                dir,
                ambient,
                ramp: 0.0,
                start: 0.0,
                on: On::Character,
                effect: true,
            };
            let [r, g, blue, a] = e.color.to_le_bytes().map(|c| f32::from(c) / BYTE_ONE);
            let a = Some(a).filter(|&a| a < 1.0);
            let tint = Some([r, g, blue]).filter(|&t| t != [1.0; 3]);
            let look = UnitLook { transparency: a, tint, sun, ..UnitLook::default() };
            self.add_model(gfx, &mut b, &mut m, l, look, None);
            self.effect_models.insert(e.key, Some(m));
        }
        self.add_effects(gfx, &mut b, scene);
        self.add_sprites(gfx, &mut b, scene);
        // Opaque surfaces, then blended ones from far to near; equal ones in order.
        b.order.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)).then(x.2.cmp(&y.2)));
        let Builder { mut frame, order, .. } = b;
        let mut draws: Vec<Option<SurfaceDraw>> =
            std::mem::take(&mut frame.draws).into_iter().map(Some).collect();
        frame.draws = order.iter().filter_map(|o| draws[o.2].take()).collect();
        let look = scene.look();
        frame.depth_of_field = look.depth_of_field.map(|[focus_distance, aperture, focal_length]| {
            DepthOfField { focus_distance, aperture, focal_length, kernel: DOF_KERNEL }
        });
        frame.bloom = look.bloom.map(|[intensity, threshold, soft_knee]| Bloom {
            intensity,
            threshold,
            soft_knee,
            clamp: BLOOM_CLAMP,
            diffusion: BLOOM_DIFFUSION,
        });
        frame.blur = screen_blur(scene, gfx.extent());
        let sky = self.sky_filter(scene);
        let e = scene.effects.drawn();
        if e.hold_filter && ticked {
            // The filter's strength as its target holds it (the offset dims it).
            let strength =
                scene.sky_drawn.as_ref().map_or(0.0, |(d, _)| (1.0 + d.strength / 255.0).clamp(0.0, 1.0));
            frame.hold_filter = Some(HoldFilter { sky, filter_strength: strength, fade: [0.0; 4] });
        }
        frame.sky_filter = sky.filter(|_| !scene.effects.encounter.filter_off);
        Some(frame)
    }

    fn sky_filter(&mut self, scene: &SceneState) -> Option<SkyFilter> {
        let (d, state) = scene.sky_drawn.as_ref()?;
        // Subtracting from the cleared target leaves nothing to add.
        if d.mode == sky::MODE_SUBTRACT {
            return None;
        }
        let filters = self.sky_colors()?;
        let (new, old) = (filters.get(d.now)?, filters.get(d.previous)?);
        let grid = state.grid(d, new, old);
        // The offset dims how strongly the grid is laid over the scene.
        let k = (1.0 + d.strength / 255.0).clamp(0.0, 1.0);
        Some(SkyFilter {
            rgb: grid.rgb,
            alpha: grid.alpha,
            lower_left: grid.lower_left,
            blended: d.mode == sky::MODE_BLEND,
            brighten: SKY_BRIGHTEN,
            rows_per_screen: SKY_ROWS_PER_SCREEN,
            color_scale: SKY_COLOR_SCALE,
            strength: (1.5 * k * k).min(1.0),
        })
    }

    fn add_model(
        &mut self,
        gfx: &mut Gfx,
        b: &mut Builder,
        m: &mut ModelInstance,
        light: Lighting,
        look: UnitLook,
        flip: Option<usize>,
    ) {
        // Glows turn to the camera (their up as near the view's), at the scene's alpha power if it sets one.
        m.face_camera(b.camera, rotate(b.camera_rot, [0.0, 1.0, 0.0]));
        if let Some(p) = b.scene.glow_power {
            m.set_facing_float("_AlfPower", p);
        }
        let world = m.world();
        let model = m.model.clone();
        // See-through alphas reach the objects below (parents come first).
        let mut see_through: Vec<Option<f32>> = vec![None; model.nodes.len()];
        for (i, n) in model.nodes.iter().enumerate() {
            see_through[i] = m.node_alpha[i].or_else(|| n.parent.and_then(|p| see_through[p]));
        }
        // Vertices of each drawn object, once.
        let mut placed: HashMap<usize, (u32, [f32; 3])> = HashMap::new();
        let mut skinned = Vec::new();
        for s in m.surfaces() {
            let mesh = &model.meshes[s.mesh];
            let node = &model.nodes[s.node];
            let Some(renderer) = &node.renderer else { continue };
            let (base, center) = *placed.entry(s.node).or_insert_with(|| {
                let base = b.frame.vertices.len() as u32;
                let bones: Vec<Mat4> =
                    renderer.bones.iter().map(|o| o.map_or(Mat4::IDENTITY, |o| world[o])).collect();
                mesh.skin(&bones, &m.shapes[s.node], &mut skinned);
                let rigid = (mesh.influences.is_empty()).then(|| (world[s.node], normals(&world[s.node])));
                let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
                for (v, &(p, n)) in mesh.vertices.iter().zip(&skinned) {
                    let (pos, normal) = match &rigid {
                        Some((w, nw)) => (w.point(p), nw.vector(n)),
                        None => (p, n),
                    };
                    for a in 0..3 {
                        lo[a] = lo[a].min(pos[a]);
                        hi[a] = hi[a].max(pos[a]);
                    }
                    b.frame.vertices.push(SceneVertex {
                        pos,
                        normal,
                        uv0: v.uv0,
                        uv1: v.uv1,
                        color: v.color,
                    });
                }
                (base, [0, 1, 2].map(|a| (lo[a] + hi[a]) * 0.5))
            });
            let sub = mesh.sub_meshes[s.sub_mesh];
            let over = node.layer == OVER_LAYER;
            if over && b.over.is_none() {
                continue;
            }
            let range = sub.first_index as usize..(sub.first_index + sub.index_count) as usize;
            let Some(indices) = mesh.indices.get(range) else { continue };
            let material = &m.materials[s.material];
            let float = |n: &str, d: f32| material.float(n).unwrap_or(d);
            // Effects' models: surfaces of other shaders are not ported (told when it loads).
            let shiny = light.effect && is_shiny(material);
            if light.effect && !shiny && material.float("_ModeOp").is_none() {
                continue;
            }
            let mut state = SurfaceState {
                cull: float("_Cull", 2.0) as i32,
                mirrored: mesh.influences.is_empty() && world[s.node].det3() < 0.0,
                src: float("_SrcBlend", 1.0) as i32,
                dst: float("_DstBlend", 0.0) as i32,
                op: float("_BlendOp", 0.0) as i32,
                depth_write: float("_ZWrite", 1.0) != 0.0,
                shadowed: light.on == On::Scenery && b.shadow.is_some(),
            };
            let mut queue = material.queue;
            if light.effect && queue / 1000 == BLENDED_QUEUE / 1000 {
                queue = match float("_ModeOp", 0.0) {
                    4.0 => ADDED_QUEUE,
                    5.0 => TAKEN_QUEUE,
                    _ => BLENDED_QUEUE,
                };
            }
            let mut params =
                if shiny { shiny_params(material, look.sun, b) } else { params(material, light, b) };
            if let Some(tint) = look.tint.filter(|_| !shiny) {
                params.adjust[1..].copy_from_slice(&tint);
            }
            if let Some(m) = b.over.filter(|_| over) {
                params.view_proj = m.c;
                queue += OVER_QUEUE;
            }
            // A color a script gave the unit, in place of its materials' own (their direct light off).
            if let Some([r, g, b]) = look.color {
                params.all = [r, g, b, 1.0];
                params.main_color[3] = 0.0;
            }
            if look.ripple != 0.0 {
                params.ripple = [look.ripple, (b.time * RIPPLE_SPEED).fract(), 0.0, 0.0];
            }
            if let Some(a) = look.transparency.filter(|_| !shiny) {
                if state.src != 5 {
                    (state.op, state.src, state.dst, state.depth_write) = (0, 5, 10, true);
                    queue = BLENDED_QUEUE;
                }
                params.alpha[1] = a;
                params.alpha[2] = 0.0;
            }
            // A see-through part of the field: materials without a mode of their own blend by alpha, without depth
            // writes; every material's alpha power is the part's alpha.
            if let Some(a) = see_through[s.node] {
                if float("_ModeOp", 0.0) == 0.0 {
                    (state.op, state.src, state.dst, state.depth_write) = (0, 5, 10, false);
                    queue = BLENDED_QUEUE;
                }
                params.alpha[1] = a;
            }
            // A picture sequence replaces the main texture.
            let images = &node.flip_images;
            let sequence = flip.filter(|&t| t > 0 && images.len() > 1);
            let main = match sequence {
                Some(t) => images.get((t + 1).min(images.len() - 1)).cloned(),
                None => material.textures.get("_MainTex").map(|t| t.0.clone()),
            };
            let main = main.and_then(|r| self.texture(gfx, &r));
            let ramp = material.textures.get("_Ramp1").filter(|_| material.has_keyword("ENABLE_RAMP1"));
            let ramp = ramp.and_then(|t| self.texture(gfx, &t.0.clone()));
            let d = [0, 1, 2].map(|a| center[a] - b.camera[a]);
            let distance = d.iter().map(|v| v * v).sum::<f32>();
            // Opaque surfaces in any order, blended ones farthest first.
            let key = if queue <= OPAQUE_LIMIT { 0.0 } else { -distance };
            b.order.push((queue, key, b.frame.draws.len()));
            b.frame.draws.push(SurfaceDraw {
                base_vertex: (base as i32 + sub.base_vertex) as u32,
                indices: indices.to_vec(),
                params,
                state,
                textures: [main, self.toon, ramp],
                caster: (light.on != On::Scenery && !light.effect && look.casts != Casts::Nothing).then_some(
                    Caster {
                        see_through: material.see_through,
                        front_only: material.cut_out,
                        second: look.casts == Casts::Second,
                    },
                ),
            });
        }
        self.add_particles(gfx, b, m, &world);
    }

    /// The particles of an instance's particle systems: quads facing the view, turned by their rotation, in their
    /// size (held below the system's share of the view's height), coloured by their colour and the shader's tint.
    fn add_particles(&mut self, gfx: &mut Gfx, b: &mut Builder, m: &ModelInstance, world: &[Mat4]) {
        let right = rotate(b.camera_rot, [1.0, 0.0, 0.0]);
        let up = rotate(b.camera_rot, [0.0, 1.0, 0.0]);
        for (i, node) in m.model.nodes.iter().enumerate() {
            let (Some(system), Some(Some(state))) = (&node.particles, m.particles.get(i)) else { continue };
            if !m.node_active[i] || state.particles.is_empty() {
                continue;
            }
            let material = &m.materials[system.material];
            let Some(&(_, mode, src, dst)) = PARTICLE_SHADERS.iter().find(|s| s.0 == material.shader) else {
                log::warn!("particle shader {:?} is not ported", material.shader);
                continue;
            };
            let Some(texture) =
                material.textures.get("_MainTex").and_then(|t| self.texture(gfx, &t.0.clone()))
            else {
                continue;
            };
            let base = b.frame.vertices.len() as u32;
            let mut indices = Vec::new();
            let mut centre = [0.0; 3];
            let count = state.particles.len() as f32;
            for (k, p) in state.drawn(system).enumerate() {
                let at = world[i].point(p.pos);
                let depth = -b.view.point(at)[2];
                let limit = system.max_size * 2.0 * depth.max(0.0) * (b.fovy * 0.5).tan();
                let half = p.size.min(limit) * 0.5;
                let (s, c) = p.rotation.sin_cos();
                let corners = [
                    ([-1.0, -1.0], [0.0, 0.0]),
                    ([1.0, -1.0], [1.0, 0.0]),
                    ([1.0, 1.0], [1.0, 1.0]),
                    ([-1.0, 1.0], [0.0, 1.0]),
                ];
                for (sign, uv) in corners {
                    let (x, y) = (sign[0] * half, sign[1] * half);
                    let (x, y) = (c * x - s * y, s * x + c * y);
                    let pos = std::array::from_fn(|a| at[a] + right[a] * x + up[a] * y);
                    b.frame.vertices.push(SceneVertex {
                        pos,
                        normal: [0.0, 1.0, 0.0],
                        uv0: uv,
                        uv1: uv,
                        color: p.color,
                    });
                }
                (0..3).for_each(|a| centre[a] += at[a] / count);
                let q = 4 * k as u32;
                indices.extend([q, q + 1, q + 2, q, q + 2, q + 3]);
            }
            let distance = (0..3).map(|a| (centre[a] - b.camera[a]).powi(2)).sum::<f32>();
            let state = SurfaceState {
                cull: 0,
                mirrored: false,
                src,
                dst,
                op: 0,
                depth_write: false,
                shadowed: false,
            };
            let st = material.textures.get("_MainTex").map_or([1.0, 1.0, 0.0, 0.0], |t| t.1);
            let params = SurfaceParams {
                view_proj: b.view_proj.c,
                mode: [mode, 0.0, 0.0, 0.0],
                main_color: material.color("_TintColor").unwrap_or([0.5; 4]),
                main_st: st,
                ..Default::default()
            };
            b.order.push((material.queue, -distance, b.frame.draws.len()));
            b.frame.draws.push(SurfaceDraw {
                base_vertex: base,
                indices,
                params,
                state,
                textures: [Some(texture), None, None],
                caster: None,
            });
        }
    }
}

/// The bundle with the models of effects, the shader's mode for them, and the queues of those that add and take away.
const EFFECT_MODELS: &str = "sobed_pb";
const EFFECT_MODEL: f32 = 6.0;
/// The shader's mode for shiny surfaces.
const SHINY: f32 = 7.0;
const ADDED_QUEUE: i32 = 3100;
const TAKEN_QUEUE: i32 = 3200;

/// The particle shaders drawn: name, the shader's mode for them (doubled tint times colour and picture; a doubled
/// product around grey), and their blend source and destination.
const PARTICLE_SHADERS: [(&str, f32, i32, i32); 2] = [
    ("Legacy Shaders/Particles/Additive", 4.0, 5, 1),
    ("Legacy Shaders/Particles/Multiply (Double)", 5.0, 2, 3),
];

/// The materials effect meshes use, by number: blend source, destination and operation, depth writes, queue. Both
/// sides drawn; 0 to 3 vertex colours only, 4 to 7 the same with a texture.
const EFFECT_MATERIALS: [(i32, i32, i32, bool, i32); 8] = [
    (1, 0, 0, true, 2000),
    (5, 10, 0, false, 3000),
    (5, 1, 0, false, 3100),
    (5, 1, 2, false, 3200),
    (1, 0, 0, true, 2000),
    (5, 10, 0, false, 3000),
    (5, 1, 0, false, 3100),
    (5, 1, 2, false, 3200),
];
/// Textured materials follow the plain ones.
const TEXTURED_MATERIALS: u16 = 4;
/// The shader's mode for a texture times the vertex colours.
const TEXTURED_COLOR_MODE: f32 = 3.0;
/// The general sprite pictures, by number, in bundle `bill`.
const GENERAL_PICTURES: [&str; 8] =
    ["bil00", "smoke16", "mblur8", "mblur8_3", "smoke07", "smoke08", "smoke10", "smoke12"];
/// A sprite picture's quad: half its pixel size in sixteenths, per unit of a sprite's size.
const PICTURE_SCALE: f32 = 0.0625;

/// `v` turned by the rotation `q`.
fn rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let (u, w) = ([q[0], q[1], q[2]], q[3]);
    let cross = |a: [f32; 3], b: [f32; 3]| {
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    };
    let t = cross(u, v).map(|k| 2.0 * k);
    let c = cross(u, t);
    std::array::from_fn(|i| v[i] + w * t[i] + c[i])
}
/// The shader's mode for plain vertex colours.
const VERTEX_COLOR_MODE: f32 = 2.0;

impl SceneScreen {
    /// A sprite picture (a general one, or a picture file) and its size.
    fn picture(&mut self, gfx: &mut Gfx, picture: &Picture) -> Option<(TextureId, [u32; 2])> {
        if let Some(p) = self.pictures.get(picture) {
            return *p;
        }
        let file = match picture {
            Picture::General(n) => {
                GENERAL_PICTURES.get(*n as usize).map(|n| ("bill".to_owned(), format!("dds3data/bill/{n}")))
            }
            Picture::File { bundle, path } => Some((bundle.clone(), path.clone())),
            Picture::Own(_) => None,
        };
        let p = file.and_then(|(bundle, path)| {
            let mut assets = self.assets.borrow_mut();
            let r = ["tga", "png"].iter().find_map(|e| assets.find_file(&bundle, &path, e))?;
            let t = assets
                .bundle(&bundle)
                .and_then(|b| b.texture2d(r))
                .inspect_err(|e| log::error!("{path}: {e:#}"))
                .ok()?;
            let id = gfx.upload_scene_texture(&t, Sampling { wrap: t.wrap, point: t.point });
            id.inspect_err(|e| log::error!("{path}: {e:#}")).ok().map(|id| (id, [t.width, t.height]))
        });
        if p.is_none() {
            log::warn!("sprite picture {picture:?} is missing");
        }
        self.pictures.insert(picture.clone(), p);
        p
    }

    /// The particles' sprites: quads facing the camera, turned by each sprite's turn, in their picture's size.
    /// The effects' meshes of this tick.
    fn add_effects(&mut self, gfx: &mut Gfx, b: &mut Builder, scene: &SceneState) {
        for m in &scene.effect_meshes {
            let Some(&(src, dst, op, depth_write, queue)) = EFFECT_MATERIALS.get(usize::from(m.material))
            else {
                log::warn!("effect material {} is not ported", m.material);
                continue;
            };
            let texture = match &m.picture {
                None => None,
                Some(p) => match self.picture(gfx, p) {
                    Some((t, _)) => Some(t),
                    None => continue,
                },
            };
            let base = b.frame.vertices.len() as u32;
            let mut centre = [0.0; 3];
            for (n, (p, c)) in m.positions.iter().zip(&m.colors).enumerate() {
                let uv = m.uvs.get(n).copied().unwrap_or_default();
                let pos = place(*p);
                (0..3).for_each(|i| centre[i] += pos[i] / m.positions.len() as f32);
                b.frame.vertices.push(SceneVertex {
                    pos,
                    normal: [0.0, 1.0, 0.0],
                    uv0: uv,
                    uv1: uv,
                    color: *c,
                });
            }
            let distance = (0..3).map(|i| (centre[i] - b.camera[i]).powi(2)).sum::<f32>();
            let state = SurfaceState { cull: 0, mirrored: false, src, dst, op, depth_write, shadowed: false };
            let params = SurfaceParams {
                view_proj: b.view_proj.c,
                mode: [
                    if texture.is_some() { TEXTURED_COLOR_MODE } else { VERTEX_COLOR_MODE },
                    0.0,
                    0.0,
                    0.0,
                ],
                main_st: [1.0, 1.0, 0.0, 0.0],
                ..Default::default()
            };
            let key = if queue <= OPAQUE_LIMIT { 0.0 } else { -distance };
            b.order.push((queue, key, b.frame.draws.len()));
            b.frame.draws.push(SurfaceDraw {
                base_vertex: base,
                indices: m.indices.clone(),
                params,
                state,
                textures: [texture, None, None],
                caster: None,
            });
        }
    }

    fn add_sprites(&mut self, gfx: &mut Gfx, b: &mut Builder, scene: &SceneState) {
        for batch in &scene.sprite_batches {
            let Some((texture, [w, h])) = self.picture(gfx, &batch.picture) else { continue };
            let material = batch.mode + TEXTURED_MATERIALS;
            let Some(&(src, dst, op, depth_write, queue)) = EFFECT_MATERIALS.get(usize::from(material))
            else {
                log::warn!("sprite mode {} is not ported", batch.mode);
                continue;
            };
            // The whole picture, or the sprite's frame cut from it (its corners in sixteenths of a pixel).
            let whole = SpriteFrame {
                half: [(w >> 1) as f32 * PICTURE_SCALE, (h >> 1) as f32 * PICTURE_SCALE],
                ..SpriteFrame::default()
            };
            let (pw, ph) = (w as f32 * 16.0, h as f32 * 16.0);
            let base = b.frame.vertices.len() as u32;
            let mut indices = Vec::new();
            let mut centre = [0.0; 3];
            for (k, s) in batch.sprites.iter().enumerate() {
                let f = batch.frames.get(s.frame).copied().unwrap_or(whole);
                let (half, offset) = (f.half, f.offset);
                let [[u0, v0], [u1, v1]] = f.corners.unwrap_or([[0.0, 0.0], [pw, ph]]);
                let (u0, u1, v0, v1) = (u0 / pw, u1 / pw, 1.0 - v0 / ph, 1.0 - v1 / ph);
                let rot = s.rot + f.turn;
                let (z, c) = (scene::sin(rot * 0.5), scene::cos(rot * 0.5));
                let (m00, m01, m10) = (1.0 - 2.0 * z * z, -2.0 * z * c, 2.0 * z * c);
                let at = place(s.pos);
                let color = std::array::from_fn(|i| (s.color >> (8 * i) & 0xFF) as f32 / 128.0);
                let corners = [
                    ([-1.0, -1.0], [u0, v0]),
                    ([1.0, -1.0], [u1, v0]),
                    ([1.0, 1.0], [u1, v1]),
                    ([-1.0, 1.0], [u0, v1]),
                ];
                for (sign, uv) in corners {
                    let x = (offset[0] + sign[0] * half[0]) * s.size;
                    let y = (offset[1] + sign[1] * half[1]) * s.size;
                    let turned = [m00 * x + m01 * y, m10 * x + m00 * y];
                    let v = match batch.plane {
                        Some(m) => {
                            let [x, y, z] = m.map(|r| (r[0] * turned[0] + r[1] * turned[1]) / UNIT);
                            [x, -y, z]
                        }
                        None => rotate(b.camera_rot, [turned[0] / UNIT, -turned[1] / UNIT, 0.0]),
                    };
                    let pos = std::array::from_fn(|i| at[i] + v[i]);
                    b.frame.vertices.push(SceneVertex {
                        pos,
                        normal: [0.0, 1.0, 0.0],
                        uv0: uv,
                        uv1: uv,
                        color,
                    });
                }
                (0..3).for_each(|i| centre[i] += at[i] / batch.sprites.len() as f32);
                let q = 4 * k as u32;
                indices.extend([q, q + 1, q + 3, q + 1, q + 2, q + 3]);
            }
            if indices.is_empty() {
                continue;
            }
            let distance = (0..3).map(|i| (centre[i] - b.camera[i]).powi(2)).sum::<f32>();
            let state = SurfaceState { cull: 0, mirrored: false, src, dst, op, depth_write, shadowed: false };
            let params = SurfaceParams {
                view_proj: b.view_proj.c,
                mode: [TEXTURED_COLOR_MODE, 0.0, 0.0, 0.0],
                main_st: [1.0, 1.0, 0.0, 0.0],
                ..Default::default()
            };
            let key = if queue <= OPAQUE_LIMIT { 0.0 } else { -distance };
            b.order.push((queue, key, b.frame.draws.len()));
            b.frame.draws.push(SurfaceDraw {
                base_vertex: base,
                indices,
                params,
                state,
                textures: [Some(texture), None, None],
                caster: None,
            });
        }
    }
}

/// A scene position in model units.
/// The node of a part of the field.
fn part_node(f: &ModelInstance, name: &str) -> Option<usize> {
    let is = |n: &str| n.eq_ignore_ascii_case(name);
    // (Some nodes go without the "md_" of their part's name.)
    let short = |n: &str| {
        name.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("md_")) && n.eq_ignore_ascii_case(&name[3..])
    };
    let nodes = &f.model.nodes;
    let top = |test: &dyn Fn(&str) -> bool| nodes.iter().position(|n| n.parent == Some(0) && test(&n.name));
    // A few areas keep their parts in groups.
    top(&is).or_else(|| top(&short)).or_else(|| nodes.iter().position(|n| n.parent.is_some() && is(&n.name)))
}

/// Put the parts of the field that moved where they stand.
fn move_parts(f: &mut ModelInstance, scene: &SceneState, alpha: f32) {
    for (name, at) in &scene.parts {
        if let Some(i) = part_node(f, name) {
            let at: [f32; 3] = std::array::from_fn(|k| at.last[k] + (at.now[k] - at.last[k]) * alpha);
            // The field stands turned half around.
            f.locals[i].0 = at.map(|v| -v / UNIT);
        }
    }
    for (name, turn) in &scene.part_turns {
        if let Some(i) = part_node(f, name) {
            f.locals[i].1 = quat_conj(quat_nlerp(turn.last, turn.now, alpha));
        }
    }
}

fn place(p: [f32; 3]) -> [f32; 3] {
    [p[0] / UNIT, -p[1] / UNIT, p[2] / UNIT]
}

/// A scene rotation as the models use it.
fn turn(r: [f32; 4]) -> [f32; 4] {
    [r[0], -r[1], r[2], r[3]]
}

/// An effect model's rotation: half a turn after the scene rotation undone.
fn effect_turn(r: [f32; 4]) -> [f32; 4] {
    quat_mul(quat_y(180.0), quat_conj(r))
}

/// A unit's model placed at `p`, turned by `r`.
fn unit_root(u: &Unit, p: [f32; 3], r: [f32; 4]) -> ([f32; 3], [f32; 4], [f32; 3]) {
    let r = if u.half_turn { quat_mul(turn(r), quat_y(180.0)) } else { turn(r) };
    (place(p), r, u.place.scale)
}

/// The matrix normals follow: the transposed inverse.
fn normals(m: &Mat4) -> Mat4 {
    let i = m.affine_inverse();
    let mut out = Mat4::IDENTITY;
    for c in 0..3 {
        for r in 0..3 {
            out.c[c][r] = i.c[r][c];
        }
    }
    out
}

fn vec4(v: [f32; 3], w: f32) -> [f32; 4] {
    [v[0], v[1], v[2], w]
}

/// Where placed lights see a unit, in the scene's units: its skin, or where it stands.
fn centre(m: &ModelInstance, pos: [f32; 3]) -> [f32; 3] {
    let Some(skin) = m.model.nodes.iter().position(|n| n.name.contains(SKIN)) else { return pos };
    let [x, y, z] = m.world()[skin].point([0.0; 3]);
    [x * UNIT, -y * UNIT, z * UNIT]
}

/// The scene's light all round, baked: nine terms each for red, green and blue.
#[rustfmt::skip]
const ALL_ROUND: [[f32; 9]; 3] = [
    [0.114_802_23, 0.006_147_425_6, -0.010_436_032, 1.390_113_5e-6, 7.098_735e-7,
        -0.001_517_477, 0.012_213_718, -9.174_177e-6, 0.017_304_745],
    [0.119_767_89, 0.037_203_915, -0.018_356_67, 3.260_893_2e-6, 1.565_806_1e-6,
        -0.003_281_879_2, 0.014_490_275, -1.100_759_1e-5, 0.019_398_259],
    [0.105_756_84, 0.063_890_71, -0.024_779_387, 5.957_519_5e-6, 2.940_916e-6,
        -0.006_766_433, 0.012_178_227, -8.383_577e-6, 0.013_148_044],
];

/// Whether a surface mirrors its surroundings (no blend mode of the game's own shaders, but a gloss).
fn is_shiny(m: &Material) -> bool {
    m.float("_ModeOp").is_none() && m.float("_Glossiness").is_some()
}

/// The parameters of a shiny surface.
fn shiny_params(m: &Material, sun: Option<([f32; 3], [f32; 3])>, b: &Builder) -> SurfaceParams {
    let f = |n: &str, d: f32| m.float(n).unwrap_or(d);
    let (way, color) = sun.unwrap_or_default();
    // Its picture's alpha counts where the material says so.
    let by_alpha = f("_SmoothnessTextureChannel", 0.0) != 0.0;
    let gloss = f(if by_alpha { "_GlossMapScale" } else { "_Glossiness" }, 0.0);
    let first = |c: &[f32; 9]| [c[3], c[1], c[2], c[0] - c[6]];
    let second = |c: &[f32; 9]| [c[4], c[5], c[6] * 3.0, c[7]];
    let [r, g, blue] = &ALL_ROUND;
    SurfaceParams {
        view_proj: b.view_proj.c,
        view_z: [b.view.c[0][2], b.view.c[1][2], b.view.c[2][2], b.view.c[3][2]],
        camera_pos: vec4(b.camera, 1.0),
        light_vector: vec4(way, 0.0),
        light_color: vec4(color, 1.0),
        main_color: m.color("_Color").unwrap_or([1.0; 4]),
        main_st: m.textures.get("_MainTex").map_or([1.0, 1.0, 0.0, 0.0], |t| t.1),
        mode: [SHINY, 0.0, 0.0, 0.0],
        adjust: [f("_Metallic", 0.0), gloss, f32::from(u8::from(by_alpha)), 0.0],
        alpha: [f("_BlendPower", 100.0), 1.0, 0.0, 0.0],
        shadow_view_proj: [first(r), first(g), first(blue), second(r)],
        shadow: second(g),
        shadow_clip: second(blue),
        ramp: [r[8], g[8], blue[8], 0.0],
        ..Default::default()
    }
}

/// A material's shader parameters in this light.
fn params(m: &Material, light: Lighting, b: &Builder) -> SurfaceParams {
    let f = |n: &str, d: f32| m.float(n).unwrap_or(d);
    let color = |n: &str, d: [f32; 4]| m.color(n).unwrap_or(d);
    let flag = |k: &str| f32::from(u8::from(m.has_keyword(k)));
    let character = !light.effect && m.float("_ToonType").is_some();
    let scene = b.scene;
    let dir = light.dir;
    let mut fog_color = scene.fog_color.now.map(|v| v * 255.0 / BYTE_ONE);
    if light.on == On::Scenery && fog_color == [0.0; 3] {
        fog_color = [0.01; 3];
    }
    if light.on == On::Scenery {
        fog_color = fog_color.map(|v| v * scene::field_light(scene.event).1);
    }
    let [_, fog_min, fog_near, _] = scene.fog.now;
    let no_fog = if light.effect { 1.0 } else { f("_Use_FogOff", 0.0) };
    let thick = (256.0 - fog_min) / BYTE_ONE;
    let mut lit = light.color;
    let (mut near, mut strength, mut clear) = (fog_near.max(FOG_NEAR_LIMIT), thick, [0.0; 4]);
    // A field's areas have rules of their own.
    if let Some(place) = scene.fog_place().filter(|_| !light.effect) {
        let own = place.fog(light.on, fog_near, thick, fog_color);
        (near, strength, fog_color) = (own.near, own.thick, own.color);
        if let Some(v) = own.light {
            lit = [v; 3];
        }
        let [x, y, z] = b.player;
        clear = [x, if light.on == On::Scenery { y } else { y + 1.0 }, z, own.clear];
    }
    let fog = [0.0, near / 10.0, strength, no_fog];
    let main = color("_MainColor", [0.5, 0.5, 0.5, 0.0]);
    let st = m.textures.get("_MainTex").map_or([1.0, 1.0, 0.0, 0.0], |t| t.1);
    SurfaceParams {
        view_proj: b.view_proj.c,
        view_z: [b.view.c[0][2], b.view.c[1][2], b.view.c[2][2], b.view.c[3][2]],
        camera_pos: vec4(b.camera, 1.0),
        light_vector: if light.effect {
            [-dir[0], dir[1], -dir[2], 0.0]
        } else {
            [dir[0], -dir[1], dir[2], 0.0]
        },
        light_color: vec4(lit, 1.0),
        ambient: vec4(light.ambient, 1.0),
        clear,
        ambient_light: color("_AmbientLight", [0.5, 0.5, 0.5, 1.0]),
        ex_light: color("_ExLightColor", [1.0; 4]),
        main_color: [main[0], main[1], main[2], f("_mDirect", 0.0)],
        fog_color: vec4(fog_color.map(|v| v * 0.5), 1.0),
        fog,
        main_st: st,
        uv: [
            f("_MainAngleW", 0.0),
            if character { 0.0 } else { f("_MainUVset", 0.0) },
            flag("ENABLE_MAINTEXURE"),
            flag("ENABLE_VERTEXCOLOR"),
        ],
        mode: [
            if light.effect && m.has_keyword("EFFECT_MODE") { EFFECT_MODEL } else { character.into() },
            flag("LIGHTOFF_USE"),
            flag("MAINIMGALF_USE"),
            f("_ModeOp", 0.0),
        ],
        adjust: [f("_Adj_Bright", 1.0), f("_Adj_ColorR", 1.0), f("_Adj_ColorG", 1.0), f("_Adj_ColorB", 1.0)],
        alpha: [
            f("_BlendPower", 100.0),
            f("_AlfPower", 1.0),
            f("_AlfRGBPower", 0.0),
            f("_MainUse_ImgVal", 0.0),
        ],
        emission: [f("_EmiPower", 0.0), f("_Ura_Bright", 1.0), f("_Use_pMesh", 0.0), 0.0],
        toon: if light.effect {
            [f("_Gloss", 0.0), 0.0, 0.0, 0.0]
        } else {
            [light.ramp, light.start, f("_ToonTypeDiv", 1.0), RIM_RAMP]
        },
        ramp_color: {
            let c = color("_Ramp1Color", [0.5, 0.5, 0.5, 0.0]);
            [c[0], c[1], c[2], flag("ENABLE_RAMP1")]
        },
        ramp_st: m.textures.get("_Ramp1").map_or([1.0, 1.0, 0.0, 0.0], |t| t.1),
        ramp: [
            f("_Ramp1AngleW", 0.0),
            f("_Ramp1UVset", 0.0),
            f("_Ramp1Blend", 0.0),
            f("_Ramp1BlendPower", 100.0),
        ],
        all: if light.effect {
            let [r, g, b, _] = color("_Specular", [0.0; 4]);
            [r, g, b, f("_SpecularLevel", 0.0)]
        } else {
            [f("_all_r", 1.0), f("_all_g", 1.0), f("_all_b", 1.0), 1.0]
        },
        shadow_view_proj: b.shadow.map_or([[0.0; 4]; 4], |s| s.1.c),
        shadow: b.shadow.map_or([0.0; 4], |(s, _)| {
            [s.strength, s.fades, f32::from(u8::from(s.in_front)), s.ground / -UNIT + GROUND]
        }),
        shadow_clip: b.shadow.map_or([0.0; 4], |(s, _)| {
            let (sin, cos) = s.turn[1].to_radians().sin_cos();
            [s.caster[0] / UNIT, s.caster[1] / UNIT, sin, cos]
        }),
        ripple: [0.0; 4],
        second_view_proj: b.second.map_or([[0.0; 4]; 4], |s| s.1.c),
        second: [b.second.map_or(0.0, |s| s.0.strength), 0.0, 0.0, 0.0],
    }
}

/// How a unit's own state changes how it is drawn: drawn see-through (alpha), and a color of its own.
#[derive(Clone, Copy, Debug, Default)]
struct UnitLook {
    transparency: Option<f32>,
    /// How far it ripples, and which shadow it casts.
    ripple: f32,
    casts: Casts,
    color: Option<[f32; 3]>,
    /// What its materials' colors are multiplied by, in place of their own.
    tint: Option<[f32; 3]>,
    /// The way to the light of its shiny surfaces, and its colour.
    sun: Option<([f32; 3], [f32; 3])>,
}

/// Where a shadow is cast from.
fn shadow_view_proj(s: &Shadow) -> Mat4 {
    let turn = quat_mul(quat_y(s.turn[1]), quat_euler([s.turn[0], 0.0, 0.0], 0));
    Mat4::orthographic(s.size, 1.0, SHADOW_NEAR, s.far).mul(&Mat4::view(s.pos, turn))
}

/// The screen effects as the renderer takes them.
/// Where the blur's centre falls: offsets are in screen pixels; a centre far off the screen turns it off.
const BLUR_REACH: [f32; 2] = [-0.5, 1.5];

fn screen_blur(scene: &SceneState, (w, h): (u32, u32)) -> ScreenBlur {
    let e = scene.effects.drawn();
    let o = e.blur.offset;
    let center = [e.blur.center[0] + o[0] / w as f32, e.blur.center[1] - o[1] / h as f32];
    let far = |c: [f32; 2]| c.iter().any(|c| *c < BLUR_REACH[0] || *c > BLUR_REACH[1]);
    let off = far(center);
    let tall = h as f32 / w as f32;
    let multi = [e.multi.center[0] + e.multi.aside * tall, e.multi.center[1]];
    let round = [e.round.center[0] + e.round.aside * tall, e.round.center[1]];
    ScreenBlur {
        blur_blend: if off { 0 } else { e.blur.blend as i32 },
        blur_rotation: e.blur.rotation,
        blur_scale: e.blur.scale,
        blur_color: e.blur.color,
        blur_center: center,
        multi_blend: if far(multi) { 0 } else { e.multi.blend as i32 },
        multi_rotation: e.multi.rotation,
        multi_scale: e.multi.scale,
        multi_area: e.multi.area,
        multi_color: e.multi.color,
        multi_center: multi,
        distortion_blend: e.distortion.blend as i32,
        distortion_time: e.distortion.time,
        distortion: e.distortion.strength,
        distortion_color: e.distortion.color,
        distortion_area: e.distortion.area,
        distortion_center: {
            let (c, o) = (e.distortion.center, e.distortion.offset);
            [c[0] + o[0] / w as f32 + e.distortion.aside * tall, c[1] - o[1] / h as f32]
        },
        haze_rotation: e.distortion.haze_rotation,
        haze_alpha: e.distortion.haze_alpha,
        haze_color: e.distortion.haze_color,
        haze_size: e.distortion.haze_size,
        round_blend: if far(round) { 0 } else { e.round.blend },
        round_area: e.round.area,
        round_color: e.round.color,
        round_center: round,
        filter_blend: e.filter.blend as i32,
        filter_color: e.filter.color,
        held: e.held,
    }
}

/// The frame a clip is at that has played through `time` times.
fn frame_of((time, length, loops): (f32, f32, bool)) -> Option<i32> {
    let frames = (length * aerugo_sim::GAME_TICK_HZ as f32) as i32;
    if frames == 0 {
        return None;
    }
    Some(if loops || time < 1.0 { (time * frames as f32) as i32 % frames } else { frames - 1 })
}

impl SceneView for SceneScreen {
    fn show_field(&mut self, field: &FieldModel) {
        match self.load(&field.bundle, &field.dir, &field.prefab) {
            Ok(mut m) => {
                let (p, r, s) = m.locals[0];
                m.root = Some((p, quat_mul(r, quat_y(180.0)), s));
                self.field = Some(m);
            }
            Err(e) => {
                // (The original shows nothing for areas without a model.)
                log::warn!("field {}: {e:#}", field.prefab);
                self.field = None;
            }
        }
    }

    fn hide_field(&mut self) {
        self.field = None;
    }

    fn show_field_part(&mut self, name: &str, shown: bool) {
        let Some(f) = &mut self.field else { return };
        match part_node(f, name) {
            Some(i) => f.node_active[i] = shown,
            None => log::warn!("the field has no part {name}"),
        }
    }

    fn field_part_alpha(&mut self, name: &str, alpha: Option<f32>) {
        let Some(f) = &mut self.field else { return };
        match part_node(f, name) {
            Some(i) => f.node_alpha[i] = alpha,
            None => log::warn!("the field has no part {name}"),
        }
    }

    fn run_field_part(&mut self, name: &str, state: &str, speed: f32, go: bool) {
        let Some(f) = &mut self.field else { return };
        // The animator of the area itself.
        if let Some((_, a)) = f.animators.iter_mut().find(|(o, _)| *o == 0) {
            a.run_part(name, state, speed, go);
        }
    }

    fn add_unit(&mut self, unit: &Unit) {
        match self.load(&unit.bundle, &unit.dir, &unit.prefab) {
            Ok(instance) => {
                let prefab = unit.prefab.clone();
                self.units.insert(
                    unit.id,
                    UnitModel { prefab, instance, flip_ticks: 0, held: false, stopped: false, speed: 1.0 },
                );
            }
            Err(e) => log::error!("unit {}: {e:#}", unit.prefab),
        }
    }

    fn bone_point(&self, unit: &Unit, bone: &str, at: [f32; 3]) -> Option<[f32; 3]> {
        let m = &self.units.get(&unit.id)?.instance;
        let w = m.world_of(m.bone(bone)?, unit_root(unit, unit.place.pos, unit.place.rot));
        // The bone's place in scene units; the offset turned and scaled with it, in the model's axes.
        let v = [-at[0], at[2], -at[1]];
        let p: [f32; 3] =
            std::array::from_fn(|r| w.c[3][r] * UNIT + (0..3).map(|k| w.c[k][r] * v[k]).sum::<f32>());
        Some([p[0], -p[1], p[2]])
    }

    fn remove_unit(&mut self, id: i32) {
        self.units.remove(&id);
    }

    fn play_motion(&mut self, id: i32, motion: i32, blend: f32) {
        let Some(u) = self.units.get_mut(&id) else { return };
        // Demons' states are named apart, and follow the motion parameter.
        let demon = u.prefab.starts_with(DEMON);
        let name = if demon { format!("b{motion:02}") } else { format!("{motion:02}") };
        for (_, a) in &mut u.instance.animators {
            if demon {
                a.set_motion(motion);
                // (Some controllers number their states' names in hexadecimal.)
                if a.enter_motion(0, motion, blend) {
                    continue;
                }
            }
            if a.has_state(0, &name) {
                a.cross_fade(0, &name, blend);
            }
        }
    }

    fn motion_speed(&mut self, id: i32, speed: f32) {
        if let Some(u) = self.units.get_mut(&id) {
            u.speed = speed;
        }
    }

    fn stop_motion(&mut self, id: i32, stopped: bool) {
        if let Some(u) = self.units.get_mut(&id) {
            u.stopped = stopped;
        }
    }

    fn set_motion_parameter(&mut self, id: i32, value: i32) {
        if let Some(u) = self.units.get_mut(&id) {
            for (_, a) in &mut u.instance.animators {
                a.set_motion(value);
            }
        }
    }

    fn set_unit_float(&mut self, id: i32, name: &str, value: f32) {
        if let Some(u) = self.units.get_mut(&id) {
            for m in &mut u.instance.materials {
                m.set_float(name, value);
            }
        }
    }

    fn hold_motion(&mut self, id: i32, held: bool) {
        if let Some(u) = self.units.get_mut(&id) {
            u.held = held;
        }
    }

    fn change_motion(&mut self, id: i32, motion: i32, blend: f32) {
        let Some(u) = self.units.get_mut(&id) else { return };
        for (_, a) in &mut u.instance.animators {
            a.change(0, &format!("{motion:02}"), blend);
        }
    }

    fn motion_frame(&self, id: i32, motion: i32) -> Option<i32> {
        let name = format!("{motion:02}");
        let mut states = self.units.get(&id)?.instance.animators.iter();
        frame_of(states.find_map(|(_, a)| a.settled_in(0, &name))?)
    }

    fn frame(&self, id: i32) -> i32 {
        let Some(u) = self.units.get(&id) else { return 0 };
        u.instance.animators.iter().find_map(|(_, a)| a.current(0)).and_then(frame_of).unwrap_or(0)
    }

    fn play_group(&mut self, id: i32, group: usize, motion: Option<i32>, blend: f32) {
        let Some(u) = self.units.get_mut(&id) else { return };
        let name = motion.map_or("default".to_string(), |m| format!("{group:02}_{m:02}"));
        for (_, a) in &mut u.instance.animators {
            if a.has_state(group, &name) {
                a.cross_fade(group, &name, blend);
            }
        }
    }

    fn group_ended(&self, id: i32, group: usize) -> bool {
        let Some(u) = self.units.get(&id) else { return false };
        u.instance.animators.iter().any(|(_, a)| a.normalized_time(group).is_some_and(|t| t >= 1.0))
    }

    fn pose_motion(&mut self, id: i32, seconds: f32) {
        if let Some(u) = self.units.get_mut(&id) {
            for (_, a) in &mut u.instance.animators {
                a.pose(0, seconds);
            }
        }
    }

    fn motion_ended(&self, id: i32) -> bool {
        let Some(u) = self.units.get(&id) else { return false };
        u.instance.animators.iter().any(|(_, a)| a.normalized_time(0).is_some_and(|t| t >= 1.0))
    }
}
