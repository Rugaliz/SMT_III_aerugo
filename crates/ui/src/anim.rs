//! UI animation: clips that drive image and text colors, rectangle positions, scales, group alpha and object
//! activity, and the
//! animator component that plays them through its controller's states and transitions.
//!
//! A clip stores curves in three groups, in this binding order: streamed (piecewise cubic segments), dense
//! (sampled frames, not supported: no UI clip uses them) and constant. Each curve is bound to a property of an object below the animator by two
//! CRC-32 hashes: the object's path relative to the animator and the property name.

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;

/// CRC-32 (IEEE), as used for the binding hashes.
pub fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
        }
    }
    !c
}

/// Image color channels an animation can drive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorChannel {
    R,
    G,
    B,
    A,
}

impl ColorChannel {
    /// The channel of color property `name` whose hash is `h`.
    fn from_hash(name: &str, h: u32) -> Option<Self> {
        [("r", Self::R), ("g", Self::G), ("b", Self::B), ("a", Self::A)]
            .into_iter()
            .find(|(n, _)| crc32(format!("{name}.{n}").as_bytes()) == h)
            .map(|(_, c)| c)
    }
}

/// A property an animation can drive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Property {
    ImageColor(ColorChannel),
    TextColor(ColorChannel),
    /// Local scale along an axis (0..3).
    Scale(u8),
    /// Turn about an axis (0..3), in degrees.
    Turn(u8),
    AnchoredX,
    AnchoredY,
    /// Width and height beyond the anchors.
    Width,
    Height,
    GroupAlpha,
    Active,
}

/// Unity class ids of the animated components.
const CLASS_GAME_OBJECT: u64 = 1;
const CLASS_TRANSFORM: u64 = 4;
const CLASS_MONO_BEHAVIOUR: u64 = 114;
const CLASS_RECT_TRANSFORM: u64 = 224;
const CLASS_CANVAS_GROUP: u64 = 225;
/// The clip number of a state without one.
const NO_CLIP: usize = u32::MAX as usize;
/// Attribute number (not a hash) of a transform's scale: one binding for three curves.
const ATTRIBUTE_SCALE: u32 = 3;
/// Likewise of its turn (angles).
const ATTRIBUTE_TURN: u32 = 4;

impl Property {
    /// The properties (one per curve) bound by class id `class` and attribute hash `attr`.
    fn from_binding(class: u64, attr: u32) -> Option<Vec<Self>> {
        let is = |name: &str| crc32(name.as_bytes()) == attr;
        let one = match class {
            CLASS_TRANSFORM if attr == ATTRIBUTE_SCALE => {
                return Some((0..3).map(Self::Scale).collect());
            }
            CLASS_TRANSFORM if attr == ATTRIBUTE_TURN => {
                return Some((0..3).map(Self::Turn).collect());
            }
            CLASS_MONO_BEHAVIOUR => ColorChannel::from_hash("m_Color", attr)
                .map(Self::ImageColor)
                .or_else(|| ColorChannel::from_hash("m_fontColor", attr).map(Self::TextColor)),
            CLASS_RECT_TRANSFORM if is("m_AnchoredPosition.x") => Some(Self::AnchoredX),
            CLASS_RECT_TRANSFORM if is("m_AnchoredPosition.y") => Some(Self::AnchoredY),
            CLASS_RECT_TRANSFORM if is("m_SizeDelta.x") => Some(Self::Width),
            CLASS_RECT_TRANSFORM if is("m_SizeDelta.y") => Some(Self::Height),
            CLASS_CANVAS_GROUP if is("m_Alpha") => Some(Self::GroupAlpha),
            CLASS_GAME_OBJECT if is("m_IsActive") => Some(Self::Active),
            _ => None,
        };
        one.map(|p| vec![p])
    }
}

/// One animated property: which object (path hash) and which property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Binding {
    pub path: u32,
    pub property: Property,
}

/// A cubic segment of a streamed curve, starting at `time`: `((a·dt + b)·dt + c)·dt + d`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Key {
    time: f32,
    coeff: [f32; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnimClip {
    pub start: f32,
    pub stop: f32,
    pub looping: bool,
    /// Per streamed curve, its segments in time order.
    streamed: Vec<Vec<Key>>,
    constants: Vec<f32>,
    pub bindings: Vec<Binding>,
}

fn f32_of(v: &Value) -> Result<f32> {
    v.as_f64().map(|f| f as f32).context("expected a number")
}

fn words(v: &Value) -> Result<Vec<u32>> {
    v.as_array()
        .context("expected an array")?
        .iter()
        .map(|w| w.as_u64().map(|x| x as u32).context("word"))
        .collect()
}

impl AnimClip {
    /// Load an `AnimationClip` object value.
    pub fn load(v: &Value) -> Result<Self> {
        let mc = &v["m_MuscleClip"];
        let clip = &mc["m_Clip"]["data"];
        let sc = &clip["m_StreamedClip"];
        let curve_count = sc["curveCount"].as_u64().context("streamed curve count")? as usize;
        let mut streamed = vec![Vec::new(); curve_count];
        let data = words(&sc["data"])?;
        let mut i = 0;
        while i < data.len() {
            ensure!(i + 2 <= data.len(), "truncated streamed frame");
            let time = f32::from_bits(data[i]);
            let n = data[i + 1] as usize;
            i += 2;
            for _ in 0..n {
                ensure!(i + 5 <= data.len(), "truncated streamed key");
                let curve = data[i] as usize;
                ensure!(curve < curve_count, "streamed key for curve {curve}");
                let coeff = [data[i + 1], data[i + 2], data[i + 3], data[i + 4]].map(f32::from_bits);
                streamed[curve].push(Key { time, coeff });
                i += 5;
            }
        }
        let dense_curves = clip["m_DenseClip"]["m_CurveCount"].as_u64().context("dense curves")? as usize;
        ensure!(dense_curves == 0, "dense (sampled) curves are not supported");
        let constants: Vec<f32> = clip["m_ConstantClip"]["data"]
            .as_array()
            .context("constants")?
            .iter()
            .map(f32_of)
            .collect::<Result<_>>()?;
        let mut bindings = Vec::new();
        for b in v["m_ClipBindingConstant"]["genericBindings"].as_array().context("bindings")? {
            let attr = b["attribute"].as_u64().context("attribute")? as u32;
            let path = b["path"].as_u64().context("path")? as u32;
            let class = b["typeID"].as_u64().context("binding class")?;
            let Some(properties) = Property::from_binding(class, attr) else {
                bail!("animated property {attr:#x} of class {class} is not supported");
            };
            ensure!(b["isPPtrCurve"].as_u64() == Some(0), "object reference curves are not supported");
            bindings.extend(properties.into_iter().map(|property| Binding { path, property }));
        }
        ensure!(
            bindings.len() == curve_count + dense_curves + constants.len(),
            "{} bindings for {} curves",
            bindings.len(),
            curve_count + dense_curves + constants.len()
        );
        Ok(Self {
            start: f32_of(&mc["m_StartTime"])?,
            stop: f32_of(&mc["m_StopTime"])?,
            looping: mc["m_LoopTime"].as_bool().unwrap_or(false),
            streamed,
            constants,
            bindings,
        })
    }

    /// Value of every binding at clip time `t` (already wrapped into the clip's range).
    pub fn sample(&self, t: f32) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.bindings.len());
        for keys in &self.streamed {
            let k = keys.iter().rev().find(|k| k.time <= t).or(keys.first());
            out.push(k.map_or(0.0, |k| {
                let dt = t - k.time;
                let [a, b, c, d] = k.coeff;
                ((a * dt + b) * dt + c) * dt + d
            }));
        }
        out.extend_from_slice(&self.constants);
        out
    }

    /// Clip time after `elapsed` seconds of play.
    pub fn time_at(&self, elapsed: f32) -> f32 {
        let len = self.stop - self.start;
        if len <= 0.0 {
            return self.start;
        }
        if self.looping { self.start + elapsed.rem_euclid(len) } else { self.start + elapsed.min(len) }
    }
}

/// An animator parameter: name hash and default value.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: u32,
    pub default: i32,
}

/// Comparison of a transition condition (the engine's condition modes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CondMode {
    Greater,
    Less,
    Equals,
    NotEqual,
}

/// One transition condition: parameter index, comparison and threshold.
#[derive(Clone, Debug, PartialEq)]
pub struct Condition {
    pub param: usize,
    pub mode: CondMode,
    pub threshold: f32,
}

/// A transition to state `dest` when every condition holds (and, with an exit time, once the state has played
/// that far).
#[derive(Clone, Debug, PartialEq)]
pub struct Transition {
    pub dest: usize,
    pub conditions: Vec<Condition>,
    /// Normalized time the source state must reach first.
    pub exit_time: Option<f32>,
    /// Seconds (or normalized) of cross-fade; only instant transitions are played as written.
    pub duration: f32,
    /// The duration is in seconds, not in lengths of the state left.
    pub fixed: bool,
    /// Normalized time the destination starts at.
    pub offset: f32,
    pub can_transition_to_self: bool,
}

/// One state: its motion (none for an empty state), speed and outgoing transitions.
#[derive(Clone, Debug, PartialEq)]
pub struct StateDef {
    pub name: u32,
    pub speed: f32,
    pub clip: Option<AnimClip>,
    /// Index into the controller's bindings of each of the clip's bindings.
    pub binding_index: Vec<usize>,
    /// Properties the motion does not animate go back to their values from before the animator ran.
    pub write_defaults: bool,
    pub transitions: Vec<Transition>,
}

/// A layer of an animator controller, the lowest with those above it: parameters, states, transitions from any state, and every property
/// its clips animate.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimatorDef {
    pub params: Vec<Param>,
    pub states: Vec<StateDef>,
    pub any_state: Vec<Transition>,
    pub default_state: usize,
    pub bindings: Vec<Binding>,
    /// Keep the playing state when disabled (else re-enabling starts the default state over).
    pub keep_state_on_disable: bool,
    pub enabled: bool,
    /// Layers that write over this one, each with the same parameters.
    pub above: Vec<std::rc::Rc<AnimatorDef>>,
}

fn u64_of(v: &Value, what: &str) -> Result<u64> {
    v.as_u64().with_context(|| what.to_string())
}

fn flag(v: &Value) -> bool {
    v.as_bool().unwrap_or_else(|| v.as_u64().is_some_and(|x| x != 0))
}

impl AnimatorDef {
    /// Build from an `Animator` component, its controller and the controller's clips (object values).
    pub fn load(animator: &Value, controller: &Value, clips: &[Value]) -> Result<Self> {
        let c = &controller["m_Controller"];
        let layers = c["m_LayerArray"].as_array().context("layers")?;
        let mut def = Self::load_layer(animator, c, clips, 0)?;
        for (i, layer) in layers.iter().enumerate().skip(1) {
            let l = &layer["data"];
            let own = l["m_StateMachineIndex"].as_u64() == Some(i as u64);
            let over = l["(int&)m_LayerBlendingMode"].as_u64() == Some(0);
            ensure!(own && over && f32_of(&l["m_DefaultWeight"])? == 1.0, "only full layers are supported");
            def.above.push(std::rc::Rc::new(Self::load_layer(animator, c, clips, i)?));
        }
        Ok(def)
    }

    fn load_layer(animator: &Value, c: &Value, clips: &[Value], layer: usize) -> Result<Self> {
        let machines = c["m_StateMachineArray"].as_array().context("state machines")?;
        let machine = machines.get(layer).context("a layer's state machine")?;
        let mut params = Vec::new();
        let values = c["m_Values"]["data"]["m_ValueArray"].as_array().context("parameters")?;
        let ints = c["m_DefaultValues"]["data"]["m_IntValues"].as_array().context("int defaults")?;
        let none = Vec::new();
        let switches = c["m_DefaultValues"]["data"]["m_BoolValues"].as_array().unwrap_or(&none);
        for p in values {
            // Value types: 3 is an integer, 4 a switch.
            let index = u64_of(&p["m_Index"], "parameter index")? as usize;
            // Switches are kept as 0 and 1.
            let default = match u64_of(&p["m_Type"], "parameter type")? {
                3 => ints.get(index).and_then(Value::as_i64).context("int default")? as i32,
                4 => {
                    let v = switches.get(index).context("switch default")?;
                    i32::from(flag(v))
                }
                t => bail!("parameters of type {t} are not supported"),
            };
            params.push(Param { name: u64_of(&p["m_ID"], "parameter name")? as u32, default });
        }
        let transition = |t: &Value| -> Result<Transition> {
            let d = &t["data"];
            let mut conditions = Vec::new();
            for cond in d["m_ConditionConstantArray"].as_array().context("conditions")? {
                let cd = &cond["data"];
                let id = u64_of(&cd["m_EventID"], "condition parameter")? as u32;
                let param =
                    params.iter().position(|p| p.name == id).context("condition on unknown parameter")?;
                let mode = match u64_of(&cd["m_ConditionMode"], "condition mode")? {
                    1 => CondMode::NotEqual,
                    2 => CondMode::Equals,
                    3 => CondMode::Greater,
                    4 => CondMode::Less,
                    6 => CondMode::Equals,
                    7 => CondMode::NotEqual,
                    m => bail!("condition mode {m} is not supported"),
                };
                // The first two ask whether a switch is on or off.
                let threshold = match u64_of(&cd["m_ConditionMode"], "condition mode")? {
                    1 | 2 => 0.0,
                    _ => f32_of(&cd["m_EventThreshold"])?,
                };
                conditions.push(Condition { param, mode, threshold });
            }
            Ok(Transition {
                dest: u64_of(&d["m_DestinationState"], "destination")? as usize,
                conditions,
                exit_time: flag(&d["m_HasExitTime"]).then(|| f32_of(&d["m_ExitTime"])).transpose()?,
                duration: f32_of(&d["m_TransitionDuration"])?,
                fixed: flag(&d["m_HasFixedDuration"]),
                offset: f32_of(&d["m_TransitionOffset"])?,
                can_transition_to_self: flag(&d["m_CanTransitionToSelf"]),
            })
        };
        let sm = &machine["data"];
        let mut bindings: Vec<Binding> = Vec::new();
        let mut states = Vec::new();
        for st in sm["m_StateConstantArray"].as_array().context("states")? {
            let st = &st["data"];
            let trees = st["m_BlendTreeConstantArray"].as_array().context("blend trees")?;
            let clip = match trees.as_slice() {
                [] => None,
                [t] => {
                    let nodes = t["data"]["m_NodeArray"].as_array().context("blend nodes")?;
                    ensure!(nodes.len() == 1, "blend trees are not supported");
                    let clip_id = u64_of(&nodes[0]["data"]["m_ClipID"], "clip id")? as usize;
                    // A state without a motion names no clip.
                    match clip_id {
                        NO_CLIP => None,
                        n => Some(AnimClip::load(clips.get(n).context("clip index")?)?),
                    }
                }
                _ => bail!("only single-motion states are supported"),
            };
            let mut binding_index = Vec::new();
            for b in clip.iter().flat_map(|c| &c.bindings) {
                let i = bindings.iter().position(|x| x == b).unwrap_or_else(|| {
                    bindings.push(*b);
                    bindings.len() - 1
                });
                binding_index.push(i);
            }
            states.push(StateDef {
                name: u64_of(&st["m_NameID"], "state name")? as u32,
                speed: f32_of(&st["m_Speed"])?,
                clip,
                binding_index,
                write_defaults: flag(&st["m_WriteDefaultValues"]),
                transitions: st["m_TransitionConstantArray"]
                    .as_array()
                    .context("transitions")?
                    .iter()
                    .map(transition)
                    .collect::<Result<_>>()?,
            });
        }
        let any_state = sm["m_AnyStateTransitionConstantArray"]
            .as_array()
            .context("any-state transitions")?
            .iter()
            .map(transition)
            .collect::<Result<Vec<_>>>()?;
        let default_state = u64_of(&sm["m_DefaultState"], "default state")? as usize;
        ensure!(default_state < states.len(), "default state index");
        ensure!(
            states.iter().flat_map(|s| &s.transitions).chain(&any_state).all(|t| t.dest < states.len()),
            "transition to a missing state"
        );
        Ok(Self {
            params,
            states,
            any_state,
            default_state,
            bindings,
            keep_state_on_disable: animator["m_KeepAnimatorControllerStateOnDisable"]
                .as_bool()
                .unwrap_or(false),
            enabled: animator["m_Enabled"].as_u64() != Some(0),
            above: Vec::new(),
        })
    }

    pub fn param(&self, name_hash: u32) -> Option<usize> {
        self.params.iter().position(|p| p.name == name_hash)
    }

    pub fn state_index(&self, name_hash: u32) -> Option<usize> {
        self.states.iter().position(|s| s.name == name_hash)
    }
}

/// A state being left: its time, how far the next one has faded in, and how long that takes (seconds).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Leaving {
    state: usize,
    elapsed: f32,
    faded: f32,
    lasts: f32,
}

/// Play state of one animator instance.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimatorState {
    pub def: std::rc::Rc<AnimatorDef>,
    pub enabled: bool,
    pub state: usize,
    /// Seconds played in the current state.
    pub elapsed: f32,
    /// The state being left while the new one fades in.
    leaving: Option<Leaving>,
    pub ints: Vec<i32>,
    /// Values of every bound property from before the animator first wrote them.
    pub defaults: Option<Vec<f32>>,
    /// The layers above.
    pub above: Vec<AnimatorState>,
}

impl AnimatorState {
    pub fn new(def: std::rc::Rc<AnimatorDef>) -> Self {
        let enabled = def.enabled;
        let ints = def.params.iter().map(|p| p.default).collect();
        let above = def.above.iter().map(|d| Self::new(d.clone())).collect();
        let state = def.default_state;
        Self { state, def, enabled, elapsed: 0.0, leaving: None, ints, defaults: None, above }
    }

    /// Back to the default state from its start, with the parameters at their defaults.
    pub fn reset(&mut self) {
        self.state = self.def.default_state;
        self.elapsed = 0.0;
        self.leaving = None;
        self.ints = self.def.params.iter().map(|p| p.default).collect();
        self.above.iter_mut().for_each(Self::reset);
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        for l in &mut self.above {
            l.set_enabled(enabled);
        }
        if enabled && !self.enabled && !self.def.keep_state_on_disable {
            // Re-enabled without keeping its state: the default state starts over.
            self.reset();
        }
        self.enabled = enabled;
    }

    /// Start state `name_hash` at normalized time `t`.
    pub fn play(&mut self, name_hash: u32, t: f32) {
        let Some(i) = self.def.state_index(name_hash) else {
            if let Some(l) = self.above.iter_mut().find(|l| l.def.state_index(name_hash).is_some()) {
                return l.play(name_hash, t);
            }
            log::warn!("animator has no state {name_hash:#x}");
            return;
        };
        self.enter(i, t);
    }

    fn enter(&mut self, state: usize, t: f32) {
        self.leaving = None;
        self.state = state;
        self.elapsed = self.def.states[state].clip.as_ref().map_or(0.0, |c| t * (c.stop - c.start));
    }

    pub fn int(&self, name_hash: u32) -> Option<i32> {
        self.def.param(name_hash).map(|i| self.ints[i])
    }

    pub fn set_int(&mut self, name_hash: u32, v: i32) {
        match self.def.param(name_hash) {
            Some(i) => {
                self.ints[i] = v;
                for l in &mut self.above {
                    l.set_int(name_hash, v);
                }
            }
            None => log::warn!("animator has no parameter {name_hash:#x}"),
        }
    }

    /// Normalized time of the current state (0 at its start, 1 after one length).
    pub fn normalized_time(&self) -> f32 {
        match &self.def.states[self.state].clip {
            Some(c) if c.stop > c.start => self.elapsed / (c.stop - c.start),
            _ => 0.0,
        }
    }

    fn holds(&self, t: &Transition) -> bool {
        let time_ok = t.exit_time.is_none_or(|e| self.normalized_time() >= e);
        time_ok
            && t.conditions.iter().all(|c| {
                let v = self.ints[c.param] as f32;
                match c.mode {
                    CondMode::Greater => v > c.threshold,
                    CondMode::Less => v < c.threshold,
                    CondMode::Equals => v == c.threshold,
                    CondMode::NotEqual => v != c.threshold,
                }
            })
    }

    /// Take the first transition that holds: from any state first, then from the current state.
    fn transition(&mut self) {
        let def = self.def.clone();
        let any = def.any_state.iter().filter(|t| t.can_transition_to_self || t.dest != self.state);
        let own = def.states[self.state].transitions.iter();
        if let Some(t) = any.chain(own).find(|t| self.holds(t)) {
            let length = def.states[self.state].clip.as_ref().map_or(1.0, |c| c.stop - c.start);
            let lasts = if t.fixed { t.duration } else { t.duration * length };
            let old = Leaving { state: self.state, elapsed: self.elapsed, faded: 0.0, lasts };
            self.enter(t.dest, t.offset);
            self.leaving = (lasts > 0.0).then_some(old);
        }
    }

    /// One update: transitions, then the current state's time.
    pub fn advance(&mut self, dt: f32) {
        if self.enabled {
            // A fade runs to its end before another state is taken.
            if self.leaving.is_none() {
                self.transition();
            }
            self.elapsed += dt * self.def.states[self.state].speed;
            if let Some(l) = &mut self.leaving {
                l.elapsed += dt * self.def.states[l.state].speed;
                l.faded += dt;
                if l.faded >= l.lasts {
                    self.leaving = None;
                }
            }
        }
    }

    /// The value to write to each of the controller's bindings (`None`: leave it as it is).
    pub fn sample(&self) -> Vec<Option<f32>> {
        let mut out = self.sample_state(self.state, self.elapsed);
        if let Some(l) = &self.leaving {
            let share = l.faded / l.lasts;
            for (new, old) in out.iter_mut().zip(self.sample_state(l.state, l.elapsed)) {
                *new = match (old, *new) {
                    (Some(a), Some(b)) => Some(a + (b - a) * share),
                    (a, b) => b.or(a),
                };
            }
        }
        out
    }

    fn sample_state(&self, state: usize, elapsed: f32) -> Vec<Option<f32>> {
        let st = &self.def.states[state];
        let mut out: Vec<Option<f32>> = match (&self.defaults, st.write_defaults) {
            (Some(d), true) => d.iter().copied().map(Some).collect(),
            _ => vec![None; self.def.bindings.len()],
        };
        if let Some(c) = &st.clip {
            for (&i, v) in st.binding_index.iter().zip(c.sample(c.time_at(elapsed))) {
                out[i] = Some(v);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bindings_name_their_properties() {
        let hash = |n: &str| crc32(n.as_bytes());
        assert_eq!(
            Property::from_binding(CLASS_TRANSFORM, ATTRIBUTE_SCALE),
            Some(vec![Property::Scale(0), Property::Scale(1), Property::Scale(2)])
        );
        assert_eq!(
            Property::from_binding(CLASS_MONO_BEHAVIOUR, hash("m_fontColor.a")),
            Some(vec![Property::TextColor(ColorChannel::A)])
        );
        assert_eq!(
            Property::from_binding(CLASS_MONO_BEHAVIOUR, hash("m_Color.g")),
            Some(vec![Property::ImageColor(ColorChannel::G)])
        );
        assert_eq!(Property::from_binding(CLASS_TRANSFORM, 1), None);
    }

    #[test]
    fn crc_of_binding_names() {
        assert_eq!(crc32(b"m_Color.a"), 304_273_561);
        assert_eq!(crc32(b"title_press"), 3_174_419_146);
    }

    #[test]
    fn layers_share_their_parameters() {
        let layer = |above| AnimatorDef {
            params: vec![Param { name: 7, default: 0 }],
            states: vec![StateDef {
                name: 1,
                speed: 1.0,
                clip: None,
                binding_index: vec![],
                write_defaults: false,
                transitions: vec![],
            }],
            any_state: vec![],
            default_state: 0,
            bindings: vec![],
            keep_state_on_disable: false,
            enabled: true,
            above,
        };
        let mut a = AnimatorState::new(std::rc::Rc::new(layer(vec![std::rc::Rc::new(layer(vec![]))])));
        a.set_int(7, 3);
        assert_eq!((a.int(7), a.above[0].int(7)), (Some(3), Some(3)));
        a.set_enabled(false);
        assert!(!a.above[0].enabled);
    }

    #[test]
    fn states_fade_into_each_other() {
        let state = |value: f32, transitions| StateDef {
            name: 0,
            speed: 1.0,
            clip: Some(AnimClip {
                start: 0.0,
                stop: 1.0,
                looping: true,
                streamed: Vec::new(),
                constants: vec![value],
                bindings: Vec::new(),
            }),
            binding_index: vec![0],
            write_defaults: false,
            transitions,
        };
        let to = |dest, v: f32| Transition {
            dest,
            conditions: vec![Condition { param: 0, mode: CondMode::Equals, threshold: v }],
            exit_time: None,
            duration: 0.1,
            fixed: true,
            offset: 0.0,
            can_transition_to_self: false,
        };
        let def = AnimatorDef {
            params: vec![Param { name: 7, default: 0 }],
            states: vec![state(0.0, vec![to(1, 1.0)]), state(10.0, vec![to(0, 0.0)])],
            any_state: Vec::new(),
            default_state: 0,
            bindings: vec![Binding { path: 0, property: Property::AnchoredX }],
            keep_state_on_disable: false,
            enabled: true,
            above: Vec::new(),
        };
        let mut a = AnimatorState::new(std::rc::Rc::new(def));
        a.set_int(7, 1);
        a.advance(0.05);
        assert_eq!(a.sample(), vec![Some(5.0)]);
        a.advance(0.05);
        assert_eq!(a.sample(), vec![Some(10.0)]);
    }
}
