//! Lengths, sizes and names as the chip and the notes write them.

use std::time::Duration;
use sw_api::sw_picture_api::video::{ClipEnd, ClipSpan};
use ww_si::Bytes;

/// The biggest file a comment on GitHub takes on the free plan.
const GITHUB_MAX: Bytes<u64> = Bytes::new(10_000_000);

/// `length` in whole seconds, as "0:42" or "1:02:03".
pub(crate) fn clock(length: ClipSpan) -> String {
    let whole = Duration::from_nanos(length.get()).as_secs();
    let (hours, minutes, seconds) = (whole / 3600, whole / 60 % 60, whole % 60);
    if hours == 0 {
        format!("{minutes}:{seconds:02}")
    } else {
        format!("{hours}:{minutes:02}:{seconds:02}")
    }
}

/// `bytes` as "9.1 MB": with a decimal below ten, never rounded up.
pub(crate) fn size(bytes: Bytes<u64>) -> String {
    let bytes = bytes.get();
    let units = [(1_000_000_000, "GB"), (1_000_000, "MB"), (1_000, "kB")];
    let Some((unit, name)) = units.into_iter().find(|(unit, _)| bytes >= *unit) else {
        return format!("{bytes} B");
    };
    let (whole, tenth) = (bytes / unit, bytes % unit / (unit / 10));
    if whole < 10 {
        format!("{whole}.{tenth} {name}")
    } else {
        format!("{whole} {name}")
    }
}

/// What a file of `bytes` is too big for.
pub(crate) fn too_big(bytes: Bytes<u64>) -> Option<&'static str> {
    (bytes > GITHUB_MAX).then_some("Too big for a GitHub comment on the free plan (10 MB)")
}

/// Why a film ended that the person did not stop.
pub(crate) fn ended(end: ClipEnd) -> Option<&'static str> {
    match end {
        ClipEnd::Done | ClipEnd::Stopped => None,
        ClipEnd::Longest => Some("It reached the length it was given"),
        ClipEnd::Frames => Some("It reached the most frames a video holds"),
        ClipEnd::Disk => Some("It ended because the disk is nearly full"),
        ClipEnd::TileGone => Some("It ended because what it showed was closed"),
        ClipEnd::ProjectClosed => Some("It ended because the project was closed"),
        ClipEnd::CallerGone => Some("It ended because the program that began it ended"),
        ClipEnd::Unknown(_) => Some("It ended for a reason this version does not know"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_length_is_told_in_whole_seconds() {
        let told = [0, 12_900_000_000, 61_000_000_000, 3_723_000_000_000].map(|nanos| clock(ClipSpan::new(nanos)));
        assert_eq!(told, ["0:00", "0:12", "1:01", "1:02:03"]);
    }

    #[test]
    fn a_size_is_never_told_as_more_than_it_is() {
        let told = [999, 3_490_000, 9_990_000, 12_999_999, 10 << 30].map(|bytes| size(Bytes::new(bytes)));
        assert_eq!(told, ["999 B", "3.4 MB", "9.9 MB", "12 MB", "10 GB"]);
    }

    #[test]
    fn a_file_over_the_limit_is_too_big_for_a_comment() {
        assert_eq!(too_big(Bytes::new(10_000_000)), None);
        assert!(too_big(Bytes::new(10_000_001)).is_some());
    }
}
