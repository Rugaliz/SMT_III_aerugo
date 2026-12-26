//! Where the settings are kept between runs: a file of the port's own.

use std::path::{Path, PathBuf};

use aerugo_sim::settings::{GROUPS, Settings, VALUES, Values};
use anyhow::{Context, Result, bail};

/// The file's first line.
const MARK: &str = "aerugo settings 1";
const FOLDER: &str = "aerugo-smt3";
const FILE: &str = "settings.txt";

/// `AERUGO_SETTINGS`, or the file in the user's folder of configurations (`%APPDATA%` on Windows, else `~/.config`).
pub fn path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("AERUGO_SETTINGS") {
        return Some(PathBuf::from(p));
    }
    let var = |name| std::env::var_os(name).map(PathBuf::from);
    let folder = if cfg!(windows) {
        var("APPDATA")?
    } else {
        var("XDG_CONFIG_HOME").or_else(|| Some(var("HOME")?.join(".config")))?
    };
    Some(folder.join(FOLDER).join(FILE))
}

/// What is kept.
#[derive(Debug, PartialEq)]
pub struct Kept {
    pub values: Values,
    /// Downloadable contents whose message was shown.
    pub contents: Vec<i32>,
}

fn parse(text: &str) -> Result<Kept> {
    let mut lines = text.lines();
    if lines.next() != Some(MARK) {
        bail!("not a settings file");
    }
    let mut values = [[0; VALUES]; GROUPS];
    for group in &mut values {
        let line = lines.next().context("the settings end early")?;
        for (v, text) in group.iter_mut().zip(line.split_whitespace()) {
            *v = text.parse().with_context(|| format!("{text:?} is not a setting"))?;
        }
    }
    let contents =
        lines.next().unwrap_or_default().split_whitespace().filter_map(|t| t.parse().ok()).collect();
    Ok(Kept { values, contents })
}

fn format(values: &Values, contents: &[i32]) -> String {
    let mut out = format!("{MARK}\n");
    for group in values {
        let used = group.iter().rposition(|&v| v != 0).map_or(0, |i| i + 1);
        let line: Vec<String> = group[..used].iter().map(i32::to_string).collect();
        out.push_str(&line.join(" "));
        out.push('\n');
    }
    let contents: Vec<String> = contents.iter().map(i32::to_string).collect();
    out.push_str(&contents.join(" "));
    out.push('\n');
    out
}

/// The kept settings, if there are any.
pub fn load(path: &Path) -> Option<Kept> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            log::error!("{}: {e}", path.display());
            return None;
        }
    };
    parse(&text).inspect_err(|e| log::error!("{}: {e:#}", path.display())).ok()
}

pub fn store(path: &Path, settings: &Settings, contents: &[i32]) -> Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).with_context(|| folder.display().to_string())?;
    }
    std::fs::write(path, format(&settings.kept, contents)).with_context(|| path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_settings_come_back() {
        let s = Settings::new(true);
        let kept = Kept { values: *s.kept, contents: vec![1, 10] };
        assert_eq!(parse(&format(&s.kept, &kept.contents)).unwrap(), kept);
        assert!(parse("else").is_err());
        assert!(parse(MARK).is_err());
    }
}
