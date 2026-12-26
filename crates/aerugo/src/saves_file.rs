//! The port's own file of saved games, in the original's format. The original's file is never written.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use aerugo_sim::save::SaveFile;
use anyhow::{Context, Result};

const FILE: &str = "saves.sav";

/// `AERUGO_SAVES`, or the file beside the settings.
pub fn path(settings: Option<&Path>) -> Option<PathBuf> {
    match std::env::var_os("AERUGO_SAVES") {
        Some(p) => Some(PathBuf::from(p)),
        None => Some(settings?.with_file_name(FILE)),
    }
}

/// The saved games, if there are any.
pub fn load(path: &Path) -> Result<Option<SaveFile>> {
    match std::fs::read(path) {
        Ok(d) => Ok(Some(SaveFile::open(&d).with_context(|| path.display().to_string())?)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| path.display().to_string()),
    }
}

/// Change the file (a new one if there is none; one that can't be read is left alone). It is written beside and then
/// put in place, so that a failure leaves the old one.
pub fn change(path: &Path, change: impl FnOnce(&mut SaveFile)) -> Result<()> {
    let mut file = load(path)?.unwrap_or_else(SaveFile::empty);
    change(&mut file);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).with_context(|| folder.display().to_string())?;
    }
    let new = path.with_extension("new");
    std::fs::write(&new, file.to_bytes()).with_context(|| new.display().to_string())?;
    std::fs::rename(&new, path).with_context(|| path.display().to_string())
}

/// Take the saved games of the file `from` (only read) into the free places of the port's own at `own`: how many were
/// taken, and how many found none.
pub fn import(from: &Path, own: &Path) -> Result<(usize, usize)> {
    let other = load(from)?.with_context(|| format!("{}: no such file", from.display()))?;
    let mut done = (0, 0);
    change(own, |f| done = f.take_in(&other))?;
    Ok(done)
}

/// Now, as the original counts time: 100 ns steps since the year 1, by the local clock.
pub fn now() -> i64 {
    const TO_1970: i64 = 719_162;
    const SECOND: i64 = 10_000_000;
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let part = i64::from(since.subsec_nanos()) / 100;
    let local = aerugo_platform::local_time().map(|[year, month, day, hour, minute, second]| {
        let day = days(year.into(), month.into(), day.into()) + TO_1970;
        ((day * 24 + i64::from(hour)) * 60 + i64::from(minute)) * 60 + i64::from(second)
    });
    local.unwrap_or(TO_1970 * 86400 + since.as_secs() as i64) * SECOND + part
}

/// Days from 1970 to a date.
fn days(year: i64, month: i64, day: i64) -> i64 {
    // Years from March on, so that a leap day comes last.
    let y = if month < 3 { year - 1 } else { year };
    let before = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    365 * y + y / 4 - y / 100 + y / 400 + before - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_counted_in_days() {
        assert_eq!((days(1970, 1, 1), days(2000, 3, 1), days(2024, 12, 31)), (0, 11_017, 20_088));
    }

    #[test]
    fn a_file_is_made_and_changed() {
        let folder = std::env::temp_dir().join(format!("aerugo-saves-{}", std::process::id()));
        let path = folder.join("a.sav");
        assert!(load(&path).unwrap().is_none());
        change(&path, |f| f.contents = vec![2]).unwrap();
        change(&path, |f| f.contents.push(9)).unwrap();
        assert_eq!(load(&path).unwrap().unwrap().contents, [2, 9]);
        // What is no save file stays as it is.
        std::fs::write(&path, b"other").unwrap();
        assert!(change(&path, |_| {}).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"other");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
