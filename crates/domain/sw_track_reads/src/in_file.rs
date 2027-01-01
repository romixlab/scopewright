//! The name that a track of a file is bound by, which has no device: the name of the file stands for it (FILE-31).

use sw_api_types::{ROLE_MAX, RoleOwned, SourceRefOwned};
use sw_items::tape::FILE_DIMENSION;
use ww_api::prelude::MaxLen;

/// Letters of the digest that tells two names apart which would read the same, with the sign before it.
const DIGEST_LETTERS: usize = 9;

/// The source that the track `label` of a file is found by: the name of its file without its ending, as a role may be
/// written, and its label. `dimension` gives a dimension of the track; `None` for a track of no file, and for a label longer
/// than a source holds.
#[must_use]
pub fn source_in_file<'d>(dimension: impl Fn(&str) -> Option<&'d str>, label: &str) -> Option<SourceRefOwned> {
    let role = role_of(dimension(FILE_DIMENSION)?);
    Some(SourceRefOwned {
        role: RoleOwned(MaxLen::new(role).ok()?),
        path: MaxLen::new(label.to_owned()).ok()?,
    })
}

/// The file name `file` as a role: letters and digits stay, anything else is a `-`. A name that is cut, or that has letters a role
/// has not, ends in a digest of it, so that no two files are taken for one.
fn role_of(file: &str) -> String {
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    let stem = if stem.is_empty() { file } else { stem };
    let letter = |letter: char| {
        if letter.is_ascii_alphanumeric() || letter == '_' {
            letter
        } else {
            '-'
        }
    };
    let role: String = stem.chars().map(letter).collect();
    if !role.is_empty() && stem.is_ascii() && role.len() <= ROLE_MAX {
        return role;
    }
    let kept: String = role.chars().take(ROLE_MAX.saturating_sub(DIGEST_LETTERS)).collect();
    format!("{kept}-{:08x}", digest(stem))
}

/// The FNV-1a digest of `text`, the same in every build: a binding is kept with the project.
fn digest(text: &str) -> u32 {
    text.bytes()
        .fold(0x811c_9dc5, |digest: u32, byte| (digest ^ u32::from(byte)).wrapping_mul(0x0100_0193))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::role_is_valid;

    fn role(file: &str) -> String {
        let source = source_in_file(|name| (name == FILE_DIMENSION).then_some(file), "imu.x").expect("a track of a file");
        assert!(role_is_valid(source.role.0.as_str()), "{source:?}");
        assert_eq!(source.path.as_str(), "imu.x");
        source.role.0.as_str().to_owned()
    }

    #[test]
    fn the_name_of_the_file_stands_for_the_device() {
        assert_eq!(role("arm_log.mcap"), "arm_log");
        assert_eq!(role("arm 2026-12-30.run.mcap"), "arm-2026-12-30-run");
        assert_eq!(source_in_file(|_| None, "imu.x"), None, "a track of no file");
        let long = "x".repeat(200);
        assert_eq!(source_in_file(|_| Some("arm.mcap"), &long), None, "a label no source holds");
    }

    #[test]
    fn two_files_never_read_as_one() {
        let long = |end: &str| role(&format!("{}{end}.mcap", "a-very-long-name-of-a-log-of-a-robot-"));
        assert_ne!(long("1"), long("2"));
        assert_ne!(role("рука.mcap"), role("нога.mcap"));
        let _valid = role(".mcap");
    }
}
