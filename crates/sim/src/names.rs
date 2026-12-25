//! The names of the player and their friends: a last name, a given name and a nickname each, stored as UTF-16
//! units with the language they were entered in.

/// People with names: the player and three friends.
pub const PEOPLE: usize = 4;

/// Which of a person's names a text shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameKind {
    /// Last and given name, in the language's order.
    Full,
    Last,
    Given,
    Nick,
}

/// Unit of a letter slot left empty.
pub const EMPTY: u16 = 0xFFFF;
/// What an empty slot shows as: an ideographic space.
const SPACE: u16 = 0x3000;
/// Keeps a typed `<` from starting a tag.
const ZERO_WIDTH_SPACE: char = '\u{200B}';

/// Names a new game starts with, the player's as they are, the others as message ids.
const NEW_GAME_NAMES: [[&str; 2]; PEOPLE] = [
    ["あとらす", "たろう"],
    ["NMEDRAW_L0009", "NMEDRAW_L0010"],
    ["NMEDRAW_L0011", "NMEDRAW_L0012"],
    ["NMEDRAW_L0013", "NMEDRAW_L0014"],
];
const NEW_GAME_NICKNAMES: [&str; PEOPLE] = ["シュジンコウ", "タカオユウコ", "セキイサム", "オガタチアキ"];
/// Message ids of the names shown when the stored ones belong to another language: last, given, nickname.
const OTHER_LANGUAGE_NAMES: [[&str; 3]; PEOPLE] = [
    ["NMEDRAW_L0023", "NMEDRAW_L0024", "NMEDRAW_L0025"],
    ["NMEDRAW_L0009", "NMEDRAW_L0010", "NMEDRAW_L0025"],
    ["NMEDRAW_L0011", "NMEDRAW_L0012", "NMEDRAW_L0025"],
    ["NMEDRAW_L0013", "NMEDRAW_L0014", "NMEDRAW_L0025"],
];

#[derive(Clone, Debug, Default)]
struct Person {
    last: Vec<u16>,
    given: Vec<u16>,
    nick: Vec<u16>,
}

#[derive(Clone, Debug, Default)]
pub struct Names {
    /// Language the names were entered in.
    pub language: usize,
    people: [Person; PEOPLE],
}

fn western(language: usize) -> bool {
    (1..=5).contains(&language)
}

/// UTF-16 units of `s`.
pub fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

impl Names {
    /// The names of a new game.
    pub fn new(language: usize, localize: &dyn Fn(&str) -> String) -> Self {
        let mut n = Self { language, ..Self::default() };
        for (i, p) in n.people.iter_mut().enumerate() {
            let text = |id: &str| if i == 0 { units(id) } else { units(&localize(id)) };
            p.last = text(NEW_GAME_NAMES[i][0]);
            p.given = text(NEW_GAME_NAMES[i][1]);
            p.nick = units(NEW_GAME_NICKNAMES[i]);
        }
        n
    }

    /// Person `who`'s last name, given name and nickname as they are stored.
    pub fn stored(&self, who: usize) -> [&[u16]; 3] {
        let p = &self.people[who];
        [&p.last, &p.given, &p.nick]
    }

    /// Store person `who`'s last and given name.
    pub fn set_names(&mut self, who: usize, last: &[u16], given: &[u16]) {
        if let Some(p) = self.people.get_mut(who) {
            p.last = last.to_vec();
            p.given = given.to_vec();
        }
    }

    /// Store the player's nickname.
    pub fn set_nickname(&mut self, nick: &[u16]) {
        self.set_nickname_of(0, nick);
    }

    /// Store person `who`'s nickname.
    pub fn set_nickname_of(&mut self, who: usize, nick: &[u16]) {
        if let Some(p) = self.people.get_mut(who) {
            p.nick = nick.to_vec();
        }
    }

    /// The text of person `who`'s name in the game's `language`.
    pub fn text(
        &self,
        kind: NameKind,
        who: usize,
        language: usize,
        localize: &dyn Fn(&str) -> String,
    ) -> String {
        let Some(p) = self.people.get(who) else {
            log::warn!("name of person {who}: there are {PEOPLE}");
            return String::new();
        };
        // Western languages share their names.
        let same = if western(self.language) { western(language) } else { self.language == language };
        let part = |stored: &[u16], i: usize| {
            if same { shown(stored, western(language)) } else { localize(OTHER_LANGUAGE_NAMES[who][i]) }
        };
        match kind {
            NameKind::Last => part(&p.last, 0),
            NameKind::Given => part(&p.given, 1),
            NameKind::Nick => part(&p.nick, 2),
            NameKind::Full if western(language) => {
                format!("{} {}", part(&p.given, 1), part(&p.last, 0))
            }
            NameKind::Full => format!("{}{}", part(&p.last, 0), part(&p.given, 1)),
        }
    }
}

/// Stored units as shown: empty slots as spaces, and in western languages typed angle brackets that cannot
/// form tags.
fn shown(stored: &[u16], western: bool) -> String {
    let spaced: Vec<u16> = stored.iter().map(|&u| if u == EMPTY { SPACE } else { u }).collect();
    let text = String::from_utf16_lossy(&spaced);
    if !western {
        return text;
    }
    let mut s: Vec<char> = text.chars().collect();
    let mut start = 0;
    while let Some(i) = s.iter().skip(start).position(|&c| c == '<').map(|i| i + start) {
        start = i + 1;
        if s.get(start) == Some(&'>') {
            continue;
        }
        s.insert(start, ZERO_WIDTH_SPACE);
        if let Some(e) = s.iter().skip(start).position(|&c| c == '>').map(|e| e + start) {
            s.insert(e - 1, ZERO_WIDTH_SPACE);
        }
    }
    s.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_order_and_empty_slots() {
        let loc = |id: &str| format!("[{id}]");
        let mut n = Names::new(1, &loc);
        assert_eq!(n.text(NameKind::Full, 1, 1, &loc), "[NMEDRAW_L0010] [NMEDRAW_L0009]");
        n.set_names(0, &[0x41, EMPTY, 0x42], &units("Cd"));
        assert_eq!(n.text(NameKind::Full, 0, 2, &loc), "Cd A\u{3000}B");
        assert_eq!(n.text(NameKind::Last, 0, 2, &loc), "A\u{3000}B");
        // Names of another language group show the fixed ones.
        assert_eq!(n.text(NameKind::Given, 0, 0, &loc), "[NMEDRAW_L0024]");
        assert_eq!(n.text(NameKind::Nick, 0, 0, &loc), "[NMEDRAW_L0025]");
        n.language = 0;
        assert_eq!(n.text(NameKind::Full, 0, 0, &loc), "A\u{3000}BCd");
    }

    #[test]
    fn typed_brackets_do_not_form_tags() {
        assert_eq!(shown(&units("a<b>"), true), "a<\u{200B}\u{200B}b>");
        assert_eq!(shown(&units("<>"), true), "<>");
        assert_eq!(shown(&units("x<"), true), "x<\u{200B}");
        assert_eq!(shown(&units("a<b>"), false), "a<b>");
    }
}
