//! Talking to demons in battle: a conversation step by step, what the demon asks for, and how it ends. A step says
//! something, waits, or leads to the next; steps that do neither cost no time.

use crate::battle_ai::Place;
use crate::global::{GlobalWork, Unit};
use crate::party;
use crate::rng::Rng;
use crate::talk_tables::{self as tables, SKILLS, TALKERS, TalkSkill, Talker};

/// The plain talk, and the skill numbers the talk's table starts with and that have rules of their own.
pub const TALK: i32 = 0x180;
const LOUD_ENTRANCES: [(i32, u16, i32); 3] = [(0x189, 0x8F, 3), (0x18A, 0x71, 4), (0x18B, 2, 5)];
const CURSING: i32 = 0x18B;
const LOAN: i32 = 0x191;
const DUEL: i32 = 0x193;
const DARK_TALK: i32 = 0x1A5;
/// What party members help with, and the skills that do (one of them only among its own race).
const HAGGLE: [i32; 1] = [0x199];
const CALM: [i32; 3] = [0x19A, 0x1A2, 0x1A3];
const DETAIN: [i32; 2] = [0x19B, 0x1A3];
const PERSUADE: [i32; 8] = [KINSHIP, CHARMING, 0x19E, 0x19F, 0x1A0, 0x1A1, 0x1A3, 0x1A4];
const KINSHIP: i32 = 0x19C;
const CHARMING: i32 = 0x19D;
/// The likeliest one, and one more with words of its own for one demon each.
const SOOTHING: i32 = 0x1A2;
const SETTLING: i32 = 0x1A3;
/// Demons the charming one never works on.
const UNCHARMED: [u16; 6] = [0x3A, 0x3C, 0x3D, 0x5A, 0x5B, 0x5C];
/// The skills whose helper may get on well with the demon.
const HELP_AFFINITY: [i32; 8] = [0x19C, 0x19D, 0x19E, 0x19F, 0x1A0, 0x1A1, 0x1A3, 0x1A4];
/// What is told of each helper's skill.
const HELP_TOLD: [(i32, i32); 10] = [
    (0x199, 0xC),
    (0x19A, 0xD),
    (0x19B, 0xF),
    (0x19C, 0x10),
    (0x19D, 0x12),
    (0x19E, 0x13),
    (0x19F, 0x14),
    (0x1A2, 0xE),
    (0x1A3, 0x15),
    (0x1A4, 0x11),
];
/// What a demon that is persuaded says to it.
const PERSUADED: [(i32, i32); 6] =
    [(0x1A2, 0x6E), (0x1A4, 0x6F), (0x19D, 0x70), (0x19E, 0x71), (0x19F, 0x72), (0x1A3, 0x73)];
/// Skills one brings to help at most.
const HELP_MOST: usize = 8;
/// The skill of a talker who is teased.
const TEASED: i32 = 0x163;

/// How a talk ends: nothing came of it, the demon leaves, it joins to be spared, anger, it is not
/// spared, the hero fell, the demon joins.
pub const NOTHING: u8 = 1;
pub const LEAVES: u8 = 2;
pub const SPARED: u8 = 3;
pub const ANGER: u8 = 4;
pub const NOT_SPARED: u8 = 7;
pub const HERO_FELL: u8 = 8;
pub const JOINS: u8 = 9;

/// Unit bit: the hero; the statuses nobody talks in.
const HERO: u32 = 4;
const SPEECHLESS: [u16; 7] = [1, 2, 4, 8, 0x10, 0x200, 0x400];
const STATUS: u16 = 0xFFF;
const FULL_MOON: i32 = 8;
/// Races.
const ELEMENT: u8 = 7;
const MITAMA: u8 = 8;
const VILE: u8 = 0x12;
const TYRANT: u8 = 0x13;
const WILD: std::ops::RangeInclusive<u8> = 0x15..=0x17;
const CORPSE: u8 = 0x21;
/// Demons that never bargain.
const PROUD: [u16; 12] = [3, 4, 5, 8, 0xA, 0xD, 0x10, 0x18, 0x1D, 0x1E, 0x96, 0x99];
/// One that never joins when asked.
const NEVER_JOINS: u16 = 0x9A;
/// The easy demons of the first hours (the first list with one more).
const FIRST_DEMONS: [u16; 3] = [0x3D, 0x5C, 0x61];
const FIRST_DEMONS_TOO: [u16; 4] = [0x3D, 0x5B, 0x5C, 0x61];
/// Event flags: the first hours are over; prices are lower (and are not any more); others may butt in; a boss's words;
/// the pairs that have met.
const GROWN: i32 = 8;
const CHEAPER: i32 = 0x1A;
const NO_LONGER_CHEAPER: i32 = 0x16;
const BUTT_IN: i32 = 0xC04;
const BOSS_WORDS: i32 = 0xE80;
const PAIRS_MET: i32 = 0xB00;
/// Battle areas nobody talks in.
const SILENT_AREAS: std::ops::RangeInclusive<i32> = 0xF0..=0xF6;
/// Ticks of a yes or no.
const REPLY: u32 = 15;
/// The most of an item: counted ones, and those there is one of.
const COUNTED_ITEMS: i32 = 0x70;
const MOST_ITEMS: u8 = 99;

/// Why one talks: asked by the player, out of one's mind, an enemy after a failed escape, one that
/// begs for its life, one that wants what another got, or
/// one that talks before it strikes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Why {
    #[default]
    Asked,
    Panicking,
    FailedEscape,
    Begging,
    JoiningIn,
    StrikingUp,
}

/// What a demon asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Demand {
    #[default]
    None,
    Item,
    Macca,
    Question,
    Life,
}

/// What a step asks of the battle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// The unit at `place` says yes or no with its motion (and voice, unless it only moves).
    Motion {
        place: usize,
        yes: bool,
        voice: bool,
    },
    /// The unit at `place` steps forward to the one at `to`.
    Forward {
        place: usize,
        to: usize,
    },
    /// It steps back from the one at `to`, away from it.
    Back {
        place: usize,
        to: usize,
    },
    /// It is put unseen behind where one talks to the one at `to`; it comes forward from there, in sight.
    Behind {
        place: usize,
        to: usize,
    },
    StepUp {
        place: usize,
        to: usize,
    },
    /// One that faded out has its look back; it goes home.
    Restore(usize),
    Home(usize),
    /// A unit is shown or hidden.
    Seen(usize, bool),
    /// The name of a skill.
    Name(i32),
    /// The camera looks at both talkers over a helper's shoulder.
    Helper(usize),
    /// The camera shows both talkers (who stands before the demon), one alone, or turns to one that butts in.
    Both(usize),
    One(usize),
    Butt(usize),
    /// The word "talk" over a place.
    Word(usize),
    /// The unit at `place` is healed fully.
    Heal(usize),
    /// Life goes from the talker to the demon.
    Drain(i32),
    /// The talker's dying curse on the demon.
    Curse,
    /// The party's rows are shown, or put away; its macca.
    Party(bool),
    Macca(bool),
}

/// What is said: a message or selection of a file, and what its words stand for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    pub file: (usize, &'static str),
    pub number: i32,
    pub choice: bool,
    /// The place of the demon that speaks, and of the talker; an item and an amount.
    pub demon: usize,
    pub talker: usize,
    pub item: i32,
    pub macca: i32,
}

/// What a tick hears from the windows, and has them do.
#[derive(Clone, Debug, Default)]
pub struct Voice {
    /// The answer (0 for a message), once the line shown is over.
    pub said: Option<i32>,
    /// The window closes; then a line is shown.
    pub hush: bool,
    pub say: Option<Line>,
}

/// What the talk reads and changes around it.
#[derive(Debug)]
pub struct World<'a> {
    pub places: &'a [Place],
    pub enemies: i32,
    /// The battle is one that can't be left.
    pub boss: bool,
    pub area: i32,
    pub moon: i32,
    pub g: &'a mut GlobalWork,
    pub rng: &'a mut Rng,
    pub asks: &'a mut Vec<Ask>,
    /// Effects of the talk still run.
    pub busy: bool,
}

/// A step: its part of the talk and its number there.
type Step = (u8, u8);

/// What follows a step's call: it is called again, another comes, or the talk ends.
enum Then {
    Stay,
    Go(Step),
    End(u8),
}
use Then::{End, Go, Stay};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Running,
    /// A line is about to be shown; it is being shown.
    Speaking,
    Listening,
    Over,
}

/// A conversation.
#[derive(Clone, Debug, Default)]
pub struct Talk {
    pub talker: usize,
    pub demon: usize,
    why: Why,
    skill: i32,
    state: State,
    step: Step,
    phase: u32,
    next: Option<Step>,
    /// The two steps before.
    before: [Step; 2],
    line: Option<Line>,
    hush: bool,
    wait: u32,
    result: Option<u8>,
    answer: i32,
    /// Where to go once the talker stands there; after "well then"; after a right and a wrong answer.
    there: Step,
    then: Step,
    right: Step,
    wrong: Step,
    /// 0 none, 1 it goes well, 2 badly; and what it says to that.
    affinity: u8,
    affinity_words: i32,
    /// Words said on arrival, which may end the talk.
    entrance: Option<i32>,
    refusal: bool,
    param: i32,
    /// Offers met, times it was won over, demands lowered, and further demands after a refusal.
    offers: i32,
    won: i32,
    lowered: i32,
    refused: i32,
    demand: Demand,
    amount: i32,
    last_demand: Demand,
    item: i32,
    macca: i32,
    question: (usize, usize),
    pair: usize,
    butting: usize,
    /// The last ones said of a few sets of like words.
    pondering: i32,
    wavering: i32,
    well_then: i32,
    /// Who may help, with their skills, until they have.
    helpers: Option<Vec<(usize, Vec<i32>)>>,
    /// Who helps, and stands before the demon for the talker; with what; and where that leads.
    helper: usize,
    helps: bool,
    help_skill: i32,
    worked: Step,
    failed: Step,
    /// What the demon says to a helper it likes.
    liked: Option<i32>,
    /// Where to go once the talker is back.
    back: Step,
    /// What a demon that begs offers: itself, macca, an item, information.
    offer: i32,
    news: i32,
    /// The talk brought something.
    pub paid: bool,
}

/// The first of the skills that help in talks.
const HELP_FIRST: i32 = 0x199;

fn listed_help(skill: i32) -> bool {
    (TALK..TALK + SKILLS.len() as i32).contains(&skill) && skill_row(skill).kind == 7
}

/// Whether a unit is in a state to talk.
pub fn talks(u: &Unit) -> bool {
    !SPEECHLESS.contains(&(u.bad_status & STATUS))
}

fn talker_of(id: u16) -> &'static Talker {
    &TALKERS[usize::from(id).min(TALKERS.len() - 1)]
}

fn race(u: &Unit) -> u8 {
    crate::devil_ai_tables::ENEMY_FORMATS.get(usize::from(u.id)).map_or(0, |f| f.race)
}

/// The skill's row (the plain talk's for a number that has none).
fn skill_row(skill: i32) -> &'static TalkSkill {
    usize::try_from(skill - TALK).ok().and_then(|n| SKILLS.get(n)).unwrap_or(&SKILLS[0])
}

/// Whether `skill` is one to begin a talk with.
pub fn listed(skill: i32) -> bool {
    (TALK..TALK + SKILLS.len() as i32).contains(&skill) && skill_row(skill).kind < 7
}

/// Whether a talk with `skill` can be had: what it leads to is ported.
pub fn begins(skill: i32) -> bool {
    listed(skill) && skill != DUEL
}

/// Rounded to tens; at least 1.
fn tens(n: i32) -> i32 {
    match (n + 5) / 10 * 10 {
        0 => 1,
        n => n,
    }
}

/// One of `list` by its shares (percent), or none.
fn pick(shares: impl Iterator<Item = u32>, rng: &mut Rng) -> Option<usize> {
    let r = rng.below(100);
    let mut sum = 0;
    shares.into_iter().position(|s| {
        sum += s;
        r < sum
    })
}

/// Whether `a` and `b` are what `code` asks for.
fn suits(a: &Unit, b: &Unit, code: u32, well: bool, moon: i32, rng: &mut Rng) -> bool {
    let (la, lb) = (i32::from(a.level), i32::from(b.level));
    match code {
        0x8000_0000 => return moon == 0 && race(b) != TYRANT,
        0x8000_0001 => return la <= lb - 10 && rng.below(100) < 70,
        0x8000_0002 => return !well && talker_of(b.id).character & 2 != 0,
        _ => {}
    }
    const HERO_CHARACTER: u32 = 0x14;
    let hero = |u: &Unit| u.flag & HERO != 0;
    let character = if hero(a) { HERO_CHARACTER } else { talker_of(a.id).character };
    let traits = code & 0x3E;
    character & traits == traits
        && (code & 0x40 == 0 || la >= lb + 10)
        && (code & 0x80 == 0 || la <= lb - 10)
        && (code & 0x100 == 0 || (!hero(a) && !hero(b) && race(a) == race(b)))
        && (code & 0x200 == 0 || a.id == 0x8F)
        && (code & 0x400 == 0 || a.id == 0x14)
}

impl World<'_> {
    fn grown(&self) -> bool {
        self.g.flag(GROWN)
    }

    fn hero_level(&self) -> i32 {
        self.places[0].unit.level.into()
    }

    fn known(&self, id: u16) -> bool {
        party::find_demon(self.g, id.into()).is_some()
    }

    fn stock_full(&self) -> bool {
        let used = self.g.party.iter().skip(4).take(12).filter(|u| u.flag & 1 != 0).count();
        used as i32 >= self.g.max_stock
    }

    fn below(&mut self, n: u32) -> i32 {
        self.rng.below(n) as i32
    }

    fn item_full(&self, item: i32) -> bool {
        if item >= COUNTED_ITEMS {
            return self.g.item_owned(item);
        }
        usize::try_from(item).ok().and_then(|i| self.g.items.get(i)).is_some_and(|&n| n >= MOST_ITEMS)
    }

    /// The macca a demon of `level` asks for.
    fn asked_macca(&mut self, level: i32) -> i32 {
        let r = self.below(10) + 21;
        match (5 - ((r * level) as f32 * -0.8) as i32) / 10 * 10 {
            0 => 1,
            n => n,
        }
    }

    fn asked_macca_again(&mut self, level: i32) -> i32 {
        let a = self.asked_macca(level);
        tens((self.below(20) + 50) * a / 100)
    }

    fn given_macca(&mut self, id: u16) -> i32 {
        let carried = crate::devil_ai_tables::ENEMY_FORMATS[usize::from(id)].macca;
        tens((self.below(4) + 5) * i32::from(carried))
    }

    fn small_macca(&mut self, level: i32) -> i32 {
        let a = self.asked_macca(level);
        tens((self.below(30) + 40) * a / 100)
    }

    fn gift(&mut self, of: &[(u8, u8); 4]) -> i32 {
        pick(of.iter().map(|g| g.0.into()), self.rng).map_or(0, |i| of[i].1.into())
    }

    /// An item asked for by a demon of `level` (0: none).
    fn asked_item(&mut self, level: i32, again: bool) -> i32 {
        if !(1..=99).contains(&level) {
            return 0;
        }
        let row = (level - 1) as usize / 5;
        let of: &[(u8, u32)] = if again { &tables::ASKED_AGAIN[row] } else { &tables::ASKED[row] };
        of[pick(of.iter().map(|i| i.1), self.rng).unwrap_or(0)].0.into()
    }

    /// The kind of question: 0 plain, 1 to 3 of a belief.
    fn question_kind(&mut self, id: u16) -> usize {
        if talker_of(id).own_questions {
            return pick(tables::QUESTIONS.into_iter(), self.rng).unwrap_or(0);
        }
        let asked = self.g.talks.questions.map(i32::from);
        let plain = if asked[0] < (asked[1] + asked[2] + asked[3]) * 2 {
            self.below(2) != 0
        } else {
            self.below(100) > 79
        };
        if plain {
            0
        } else if self.below(100) < 30 {
            2
        } else {
            3
        }
    }

    fn count_question(&mut self, kind: usize) {
        let n = &mut self.g.talks.questions[kind];
        *n = n.saturating_add(1);
    }

    fn speak_for(&mut self, belief: u8) {
        if belief != 0 {
            let n = &mut self.g.talks.beliefs[usize::from(belief)];
            *n = (*n + 1).min(0x80);
        }
    }
}

impl Talk {
    pub fn new(why: Why, talker: usize, demon: usize, skill: i32) -> Self {
        let step = match why {
            Why::Asked | Why::Panicking => (1, 7),
            Why::FailedEscape => (16, 1),
            Why::Begging => (15, 1),
            Why::JoiningIn => (14, 1),
            Why::StrikingUp => (13, 1),
        };
        let skill =
            if matches!(why, Why::FailedEscape | Why::Begging | Why::StrikingUp) { TALK } else { skill };
        Self { why, talker, demon, skill, step, ..Self::default() }
    }

    /// What the talker wants: 0 the demon itself, 1 macca, 2 macca or an item, 3 a stone, 4 a trade, 5 a duel,
    /// 6 information.
    fn wants(&self) -> u8 {
        [0, 2, 3, 4, 1, 5, 6, 0][usize::from(skill_row(self.skill).kind.min(7))]
    }

    /// One tick. How the talk ended, once it has.
    pub fn tick(&mut self, w: &mut World, voice: &mut Voice) -> Option<u8> {
        if self.helpers.is_none() {
            self.gather(w);
        }
        match self.state {
            State::Speaking => {
                voice.say = self.line;
                self.state = State::Listening;
                return None;
            }
            State::Listening => {
                if let Some(a) = voice.said {
                    if self.line.take().is_some_and(|l| l.choice) {
                        self.answer = a;
                    }
                    self.state = State::Running;
                }
                return None;
            }
            State::Over => {
                voice.hush = true;
                return self.result;
            }
            State::Running => {}
        }
        if w.busy || self.pending() {
            return None;
        }
        loop {
            if self.next.is_none() {
                let then = self.run(w);
                if std::mem::take(&mut self.hush) {
                    voice.hush = true;
                }
                self.phase += 1;
                match then {
                    Stay => {}
                    Go(s) => self.next = Some(s),
                    End(r) => self.result = Some(r),
                }
                let shown = |a: &Ask| matches!(a, Ask::Both(_) | Ask::One(_) | Ask::Party(_) | Ask::Macca(_));
                if !w.asks.iter().all(shown) || self.pending() {
                    return None;
                }
            }
            let next = self.next.take()?;
            self.before = [self.step, self.before[0]];
            (self.step, self.phase) = (next, 0);
            log::debug!("talk: step {next:?}");
        }
    }

    /// Whether the talk waits for ticks, a line or its end.
    fn pending(&mut self) -> bool {
        if self.wait > 0 {
            self.wait -= 1;
            return true;
        }
        if self.line.is_some() {
            self.state = State::Speaking;
            return true;
        }
        if self.result.is_some() {
            self.state = State::Over;
            return true;
        }
        false
    }

    fn put(&mut self, file: (usize, &'static str), number: i32, choice: bool) {
        let (demon, talker, item, macca) = (self.demon, self.talker, self.item, self.macca);
        self.line = Some(Line { file, number, choice, demon, talker, item, macca });
    }

    fn file(w: &World, place: usize, kind: usize) -> (usize, &'static str) {
        let voice = usize::from(talker_of(w.places[place].unit.id).voice);
        tables::VOICES.get(voice).unwrap_or(&tables::VOICES[7])[kind]
    }

    fn say(&mut self, w: &World, n: i32) {
        self.put(Self::file(w, self.demon, 0), n, false);
    }

    fn choose(&mut self, w: &World, n: i32) {
        self.put(Self::file(w, self.demon, 0), n, true);
    }

    fn say_affinity(&mut self, w: &World, n: i32) {
        self.put(Self::file(w, self.demon, 1), n, false);
    }

    fn quiz(&mut self, w: &World, n: i32, choice: bool) {
        self.put(Self::file(w, self.demon, 2), n, choice);
    }

    fn tell(&mut self, n: i32) {
        self.put(tables::HELP, n, false);
    }

    fn end_with(&mut self, w: &World, n: i32, r: u8) -> Then {
        self.say(w, n);
        End(r)
    }

    fn go_saying(&mut self, w: &World, n: i32, next: Step) -> Then {
        self.say(w, n);
        Go(next)
    }

    /// The demon says yes or no.
    fn reply(&mut self, w: &mut World, yes: bool) -> Then {
        self.hush = true;
        w.asks.push(Ask::Motion { place: self.demon, yes, voice: true });
        self.wait = REPLY;
        Stay
    }

    /// Words of a set of four from `first` on, but not the `last` ones again.
    fn vary(w: &mut World, first: i32, last: i32) -> i32 {
        loop {
            let n = first + w.below(4);
            if n != last {
                return n;
            }
        }
    }

    /// Who of the party may help, and with what.
    fn gather(&mut self, w: &World) {
        let able = |i: &usize| {
            let p = &w.places[*i];
            *i != self.talker && p.flag & 1 != 0 && p.alive() && talks(&p.unit)
        };
        let known = |i: usize| {
            let own = w.places[i].unit.skills.iter().copied();
            own.filter(|&s| HELP_FIRST <= s && listed_help(s)).take(HELP_MOST).collect()
        };
        let mut l: Vec<(usize, Vec<i32>)> = (0..4)
            .filter(|&i| i != self.talker && w.places[i].flag & 1 != 0)
            .map(|i| (i, if able(&i) { known(i) } else { Vec::new() }))
            .collect();
        // The quickest first, in the order the original's sort leaves equals in.
        let agility = |n: usize| party::stat(&w.places[n].unit, 4);
        for a in 0..l.len() {
            for b in a + 1..l.len() {
                if agility(l[a].0) < agility(l[b].0) {
                    l.swap(a, b);
                }
            }
        }
        self.helpers = Some(l);
    }

    /// The first party member with a skill for this steps in (each once in a talk): it works out or it does not.
    fn call_helper(&mut self, w: &mut World, with: &[i32], worked: Step, failed: Step) -> Option<Then> {
        let kin = race(&w.places[self.demon].unit);
        let l = self.helpers.as_mut()?;
        for (i, own) in l.iter_mut() {
            let same = race(&w.places[*i].unit) == kin;
            let fits = |s: &&i32| with.contains(s) && (**s != KINSHIP || same);
            let of: Vec<i32> = own.iter().filter(fits).copied().collect();
            if of.is_empty() {
                continue;
            }
            (self.helper, self.help_skill) = (*i, of[w.rng.below(of.len() as u32) as usize]);
            own.clear();
            (self.worked, self.failed) = (worked, failed);
            log::debug!("talk: place {} helps with skill {:#x}", self.helper, self.help_skill);
            return Some(Go((6, 52)));
        }
        None
    }

    /// The talker comes back to the front, if a helper stands there; then `next`.
    fn talker_back(&mut self, next: Step) -> Then {
        self.back = next;
        Go((6, 74))
    }

    /// A refusal or failure ends the talk; with the dying curse first.
    fn finish(&mut self, w: &World, r: u8) -> Then {
        if self.skill != CURSING || w.places[self.talker].unit.hp == 0 {
            return End(r);
        }
        self.param = r.into();
        Go((10, 33))
    }

    /// Whether the demon is one of `list` in the first hours, and asked to join.
    fn first(&self, w: &World, list: &[u16]) -> bool {
        list.contains(&w.places[self.demon].unit.id) && !w.grown() && self.wants() == 0
    }

    /// How likely (percent) the talker's wits beat the demon's.
    fn wits(&self, w: &World) -> (i32, i32) {
        (party::stat(&w.places[self.talker].unit, 1), party::stat(&w.places[self.demon].unit, 1))
    }

    fn heard_out(&mut self, w: &mut World, item: bool) -> Then {
        if item {
            w.g.add_item(self.item, 1);
        } else {
            w.g.add_macca(self.macca);
        }
        Stay
    }

    #[allow(clippy::too_many_lines)]
    fn run(&mut self, w: &mut World) -> Then {
        let e = w.places[self.demon].unit.clone();
        let p = w.places[self.talker].unit.clone();
        let (le, lp) = (i32::from(e.level), i32::from(p.level));
        let kin = race(&e);
        let proud = PROUD.contains(&e.id);
        let full = w.moon == FULL_MOON;
        let wants = self.wants();
        let hero = |u: &Unit| u.flag & HERO != 0;
        let phase = self.phase;
        let arrive = |t: &mut Self, s: Step| {
            t.there = s;
            Go((1, 31))
        };
        match self.step {
            // ---- May they talk at all.
            (1, 7) if !talks(&e) => arrive(self, (1, 9)),
            (1, 7) => Go((1, 3)),
            (1, 9) => {
                let n = match e.bad_status & STATUS {
                    1 => 0xA,
                    2 => 0xE,
                    4 => 0xB,
                    8 => 0xD,
                    0x10 => 0xC,
                    0x200 => 9,
                    _ => 8,
                };
                self.end_with(w, n, NOTHING)
            }
            (1, 3) if self.why == Why::Panicking && !talks(&p) => arrive(self, (1, 4)),
            (1, 3) => {
                let loud = LOUD_ENTRANCES.iter().find(|l| (l.0, l.1) == (self.skill, p.id));
                self.entrance = loud.map(|l| l.2);
                Go((1, 10))
            }
            (1, 4) if phase == 0 => {
                self.wait = 30;
                Stay
            }
            (1, 4) => self.end_with(w, if full && !proud { 0x98 } else { 0x111 }, NOTHING),
            (1, 10) if e.id >= 0x100 || w.boss || SILENT_AREAS.contains(&w.area) => arrive(self, (1, 11)),
            (1, 10) => Go((1, 26)),
            (1, 11) if phase == 0 => {
                self.wait = 30;
                Stay
            }
            (1, 11) => {
                let id = i32::from(e.id);
                let boss = if SILENT_AREAS.contains(&w.area) {
                    Some(if w.area == 0xF3 && !w.g.flag(BOSS_WORDS) { 0x79 } else { 0x80 })
                } else if (0x170..0x18F).contains(&id) {
                    Some(8)
                } else {
                    (id >= 0x100).then_some(id - 0x100)
                };
                match boss {
                    Some(n) => self.put(tables::BOSSES, n, false),
                    None => self.say(w, 0x12A),
                }
                End(NOTHING)
            }
            (1, 26) => {
                let pair = tables::PAIRS.iter().position(|(_, h)| (h.talker, h.demon) == (p.id, e.id));
                match pair.filter(|_| !full) {
                    Some(n) => {
                        (self.pair, self.entrance) = (n, None);
                        arrive(self, (5, 1))
                    }
                    None => Go((1, 18)),
                }
            }
            (1, 18) if proud || (kin != CORPSE && full) => arrive(self, (2, 1)),
            (1, 18) => Go((1, 33)),
            (1, 33) => {
                let great = wants == 0 && self.great(&e);
                if p.id != e.id && (great || (talker_of(e.id).dark && self.skill != DARK_TALK)) {
                    arrive(self, (1, 32))
                } else {
                    Go((1, 12))
                }
            }
            (1, 32) => {
                self.wait = 15;
                if let Some(n) = PROUD.iter().position(|&id| id == e.id && id == p.id) {
                    return self.end_with(w, 0x74 + n as i32, LEAVES);
                }
                let n = match (proud, wants == 0 && self.great(&e)) {
                    (true, _) => 0x80,
                    (_, true) => 0x127,
                    _ => 0x20,
                };
                self.end_with(w, n, NOTHING)
            }
            (1, 12) => {
                let debts = w.g.talks.loans[usize::from(kin) & 0x3F];
                if debts > 2 && w.g.macca > 499 {
                    let chance = match debts {
                        3..=5 => 30,
                        6..=10 => 50,
                        _ => 70,
                    };
                    if w.below(100) < chance {
                        return arrive(self, (1, 15));
                    }
                }
                Go((1, 39))
            }
            (1, 15) if phase == 0 => self.reply(w, false),
            (1, 15) => self.go_saying(w, 7, (1, 16)),
            (1, 16) => {
                self.macca = w.g.macca / 3;
                w.g.talks.loans[usize::from(kin) & 0x3F] = 0;
                self.tell(4);
                w.g.add_macca(-self.macca);
                End(NOTHING)
            }
            (1, 39) if kin == CORPSE && wants == 0 => {
                self.param = if w.below(2) == 0 { 0x2C } else { 0x2B };
                self.refusal = true;
                Go((1, 31))
            }
            (1, 39) => {
                if !hero(&p) && !hero(&e) && p.id == e.id {
                    self.entrance = None;
                    return arrive(self, (4, 1));
                }
                if w.known(e.id) && wants == 0 {
                    self.entrance = None;
                    return arrive(self, (3, 1));
                }
                Go(if w.enemies != 1 && w.g.flag(BUTT_IN) { (1, 24) } else { (1, 27) })
            }
            (1, 24) => {
                for i in 4..14 {
                    let q = &w.places[i];
                    if i == self.demon || q.flag & 3 != 3 || !q.alive() || !talks(&q.unit) {
                        continue;
                    }
                    if !talker_of(q.unit.id).keeps_out && w.below(100) < 50 / (w.enemies - 1).max(1) {
                        self.butting = i;
                        return Go((1, 25));
                    }
                }
                Go((1, 27))
            }
            (1, 25) if phase == 0 => {
                w.asks.extend([Ask::Word(self.butting), Ask::Butt(self.butting)]);
                Stay
            }
            (1, 25) => {
                w.asks.push(Ask::Motion { place: self.butting, yes: false, voice: true });
                self.hush = true;
                self.put(Self::file(w, self.butting, 0), 0x11, false);
                if let Some(l) = &mut self.line {
                    l.demon = self.butting;
                }
                End(ANGER)
            }
            (1, 27) => arrive(self, (1, 30)),
            (1, 30) if phase == 0 => {
                self.wait = 15;
                Stay
            }
            (1, 30) => {
                let n = if wants == 0 && w.enemies == 1 { 0xF } else { 0x13 + i32::from(wants) };
                self.go_saying(w, n, (1, 35))
            }
            (1, 31) => match phase {
                0 => {
                    let (p, d) = (self.talker, self.demon);
                    match self.why {
                        Why::Asked | Why::Panicking => w.asks.push(Ask::Forward { place: p, to: d }),
                        Why::Begging | Why::JoiningIn | Why::StrikingUp => {
                            w.asks.push(Ask::Forward { place: d, to: p })
                        }
                        Why::FailedEscape => return Stay,
                    }
                    w.asks.push(Ask::Both(p));
                    Stay
                }
                1 => Stay,
                2 => {
                    if let Some(n) = self.entrance.take() {
                        self.say(w, n);
                    }
                    if self.refusal {
                        return self.end_with(w, self.param, NOTHING);
                    }
                    Stay
                }
                _ => Go(self.there),
            },
            (1, 35) if wants == 0 && skill_row(self.skill).kind == 0 => {
                if w.hero_level() < le {
                    return self.end_with(w, 0x36, NOTHING);
                }
                match kin {
                    ELEMENT => self.end_with(w, 0x65, NOTHING),
                    MITAMA => self.end_with(w, 0x66, NOTHING),
                    CORPSE => self.end_with(w, 0x37, NOTHING),
                    _ => Go((6, 1)),
                }
            }
            (1, 35) => Go((6, 1)),

            // ---- The full moon.
            (2, 1) => {
                let mad = matches!(kin, TYRANT | VILE | ELEMENT | MITAMA)
                    || matches!(e.id, NEVER_JOINS | 0x24..=0x27 | 0x6E | 0x90);
                Go(if proud {
                    (1, 32)
                } else if mad || w.below(100) < 50 {
                    (2, 2)
                } else {
                    (2, 4)
                })
            }
            (2, 2) if phase == 0 => {
                if matches!(e.id, 0x24..=0x27 | 0x6E | 0x90 | NEVER_JOINS) {
                    return Stay;
                }
                self.reply(w, false)
            }
            (2, 2) => {
                let n = 0x1A + w.below(2);
                self.end_with(w, n, NOTHING)
            }
            (2, 4) => {
                self.question = (w.question_kind(e.id), 0);
                w.count_question(self.question.0);
                Go((2, 5))
            }
            (2, 5) if phase == 0 => {
                if self.question.0 == 0 {
                    self.question.1 = w.below(2) as usize;
                }
                self.quiz(w, self.moon_question(), false);
                Stay
            }
            (2, 5) => {
                self.quiz(w, self.moon_question() + 1, true);
                Go((2, 6))
            }
            (2, 6) => {
                let (mine, its) = self.wits(w);
                let mut chance = if mine < its { 30 } else { 70 };
                if self.question.0 == 0 && self.answer != 0 {
                    chance = 100 - chance;
                }
                let r = w.below(100);
                if let Some(row) = [None, Some(1), Some(2), Some(0)][self.question.0] {
                    self.answered(w, &e, row);
                }
                Go(if r < chance { (2, 7) } else { (2, 13) })
            }
            (2, 7) if phase == 0 => self.reply(w, true),
            (2, 7) => {
                let n = if self.question.0 == 0 {
                    [0xD, 0x13][self.question.1] + if self.answer != 0 { 2 } else { 0 }
                } else {
                    9
                };
                self.quiz(w, n, false);
                Go((2, 10))
            }
            (2, 10) => {
                let mut stays = if WILD.contains(&kin) { 0 } else { 70 };
                if w.known(e.id) || w.stock_full() || w.hero_level() < le {
                    stays = 100;
                }
                if !matches!(kin, TYRANT | VILE) && w.below(100) >= stays {
                    return self.go_saying(w, 0x2A, (2, 12));
                }
                self.go_saying(w, 0x29, (2, 11))
            }
            (2, 11) => {
                self.macca = w.small_macca(le);
                self.tell(3);
                w.g.add_macca(self.macca);
                Go((10, 28))
            }
            (2, 12) => {
                self.tell(9);
                Go((9, 7))
            }
            (2, 13) if phase == 0 => self.reply(w, false),
            (2, 13) => {
                let n = if self.question.0 == 0 {
                    [0xE, 0x14][self.question.1] + if self.answer != 0 { 2 } else { 0 }
                } else {
                    10
                };
                self.quiz(w, n, false);
                Go((2, 14))
            }
            (2, 14) => {
                w.asks.push(Ask::One(self.demon));
                if w.below(2) == 0 {
                    self.go_saying(w, 0x2F, (2, 16))
                } else {
                    self.go_saying(w, 0x2E, (10, 23))
                }
            }
            (2, 16) => self.finish(w, ANGER),

            // ---- One like it is in the party already.
            (3, 1) => self.go_saying(w, 0x30, (3, 2)),
            (3, 2) | (4, 13) => {
                self.tell(1);
                End(LEAVES)
            }

            // ---- Two of a kind.
            (4, 1) => {
                self.wait = 15;
                let own = match e.id {
                    0x59 => 0x8C,
                    0x38 => 0x8D,
                    id @ 0x68..=0x71 => 0x81 + i32::from(id) - 0x68,
                    NEVER_JOINS => 0x8B,
                    _ => return self.go_saying(w, 0x31, (4, 2)),
                };
                self.end_with(w, own, LEAVES)
            }
            (4, 2) => Go(if w.below(2) == 0 { (4, 4) } else { (4, 12) }),
            (4, 4) => Go((4, 5 + w.below(3) as u8)),
            (4, 5) => {
                self.macca = w.small_macca(le);
                self.go_saying(w, 0x33, (4, 8))
            }
            (4, 6) => {
                self.item = w.gift(&talker_of(e.id).gifts);
                if self.item == 0 {
                    self.item = 0x12;
                }
                if w.item_full(self.item) {
                    return Go((4, 5));
                }
                self.go_saying(w, 0x34, (4, 9))
            }
            (4, 7) => self.go_saying(w, 0x35, (4, 10)),
            (4, 8) | (4, 9) => {
                self.heard_out(w, self.step.1 == 9);
                Go((4, 11))
            }
            (4, 10) => {
                self.hush = true;
                w.asks.push(Ask::Heal(self.talker));
                Go((4, 11))
            }
            (4, 11) => {
                match self.before[0].1 {
                    8 => self.tell(3),
                    9 => self.tell(5),
                    _ => {
                        self.put(tables::HELP_LATER, 7, false);
                        self.wait = 60;
                    }
                }
                Go((4, 12))
            }
            (4, 12) => self.go_saying(w, 0x32, (4, 13)),

            // ---- A pair with a history.
            (5, 1) => {
                let flag = PAIRS_MET + tables::PAIRS[self.pair].0;
                if w.known(e.id) || w.g.flag(flag) {
                    return Go((1, 33));
                }
                w.g.set_flag(flag);
                Go((5, 3))
            }
            (5, 3) => {
                let h = &tables::PAIRS[self.pair].1;
                if phase >= h.messages.1 {
                    return Go((5, 4));
                }
                self.put(tables::HISTORIES, h.messages.0 + phase as i32, false);
                for &(_, whose, yes) in h.motions.iter().filter(|m| m.0 == phase + 1) {
                    let place = if whose == 1 { self.talker } else { self.demon };
                    w.asks.push(Ask::Motion { place, yes: yes == 1, voice: false });
                }
                Stay
            }
            (5, 4) => {
                let h = &tables::PAIRS[self.pair].1;
                if h.anger {
                    return End(ANGER);
                }
                for &(item, n) in h.items.iter().take_while(|i| i.0 != 0) {
                    w.g.add_item(item.into(), n.into());
                }
                Go((5, 9))
            }
            (5, 9) => match tables::PAIRS[self.pair].1.items.get(phase as usize) {
                Some(&(item, _)) if item != 0 => {
                    self.item = item.into();
                    self.tell(8);
                    Stay
                }
                _ => End(LEAVES),
            },

            // ---- How the demon takes to the talker.
            (6, 1) => {
                if wants == 0 && w.stock_full() {
                    return Go((9, 6));
                }
                self.affinity = 0;
                let row = skill_row(self.skill);
                for (kind, list) in [(1, &row.well), (2, &row.badly)] {
                    for &(from, to, words) in list.iter().filter(|l| (l.0, l.1) != (0, 0)) {
                        let mine = suits(&p, &e, from, kind == 1, w.moon, w.rng);
                        let its = suits(&e, &p, to, kind == 1, w.moon, w.rng);
                        if mine && its {
                            (self.affinity, self.affinity_words) = (kind, words);
                            break;
                        }
                    }
                    if self.affinity != 0 {
                        break;
                    }
                }
                Go([(6, 2), (6, 3), (6, 6)][usize::from(self.affinity)])
            }
            (6, 2) => {
                if party::has_skill(&p, TEASED) && w.below(10) < 4 {
                    return self.go_saying(w, 0x126, (6, 4));
                }
                self.pondering = Self::vary(w, 0x1C, self.pondering);
                self.go_saying(w, self.pondering, (6, 9))
            }
            (6, 3 | 6) if phase == 0 => self.reply(w, self.step.1 == 3),
            (6, 3 | 6) => {
                self.say_affinity(w, self.affinity_words);
                Go((6, self.step.1 + 1))
            }
            (6, 4) => {
                if w.below(100) < 65 {
                    return Go((9, 1));
                }
                self.say_affinity(w, 0x26);
                Go((6, 9))
            }
            (6, 7) => {
                if w.below(100) < 70 {
                    return Go((10, 1));
                }
                self.say_affinity(w, 0x27);
                Go((6, 9))
            }

            // ---- The bargaining.
            (6, 9) => {
                let row = tables::DEMANDS[usize::from(talker_of(e.id).demands)];
                let kinds = [Demand::Item, Demand::Macca, Demand::Question, Demand::Life];
                let last = self.last_demand;
                self.demand = loop {
                    let d = kinds[pick(row.into_iter(), w.rng).unwrap_or(0).min(3)];
                    if !matches!(last, Demand::Question | Demand::Life) || d != last {
                        break d;
                    }
                };
                if wants == 4 {
                    self.demand = Demand::Item;
                }
                (self.last_demand, self.amount) = (self.demand, 0);
                match self.demand {
                    Demand::Question => Go((6, 21)),
                    Demand::Life => self.go_saying(w, 0x41, (6, 70)),
                    _ => Go((6, 17)),
                }
            }
            (6, 17) => {
                if self.demand == Demand::Macca {
                    let mut m = w.asked_macca(le);
                    match self.affinity {
                        1 => m = m * 50 / 100,
                        2 => m *= 2,
                        _ => {}
                    }
                    if !w.grown() {
                        m = tens(m * 50 / 100);
                    }
                    if w.g.flag(CHEAPER) && !w.g.flag(NO_LONGER_CHEAPER) {
                        m = tens(m * 8 / 10);
                    }
                    (self.amount, self.macca) = (m, m);
                    w.asks.push(Ask::Macca(true));
                    self.go_saying(w, 0x3F, (6, 70))
                } else {
                    let item = w.asked_item(le, false);
                    self.amount = if item == 0 { 8 } else { item };
                    self.item = self.amount;
                    self.go_saying(w, 0x40, (6, 70))
                }
            }
            (6, 70) if phase == 0 => {
                let n = match self.demand {
                    Demand::Item => 0x3A,
                    Demand::Life => 0x3B,
                    _ => 0x39,
                };
                self.choose(w, n);
                Stay
            }
            (6, 70) if self.answer != 0 => {
                w.asks.push(Ask::Macca(false));
                Go((6, 48))
            }
            (6, 42) if phase == 0 => {
                self.choose(w, 0x48);
                Stay
            }
            (6, 42) if self.answer != 0 => {
                w.asks.push(Ask::Macca(false));
                self.then = (6, 39);
                Go((6, 65))
            }
            (6, 42 | 70) => Go(if self.demand == Demand::Life { (11, 2) } else { (6, 22) }),
            (6, 48) if self.lowered >= 3 => Go((10, 1)),
            (6, 48) => {
                self.then = (6, 9);
                if self.demand == Demand::Macca
                    && let Some(t) = self.call_helper(w, &HAGGLE, (6, 58), (6, 63))
                {
                    return t;
                }
                Go((6, 65))
            }
            (6, 22) => {
                let paid = if self.demand == Demand::Item {
                    let has = usize::try_from(self.amount)
                        .ok()
                        .and_then(|i| w.g.items.get(i))
                        .is_some_and(|&n| n > 0);
                    if has {
                        w.g.add_item(self.amount, -1);
                    }
                    has
                } else {
                    let has = w.g.macca >= self.amount;
                    w.asks.push(Ask::Macca(false));
                    if has {
                        w.g.add_macca(-self.amount);
                    }
                    has
                };
                Go(if paid { (6, 24) } else { (6, 23) })
            }
            (6, 23) if phase == 0 => self.reply(w, false),
            (6, 23) => {
                self.then = (6, 9);
                self.go_saying(w, if self.demand == Demand::Item { 0x51 } else { 0x50 }, (6, 65))
            }
            (6, 24) => self.weigh(w, le, lp, kin, wants),
            (6, 25) => {
                self.wavering = Self::vary(w, 0x25, self.wavering);
                self.go_saying(w, self.wavering, (6, 28))
            }
            (6, 28) => {
                if let Some(t) = self.call_helper(w, &PERSUADE, (6, 29), (6, 33)) {
                    return t;
                }
                let grown = w.grown();
                if self.offers < 2 && grown {
                    return Go((6, 36));
                }
                if self.offers == 3 && grown && le <= lp - 17 {
                    return Go((9, 1));
                }
                let chance = self.offers > 2 || !grown || le < lp - 10;
                Go(if chance && w.below(10) < 2 { (9, 1) } else { (6, 36) })
            }
            (6, 36) if self.first(w, &FIRST_DEMONS_TOO) && self.offers > 2 => Go((9, 1)),
            (6, 37)
                if (self.first(w, &FIRST_DEMONS_TOO) && self.offers >= 3)
                    || (self.offers == 3 && w.grown() && le <= lp - 17) =>
            {
                Go((9, 1))
            }
            (6, 36..=38) => {
                let n = 0x5C + self.offers.clamp(1, 4);
                self.say(w, n);
                self.talker_back((6, 39))
            }
            (6, 39) => {
                let row = tables::FURTHER[usize::from(talker_of(e.id).further)];
                self.demand = if e.id == 0x5C && !w.grown() && wants == 0 {
                    w.below(1);
                    Demand::Life
                } else {
                    let kinds = [Demand::Macca, Demand::Item, Demand::Life];
                    kinds[pick(row.into_iter(), w.rng).unwrap_or(0)]
                };
                if wants == 4 {
                    self.demand = Demand::Item;
                }
                if self.last_demand != Demand::Life && self.demand == Demand::Life {
                    self.demand = if w.below(2) == 0 { Demand::Macca } else { Demand::Item };
                }
                self.last_demand = self.demand;
                let n = match self.demand {
                    Demand::Item => {
                        let item = w.asked_item(le, true);
                        self.amount = if item == 0 { 0x10 } else { item };
                        self.item = self.amount;
                        0x4B
                    }
                    Demand::Macca => {
                        self.amount = w.asked_macca_again(le);
                        self.macca = self.amount;
                        w.asks.push(Ask::Macca(true));
                        0x4A
                    }
                    _ => 0x4C,
                };
                self.go_saying(w, n, (6, 42))
            }
            (6, 43) if phase == 0 => {
                self.say(w, 0x4E);
                Stay
            }
            (6, 43) => {
                if w.enemies == 1 && self.offers > 3 && w.below(10) < 6 {
                    return self.go_saying(w, 0x61, (9, 1));
                }
                self.go_saying(w, 0x62, (6, 44))
            }
            (6, 44) => self.call_helper(w, &DETAIN, (6, 46), (6, 47)).unwrap_or(Go((10, 23))),
            (6, 65) => {
                if self.won != 0 {
                    return Go((10, 1));
                }
                let mut chance = match self.affinity {
                    1 if kin == TYRANT => 40,
                    1 => 30,
                    2 => 70,
                    _ => 50,
                };
                if kin != TYRANT {
                    let (mine, its) = self.wits(w);
                    if its + 5 < mine {
                        chance -= 5;
                    } else if mine < its - 5 {
                        chance += 5;
                    }
                }
                if self.offers < 4 {
                    Go(if w.below(100) < chance { (10, 1) } else { (6, 66) })
                } else if w.below(10) < 3 {
                    Go((6, 66))
                } else {
                    self.go_saying(w, 0x129, (9, 1))
                }
            }
            (6, 66) => {
                self.refused += 1;
                if self.refused >= 4 {
                    return Go((10, 1));
                }
                self.well_then = Self::vary(w, 0x21, self.well_then);
                self.go_saying(w, self.well_then, self.then)
            }
            (6, 21) => {
                (self.demand, self.last_demand) = (Demand::Question, Demand::Question);
                (self.right, self.wrong) = ((6, 24), (6, 65));
                self.go_saying(w, if self.won == 0 { 0x3E } else { 0x38 }, (7, 3))
            }

            // ---- A party member helps.
            (6, 52) => {
                self.hush = true;
                self.liked = None;
                Go((6, 53))
            }
            (6, 53) => {
                let (talker, helper, demon) = (self.talker, self.helper, self.demon);
                match phase {
                    0 => {
                        w.asks.push(Ask::Helper(helper));
                        let n = HELP_TOLD.iter().find(|t| t.0 == self.help_skill).map_or(0, |t| t.1);
                        self.tell(n);
                    }
                    1 => {
                        self.hush = true;
                        w.asks.extend([
                            Ask::Both(talker),
                            Ask::Back { place: talker, to: demon },
                            Ask::Seen(helper, false),
                            Ask::Behind { place: helper, to: demon },
                        ]);
                        self.wait = 10;
                    }
                    2 => {
                        w.asks.extend([
                            Ask::Seen(talker, false),
                            Ask::Restore(talker),
                            Ask::StepUp { place: helper, to: demon },
                            Ask::Seen(helper, true),
                            Ask::Both(helper),
                        ]);
                        self.helps = true;
                        self.wait = 5;
                    }
                    3 => {
                        w.asks.push(Ask::Name(self.help_skill));
                        self.wait = 60;
                    }
                    _ => return Go((6, 54)),
                }
                Stay
            }
            (6, 54) => {
                let own = [(SOOTHING, 0x14, 2, 0x58), (SETTLING, 0xF, 6, 0x59)];
                let id = w.places[self.helper].unit.id;
                if let Some(o) = own.iter().find(|o| (o.0, o.1) == (self.help_skill, id)) {
                    self.put(tables::VOICES[o.2][0], o.3, false);
                }
                Go((6, 56))
            }
            (6, 56) => {
                let h = w.places[self.helper].unit.clone();
                if HELP_AFFINITY.contains(&self.help_skill) {
                    for &(from, to, words) in
                        skill_row(self.help_skill).well.iter().filter(|l| (l.0, l.1) != (0, 0))
                    {
                        let mine = suits(&h, &e, from, true, w.moon, w.rng);
                        let its = suits(&e, &h, to, true, w.moon, w.rng);
                        if mine && its {
                            self.liked = Some(words);
                            break;
                        }
                    }
                }
                Go((6, 57))
            }
            (6, 57) => {
                let mut chance = if self.help_skill == SOOTHING { 85 } else { 70 };
                let (mine, its) = self.wits(w);
                if its + 5 < mine {
                    chance += 10;
                } else if mine < its - 5 {
                    chance -= 10;
                }
                if self.help_skill == CHARMING && UNCHARMED.contains(&e.id) {
                    chance = 0;
                }
                Go(if w.below(100) < chance { self.worked } else { self.failed })
            }
            // It wavers no more...
            (6, 29) => match self.liked {
                Some(n) => {
                    self.say_affinity(w, n);
                    Go((6, 31))
                }
                None => Go((6, 32)),
            },
            (6, 31) if w.below(10) == 0 => {
                self.say(w, 0x114);
                self.talker_back((6, 39))
            }
            (6, 31) => Go((9, 1)),
            (6, 32) if w.below(10) < 2 => Go((6, 34)),
            (6, 32) => {
                if let Some(t) = PERSUADED.iter().find(|t| t.0 == self.help_skill) {
                    self.say(w, t.1);
                }
                Go((9, 1))
            }
            // ...or is not persuaded.
            (6, 33) if self.help_skill == CHARMING && UNCHARMED.contains(&e.id) => {
                self.go_saying(w, 0x8E, (6, 38))
            }
            (6, 33) => {
                w.below(10);
                Go((6, 34))
            }
            (6, 34) => self.go_saying(w, 0x47, (6, 38)),
            // It is held back from making off, or not.
            (6, 46) => {
                (self.offers, self.won) = (0, 0);
                self.say(w, 0x4F);
                self.talker_back((6, 9))
            }
            (6, 47) => {
                self.put(tables::HELP_LATER, 9, false);
                self.wait = 60;
                Go((10, 29))
            }
            // It takes half, or no less.
            (6, 58) => {
                self.lowered += 1;
                self.amount = self.amount * 50 / 100;
                self.macca = self.amount;
                self.say(w, 0x59 + self.lowered);
                self.talker_back((6, 60))
            }
            (6, 60) => {
                w.asks.push(Ask::Macca(true));
                self.go_saying(w, 0x54 + self.lowered, (6, 70))
            }
            (6, 63) if phase == 0 => self.reply(w, false),
            (6, 63) => {
                self.say(w, 0x53);
                self.talker_back((6, 64))
            }
            (6, 64) => {
                w.asks.push(Ask::Macca(true));
                self.go_saying(w, 0x54, (6, 70))
            }
            (6, 74) if !self.helps => Go(self.back),
            (6, 74) => {
                let (talker, helper, demon) = (self.talker, self.helper, self.demon);
                match phase {
                    0 => w.asks.extend([
                        Ask::Back { place: helper, to: demon },
                        Ask::Seen(talker, false),
                        Ask::Behind { place: talker, to: demon },
                        Ask::Both(talker),
                    ]),
                    1 => w.asks.extend([
                        Ask::Seen(helper, false),
                        Ask::Restore(helper),
                        Ask::Home(helper),
                        Ask::Seen(talker, true),
                        Ask::StepUp { place: talker, to: demon },
                    ]),
                    _ => {
                        self.helps = false;
                        return Go(self.back);
                    }
                }
                self.wait = 10;
                Stay
            }

            // ---- One that struck first talks instead: a question, or an item it wants; then it gives something.
            (13, 1) => arrive(self, (13, 2)),
            (13, 2) => {
                let asks = w.below(2) == 0 && !WILD.contains(&kin);
                Go(if asks { (13, 3) } else { (13, 4) })
            }
            (13, 3) => {
                (self.right, self.wrong) = ((12, 27), (13, 11));
                self.go_saying(w, 0xFE, (7, 3))
            }
            (13, 4) => {
                self.demand = Demand::Item;
                self.item = w.asked_item(le, false);
                self.go_saying(w, 0xFF, (13, 5))
            }
            (13, 5) if phase == 0 => {
                self.choose(w, 0xD3);
                Stay
            }
            (13, 5) if self.answer != 0 => Go(if w.below(2) == 0 { (13, 10) } else { (13, 12) }),
            (13, 5) => {
                let has =
                    usize::try_from(self.item).ok().and_then(|i| w.g.items.get(i)).is_some_and(|&n| n > 0);
                Go(if has { (13, 9) } else { (13, 8) })
            }
            (13, 8 | 10) if phase == 0 => self.reply(w, false),
            (13, 8) if phase == 1 => {
                self.say(w, 0x51);
                Stay
            }
            (13, 8) => self.end_with(w, 0x12B, NOTHING),
            (13, 9) if phase == 0 => self.reply(w, true),
            (13, 9) => {
                w.g.add_item(self.item, -1);
                self.go_saying(w, 0x101, (12, 27))
            }
            (13, 10) => self.end_with(w, 0x100, NOTHING),
            (13, 11) => End(NOTHING),
            (13, 12) => self.go_saying(w, 0x116, (10, 28)),
            (12, 27) => {
                let mut to = [28, 35, 40, 43][w.below(4) as usize];
                if WILD.contains(&kin) {
                    to = 28;
                }
                if matches!(kin, TYRANT | VILE) || e.id == NEVER_JOINS {
                    to = 40;
                }
                if to == 28 && (w.known(e.id) || w.stock_full() || w.hero_level() < le) {
                    to = 40;
                }
                Go((12, to))
            }
            (12, 28) => self.go_saying(w, 0x105, (12, 29)),
            (12, 29) if phase == 0 => {
                self.choose(w, 0xD4);
                Stay
            }
            (12, 29) => Go(if self.answer == 0 { (12, 30) } else { (12, 38) }),
            (12, 30) if phase == 0 => self.reply(w, true),
            (12, 30) => {
                let n = 0x106 + w.below(2);
                self.go_saying(w, n, (12, 31))
            }
            (12, 31) => {
                self.tell(2);
                End(JOINS)
            }
            (12, 35) => self.go_saying(w, 0x102, (15, 14)),
            (12, 38) => {
                let n = 0x108 + w.below(2);
                self.go_saying(w, n, (10, 23))
            }
            (12, 40) => {
                self.say(w, 0x103);
                self.macca = w.small_macca(le);
                Go((12, 41))
            }
            (12, 41) => {
                self.tell(3);
                self.offer = 1;
                Go((15, 17))
            }
            (12, 43) => {
                self.item = w.gift(&talker_of(e.id).gifts).max(1);
                if w.item_full(self.item) {
                    return Go((12, 40));
                }
                self.go_saying(w, 0x104, (12, 44))
            }
            (12, 44) => {
                self.tell(5);
                self.offer = 2;
                Go((15, 17))
            }

            // ---- Another wants what the last one got.
            (14, 1) => arrive(self, (14, 2)),
            (14, 2) if phase == 0 => self.reply(w, true),
            (14, 2) => self.go_saying(w, 0x110, (1, 30)),

            // ---- The last one begs for its life.
            (15, 1) => arrive(self, (15, 5)),
            (15, 5) => {
                self.offer = w.below(4);
                if WILD.contains(&kin) {
                    self.offer = 0;
                }
                if self.offer == 0 && (w.known(e.id) || w.stock_full() || w.hero_level() < le) {
                    self.offer = 1;
                }
                if self.offer == 2 {
                    self.item = w.gift(&talker_of(e.id).gifts).max(1);
                    if w.item_full(self.item) {
                        self.offer = 1;
                    }
                }
                if self.offer == 1 {
                    self.macca = w.small_macca(le);
                }
                self.go_saying(w, 0x10A + self.offer, (15, 7))
            }
            (15, 7) if phase == 0 => {
                self.choose(w, 0xD2);
                Stay
            }
            (15, 7) if self.answer != 0 => self.end_with(w, 0x115, NOT_SPARED),
            (15, 7) => {
                let kept = if talker_of(e.id).faithless { 40 } else { 85 };
                Go(if w.below(100) < kept { (15, 10) } else { (15, 20) })
            }
            (15, 10) if phase == 0 => self.reply(w, true),
            (15, 10) => {
                self.go_saying(w, if self.offer == 0 { 0x117 } else { 0x10F }, (15, 11 + self.offer as u8))
            }
            (15, 11) => {
                self.tell(2);
                End(SPARED)
            }
            (15, 12 | 13) => {
                self.tell(if self.offer == 1 { 3 } else { 5 });
                Go((15, 17))
            }
            (15, 17) => {
                self.heard_out(w, self.offer == 2);
                Go((10, 29))
            }
            (15, 14) => {
                let of = if w.below(2) == 0 { 0 } else { 30 };
                self.news = of + w.below(30);
                self.put(Self::file(w, self.demon, 3), self.news, false);
                Go((10, 28))
            }
            (15, 20) if phase == 0 => Stay,
            (15, 20) => self.end_with(w, 0x10E, ANGER),

            // ---- Questions.
            (7, 3) => {
                let kind = w.question_kind(e.id);
                w.count_question(kind);
                self.question = (kind, w.below(if kind == 0 { 5 } else { 2 }) as usize);
                Go((7, 11))
            }
            (7, 11) if phase == 0 => {
                self.quiz(w, self.question_words(), false);
                Stay
            }
            (7, 11) => {
                self.quiz(w, self.question_words() + 1, true);
                Go((7, 20))
            }
            (7, 20) => {
                let (mine, its) = self.wits(w);
                let mut chance = if mine >= its { 70 } else { 30 };
                let (kind, n) = self.question;
                if kind == 0 {
                    if self.answer != 0 {
                        chance = 100 - chance;
                    }
                } else {
                    chance = [chance, 80, 20][usize::from(self.affinity)];
                    self.answered(w, &e, [5, 7, 3][kind - 1] + n);
                }
                Go(if w.below(100) < chance { (7, 23) } else { (7, 24) })
            }
            (7, 23 | 24) if phase == 0 => self.reply(w, self.step.1 == 23),
            (7, 23 | 24) => {
                let wrong = self.step.1 == 24;
                let (kind, n) = self.question;
                let words =
                    if kind == 0 { 0x2B + 6 * n as i32 + if self.answer != 0 { 2 } else { 0 } } else { 0x27 };
                self.quiz(w, words + i32::from(wrong), false);
                if wrong {
                    self.then = (6, 9);
                }
                Go(if wrong { self.wrong } else { self.right })
            }

            // ---- It is won over.
            (9, 1) => {
                if !WILD.contains(&kin) {
                    self.won += 1;
                }
                if wants == 0
                    && self.offers > 1
                    && self.won == 1
                    && w.grown()
                    && !matches!(e.id, 0x5C | 0x61)
                    && w.below(10) < 8
                {
                    return self.talker_back((6, 21));
                }
                w.asks.push(Ask::One(self.demon));
                Go(match wants {
                    0 => (9, 2),
                    1 | 5 => (9, 13),
                    2 => [(9, 13), (9, 16)][w.below(2) as usize],
                    6 => (9, 19),
                    _ => (9, 16),
                })
            }
            (9, 2) if phase == 0 => self.reply(w, true),
            (9, 2) => self.go_saying(w, 0xA7, (9, 3)),
            (9, 3) if w.stock_full() => Go((9, 6)),
            (9, 3) if w.hero_level() < le => self.go_saying(w, 0xAC, (9, 10)),
            (9, 3) => {
                self.paid = true;
                self.tell(2);
                Go((9, 7))
            }
            (9, 6) => self.go_saying(w, 0xAB, (9, 10)),
            (9, 7) => End(JOINS),
            (9, 10) => self.go_saying(w, 0xAD, (10, 29)),
            (9, 13) if phase == 0 => self.reply(w, true),
            (9, 13) => {
                self.macca = w.given_macca(e.id);
                if self.skill == LOAN {
                    self.macca = self.macca * 3 / 2;
                }
                self.go_saying(w, 0xA8, (9, 14))
            }
            (9, 14) => {
                self.tell(3);
                Go((9, 15))
            }
            (9, 15) => {
                self.paid = true;
                self.heard_out(w, false);
                if self.skill == LOAN {
                    let n = &mut w.g.talks.loans[usize::from(kin) & 0x3F];
                    *n = n.saturating_add(1);
                }
                Go((10, 28))
            }
            (9, 16) => match phase {
                0 => {
                    let t = talker_of(e.id);
                    let (gifts, usual) = if wants == 3 { (&t.stones, 0x6A) } else { (&t.items, 6) };
                    self.item = w.gift(gifts);
                    if self.item == 0 {
                        self.item = usual;
                    }
                    if w.item_full(self.item) {
                        self.macca = w.given_macca(e.id);
                        return self.go_saying(w, 0x97, (9, 14));
                    }
                    Stay
                }
                1 => self.reply(w, true),
                _ => self.go_saying(w, 0xA9, (9, 17)),
            },
            (9, 17) => {
                self.tell(5);
                Go((9, 18))
            }
            (9, 18) => {
                self.paid = true;
                self.heard_out(w, true);
                Go((10, 28))
            }
            (9, 19) if phase == 0 => self.reply(w, true),
            (9, 19) => self.go_saying(w, 0xAA, (9, 20)),
            (9, 20) => match phase {
                0 => {
                    self.say(w, 0x112);
                    Stay
                }
                1 => {
                    self.choose(w, 0x113);
                    Stay
                }
                _ => {
                    let n = w.below(30) + if self.answer != 0 { 30 } else { 0 };
                    self.paid = true;
                    self.put(Self::file(w, self.demon, 3), n, false);
                    Go((10, 28))
                }
            },

            // ---- It is not.
            (10, 1) => {
                if self.first(w, &FIRST_DEMONS) {
                    return Go((10, 11));
                }
                if self.won == 0 {
                    let angry = w.below(2) == 0;
                    return Go(if angry && kin != CORPSE { (10, 2) } else { (10, 11) });
                }
                Go(if w.below(10) < 6 { (6, 43) } else { (10, 11) })
            }
            (10, 2) if phase == 0 => self.reply(w, false),
            (10, 2) => {
                let n = 0xD7 + w.below(2);
                self.go_saying(w, n, (10, 3))
            }
            (10, 3) => self.call_helper(w, &CALM, (10, 10), (10, 5)).unwrap_or(Go((10, 6))),
            (10, 5) if phase == 0 => self.reply(w, false),
            (10, 5) => {
                w.asks.push(Ask::One(self.demon));
                self.go_saying(w, 0xDA, (10, 6))
            }
            (10, 10) => {
                (self.offers, self.won) = (0, 0);
                match self.liked {
                    Some(n) => self.say_affinity(w, n),
                    None => self.say(w, 0xD9),
                }
                self.talker_back((6, 9))
            }
            (10, 6) => {
                w.asks.push(Ask::One(self.demon));
                let n = 0xDB + self.parting(w, wants);
                self.say(w, n);
                self.finish(w, ANGER)
            }
            (10, 11) => self.go_saying(w, 0xE0, (10, 12)),
            (10, 12) => {
                let chance = [40, 70, 0][usize::from(self.affinity)];
                Go(if self.offers != 0 && w.below(100) < chance { (10, 13) } else { (10, 21) })
            }
            (10, 13) => Go(if w.below(3) == 2 { (10, 17) } else { (10, 16) }),
            (10, 16) => {
                self.item = w.gift(&talker_of(e.id).gifts);
                if self.item == 0 {
                    self.item = 0x24;
                }
                if w.item_full(self.item) {
                    return Go((10, 17));
                }
                w.asks.push(Ask::One(self.demon));
                self.go_saying(w, 0xE1, (10, 19))
            }
            (10, 17) => self.go_saying(w, 0xE3, (10, 20)),
            (10, 19) => {
                self.heard_out(w, true);
                self.tell(5);
                Go((10, 22))
            }
            (10, 20) => {
                self.hush = true;
                w.asks.push(Ask::Heal(self.talker));
                Go((10, 32))
            }
            (10, 32) => {
                self.put(tables::HELP_LATER, 7, false);
                self.wait = 60;
                Go((10, 22))
            }
            (10, 22) => self.go_saying(w, 0xEA, (10, 23)),
            (10, 21) if self.first(w, &FIRST_DEMONS) || w.below(10) < 5 => Go((10, 28)),
            (10, 21) => Go((10, 24)),
            (10, 23) => {
                self.tell(1);
                Go((10, 29))
            }
            (10, 24) => {
                let n = 0xE5 + self.parting(w, wants);
                self.say(w, n);
                self.finish(w, NOTHING)
            }
            (10, 28) => self.go_saying(w, 0xE4, (10, 23)),
            (10, 29) => End(LEAVES),
            (10, 33) => match phase {
                0 => {
                    w.asks.push(Ask::Both(self.talker));
                    Stay
                }
                1 => {
                    self.say(w, 0x122);
                    Stay
                }
                2 => {
                    w.asks.push(Ask::Curse);
                    Stay
                }
                3 => {
                    self.wait = 45;
                    Stay
                }
                _ => End(self.param as u8),
            },

            // ---- It drinks the talker's life.
            (11, 2) => {
                // Always life: the draw is made all the same.
                w.below(1);
                let share = if self.before[0] == (6, 42) {
                    w.below(10) + 10
                } else if w.grown() {
                    w.below(10) + 20
                } else {
                    w.below(8) + 14
                };
                self.amount = share * i32::from(e.max_hp) / 100;
                self.hush = true;
                w.asks.extend([Ask::Party(true), Ask::Drain(self.amount)]);
                self.wait = 20;
                Go((11, 4))
            }
            (11, 4) => {
                w.asks.push(Ask::Party(false));
                if p.hp != 0 {
                    let n = if w.below(2) == 0 { 0x99 } else { 0x9C };
                    return self.go_saying(w, n, (6, 24));
                }
                if hero(&p) { End(ANGER) } else { Go((11, 9)) }
            }
            (11, 9) if phase == 0 => self.reply(w, false),
            (11, 9) => self.go_saying(w, 0x9D, (10, 24)),

            // ---- After a failed escape.
            (16, 1) => {
                w.asks.extend([Ask::Word(self.demon), Ask::Butt(self.demon)]);
                Go((16, 2))
            }
            (16, 2) => {
                let n = if full && !proud && !WILD.contains(&kin) { 0x128 } else { 0x12C };
                self.end_with(w, n, ANGER)
            }
            s => {
                log::error!("a talk has no step {s:?}");
                End(NOTHING)
            }
        }
    }

    /// Those who never join when asked.
    fn great(&self, e: &Unit) -> bool {
        matches!(race(e), TYRANT | VILE) || e.id == NEVER_JOINS
    }

    /// The first words of a full moon's question; its answers follow it.
    fn moon_question(&self) -> i32 {
        match self.question {
            (0, n) => [0xB, 0x11][n],
            (kind, _) => [5, 7, 3][kind - 1],
        }
    }

    fn question_words(&self) -> i32 {
        let n = self.question.1 as i32;
        match self.question.0 {
            0 => 0x29 + 6 * n,
            kind => [0x1F, 0x23, 0x1B][kind - 1] + 2 * n,
        }
    }

    /// The answer speaks for a belief.
    fn answered(&self, w: &mut World, e: &Unit, row: usize) {
        let voice = usize::from(talker_of(e.id).voice);
        let answer = usize::from(self.answer != 0);
        let belief = tables::BELIEFS.get(voice).map_or(0, |b| b[row][answer]);
        w.speak_for(belief);
    }

    /// Which words a failed request ends with.
    fn parting(&self, w: &mut World, wants: u8) -> i32 {
        match wants {
            0 => 0,
            2 => [1, 3][w.below(2) as usize],
            3 => 2,
            4 => 3,
            6 => 4,
            _ => 1,
        }
    }

    /// What the demon makes of a demand met: won over, wavering, wanting more, or making off.
    fn weigh(&mut self, w: &mut World, le: i32, lp: i32, kin: u8, wants: u8) -> Then {
        self.offers += 1;
        let mut r = skill_row(self.skill).shares;
        let mut shift = |win: i32, lose: i32| {
            r[0] += win;
            r[2] += lose;
            r[3] += lose;
        };
        match self.affinity {
            1 if kin == TYRANT => shift(10, -5),
            1 => shift(20, -10),
            2 => shift(-20, 10),
            _ => {}
        }
        if kin != TYRANT {
            let (mine, its) = self.wits(w);
            if its + 5 < mine {
                shift(10, -5);
            } else if mine < its - 5 {
                shift(-10, 5);
            }
        }
        if self.why == Why::JoiningIn {
            r = [70, 20, 5, 5];
        }
        let grown = w.grown();
        if self.won == 1 {
            return Go((9, 1));
        }
        if self.demand == Demand::Question {
            r[2] += r[3];
            r[3] = 0;
        }
        if self.offers < 2 && (grown || wants == 0) {
            return Go((6, 37));
        }
        if self.offers < 3 && grown && le >= lp - 10 {
            r[2] += r[0];
            r[0] = 0;
        }
        if self.offers >= 4 || (wants != 0 && self.offers >= 2) {
            return Go((9, 1));
        }
        if self.first(w, &FIRST_DEMONS_TOO) && self.offers > 1 {
            r[0] += r[3] + r[2];
            (r[2], r[3]) = (0, 0);
        }
        if le <= lp - 17 && w.below(100) < 4 {
            r[2] += r[3];
            r[3] = 0;
        }
        let v = w.below(100);
        let mut sum = 0;
        let k = r.iter().position(|&s| {
            sum += s;
            sum >= v
        });
        let k = k.unwrap_or(2);
        if k == 3 && self.offers >= 2 && wants == 0 && w.below(10) <= 5 {
            return self.go_saying(w, 99, (10, 13));
        }
        Go([(9, 1), (6, 25), (6, 37), (6, 43)][k])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIXIE: u16 = 0x3D;

    struct Scene {
        places: Vec<Place>,
        g: GlobalWork,
        rng: Rng,
        moon: i32,
        area: i32,
        enemies: i32,
    }

    fn unit(id: u16, flag: u32, level: u16) -> Unit {
        Unit { id, flag, level, hp: 100, max_hp: 100, stats: [10; 6], ..Unit::default() }
    }

    fn scene(id: u16, level: u16, seed: u32) -> Scene {
        let mut places = vec![Place::default(); 16];
        places[0] = Place { unit: unit(0, HERO | 3, level), flag: 1, ..Place::default() };
        places[4] = Place { unit: unit(id, 0x21, 5), flag: 3, ..Place::default() };
        let g = GlobalWork { macca: 50_000, max_stock: 8, ..GlobalWork::default() };
        Scene { places, g, rng: Rng::seeded(seed), moon: 3, area: 1, enemies: 1 }
    }

    /// Talk to the end, answering every choice with `answer`: the result, what was asked, and the lines.
    fn talk(s: &mut Scene, mut t: Talk, answer: i32) -> (u8, Vec<Ask>, Vec<Line>) {
        let (mut all, mut lines) = (Vec::new(), Vec::new());
        let mut said = None;
        for _ in 0..20_000 {
            let mut asks = Vec::new();
            let mut v = Voice { said, ..Voice::default() };
            let mut w = World {
                places: &s.places,
                enemies: s.enemies,
                boss: false,
                area: s.area,
                moon: s.moon,
                g: &mut s.g,
                rng: &mut s.rng,
                asks: &mut asks,
                busy: false,
            };
            let end = t.tick(&mut w, &mut v);
            for a in &asks {
                if let Ask::Drain(n) = a {
                    let u = &mut s.places[0].unit;
                    u.hp = (i32::from(u.hp) - n).max(0) as u16;
                }
            }
            all.extend(asks);
            said = None;
            if let Some(l) = v.say {
                said = Some(if l.choice { answer } else { 0 });
                lines.push(l);
            }
            if let Some(r) = end {
                return (r, all, lines);
            }
        }
        panic!("the talk never ends");
    }

    fn ask(s: &mut Scene, skill: i32, answer: i32) -> (u8, Vec<Ask>, Vec<Line>) {
        talk(s, Talk::new(Why::Asked, 0, 4, skill), answer)
    }

    #[test]
    fn every_talk_ends() {
        let mut seen = std::collections::BTreeSet::new();
        for seed in 0..12_000u32 {
            let id = (seed % 0xFF) as u16;
            let skill = TALK + (seed / 7 % SKILLS.len() as u32) as i32;
            if !begins(skill) {
                continue;
            }
            let mut s = scene(id, 60, seed + 1);
            s.moon = (seed % 9) as i32;
            s.enemies = 1 + (seed % 3) as i32;
            if seed % 2 == 0 {
                s.g.set_flag(GROWN);
            }
            if seed % 5 == 0 {
                s.g.talks.loans = [4; 64];
            }
            seen.insert(ask(&mut s, skill, (seed / 3 % 4 == 0).into()).0);
        }
        assert_eq!(seen.into_iter().collect::<Vec<_>>(), [NOTHING, LEAVES, ANGER, JOINS]);
    }

    #[test]
    fn someone_too_strong_does_not_join() {
        let (r, asks, lines) = ask(&mut scene(PIXIE, 1, 1), TALK, 0);
        assert_eq!(r, NOTHING);
        assert_eq!(lines.iter().map(|l| l.number).collect::<Vec<_>>(), [0xF, 0x36]);
        assert_eq!(asks[0], Ask::Forward { place: 0, to: 4 });
    }

    #[test]
    fn refusing_everything_never_wins_a_demon_over_early_on() {
        for seed in 1..200 {
            let mut s = scene(PIXIE, 60, seed);
            let (r, ..) = ask(&mut s, TALK, 1);
            assert_eq!(r, LEAVES);
            assert_eq!(s.g.macca, 50_000);
        }
    }

    #[test]
    fn a_full_stock_ends_the_talk() {
        let mut s = scene(PIXIE, 60, 1);
        s.g.max_stock = 0;
        let (r, _, lines) = ask(&mut s, TALK, 0);
        assert_eq!((r, lines.last().map(|l| l.number)), (LEAVES, Some(0xAD)));
    }

    #[test]
    fn a_loan_is_remembered() {
        let race = usize::from(race(&unit(PIXIE, 0, 5)));
        let lent = (1..100).any(|seed| {
            let mut s = scene(PIXIE, 60, seed);
            ask(&mut s, LOAN, 0);
            s.g.talks.loans[race] == 1
        });
        assert!(lent);
    }

    #[test]
    fn those_out_of_their_mind_make_no_sense() {
        let mut s = scene(PIXIE, 60, 1);
        s.places[0].unit.bad_status = 8;
        let t = Talk::new(Why::Panicking, 0, 4, TALK);
        let (r, _, lines) = talk(&mut s, t, 0);
        assert_eq!((r, lines[0].number), (NOTHING, 0x111));
    }

    #[test]
    fn a_failed_escape_angers() {
        let mut s = scene(PIXIE, 60, 1);
        let (r, asks, lines) = talk(&mut s, Talk::new(Why::FailedEscape, 0, 4, TALK), 0);
        assert_eq!((r, lines[0].number), (ANGER, 0x12C));
        assert_eq!(asks, [Ask::Word(4), Ask::Butt(4)]);
    }

    #[test]
    fn what_is_asked_for_goes_by_level() {
        let mut s = scene(PIXIE, 60, 1);
        let g = &mut s.g;
        let mut asks = Vec::new();
        let mut w = World {
            places: &s.places,
            enemies: 1,
            boss: false,
            area: 1,
            moon: 3,
            g,
            rng: &mut s.rng,
            asks: &mut asks,
            busy: false,
        };
        for _ in 0..200 {
            let m = w.asked_macca(50);
            assert!((840..=1200).contains(&m) && m % 10 == 0, "{m}");
            assert!((400..=850).contains(&w.asked_macca_again(50)));
        }
        assert_eq!([4, 5, 14].map(tens), [1, 10, 10]);
    }

    /// A scene with a demon of the party that knows `skill`.
    fn helped(skill: i32, seed: u32) -> Scene {
        let mut s = scene(PIXIE, 60, seed);
        s.g.set_flag(GROWN);
        s.places[2] = Place { unit: unit(0x20, 3, 20), flag: 1, ..Place::default() };
        s.places[2].unit.skills = vec![1, skill];
        s
    }

    #[test]
    fn helpers_step_in_and_go_back() {
        for skill in HELP_FIRST..=0x1A4 {
            let (mut helps, mut returns) = (0, 0);
            for seed in 1..1500 {
                let mut s = helped(skill, seed);
                s.enemies = 2;
                let (_, asks, lines) = ask(&mut s, TALK, (seed % 3 == 0).into());
                let at = |a: &Ask| asks.iter().position(|b| a == b);
                let Some(i) = at(&Ask::Helper(2)) else { continue };
                helps += 1;
                // Once in a talk; the talker goes, then the helper comes.
                assert_eq!(asks.iter().filter(|a| **a == Ask::Helper(2)).count(), 1);
                assert!(i < at(&Ask::Back { place: 0, to: 4 }).unwrap());
                assert!(at(&Ask::Back { place: 0, to: 4 }) < at(&Ask::StepUp { place: 2, to: 4 }));
                assert!(at(&Ask::Name(skill)).is_some());
                returns += usize::from(at(&Ask::Home(2)).is_some());
                assert!(!lines.is_empty());
            }
            // Kinship only works among one race.
            assert_eq!(helps > 0, skill != KINSHIP, "{skill:#x}");
            assert_eq!(returns > 0, skill != KINSHIP, "{skill:#x}");
        }
    }

    #[test]
    fn a_haggler_halves_the_price() {
        let halved = (1..500).any(|seed| {
            let mut s = helped(0x199, seed);
            let (_, _, lines) = ask(&mut s, TALK, 1);
            let Some(i) = lines.iter().position(|l| l.number == 0x5A) else { return false };
            let asked = lines[..i].iter().rev().find(|l| l.number == 0x3F).unwrap().macca;
            assert_eq!((lines[i + 1].number, lines[i + 1].macca), (0x55, asked / 2));
            true
        });
        assert!(halved);
    }

    #[test]
    fn begging_ends_as_it_should() {
        let mut seen = std::collections::BTreeSet::new();
        for seed in 1..400 {
            for answer in 0..2 {
                let mut s = scene(PIXIE, 60, seed * 0x1_0001 % 0x7FFF_FFFF + 1);
                let t = Talk::new(Why::Begging, 0, 4, TALK);
                let (r, asks, lines) = talk(&mut s, t, answer);
                assert_eq!(asks[0], Ask::Forward { place: 4, to: 0 });
                assert!((0x10A..=0x10D).contains(&lines[0].number));
                assert_eq!(answer == 1, r == NOT_SPARED);
                seen.insert(r);
            }
        }
        assert_eq!(seen.into_iter().collect::<Vec<_>>(), [LEAVES, SPARED, ANGER, NOT_SPARED]);
    }

    #[test]
    fn one_that_joins_in_bargains() {
        let mut s = scene(PIXIE, 60, 2);
        let (_, _, lines) = talk(&mut s, Talk::new(Why::JoiningIn, 0, 4, TALK), 0);
        assert_eq!((lines[0].number, lines[1].number), (0x110, 0xF));
    }

    #[test]
    fn one_that_strikes_up_a_talk_gives_something() {
        let mut seen = std::collections::BTreeSet::new();
        for seed in 1..600u32 {
            let mut s = scene(PIXIE, 60, seed.wrapping_mul(0x9E37_79B1));
            s.g.items = [5; 256];
            let t = Talk::new(Why::StrikingUp, 0, 4, TALK);
            let (r, asks, lines) = talk(&mut s, t, (seed % 3 == 0).into());
            assert_eq!(asks[0], Ask::Forward { place: 4, to: 0 });
            assert!(matches!(lines[0].number, 0xFE | 0xFF));
            seen.insert((r, s.g.macca > 50_000, s.g.items.iter().any(|&n| n > 5)));
        }
        // Nothing, it leaves (with and without macca or an item), or it joins.
        let all = [
            (NOTHING, false, false),
            (LEAVES, false, false),
            (LEAVES, false, true),
            (LEAVES, true, false),
            (JOINS, false, false),
        ];
        assert_eq!(seen.into_iter().collect::<Vec<_>>(), all);
    }

    #[test]
    fn macca_is_shown_while_it_is_asked_for() {
        for seed in 1..200 {
            let (_, asks, lines) = ask(&mut scene(PIXIE, 60, seed), TALK, (seed % 2) as i32);
            let on: Vec<bool> =
                asks.iter().filter_map(|a| if let Ask::Macca(on) = a { Some(*on) } else { None }).collect();
            assert_eq!(on.contains(&true), lines.iter().any(|l| matches!(l.number, 0x3F | 0x4A)));
            assert_ne!(on.last(), Some(&true));
        }
    }
}
