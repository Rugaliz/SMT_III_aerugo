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

/// The content messages: their size, the first one's label and where it is, and a message file's mark.
const CONTENT_BYTES: usize = 0x518;
const CONTENT_LABEL: &[u8] = b"msg_dlc_difficulty\0";
const CONTENT_LABEL_AT: usize = 0x90;
const MESSAGE_MARK: &[u8] = b"MSG1";
const MESSAGE_MARK_AT: usize = 8;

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

    /// The messages about new downloadable content: a message file among the data.
    pub fn content_messages(&self) -> Result<Vec<u8>> {
        let label = self.data.windows(CONTENT_LABEL.len()).position(|w| w == CONTENT_LABEL);
        let start = label.and_then(|l| l.checked_sub(CONTENT_LABEL_AT)).context("no content messages")?;
        let d = self.data.get(start..start + CONTENT_BYTES).context("content messages cut short")?;
        ensure!(d[MESSAGE_MARK_AT..].starts_with(MESSAGE_MARK), "content messages of another version");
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
