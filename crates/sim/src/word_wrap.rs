//! Line breaking of message text for western languages: words are added one at a time; when the text so far
//! is as wide as the window's line, the word starts a new line. Widths come from the window's text component.

/// Lines per message window.
pub const LINES: i32 = 3;
/// Line width of the message window's text by language (Japanese, English, French, Italian, German,
/// Spanish, Chinese, Korean).
pub const LINE_WIDTH: [f32; 8] = [1747.0, 1494.0, 1494.0, 1494.0, 1494.0, 1494.0, 1747.0, 1747.0];

/// Tags of the message text, by kind number: the first four take a number, `<BR>` is a line break.
const TAGS: [&str; 10] = ["<FO", "<CO", "<TP", "<SP", "<WA", "<RE", "<NW", "<AD", "<KU", "<BR"];
const KIND_BR: i32 = 9;
/// Full-width brackets hide brackets of names and other text from the tag removal while measuring.
const FULL_LT: char = '\u{FF1C}';
const FULL_GT: char = '\u{FF1E}';
/// Short tags turned back after brackets were hidden.
const RESTORED: [(&str, &str); 10] = [
    ("\u{FF1C}FO\u{FF1E}", "<FO>"),
    ("\u{FF1C}TP\u{FF1E}", "<TP>"),
    ("\u{FF1C}WA\u{FF1E}", "<WA>"),
    ("\u{FF1C}RE\u{FF1E}", "<RE>"),
    ("\u{FF1C}NW\u{FF1E}", "<NW>"),
    ("\u{FF1C}AD\u{FF1E}", "<AD>"),
    ("\u{FF1C}BR\u{FF1E}", "<BR>"),
    ("\u{FF1C}KU\u{FF1E}", "<KU>"),
    ("\u{FF1C}CO", "<CO"),
    ("\u{FF1C}SP", "<SP"),
];

struct Wrap<'a> {
    out: String,
    line: i32,
    lines: i32,
    width: f32,
    measure: &'a mut dyn FnMut(&str) -> f32,
}

/// Break `text` into the window's lines. `language` is the language number; Japanese, Chinese and Korean
/// text is returned unchanged. `spaces`: an empty result becomes one space. `measure` gives the preferred
/// width of a text with the window's text settings.
pub fn convert(text: &str, spaces: bool, language: usize, measure: &mut dyn FnMut(&str) -> f32) -> String {
    if matches!(language, 0 | 6 | 7) {
        return text.to_string();
    }
    let width = LINE_WIDTH.get(language).copied().unwrap_or(LINE_WIDTH[1]);
    let text = text.replace('\n', "<BR>");
    let mut w = Wrap { out: String::new(), line: 0, lines: LINES, width, measure };
    for word in text.split([' ', '\u{3000}']) {
        let mut word: Vec<char> = word.chars().collect();
        let mut n = word.len() as i32;
        let (mut index, mut len) = (0usize, 0usize);
        let full = loop {
            match is_tag(&word, &mut index, &mut len) {
                0 => break w.append(&word, n, true),
                2 => {
                    // A line break: the text before it ends its line.
                    let e = index;
                    let before: Vec<char> = word[..e.saturating_sub(4)].to_vec();
                    let mut line = before.clone();
                    line.push('\n');
                    if w.append(&line, before.len() as i32 + 1, false) {
                        break w.append(&word, n, true);
                    }
                    word = word[e..].to_vec();
                    n = word.len() as i32;
                    index = 0;
                    len = 0;
                }
                _ => n -= len as i32,
            }
        };
        if full {
            break;
        }
    }
    if w.out.is_empty() && spaces {
        w.out.push(' ');
    }
    w.out.replace(FULL_LT, "<").replace(FULL_GT, ">")
}

impl Wrap<'_> {
    /// Add a word (with a space after it when `spaces` and the word is not empty); returns true when the
    /// window's lines are full.
    fn append(&mut self, word: &[char], num: i32, spaces: bool) -> bool {
        let t = tag_undo(word);
        let candidate = remove_tags(&format!("{}{t}", self.out));
        if (self.measure)(&candidate) >= self.width {
            self.out.push('\n');
            self.line += 1;
            if self.line == self.lines {
                return true;
            }
            self.out.push_str(&t);
            if spaces {
                self.out.push(' ');
            }
            return false;
        }
        self.out.push_str(&t);
        if num != 0 && spaces {
            self.out.push(' ');
        }
        false
    }
}

/// The next tag at or after `index`: 0 none (or not a message tag, after which `index` may have moved
/// past it), 1 a tag (`index` after it, `len` its length), 2 a line break.
fn is_tag(s: &[char], index: &mut usize, len: &mut usize) -> i32 {
    *len = 0;
    let Some(start) = s.iter().skip(*index).position(|&c| c == '<').map(|p| p + *index) else {
        return 0;
    };
    let Some(end) = s.iter().skip(start).position(|&c| c == '>').map(|p| p + start) else {
        return 0;
    };
    if (end as i64) - (*index as i64) < 3 || (end as i64) - (start as i64) - 3 < 0 {
        return 0;
    }
    let value: String = s[start + 3..end].iter().collect();
    let name: String = s[start..start + 3].iter().collect();
    let kind = TAGS.iter().position(|t| *t == name).map_or(-1, |k| k as i32);
    let numbered = (0..=3).contains(&kind);
    match value.trim().parse::<i32>() {
        Ok(_) if (4..=9).contains(&kind) => return 0,
        Err(_) if numbered => return 0,
        _ => {}
    }
    *index = end + 1;
    if kind == -1 {
        return 0;
    }
    *len = end - start + 1;
    if kind == KIND_BR { 2 } else { 1 }
}

/// Hide the brackets of a word that is not a message tag (names and other text in brackets), keeping the
/// message tags.
fn tag_undo(word: &[char]) -> String {
    let (mut index, mut len) = (0, 0);
    let hide = if is_tag(word, &mut index, &mut len) != 0 {
        word.len() > 4 && word[4] == '<'
    } else {
        word.contains(&'<')
    };
    let mut s: String = word.iter().collect();
    if hide {
        s = s.replace('<', &FULL_LT.to_string()).replace('>', &FULL_GT.to_string());
    }
    for (from, to) in RESTORED {
        s = s.replace(from, to);
    }
    s.replace(FULL_GT, ">")
}

/// Remove every `<...>` run.
fn remove_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find('<') {
        match rest[start..].find('>') {
            Some(end) => {
                out.push_str(&rest[..start]);
                rest = &rest[start + end + 1..];
            }
            None => break,
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 10 units per character, widest line (trailing spaces do not count).
    fn measure(s: &str) -> f32 {
        s.split('\n').map(|l| l.trim_end().chars().count()).max().unwrap_or(0) as f32 * 10.0
    }

    #[test]
    fn short_text_stays_on_one_line() {
        let out = convert("<SP7>...A world.<WA>", true, 1, &mut measure);
        assert_eq!(out, "<SP7>...A world.<WA> ");
    }

    #[test]
    fn long_text_breaks_before_the_word_that_reaches_the_width() {
        // Word j makes the line 10j - 1 characters long: word 16 reaches 1494 and starts the next line.
        let word = "abcdefghi";
        let text = vec![word; 20].join(" ");
        let out = convert(&text, true, 1, &mut measure);
        let lines: Vec<&str> = out.split('\n').collect();
        assert_eq!(lines.len(), 2);
        assert!(measure(lines[0]) < 1494.0);
        assert_eq!(lines[0].split(' ').filter(|w| !w.is_empty()).count(), 15);
    }

    #[test]
    fn line_breaks_and_full_windows() {
        assert_eq!(convert("a\nb", true, 1, &mut measure), "a\nb ");
        // The third break fills the window: the text stops there.
        let mut wide = |_: &str| 2000.0;
        assert_eq!(convert("a b c d", true, 1, &mut wide), "\na \nb \n");
        // Japanese is not broken.
        assert_eq!(convert("a b", true, 0, &mut measure), "a b");
    }

    #[test]
    fn tags_and_names() {
        let (mut i, mut l) = (0, 0);
        let w: Vec<char> = "<SP7>x".chars().collect();
        assert_eq!(is_tag(&w, &mut i, &mut l), 1);
        assert_eq!((i, l), (5, 5));
        let w: Vec<char> = "<WA>".chars().collect();
        let (mut i, mut l) = (0, 0);
        assert_eq!(is_tag(&w, &mut i, &mut l), 1);
        // A bracketed name keeps its brackets (hidden while measuring).
        assert_eq!(tag_undo(&"<Name>".chars().collect::<Vec<_>>()), "\u{FF1C}Name>");
        assert_eq!(remove_tags("a<CO5>b<x"), "ab<x");
    }
}
