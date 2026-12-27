//! What the file of a film is called.

use std::path::{Path, PathBuf};
use sw_api_types::WallTime;

/// Longest part of a name that comes from the title, in characters.
const TITLE_MAX: usize = 60;

/// Most films of one second; the last name is given again past it, and its film is then not begun.
const SAME_MAX: u32 = 100;

/// The path of a new film headed `title`, begun `at`: `Timeline 26dec2026 14-03-22 UTC.mp4` in `folder`, with a number
/// behind it where a film of that name is there or being made.
pub fn free_name(folder: &Path, title: &str, at: WallTime) -> PathBuf {
    let name = name(title, at);
    let path = |number: u32| match number {
        1 => folder.join(format!("{name}.mp4")),
        _ => folder.join(format!("{name} ({number}).mp4")),
    };
    let is_free = |path: &PathBuf| !path.exists() && !crate::film::part_of(path).exists();
    (1..SAME_MAX).map(path).find(is_free).unwrap_or_else(|| path(SAME_MAX))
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
    format!("{title} {date} UTC")
}

#[cfg(test)]
mod tests {
    use super::free_name;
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
}
