//! Message text: from a page's bytes (control codes around message ids) to glyph runs that reveal one
//! character after another.
//!
//! A page is first turned into a string: control codes become tags (`<SPD 7>`, `<WAIT>`, ...), plain bytes are
//! copied. Message ids (`<E601_L0000>`) are then replaced by their text, tags are normalised, and the
//! result is split into glyphs. Tags change the style, colour, transparency mode and speed of the glyphs
//! that follow; each change starts a new run.

use crate::names::NameKind;

/// Result bit: the page waits for the player.
pub const RESULT_WAIT: u32 = 0x1;
/// Result bit: the page does not wait.
pub const RESULT_NO_WAIT: u32 = 0x2;
/// Result bit: the page starts lip movement.
pub const RESULT_LIPS: u32 = 0x4;

/// Mode bit: a line feed starts a new line (else only the return tag does).
const MODE_LINE_FEED_RETURNS: u8 = 0x4;
/// Mode bit: the "line feed" control code and the auto-delete tag are active.
const MODE_EXTENDED: u8 = 0x8;
/// The text mode in effect for event messages: the font module's initial mode (0x16).
pub const DEFAULT_MODE: u8 = 0x16;

/// A glyph's alpha when fully shown.
pub const ALPHA_FULL: u8 = 0x80;
/// A glyph starts appearing once the previous one reached this alpha.
pub const ALPHA_DELAY: u8 = 0x1C;
/// Speed value that shows a run at once.
pub const SPEED_INSTANT: u8 = 0x80;

/// Text speed multiplier for western languages.
pub const WESTERN_SPEED_SCALE: f32 = 1.8;

/// Glyph width by style: font type per style, then size per font type.
const FONT_TYPE: [usize; 9] = [0, 0, 0, 0, 1, 1, 1, 1, 0];
const FONT_SIZE: [u32; 7] = [66, 44, 55, 44, 24, 24, 20];

/// Tags whose name is followed by a number: variables and names (matched case-insensitively by prefix).
const VALUE_TAGS: [&str; 9] =
    ["<V", "<NAME2N", "<NAME2N>", "<NAME1N", "<NAME1N>", "<NAME", "<NAME>", "<CNAME", "<CNAME>"];

/// Long tag names and their three-letter forms (replaced case-insensitively, first the spaced forms).
const TAG_SHORT_FORMS: [(&str, &str); 13] = [
    ("<font ", "<FO"),
    ("<font", "<FO"),
    ("<color ", "<CO"),
    ("<color", "<CO"),
    ("<tp ", "<TP"),
    ("<tp", "<TP"),
    ("<spd ", "<SP"),
    ("<spd", "<SP"),
    ("<WAIT", "<WA"),
    ("<RET", "<RE"),
    ("<NWAIT", "<NW"),
    ("<AF_DEL", "<AD"),
    ("<KUTI", "<KU"),
];

/// One character of a message.
#[derive(Clone, Debug, PartialEq)]
pub struct Glyph {
    pub ch: char,
    pub style: u8,
    pub color: u8,
    /// Transparency mode.
    pub tp: u8,
    /// Width used by the reveal speed.
    pub width: u32,
    /// 0 (hidden) to [`ALPHA_FULL`].
    pub alpha: u8,
}

/// Glyphs drawn together: same line, colour and speed.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    /// Line number (runs on the same line share it).
    pub line: i32,
    /// Alpha added per tick, scaled by the glyph width; [`SPEED_INSTANT`] and above show a glyph at once.
    pub speed: u8,
    pub glyphs: Vec<Glyph>,
}

/// A laid-out page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MessageText {
    pub runs: Vec<Run>,
    /// `RESULT_*` bits.
    pub result: u32,
    /// The last message id the text came from.
    pub talk_tag: String,
}

/// Style, colour, transparency and speed at the start of a page (carried over from the previous page).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStart {
    pub style: u8,
    pub color: u8,
    pub tp: u8,
    pub speed: u8,
}

/// What the text needs from the game.
pub trait TextContext {
    /// Text of message id `id` (with angle brackets); unknown ids return the id.
    fn localize(&self, id: &str) -> String;
    /// The language is one of English, French, Italian, German, Spanish.
    fn western(&self) -> bool;
    /// The language is Chinese or Korean.
    fn chinese_or_korean(&self) -> bool;
    /// The player is inside a facility (slows the speed tag down).
    fn in_facility(&self) -> bool;
    /// The current field number.
    fn field_id(&self) -> i32;
    /// Text speed multiplier for western languages.
    fn western_speed_scale(&self) -> f32;
    /// The name `kind` of person `who`.
    fn name(&self, kind: NameKind, who: i32) -> String;
    /// What scripts have put in variable `n`.
    fn variable(&self, _n: i32) -> String {
        String::new()
    }
    /// Line breaking for the message window (`spaces`: words are separated by spaces).
    fn word_wrap(&self, text: String, spaces: bool) -> String;
}

/// Working state while building the runs.
struct Builder {
    style: u8,
    color: u8,
    tp: u8,
    speed: u8,
    line: i32,
    new_run: bool,
    new_line: bool,
    text: MessageText,
}

impl Builder {
    fn glyph(&mut self, ch: char) {
        // A new run is made only when a tag asked for one and the current run already has glyphs.
        if self.text.runs.last().is_some_and(|r| r.glyphs.is_empty()) {
            self.new_run = false;
        }
        if self.new_run || self.text.runs.is_empty() {
            let line = self.text.runs.last().map_or(self.line, |r| r.line);
            self.text.runs.push(Run {
                line,
                speed: self.speed.saturating_mul(2).min(SPEED_INSTANT),
                glyphs: Vec::new(),
            });
            self.new_run = false;
        }
        if self.new_line {
            if let Some(r) = self.text.runs.last_mut() {
                r.line = self.line;
            }
            self.new_line = false;
        }
        let width = FONT_SIZE[FONT_TYPE[(self.style as usize).min(FONT_TYPE.len() - 1)]];
        let g = Glyph { ch, style: self.style, color: self.color, tp: self.tp, width, alpha: 0 };
        if let Some(r) = self.text.runs.last_mut() {
            r.glyphs.push(g);
        }
    }

    fn line_break(&mut self) {
        self.line += 1;
        self.new_run = true;
        self.new_line = true;
    }
}

/// Lay out page `bytes` (without the trailing zero). `spaces`: line breaking keeps the spaces between words
/// (message text; speaker names do not).
pub fn analyze(bytes: &[u8], start: TextStart, ctx: &dyn TextContext, spaces: bool) -> MessageText {
    analyze_with_mode(bytes, start, ctx, DEFAULT_MODE, spaces)
}

fn analyze_with_mode(
    bytes: &[u8],
    start: TextStart,
    ctx: &dyn TextContext,
    mode: u8,
    spaces: bool,
) -> MessageText {
    let mut b = Builder {
        style: start.style,
        color: start.color,
        tp: start.tp,
        speed: start.speed,
        line: 0,
        new_run: true,
        new_line: false,
        text: MessageText::default(),
    };
    // Pages that start with a plain byte followed by 8 have a 4-byte header.
    let mut ofs = 0;
    if bytes.len() >= 2 && bytes[0] & 0xF0 != 0xF0 && bytes[1] == 8 {
        ofs = 4;
    }
    let at = |i: usize| bytes.get(i).copied().unwrap_or(0);
    let mut message = String::new();
    let mut index: Vec<i32> = Vec::new();
    let mut plain_run = 0;
    let mut in_tag = false;
    loop {
        let c = at(ofs);
        ofs += 1;
        if c == 0 {
            break;
        }
        if c & 0xF0 == 0xF0 {
            if in_tag {
                message = replace_space(&message);
                in_tag = false;
            }
            plain_run = 0;
            let code = u16::from(c) << 8 | u16::from(at(ofs));
            ofs += 1;
            if control_code(code, bytes, &mut ofs, &mut message, &mut index, mode, ctx, &mut b) {
                break;
            }
        } else {
            if plain_run == 0 {
                index.push(0);
            }
            message.push(char::from(c));
            let opened = in_tag || c == b'<';
            plain_run += 1;
            in_tag = c != b'>' && opened;
        }
    }
    if in_tag {
        message = replace_space(&message);
    }
    let text = replace_localize_text(&message, &index, ctx, &mut b.text.talk_tag);
    let text: Vec<char> = ctx.word_wrap(text, spaces).chars().collect();
    let mut i = 0;
    while i < text.len() {
        let c = text[i];
        if c == '<' {
            let (found, next) = text_tag(&text, i, ctx, mode, &mut b);
            if found {
                i = next;
                continue;
            }
            // Not a tag: the bracket is a character (the scan may have moved past the bracket's tag).
            b.glyph(c);
            i = next + 1;
            continue;
        }
        if c == '\n' {
            if mode & MODE_LINE_FEED_RETURNS != 0 {
                b.line_break();
            }
        } else {
            b.glyph(c);
        }
        i += 1;
    }
    b.text
}

#[allow(clippy::too_many_arguments)]
/// A control code (`code` = its two bytes); returns true when it ends the page.
fn control_code(
    code: u16,
    bytes: &[u8],
    ofs: &mut usize,
    message: &mut String,
    index: &mut Vec<i32>,
    mode: u8,
    ctx: &dyn TextContext,
    b: &mut Builder,
) -> bool {
    let at = |i: usize| bytes.get(i).copied().unwrap_or(0);
    match code {
        0xF104 => {
            index.push(-1);
            message.push_str("<WAIT>");
            return true;
        }
        0xF10F => {
            index.push(-1);
            message.push_str("<RET>");
        }
        0xF110 => {
            index.push(-1);
            message.push_str("<NWAIT>");
            return true;
        }
        0xF111 => {
            if mode & MODE_EXTENDED != 0 {
                index.push(-1);
                message.push('\n');
                return true;
            }
        }
        0xF112 => {
            index.push(-1);
            message.push_str("<KUTI>");
        }
        0xF202 | 0xF206 | 0xF207 | 0xF209 => {
            index.push(-1);
            let v = at(*ofs);
            *ofs += 1;
            let name = match code {
                0xF202 => "COLOR",
                0xF206 => "FONT",
                0xF207 => "SPD",
                _ => "TP",
            };
            message.push_str(&format!("<{name} {v}>"));
            *ofs += 1;
        }
        0xF203 => {
            // Script variables shown in text are not ported yet: nothing is inserted.
            log::debug!("message variable {} not ported", at(*ofs));
            *ofs += 2;
        }
        0xF20A..=0xF20D => {
            let kind = match code {
                0xF20A => NameKind::Full,
                0xF20B => NameKind::Last,
                0xF20C => NameKind::Given,
                _ => NameKind::Nick,
            };
            message.push_str(&ctx.name(kind, i32::from(at(*ofs)) - 1));
            *ofs += 2;
        }
        0xF20E => *ofs += 1,
        _ => *ofs = (*ofs + usize::from(code >> 8 & 0xF) * 2).saturating_sub(2),
    }
    b.new_run = true;
    false
}

/// Remove the spaces of the last unclosed tag and close it.
fn replace_space(message: &str) -> String {
    let start = message.rfind('<').unwrap_or(0);
    let tag: String = message[start..].chars().filter(|&c| c != ' ').collect::<String>() + ">";
    if start > 0 {
        // The character before the bracket is dropped, as in the original.
        let mut head: String = message[..start].to_string();
        head.pop();
        head + &tag
    } else {
        tag
    }
}

/// Replace message ids by their text, then normalise tags.
fn replace_localize_text(
    message: &str,
    index: &[i32],
    ctx: &dyn TextContext,
    talk_tag: &mut String,
) -> String {
    let mut out = String::new();
    let mut rest = message;
    let mut replaced_differs = false;
    let mut replaced = 0;
    for &kind in index {
        let end = rest.find('>').map_or(0, |e| e + 1);
        let piece = &rest[..end];
        if kind == -1 {
            if piece != "<WAIT>" && replaced_differs && ctx.field_id() == 1 {
                out.push('\n');
            }
            replaced_differs = false;
            out.push_str(piece);
        } else {
            *talk_tag = piece.to_string();
            let text = if piece == "<COLLECTIONBOOK_L0191>" {
                ctx.localize("<COLLECTIONBOOK_L0192>")
            } else {
                ctx.localize(piece)
            };
            if replaced_differs || replaced != 0 {
                out.push('\n');
            }
            out.push_str(&text);
            replaced_differs = text != piece;
            replaced += 1;
        }
        rest = &rest[end..];
    }
    // Tags: spaces removed; value tags (variables, names) resolved; the rest kept.
    let chars: Vec<char> = out.chars().collect();
    let mut tagged = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '<' {
            let Some(e) = chars[i..].iter().position(|&c| c == '>').map(|e| i + e) else {
                break;
            };
            let tag: String = chars[i..=e].iter().filter(|&&c| c != ' ').collect();
            match tag_index(&tag) {
                None => tagged.push_str(&tag),
                // The number between the tag's name and its last character; not a number: 0.
                Some(t) => {
                    let number: String = tag.chars().skip(VALUE_TAGS[t].chars().count()).collect();
                    let number = number.strip_suffix('>').unwrap_or(&number).parse().unwrap_or(0);
                    match t {
                        1 | 2 => tagged.push_str(&ctx.name(NameKind::Given, number)),
                        3 | 4 => tagged.push_str(&ctx.name(NameKind::Last, number)),
                        5 | 6 => tagged.push_str(&ctx.name(NameKind::Full, number)),
                        7 | 8 => tagged.push_str(&ctx.name(NameKind::Nick, number)),
                        _ => tagged.push_str(&ctx.variable(number)),
                    }
                }
            }
            i = e + 1;
        } else {
            tagged.push(chars[i]);
            i += 1;
        }
    }
    let mut s = tagged;
    for (long, short) in TAG_SHORT_FORMS {
        s = replace_ignore_case(&s, long, short);
    }
    s
}

/// Index of the value tag `tag` starts with (the tag must be longer than the prefix).
fn tag_index(tag: &str) -> Option<usize> {
    VALUE_TAGS
        .iter()
        .position(|t| t.len() < tag.len() && tag.get(..t.len()).is_some_and(|p| p.to_uppercase() == *t))
}

fn replace_ignore_case(s: &str, from: &str, to: &str) -> String {
    let lower = s.to_ascii_lowercase();
    let from_l = from.to_ascii_lowercase();
    let mut out = String::new();
    let mut last = 0;
    let mut pos = 0;
    while let Some(f) = lower[pos..].find(&from_l) {
        let at = pos + f;
        out.push_str(&s[last..at]);
        out.push_str(to);
        last = at + from.len();
        pos = last;
    }
    out.push_str(&s[last..]);
    out
}

/// A tag in the text at `i`. Returns whether it was a tag and the index to continue from.
fn text_tag(text: &[char], i: usize, ctx: &dyn TextContext, mode: u8, b: &mut Builder) -> (bool, usize) {
    let Some(end) = text[i..].iter().position(|&c| c == '>').map(|e| i + e) else {
        return (false, i);
    };
    if end < i + 3 {
        return (false, i);
    }
    let name: String = text[i..i + 3].iter().collect();
    let value: String = text[i + 3..end].iter().collect();
    let number = if value.is_empty() {
        None
    } else {
        match value.parse::<i32>() {
            Ok(n) => Some(n),
            Err(_) => return (false, i),
        }
    };
    let needs_number = matches!(name.as_str(), "<FO" | "<CO" | "<TP" | "<SP");
    let takes_none = matches!(name.as_str(), "<WA" | "<RE" | "<NW" | "<AD" | "<KU");
    match number {
        None if needs_number => return (false, i),
        Some(_) if takes_none => return (false, i),
        _ => {}
    }
    if ctx.chinese_or_korean() && !needs_number && !takes_none {
        return (false, i);
    }
    let next = end + 1;
    let n = number.unwrap_or(-1);
    match name.as_str() {
        "<WA" => b.text.result |= RESULT_WAIT,
        "<FO" => b.style = (n as u8).wrapping_sub(1),
        "<KU" => b.text.result |= RESULT_LIPS,
        "<AD" => {
            if mode & MODE_EXTENDED != 0 {
                b.text.result |= RESULT_WAIT;
            }
        }
        "<RE" => {
            if mode & MODE_LINE_FEED_RETURNS == 0 {
                b.line_break();
            }
        }
        "<CO" => b.color = n as u8,
        "<SP" => {
            let mut spd = if ctx.in_facility() { n * 5 - 5 } else { n * 4 - 4 };
            if ctx.western() {
                spd = (spd as f32 * ctx.western_speed_scale()) as i32;
            }
            b.speed = spd.min(i32::from(SPEED_INSTANT)) as u8;
        }
        "<NW" => b.text.result |= RESULT_NO_WAIT,
        "<TP" => b.tp = n as u8,
        // Not a tag of the font: the bracket is drawn and the scan skips past the tag (and the character after
        // it, as in the original).
        _ => return (false, end + 1),
    }
    b.new_run = true;
    (true, next)
}

impl MessageText {
    /// Advance the reveal by one tick (the original does this while drawing). Glyphs appear in order: each
    /// starts once all before it are fully shown and the previous one reached [`ALPHA_DELAY`]. Returns true
    /// when every glyph is fully shown.
    pub fn reveal(&mut self) -> bool {
        let mut all_shown = true;
        let mut prev: Option<(u8, u8)> = None; // previous glyph's alpha and tp (tp only across runs)
        for r in &mut self.runs {
            let mut first = true;
            for g in &mut r.glyphs {
                if all_shown {
                    let (prev_alpha, prev_tp) = match prev {
                        None => (ALPHA_FULL, 0),
                        Some((a, tp)) => (a, if first { tp } else { 0 }),
                    };
                    let advance = if prev_tp == 0 || prev_tp == g.tp {
                        prev_alpha >= ALPHA_DELAY
                    } else {
                        prev_alpha == ALPHA_FULL
                    };
                    if advance {
                        let step = if r.speed < SPEED_INSTANT {
                            (u32::from(r.speed) << 6) / g.width.max(1)
                        } else {
                            u32::from(r.speed)
                        } as u8;
                        if ALPHA_FULL - g.alpha.min(ALPHA_FULL) < step {
                            g.alpha = ALPHA_FULL;
                        } else {
                            g.alpha += step;
                        }
                    }
                }
                if g.alpha < ALPHA_FULL {
                    all_shown = false;
                }
                prev = Some((g.alpha, g.tp));
                first = false;
            }
        }
        all_shown
    }

    /// Show every run at once from now on.
    pub fn set_speed_instant(&mut self) {
        for r in &mut self.runs {
            r.speed = SPEED_INSTANT;
        }
    }

    /// The text lines as the message window shows them: each run starts with its colour's material, glyphs
    /// not fully shown are preceded by a zero-alpha tag. At most three lines.
    pub fn window_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        let mut cur = String::new();
        for (k, r) in self.runs.iter().enumerate() {
            let Some(first) = r.glyphs.first() else {
                return lines;
            };
            cur.push_str(&format!("<material=\"MsgFont{}\">", first.color));
            for g in &r.glyphs {
                if g.alpha != ALPHA_FULL {
                    cur.push_str("<alpha=#00>");
                }
                cur.push(g.ch);
            }
            match self.runs.get(k + 1) {
                Some(next) if next.line != r.line => {
                    lines.push(cur.replace('\t', ""));
                    cur.clear();
                    if lines.len() == 3 {
                        return lines;
                    }
                }
                Some(_) => {}
                None => {}
            }
        }
        if !cur.is_empty() && lines.len() < 3 {
            lines.push(cur.replace('\t', ""));
        }
        lines
    }

    /// Give every glyph colour `color`.
    pub fn set_color(&mut self, color: u8) {
        for g in self.runs.iter_mut().flat_map(|r| r.glyphs.iter_mut()) {
            g.color = color;
        }
    }

    /// Show every glyph fully.
    pub fn show_all(&mut self) {
        for g in self.runs.iter_mut().flat_map(|r| r.glyphs.iter_mut()) {
            g.alpha = ALPHA_FULL;
        }
    }

    /// The characters of run `i`.
    pub fn run_text(&self, i: usize) -> Option<String> {
        self.runs.get(i).map(|r| r.glyphs.iter().map(|g| g.ch).collect())
    }

    /// The characters of all glyphs.
    pub fn plain(&self) -> String {
        self.runs.iter().flat_map(|r| r.glyphs.iter().map(|g| g.ch)).collect()
    }

    /// Style, colour and transparency of the last glyph, and the last run's speed halved: the next page's
    /// start.
    pub fn carry_over(&self, previous: TextStart) -> TextStart {
        let mut s = previous;
        if let Some(r) = self.runs.last() {
            s.speed = r.speed >> 1;
            if let Some(g) = r.glyphs.last() {
                s.style = g.style;
                s.color = g.color;
                s.tp = g.tp;
            }
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Ctx;
    impl TextContext for Ctx {
        fn localize(&self, id: &str) -> String {
            match id {
                "<E601_L0000>" => "...A world.".to_string(),
                "<SPK>" => "Woman's Voice".to_string(),
                "<NAMES>" => "<NAME0>, <cname 1>, <NAME1N2>.".to_string(),
                _ => id.to_string(),
            }
        }
        fn western(&self) -> bool {
            true
        }
        fn chinese_or_korean(&self) -> bool {
            false
        }
        fn in_facility(&self) -> bool {
            false
        }
        fn name(&self, kind: NameKind, who: i32) -> String {
            format!("{kind:?}{who}")
        }
        fn field_id(&self) -> i32 {
            0
        }
        fn western_speed_scale(&self) -> f32 {
            1.8
        }
        fn word_wrap(&self, text: String, _: bool) -> String {
            text
        }
    }

    const START: TextStart = TextStart { style: 0, color: 0, tp: 0, speed: 0x80 };

    fn page() -> Vec<u8> {
        let mut p = vec![0xF2, 0x08, 0xFF, 0xFF, 0xF2, 0x07, 0x07, 0xFF];
        p.extend_from_slice(b"<E601_L0000>");
        p.extend_from_slice(&[0xF1, 0x04]);
        p
    }

    #[test]
    fn page_codes_become_one_waiting_run() {
        let t = analyze(&page(), START, &Ctx, true);
        assert_eq!(t.plain(), "...A world.");
        assert_eq!(t.result & RESULT_WAIT, RESULT_WAIT);
        assert_eq!(t.talk_tag, "<E601_L0000>");
        assert_eq!(t.runs.len(), 1);
        // Speed 7 → (7·4 − 4)·1.8 = 43, doubled for the run.
        assert_eq!(t.runs[0].speed, 86);
    }

    #[test]
    fn name_tags_and_codes_become_names() {
        let t = analyze(b"<NAMES>", START, &Ctx, true);
        assert_eq!(t.plain(), "Full0, Nick1, Last2.");
        assert_eq!(tag_index("<NAME0>"), Some(5));
    }

    #[test]
    fn glyphs_reveal_in_order() {
        let mut t = analyze(&page(), START, &Ctx, true);
        // Step (86 << 6) / 66 = 83: two ticks per glyph, the next one starting when the previous completes.
        assert!(!t.reveal());
        assert_eq!(t.runs[0].glyphs[0].alpha, 83);
        assert_eq!(t.runs[0].glyphs[1].alpha, 0);
        assert!(!t.reveal());
        assert_eq!(t.runs[0].glyphs[0].alpha, ALPHA_FULL);
        assert_eq!(t.runs[0].glyphs[1].alpha, 83);
        let lines = t.window_lines();
        assert_eq!(lines, vec!["<material=\"MsgFont0\">.<alpha=#00>.<alpha=#00>.<alpha=#00>A<alpha=#00> <alpha=#00>w<alpha=#00>o<alpha=#00>r<alpha=#00>l<alpha=#00>d<alpha=#00>.".to_string()]);
        // Glyph k completes on tick k + 2: 12 ticks for 11 glyphs.
        let mut ticks = 2;
        loop {
            ticks += 1;
            if t.reveal() {
                break;
            }
        }
        assert_eq!(ticks, 12);
        assert_eq!(t.window_lines(), vec!["<material=\"MsgFont0\">...A world.".to_string()]);
    }

    #[test]
    fn speaker_names_and_line_feeds() {
        let t = analyze(b"<SPK>", TextStart { style: 0, color: 3, tp: 0, speed: 8 }, &Ctx, false);
        assert_eq!(t.plain(), "Woman's Voice");
        assert_eq!(t.runs[0].glyphs[0].color, 3);
        // Two message ids (separated by a code) are separated by a line feed: two lines.
        let mut p = b"<SPK>".to_vec();
        p.extend_from_slice(&[0xF2, 0x07, 0x07, 0xFF]);
        p.extend_from_slice(b"<E601_L0000>");
        let t = analyze(&p, START, &Ctx, true);
        assert_eq!(t.window_lines().len(), 2);
        // Text outside message ids is not kept.
        assert_eq!(analyze(b"<SPK>ab", START, &Ctx, true).plain(), "Woman's Voice");
    }

    #[test]
    fn colour_tags_split_runs() {
        let mut p = vec![0xF2, 0x02, 0x05, 0xFF];
        p.extend_from_slice(b"<E601_L0000>");
        let t = analyze(&p, START, &Ctx, true);
        assert_eq!(t.runs.len(), 1);
        assert_eq!(t.runs[0].glyphs[0].color, 5);
        assert_eq!(t.carry_over(START).color, 5);
    }
}
