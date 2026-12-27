//! The game's texts that are not in its message tables. They are read from its installation, by number.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

/// What the file starts with: its mark and version.
const MARK: [u8; 8] = [0xAF, 0x1B, 0xB1, 0xFA, 24, 0, 0, 0];
/// Where the start of the list and its size, and the start of the texts, are.
const LIST: usize = 8;
const LIST_BYTES: usize = 12;
const TEXTS: usize = 16;
/// An entry: the text's length and place.
const ENTRY_BYTES: usize = 8;
/// How many there are; in another version of the game the numbers are others.
const COUNT: usize = 35171;

/// A message file's mark, where it is, and how far at most the first label is from it.
const MESSAGE_HEADER: usize = 0x100;
const MESSAGE_MARK: &[u8] = b"MSG1";
const MESSAGE_MARK_AT: usize = 8;
/// A script file's mark (as far into it as a message file's).
const SCRIPT_MARK: &[u8] = b"FLW0";
/// Its sections: how many, where their entries start (kind, item size, items, place) and an entry's size.
const SECTION_COUNT_AT: usize = 16;
const SECTIONS_AT: usize = 32;
const SECTION_BYTES: usize = 16;

pub struct FixedTexts {
    data: Vec<u8>,
}

impl std::fmt::Debug for FixedTexts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FixedTexts({COUNT})")
    }
}

/// Files below `dir`, at most `depth` folders down.
fn files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        match e.file_type() {
            Ok(t) if t.is_dir() && depth > 0 => files(&path, depth - 1, out),
            Ok(t) if t.is_file() && path.extension().is_some_and(|x| x == "dat") => out.push(path),
            _ => {}
        }
    }
}

fn starts_with_mark(path: &Path) -> bool {
    use std::io::Read;
    let mut b = [0; MARK.len()];
    std::fs::File::open(path).is_ok_and(|mut f| f.read_exact(&mut b).is_ok()) && b == MARK
}

impl FixedTexts {
    /// Read them from the installation `game`.
    pub fn open(game: &Path) -> Result<Self> {
        let mut found = Vec::new();
        files(&game.join("smt3hd_Data"), 2, &mut found);
        let path = found.into_iter().find(|p| starts_with_mark(p)).context("no file of fixed texts")?;
        let t = Self { data: std::fs::read(&path).with_context(|| path.display().to_string())? };
        ensure!(t.at(LIST_BYTES)? == COUNT * ENTRY_BYTES, "fixed texts of another version of the game");
        Ok(t)
    }

    /// The message file among the data whose first message is labelled `label`.
    pub fn messages(&self, label: &str) -> Result<Vec<u8>> {
        let want = format!("{label}\0");
        let found = self.data.windows(want.len()).position(|w| w == want.as_bytes());
        let label = found.with_context(|| format!("no messages {want:?}"))?;
        let from = label.saturating_sub(MESSAGE_HEADER);
        let mark = self.data[from..label].windows(MESSAGE_MARK.len()).rposition(|w| w == MESSAGE_MARK);
        let start = mark.and_then(|m| (from + m).checked_sub(MESSAGE_MARK_AT)).context("no message file")?;
        let d = self.data.get(start..start + self.at(start + 4)?).context("message file cut short")?;
        Ok(d.to_vec())
    }

    /// The enemies' script file `n` among the data (0 the usual one, 1 the second).
    pub fn enemy_scripts(&self, n: usize) -> Result<Vec<u8>> {
        let marks = self.data.windows(SCRIPT_MARK.len()).enumerate();
        let mark = marks.filter(|(_, w)| *w == SCRIPT_MARK).map(|(i, _)| i).nth(n);
        let start = mark.and_then(|m| m.checked_sub(MESSAGE_MARK_AT)).context("no script file")?;
        // The strings come after what the file's size counts: up to the end of its last section.
        let mut size = self.at(start + 4)?;
        for section in 0..self.at(start + SECTION_COUNT_AT)? {
            let s = start + SECTIONS_AT + section * SECTION_BYTES;
            size = size.max(self.at(s + 12)? + self.at(s + 4)? * self.at(s + 8)?);
        }
        let d = self.data.get(start..start + size).context("script file cut short")?;
        Ok(d.to_vec())
    }

    /// The game's message file `n`, in the order they are kept.
    pub fn message_file(&self, n: usize) -> Result<Vec<u8>> {
        let marks = self.data.windows(MESSAGE_MARK.len()).enumerate();
        let mark = marks.filter(|(_, w)| *w == MESSAGE_MARK).map(|(i, _)| i).nth(n);
        let start = mark.and_then(|m| m.checked_sub(MESSAGE_MARK_AT)).context("no message file")?;
        let d = self.data.get(start..start + self.at(start + 4)?).context("message file cut short")?;
        Ok(d.to_vec())
    }

    fn at(&self, o: usize) -> Result<usize> {
        let b = self.data.get(o..o + 4).context("fixed texts cut short")?;
        Ok(u32::from_le_bytes(b.try_into()?) as usize)
    }

    /// Text `n`.
    pub fn get(&self, n: usize) -> Result<String> {
        ensure!(n < COUNT, "there is no fixed text {n}");
        let entry = self.at(LIST)? + n * ENTRY_BYTES;
        let (length, start) = (self.at(entry)?, self.at(TEXTS)? + self.at(entry + 4)?);
        let b = self.data.get(start..start + length).context("fixed texts cut short")?;
        Ok(String::from_utf8_lossy(b).into_owned())
    }
}
