//! The battle's units: who takes part, where each stands (their formation), and their models loading one after the
//! other.

use crate::encounter_tables::ENCOUNTERS;
use crate::global::GlobalWork;
use crate::unit_visuals::{HERO, VISUALS, Visual};

/// Places in the battle: the party's (0 to 3) and the enemies' (4 to 13).
pub const FORMS: usize = 16;
pub const PARTY: std::ops::Range<usize> = 0..4;
pub const ENEMIES: std::ops::Range<usize> = 4..14;
/// The demons an encounter may bring.
const ENCOUNTER_DEMONS: usize = 10;
/// Party unit flags: in use, summoned.
const IN_USE: u32 = 1;
const SUMMONED: u32 = 2;
const IS_HERO: u32 = 4;

/// A model's loading: asked for, its sounds, its model in steps (0 to 3), registered and waiting for its entrance,
/// in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Load {
    #[default]
    None,
    Asked,
    Sounds(usize),
    Model(u8),
    Waiting,
    In,
}

/// A place in the battle and who stands there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Form {
    pub used: bool,
    pub enemy: bool,
    /// The demon (0: the hero).
    pub demon: u16,
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub visual: Option<Visual>,
    pub load: Load,
    /// Held back from entering (until let in), and entering hidden.
    pub held: bool,
    pub hidden: bool,
    /// The unit left the battle or fell.
    pub gone: bool,
    /// Its scene unit, once its model is there.
    pub unit: Option<i32>,
    /// The party's unit it stands for (the player's side).
    pub stock: Option<usize>,
    /// Ticks since it began fading in (None: not fading).
    pub fading: Option<u32>,
    /// Called during the battle: its fade is the battle's own.
    pub called: bool,
}

impl Form {
    /// An enemy, or a unit of the stock, called during the battle, its model asked for.
    pub fn called(demon: u16, stock: Option<usize>) -> Self {
        Self {
            used: true,
            enemy: stock.is_none(),
            stock,
            demon,
            visual: visual(demon),
            rot: if stock.is_none() { [0.0, 0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0, 0.0] },
            load: Load::Asked,
            called: true,
            ..Self::default()
        }
    }
}

/// The entrance fade: the alpha rises over 15 steps from the tick after it starts, then the colour, black until
/// then, rises over 20 steps to the model's own.
const ALPHA_STEPS: u32 = 15;
const COLOR_STEPS: u32 = 20;

/// The unit's alpha (None: opaque) and colour byte (128 is the model's own) `a` ticks into its entrance.
pub fn entrance(a: u32) -> (Option<f32>, u8) {
    let alpha = match a {
        0 => Some(0.0),
        _ if a <= ALPHA_STEPS => Some((128 * (a - 1) / ALPHA_STEPS) as f32 / 128.0),
        _ => None,
    };
    let start = ALPHA_STEPS + 1;
    let color = if a < start { 0 } else { (128 * (a - start).min(COLOR_STEPS) / COLOR_STEPS) as u8 };
    (alpha, color)
}

/// Whether the entrance's alpha is still rising.
pub fn alpha_fading(a: u32) -> bool {
    a <= ALPHA_STEPS
}

impl Form {
    fn size(&self) -> (f32, f32) {
        self.visual.map_or((100.0, 1.0), |v| (v.size, v.scale))
    }
}

/// The visual of demon `id` (the hero's are demon 0's).
fn visual(id: u16) -> Option<Visual> {
    VISUALS.get(usize::from(id)).copied()
}

/// The party as it starts: the hero and the summoned demons of the stock, in its order, four at most.
pub fn party(g: &GlobalWork) -> Vec<Form> {
    let mut out = Vec::new();
    for &k in g.stock_list.iter().take(usize::try_from(g.stock_count).unwrap_or(0)) {
        if out.len() >= PARTY.len() {
            break;
        }
        let Some(u) = usize::try_from(k).ok().and_then(|k| g.party.get(k)) else { continue };
        if u.flag & IN_USE != 0 && u.flag & SUMMONED != 0 {
            out.push(Form {
                used: true,
                demon: u.id,
                visual: if u.flag & IS_HERO != 0 { Some(HERO) } else { visual(u.id) },
                stock: usize::try_from(k).ok(),
                rot: [0.0, 1.0, 0.0, 0.0],
                ..Form::default()
            });
        }
    }
    out
}

/// The enemies of encounter `encounter` by place (4 + their slot; empty slots leave gaps).
pub fn enemies(encounter: i32) -> Vec<(usize, Form)> {
    let Some(e) = usize::try_from(encounter).ok().and_then(|i| ENCOUNTERS.get(i)) else { return Vec::new() };
    e.demons[..ENCOUNTER_DEMONS]
        .iter()
        .enumerate()
        .filter(|(_, d)| **d != 0)
        .map(|(slot, &d)| {
            let f = Form {
                used: true,
                enemy: true,
                demon: d,
                visual: visual(d),
                rot: [0.0, 0.0, 0.0, 1.0],
                ..Form::default()
            };
            (ENEMIES.start + slot, f)
        })
        .collect()
}

/// The formation's arc: its radius, how far it is pushed back, the narrowest and widest gaps, and the side units'
/// forward shift.
const ARC: f32 = 1200.0;
const BACK: f32 = 400.0;
const GAP: (f32, f32) = (50.0, 100.0);

/// Stand the units of one side (in place order) on their arc; returns the gap left between them.
pub fn line_up(forms: &mut [Form], enemy: bool, last_gap: f32) -> f32 {
    let at: Vec<usize> = (0..forms.len()).filter(|&i| forms[i].used && forms[i].enemy == enemy).collect();
    let n = at.len();
    if n == 0 {
        return last_gap;
    }
    let total: f32 = at.iter().map(|&i| forms[i].size()).map(|(r, s)| 2.0 * s * r).sum();
    let gap = if n == 1 {
        0.0
    } else if total > ARC {
        GAP.0
    } else {
        ((ARC - total) / (n - 1) as f32).clamp(GAP.0, GAP.1)
    };
    let a = (gap / ARC).atan();
    let mut s = -a;
    for &i in &at {
        let (r, scl) = forms[i].size();
        s += (2.0 * scl * r / ARC).atan() + a;
    }
    let mut theta = -s / 2.0;
    let zsign = if enemy { -1.0 } else { 1.0 };
    for &i in &at {
        let (r, scl) = forms[i].size();
        let h = (scl * r / ARC).atan();
        theta += h;
        forms[i].pos = [ARC * theta.sin(), 0.0, (ARC - BACK - ARC * theta.cos()) * zsign];
        theta += h + a;
    }
    gap
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entrance_fades_in_black_then_brightens() {
        assert_eq!(entrance(0), (Some(0.0), 0));
        assert_eq!(entrance(1), (Some(0.0), 0));
        assert_eq!(entrance(15), (Some(119.0 / 128.0), 0));
        assert_eq!(entrance(16), (None, 0));
        assert_eq!(entrance(19).1, 19);
        assert_eq!(entrance(36), (None, 128));
        assert!(alpha_fading(15) && !alpha_fading(16));
    }

    #[test]
    fn two_small_enemies_stand_either_side_of_the_middle() {
        // Encounter 1: two demons 92 (as the formation script shows for two units of radius 60).
        let mut forms = vec![Form::default(); FORMS];
        for (i, f) in enemies(1) {
            forms[i] = f;
        }
        let r = VISUALS[92].size;
        line_up(&mut forms, true, 0.0);
        let (a, b) = (forms[4].pos, forms[5].pos);
        assert!(a[0] < 0.0 && b[0] > 0.0 && (a[0] + b[0]).abs() < 2.0, "{a:?} {b:?}");
        // The enemies' arc stands at the far side, its front about 400 from the middle.
        assert!(a[2] > BACK - 10.0 && a[2] < BACK, "{a:?}");
        assert!(r > 0.0);
    }
}
