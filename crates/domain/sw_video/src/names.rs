//! What the file of a film is called.

use std::path::{Path, PathBuf};
use sw_api_types::WallTime;

/// Longest part of a name that comes from the title, in characters.
const TITLE_MAX: usize = 60;

/// What a name ends in, before its number.
const ZONE: &str = " UTC";

/// Most films of one second; the last name is given again past it, and its film is then not begun.
const SAME_MAX: u32 = 100;

/// The path of a new film headed `title`, begun `at`: `Timeline 26dec2026 14-03-22 UTC.mp4` in `folder`, with a number
/// behind it where a film of that name is there or being made.
pub fn free_name(folder: &Path, title: &str, at: WallTime) -> PathBuf {
    let name = name(title, at);
    let is_free = |path: &Path| !path.exists() && !crate::film::part_of(path).exists();
    unused(folder, &name, is_free).unwrap_or_else(|| numbered(folder, &name, SAME_MAX))
}

/// The first path in `folder` that `is_free` for the film `name`: without a number, then with one; `None` where none is.
pub(crate) fn unused(folder: &Path, name: &str, is_free: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    (1..SAME_MAX).map(|number| numbered(folder, name, number)).find(|path| is_free(path))
}

/// The path of the film `name` that is the `number`th of that name.
fn numbered(folder: &Path, name: &str, number: u32) -> PathBuf {
    match number {
        1 => folder.join(format!("{name}.mp4")),
        _ => folder.join(format!("{name} ({number}).mp4")),
    }
}

/// Whether `name`, without its extension, ends as [free_name] ends one: in `UTC`, or in `UTC` and a number.
pub(crate) fn is_given(name: &str) -> bool {
    let number = |rest: &str| rest.strip_suffix(')').is_some_and(|number| number.parse::<u32>().is_ok());
    let first = name.rsplit_once(" (").filter(|(_, rest)| number(rest)).map_or(name, |(first, _)| first);
    first.ends_with(ZONE)
}

/// `title` without what a file system refuses, and the date.
fn name(title: &str, at: WallTime) -> String {
    let kept = |c: char| {
        if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') {
            c
        } else {
            '-'
        }
    };
    let title: String = title.trim().chars().take(TITLE_MAX).map(kept).collect();
    let title = if title.trim().is_empty() { "Film" } else { title.trim() };
    let at = jiff::Timestamp::from_nanosecond(i128::from(at.raw())).unwrap_or_default();
    let date = at.strftime("%d%b%Y %H-%M-%S").to_string().to_lowercase();
    format!("{title} {date}{ZONE}")
}

#[cfg(test)]
mod tests {
    use super::{free_name, is_given};
    use std::path::Path;
    use sw_api_types::WallTime;
    use ww_si::Nanos;

    #[test]
    fn a_name_has_the_title_and_the_date_and_is_not_given_twice() {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let at = WallTime::new(Nanos::new(1_798_293_802_000_000_000));
        let first = free_name(folder.path(), "../I2C: bus/1", at);
        assert_eq!(first.parent(), Some(folder.path()), "it stays in the folder");
        assert_eq!(first.file_name().and_then(|name| name.to_str()), Some("---I2C- bus-1 26dec2026 14-03-22 UTC.mp4"));
        std::fs::write(crate::film::part_of(&first), "").expect("a file");
        let second = free_name(folder.path(), "../I2C: bus/1", at);
        assert!(second.to_str().is_some_and(|name| name.ends_with("UTC (2).mp4")), "{second:?}");
        assert!(free_name(Path::new("/none"), " ", at).ends_with("Film 26dec2026 14-03-22 UTC.mp4"));
    }

    #[test]
    fn a_name_of_a_film_is_told_from_one_of_somebody_else() {
        assert!(is_given("Film 26dec2026 14-03-22 UTC"));
        assert!(is_given("Film 26dec2026 14-03-22 UTC (2)"));
        for other in ["holiday", "holiday (2)", "Film UTC (new)", ""] {
            assert!(!is_given(other), "{other}");
        }
    }
}
