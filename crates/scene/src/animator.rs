//! The animator: layers playing the controller's states, with cross-fades.

use std::rc::Rc;

use anyhow::{Context, Result};
use serde_json::Value;

use crate::clip::{Clip, Property, crc32};
use crate::math::{Quat, Vec3, lerp3, quat_euler, quat_nlerp, quat_normalize};

#[derive(Clone, Debug, PartialEq)]
pub struct StateDef {
    /// Hash of the state's name.
    pub name: u32,
    pub clip: Option<usize>,
    pub speed: f32,
    /// Transitions by the motion parameter.
    pub next: Vec<Transition>,
}

/// A change to another state when the controller's motion parameter has a value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transition {
    pub to: usize,
    pub value: i32,
    /// Seconds.
    pub duration: f32,
}

/// The motion parameter, and the condition that a parameter equals a value.
const MOTION: &str = "anim";
const EQUALS: u64 = 6;
/// Layers for parts of the scenery: what their names start with, their idle state, and the motion that lets them on.
const PART_LAYER: &str = "layer_";
const IDLE: &str = "default";
const GO: i32 = 1;

/// The transitions of a list the motion parameter causes.
fn transitions(list: &Value) -> Vec<Transition> {
    let one = |t: &Value| {
        let t = &t["data"];
        let conditions = t["m_ConditionConstantArray"].as_array()?;
        let [c] = conditions.as_slice() else { return None };
        let c = &c["data"];
        let ours = c["m_EventID"].as_u64() == Some(u64::from(crc32(MOTION.as_bytes())))
            && c["m_ConditionMode"].as_u64() == Some(EQUALS);
        ours.then_some(Transition {
            to: t["m_DestinationState"].as_u64()? as usize,
            value: c["m_EventThreshold"].as_f64()? as i32,
            duration: t["m_TransitionDuration"].as_f64()? as f32,
        })
    };
    list.as_array().into_iter().flatten().filter_map(one).collect()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayerDef {
    /// Hash of its name.
    pub name: u32,
    pub weight: f32,
    pub default_state: usize,
    pub states: Vec<StateDef>,
    /// Transitions by the motion parameter from whatever state it is in.
    pub from_any: Vec<Transition>,
}

/// A controller: its layers and clips.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Controller {
    pub layers: Vec<LayerDef>,
    pub clips: Vec<Clip>,
}

impl Controller {
    /// From a controller object's value and the values of the clips it lists.
    pub fn load(controller: &Value, clips: Vec<Clip>) -> Result<Self> {
        let c = &controller["m_Controller"];
        let machines = c["m_StateMachineArray"].as_array().context("state machines")?;
        let mut layers = Vec::new();
        for (i, l) in c["m_LayerArray"].as_array().context("layers")?.iter().enumerate() {
            let l = &l["data"];
            let sm = l["m_StateMachineIndex"].as_u64().context("layer state machine")? as usize;
            let sm = &machines.get(sm).context("state machine")?["data"];
            let mut states = Vec::new();
            for s in sm["m_StateConstantArray"].as_array().context("states")? {
                let s = &s["data"];
                // Only states with a single clip: the first node of the first blend tree.
                let node = &s["m_BlendTreeConstantArray"][0]["data"]["m_NodeArray"][0]["data"];
                let clip = node["m_ClipID"].as_u64().map(|c| c as usize).filter(|&c| c < clips.len());
                states.push(StateDef {
                    name: s["m_NameID"].as_u64().context("state name")? as u32,
                    clip,
                    speed: s["m_Speed"].as_f64().unwrap_or(1.0) as f32,
                    next: transitions(&s["m_TransitionConstantArray"]),
                });
            }
            layers.push(LayerDef {
                name: l["m_Binding"].as_u64().unwrap_or(0) as u32,
                // The first layer always counts fully.
                weight: if i == 0 { 1.0 } else { l["m_DefaultWeight"].as_f64().unwrap_or(0.0) as f32 },
                default_state: sm["m_DefaultState"].as_u64().unwrap_or(0) as usize,
                states,
                from_any: transitions(&sm["m_AnyStateTransitionConstantArray"]),
            });
        }
        Ok(Self { layers, clips })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Playing {
    state: usize,
    /// Seconds since the state was entered.
    time: f32,
}

#[derive(Clone, Debug, PartialEq)]
struct LayerState {
    current: Playing,
    /// The state being faded to, how far the fade is and how long it lasts.
    next: Option<(Playing, f32, f32)>,
    /// The state to change to once no fade is under way, and the fade's length.
    wanted: Option<(usize, f32)>,
}

/// What an animator poses.
pub trait Target {
    /// The object a path hash names.
    fn object(&self, path: u32) -> Option<usize>;
    fn local(&self, object: usize) -> (Vec3, Quat, Vec3);
    /// The object's own (unanimated) transform.
    fn rest(&self, object: usize) -> (Vec3, Quat, Vec3);
    fn set_local(&mut self, object: usize, pose: (Vec3, Quat, Vec3));
    /// Whether the object starts active.
    fn rest_active(&self, object: usize) -> bool;
    fn set_active(&mut self, object: usize, active: bool);
    /// The blend shape's current and unanimated weight.
    fn shape(&self, object: usize, shape: u32) -> Option<(f32, f32)>;
    fn set_shape(&mut self, object: usize, shape: u32, weight: f32);
    /// The current and unanimated value of the object's materials whose name hashes to `name`.
    fn material_float(&self, object: usize, name: u32) -> Option<(f32, f32)>;
    fn set_material_float(&mut self, object: usize, name: u32, value: f32);
}

#[derive(Clone, Debug)]
pub struct Animator {
    pub def: Rc<Controller>,
    motion: Option<i32>,
    layers: Vec<LayerState>,
    /// How fast all of it runs.
    speed: f32,
    /// Clips stopped by states without one: what they moved goes back to rest.
    stopped: Vec<usize>,
}

impl Animator {
    pub fn new(def: Rc<Controller>) -> Self {
        let layers = def
            .layers
            .iter()
            .map(|l| LayerState {
                current: Playing { state: l.default_state, time: 0.0 },
                next: None,
                wanted: None,
            })
            .collect();
        Self { def, motion: None, layers, speed: 1.0, stopped: Vec::new() }
    }

    fn state(&self, layer: usize, name: &str) -> Option<usize> {
        let h = crc32(name.as_bytes());
        self.def.layers.get(layer)?.states.iter().position(|s| s.name == h)
    }

    /// Whether `layer` has a state of this name.
    pub fn has_state(&self, layer: usize, name: &str) -> bool {
        self.state(layer, name).is_some()
    }

    /// Enter a state at its start, at once.
    pub fn play(&mut self, layer: usize, name: &str) {
        if let Some(state) = self.state(layer, name) {
            self.layers[layer] =
                LayerState { current: Playing { state, time: 0.0 }, next: None, wanted: None };
        }
    }

    /// Fade to a state over `duration` seconds.
    pub fn cross_fade(&mut self, layer: usize, name: &str, duration: f32) {
        if let Some(state) = self.state(layer, name) {
            self.fade_to(layer, state, duration);
        }
    }

    /// Fade to the state the controller itself leads to for a motion, whatever its name. Whether there is one.
    pub fn enter_motion(&mut self, layer: usize, motion: i32, duration: f32) -> bool {
        let to = self.def.layers.get(layer).and_then(|l| l.from_any.iter().find(|t| t.value == motion));
        let to = to.map(|t| t.to).filter(|&s| s < self.def.layers[layer].states.len());
        if let Some(state) = to {
            self.fade_to(layer, state, duration);
        }
        to.is_some()
    }

    fn fade_to(&mut self, layer: usize, state: usize, duration: f32) {
        let p = Playing { state, time: 0.0 };
        let l = &mut self.layers[layer];
        if duration <= 0.0 {
            *l = LayerState { current: p, next: None, wanted: None };
        } else {
            (l.next, l.wanted) = (Some((p, 0.0, duration)), None);
        }
    }

    /// Hold the layer's current state at `seconds` from its start (at most the end of its clip).
    pub fn pose(&mut self, layer: usize, seconds: f32) {
        let Some(l) = self.layers.get(layer) else { return };
        let state = l.next.map_or(l.current.state, |n| n.0.state);
        let length = self.clip(layer, state).map_or(0.0, Clip::length);
        self.layers[layer] =
            LayerState { current: Playing { state, time: seconds.min(length) }, next: None, wanted: None };
    }

    /// Set the motion parameter: the states' transitions follow it.
    pub fn set_motion(&mut self, motion: i32) {
        self.motion = Some(motion);
    }

    /// Change to a state, fading over `duration` seconds, once no other fade is under way.
    pub fn change(&mut self, layer: usize, name: &str, duration: f32) {
        if let Some(state) = self.state(layer, name) {
            self.layers[layer].wanted = Some((state, duration));
        }
    }

    /// How many times the layer's newest state has played through (fractional).
    pub fn normalized_time(&self, layer: usize) -> Option<f32> {
        let l = self.layers.get(layer)?;
        let p = l.next.map_or(l.current, |n| n.0);
        let clip = self.clip(layer, p.state)?;
        let len = clip.length();
        (len > 0.0).then(|| p.time / len)
    }

    /// When the layer is in the state `name` and not fading: how many times it has played through, its clip's
    /// length and whether that loops.
    pub fn settled_in(&self, layer: usize, name: &str) -> Option<(f32, f32, bool)> {
        let state = self.state(layer, name)?;
        let l = self.layers.get(layer).filter(|l| l.next.is_none() && l.current.state == state)?;
        let clip = self.clip(layer, state)?;
        let len = clip.length();
        (len > 0.0).then(|| (l.current.time / len, len, clip.looping))
    }

    /// The layer's current state (when fading, the one it leaves): how many times it has played through, its clip's
    /// length and whether that loops.
    pub fn current(&self, layer: usize) -> Option<(f32, f32, bool)> {
        let now = self.layers.get(layer)?.current;
        let clip = self.clip(layer, now.state)?;
        let len = clip.length();
        (len > 0.0).then(|| (now.time / len, len, clip.looping))
    }

    /// Run the layer made for a part of the scenery as scripts want it (asked every tick): `state` is the part's own
    /// state and clip. A layer with nothing to play takes the state up; one that plays the part's clip has all of the
    /// animator run at `speed`; `go` lets it on to the state its motion parameter leads to. Without speed, the
    /// first layer that plays the part's clip goes back to its idle state.
    pub fn run_part(&mut self, part: &str, state: &str, speed: f32, go: bool) {
        let layer = crc32(format!("{PART_LAYER}{part}").as_bytes());
        for i in 0..self.layers.len() {
            let playing = self.clip(i, self.layers[i].current.state).map(|c| c.name == state);
            if speed == 0.0 {
                if playing == Some(true) {
                    self.stopped.extend(self.def.layers[i].states[self.layers[i].current.state].clip);
                    log::debug!("scenery: {part} stops");
                    self.play(i, IDLE);
                    return;
                }
                continue;
            }
            if self.def.layers[i].name != layer {
                continue;
            }
            if playing.is_none() {
                log::debug!(
                    "scenery: {part} runs{}",
                    if self.has_state(i, state) { "" } else { " (it has no animation)" }
                );
                self.play(i, state);
            } else if go {
                self.motion = Some(GO);
            }
            if playing != Some(false) {
                self.speed = speed;
                return;
            }
        }
    }

    fn clip(&self, layer: usize, state: usize) -> Option<&Clip> {
        self.def.clips.get(self.def.layers.get(layer)?.states.get(state)?.clip?)
    }

    /// The clip of a playing state and its time.
    fn posed(&self, layer: usize, p: Playing) -> Option<(&Clip, f32)> {
        let c = self.clip(layer, p.state)?;
        let backwards = self.def.layers[layer].states[p.state].speed < 0.0;
        Some((c, c.time_at(if backwards { c.length() - p.time } else { p.time })))
    }

    pub fn advance(&mut self, dt: f32) {
        let dt = dt * self.speed;
        for (l, def) in self.layers.iter_mut().zip(&self.def.layers) {
            // Backwards states count up too; their clips are read from the end.
            let speed = |s: usize| def.states.get(s).map_or(1.0, |s| s.speed.abs());
            l.current.time += dt * speed(l.current.state);
            if let Some((p, at, duration)) = &mut l.next {
                p.time += dt * speed(p.state);
                *at += dt;
                if at >= duration {
                    l.current = *p;
                    l.next = None;
                }
            }
            if let (None, Some(motion), Some(state)) = (&l.next, self.motion, def.states.get(l.current.state))
                && let Some(t) = state.next.iter().find(|t| t.value == motion)
            {
                l.wanted = Some((t.to, t.duration));
            }
            if l.next.is_none()
                && let Some((state, duration)) = l.wanted.take()
                && state != l.current.state
            {
                let p = Playing { state, time: 0.0 };
                if duration > 0.0 {
                    l.next = Some((p, 0.0, duration));
                } else {
                    l.current = p;
                }
            }
        }
    }

    /// Pose the target from the current states.
    pub fn apply(&mut self, target: &mut impl Target) {
        for c in std::mem::take(&mut self.stopped) {
            let still = Clip::default();
            fade_missing(target, &self.def.clips[c], &still, 1.0);
        }
        for (li, l) in self.layers.iter().enumerate() {
            if self.def.layers[li].weight <= 0.0 {
                continue;
            }
            let from = self.posed(li, l.current);
            let Some((p, at, duration)) = l.next else {
                if let Some((c, t)) = from {
                    apply_clip(target, c, t, 1.0);
                }
                continue;
            };
            if let Some((c, t)) = from {
                apply_clip(target, c, t, 1.0);
            }
            let k = (at / duration).clamp(0.0, 1.0);
            let to = self.posed(li, p);
            // What the new clip does not drive fades back to its own transform.
            if let (Some((old, _)), Some((new, _))) = (from, to) {
                fade_missing(target, old, new, k);
            }
            if let Some((c, t)) = to {
                apply_clip(target, c, t, k);
            }
        }
    }
}

/// Set (weight 1) or blend towards (by `k`) the clip's values at time `t`.
fn apply_clip(target: &mut impl Target, clip: &Clip, t: f32, k: f32) {
    for b in &clip.bindings {
        let Some(o) = target.object(b.path) else { continue };
        let v = |i: usize| clip.curve(b.curve + i, t);
        let (mut p, mut r, mut s) = target.local(o);
        match b.property {
            Property::Position => p = lerp3(p, [v(0), v(1), v(2)], k),
            Property::Rotation => {
                let q = quat_normalize([v(0), v(1), v(2), v(3)]);
                r = if k >= 1.0 { q } else { quat_nlerp(r, q, k) };
            }
            Property::Euler(order) => {
                let q = quat_euler([v(0), v(1), v(2)], order);
                r = if k >= 1.0 { q } else { quat_nlerp(r, q, k) };
            }
            Property::Active => {
                if k >= 0.5 {
                    target.set_active(o, v(0) >= 0.5);
                }
                continue;
            }
            Property::Scale => s = lerp3(s, [v(0), v(1), v(2)], k),
            Property::MaterialFloat(name) => {
                if let Some((w, _)) = target.material_float(o, name) {
                    target.set_material_float(o, name, w + (v(0) - w) * k);
                }
                continue;
            }
            Property::BlendShape(shape) => {
                if let Some((w, _)) = target.shape(o, shape) {
                    target.set_shape(o, shape, w + (v(0) - w) * k);
                }
                continue;
            }
            Property::Other => continue,
        }
        target.set_local(o, (p, r, s));
    }
}

/// Fade the properties only `old` drives back to the objects' own values.
fn fade_missing(target: &mut impl Target, old: &Clip, new: &Clip, k: f32) {
    for b in &old.bindings {
        if new.bindings.iter().any(|n| n.path == b.path && n.property.same(b.property)) {
            continue;
        }
        let Some(o) = target.object(b.path) else { continue };
        let (mut p, mut r, mut s) = target.local(o);
        let rest = target.rest(o);
        match b.property {
            Property::Position => p = lerp3(p, rest.0, k),
            Property::Rotation | Property::Euler(_) => r = quat_nlerp(r, rest.1, k),
            Property::Active => {
                if k >= 0.5 {
                    let active = target.rest_active(o);
                    target.set_active(o, active);
                }
                continue;
            }
            Property::Scale => s = lerp3(s, rest.2, k),
            Property::MaterialFloat(name) => {
                if let Some((w, rest)) = target.material_float(o, name) {
                    target.set_material_float(o, name, w + (rest - w) * k);
                }
                continue;
            }
            Property::BlendShape(shape) => {
                if let Some((w, rest)) = target.shape(o, shape) {
                    target.set_shape(o, shape, w + (rest - w) * k);
                }
                continue;
            }
            Property::Other => continue,
        }
        target.set_local(o, (p, r, s));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_motion_enters_the_state_its_controller_names() {
        let state =
            |name: &str| StateDef { name: crc32(name.as_bytes()), clip: None, speed: 1.0, next: Vec::new() };
        // Motion 13 is state "b0d" here, although there is a "b13" as well (motion 19).
        let layer = LayerDef {
            name: 0,
            weight: 1.0,
            default_state: 0,
            states: ["b00", "b13", "b0d"].map(state).to_vec(),
            from_any: vec![
                Transition { to: 1, value: 19, duration: 0.1 },
                Transition { to: 2, value: 13, duration: 0.1 },
            ],
        };
        let mut a = Animator::new(Rc::new(Controller { layers: vec![layer], clips: Vec::new() }));
        assert!(a.enter_motion(0, 13, 0.0));
        assert_eq!(a.layers[0].current.state, 2);
        assert!(!a.enter_motion(0, 40, 0.0) && !a.enter_motion(3, 13, 0.0));
    }

    #[test]
    fn a_part_of_the_scenery_runs_as_told() {
        let hash = |s: &str| crc32(s.as_bytes());
        let state = |name: &str, clip| StateDef { name: hash(name), clip, speed: 1.0, next: Vec::new() };
        let layer = |name: &str| LayerDef {
            name: hash(name),
            weight: 1.0,
            default_state: 0,
            states: vec![state("default", None), state("f031_007_md_hoji_01", Some(0))],
            from_any: Vec::new(),
        };
        let clip = Clip::still("f031_007_md_hoji_01", 4.0);
        let layers = vec![layer("layer_md_hoji_02"), layer("layer_md_hoji_01")];
        let mut a = Animator::new(Rc::new(Controller { layers, clips: vec![clip] }));
        let run = |a: &mut Animator, speed| a.run_part("md_hoji_01", "f031_007_md_hoji_01", speed, false);
        run(&mut a, 0.0);
        assert_eq!(a.layers[1].current.state, 0);
        run(&mut a, 0.5);
        a.advance(1.0);
        assert_eq!((a.layers[0].current.state, a.layers[1].current), (0, Playing { state: 1, time: 0.5 }));
        // Asked again it goes on; without speed it is idle, and what moved goes back.
        run(&mut a, 1.0);
        a.advance(1.0);
        assert_eq!(a.layers[1].current.time, 1.5);
        run(&mut a, 0.0);
        assert_eq!((a.layers[1].current.state, a.stopped.as_slice()), (0, &[0][..]));
    }
}
