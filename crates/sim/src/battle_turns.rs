//! The battle's turns: press turns (icons each side gets and how results use them up), the order units act in, and
//! the stack of actions waiting to be done.

/// The most icons a side can hold.
const MOST_ICONS: i32 = 8;

/// How an action went, as far as press turns are concerned (worse results use up more).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Outcome {
    Normal = 0,
    Pass = 1,
    Weak = 2,
    Critical = 3,
    Miss = 4,
    Null = 5,
    Repel = 6,
    Drain = 7,
    Escape = 8,
    Return = 9,
}

/// A side's press turns: icons left in all, and of those the full ones (the rest blink).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Press {
    pub full: i32,
    pub total: i32,
}

impl Press {
    /// A side's icons as its turn starts: each able unit gives one, demons that act twice two, and one more for the
    /// player's side when `extra` is set.
    pub fn new(units: &[bool], extra: bool) -> Self {
        let mut n: i32 = units.iter().map(|&twice| if twice { 2 } else { 1 }).sum();
        if extra {
            n += 1;
        }
        Self { full: n, total: n }
    }

    /// The change an outcome makes: (full, total).
    pub fn change(&self, o: Outcome) -> (i32, i32) {
        let (p, t) = (self.full, self.total);
        let (dp, dt) = match o {
            Outcome::Normal | Outcome::Escape | Outcome::Return => {
                if t <= p {
                    (-1, -1)
                } else {
                    (0, -1)
                }
            }
            Outcome::Pass => {
                if t <= p {
                    (-1, 0)
                } else {
                    (0, -1)
                }
            }
            Outcome::Weak | Outcome::Critical => {
                if p != 0 {
                    (-1, 0)
                } else {
                    (0, -1)
                }
            }
            Outcome::Miss | Outcome::Null => {
                let dp = if p >= t {
                    -2
                } else if t - 2 < p {
                    (t - p) - 2
                } else {
                    0
                };
                (dp, -2)
            }
            Outcome::Repel | Outcome::Drain => (-10, -10),
        };
        let dp = if p + dp > MOST_ICONS { MOST_ICONS - p } else { dp };
        let dt = if t + dt > MOST_ICONS { MOST_ICONS - t } else { dt };
        (dp, dt)
    }

    /// The change when a skill gives its side `n` more icons, all blinking: (full, total).
    pub fn gain(&self, n: i32) -> (i32, i32) {
        (0, n.min(MOST_ICONS - self.total))
    }

    /// Use up icons for an outcome (never below none).
    pub fn spend(&mut self, o: Outcome) {
        let (dp, dt) = self.change(o);
        self.full = (self.full + dp).max(0);
        self.total = (self.total + dt).max(0);
    }

    pub fn left(&self) -> bool {
        self.full > 0 || self.total > 0
    }
}

/// The order a side's units act in: places (party slots) sorted by agility, highest first, ties by place.
pub fn order(units: &[(usize, i32)]) -> Vec<usize> {
    let mut v: Vec<(usize, i32)> = units.to_vec();
    // The original's exchange sort: an earlier unit gives way to a later faster one, or an equally fast one placed
    // earlier on the field.
    for i in 0..v.len() {
        for j in i + 1..v.len() {
            if v[i].1 < v[j].1 || (v[i].1 == v[j].1 && v[i].0 > v[j].0) {
                v.swap(i, j);
            }
        }
    }
    v.into_iter().map(|u| u.0).collect()
}

/// An action waiting on the stack: its kind (0 a unit's turn, 4 a forced skill, 5 a death script, 1 to 3 talks),
/// who does it, to whom, and its value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Waiting {
    pub kind: u8,
    pub from: usize,
    pub to: usize,
    pub data: i32,
}

/// The most actions waiting.
pub const STACK: usize = 8;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_used_up_by_outcome() {
        let mut p = Press::new(&[false, false, true], false);
        assert_eq!(p, Press { full: 4, total: 4 });
        // A weakness turns a full icon blinking.
        p.spend(Outcome::Weak);
        assert_eq!(p, Press { full: 3, total: 4 });
        // A normal hit then takes the blinking one.
        p.spend(Outcome::Normal);
        assert_eq!(p, Press { full: 3, total: 3 });
        // A miss takes two.
        p.spend(Outcome::Miss);
        assert_eq!(p, Press { full: 1, total: 1 });
        p.spend(Outcome::Normal);
        assert!(!p.left());
        // A repel ends the side's turn.
        let mut q = Press::new(&[false; 4], true);
        q.spend(Outcome::Repel);
        assert_eq!(q, Press { full: 0, total: 0 });
    }

    #[test]
    fn gained_icons_blink_up_to_eight() {
        assert_eq!(Press { full: 1, total: 1 }.gain(4), (0, 4));
        assert_eq!(Press { full: 2, total: 6 }.gain(4), (0, 2));
    }

    #[test]
    fn faster_units_act_first() {
        assert_eq!(order(&[(0, 5), (1, 9), (2, 5), (3, 7)]), vec![1, 3, 0, 2]);
    }
}
