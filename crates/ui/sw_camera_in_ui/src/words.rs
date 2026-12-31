//! What a camera is said to be, in words: its state, its format, its size an hour and what is wrong.

use sw_api::sw_camera_api::{CameraFormat, CameraInputOwned, CameraState};
use ve_theme::Tone;
use ve_theme::icons::ph;
use ww_si::exact_units::Unit as _;
use ww_si::exact_units::format::{Digits, Format};
use ww_si::exact_units::units::Byte;
use ww_si::{Bytes, Secs};

/// An hour.
const HOUR: Secs<u64> = Secs::new(3_600);
/// The digits of a size: three say enough.
const SIZE_DIGITS: u8 = 3;

/// How `state` is told: its glyph, its word, what the word means, and its tone.
pub(crate) fn state(state: CameraState) -> (&'static str, &'static str, &'static str, Tone) {
    match state {
        CameraState::Closed => (ph::PROHIBIT, "closed", "The camera sees nothing now.", Tone::Neutral),
        CameraState::Open => (ph::PULSE, "open", "The camera is on for the preview. Nothing is saved.", Tone::Good),
        CameraState::Recording => (ph::RECORD, "recording", "The camera's frames are being saved.", Tone::Crit),
        CameraState::Waiting => (
            ph::HOURGLASS,
            "waiting for it",
            "It recorded as it was unplugged, and goes on once it is back.",
            Tone::Warn,
        ),
        CameraState::Busy => (ph::LOCK, "in use", "Another program has the camera.", Tone::Warn),
        CameraState::NoAccess => (ph::LOCK, "no access", "The system does not let Scopewright open the camera.", Tone::Warn),
        CameraState::Absent => (ph::PLUGS, "not connected", "The computer does not see it.", Tone::Neutral),
        CameraState::Unknown(_) => (ph::PROHIBIT, "unknown", "A newer Scopewright knows this state.", Tone::Neutral),
    }
}

/// `rate`, in thousandths of a frame a second, as a person reads it: `30`, `29.97`.
// spirit-level: allow(exact-units-plain-number) as the contract's rate
pub(crate) fn rate(rate: u32) -> String {
    let text = format!("{:.2}", f64::from(rate) / 1e3);
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// `format` as a person reads it: `1920 × 1080 · 30 a second`.
pub(crate) fn format(format: &CameraFormat) -> String {
    let size = format!("{} × {}", format.width, format.height);
    if format.rate == 0 {
        size
    } else {
        format!("{size} · {} a second", rate(format.rate))
    }
}

/// What an hour takes at `second`: `13.0 GB an hour`.
pub(crate) fn hour(second: Bytes<u64>) -> String {
    let hour = second.get().saturating_mul(HOUR.get());
    let size = Format::new().digits(Digits::significant(SIZE_DIGITS)).value(hour, &Byte::EXPR);
    format!("{size} an hour")
}

/// What is said of `camera` while it sends fewer frames than its format has, as the light is dim.
pub(crate) fn dark(camera: &CameraInputOwned) -> Option<String> {
    let (now, asked) = (camera.rate_now.filter(|_| camera.is_dark)?, camera.format?.rate);
    // a measured rate is never the round number itself
    let whole = |rate: u32| (f64::from(rate) / 1e3).round();
    Some(format!("Too dark: {} instead of {} frames a second", whole(now), whole(asked)))
}

/// What is said of the frames of `camera` that are missing; `None` while all came.
pub(crate) fn lost(camera: &CameraInputOwned) -> Option<String> {
    let lost = camera.lost.get();
    match (lost, camera.is_loss_unknown) {
        (0, false) => None,
        (0, true) => Some("Frames were lost. The camera did not tell how many".to_owned()),
        (1, false) => Some("1 frame was lost. The timeline shows where".to_owned()),
        (lost, false) => Some(format!("{lost} frames were lost. The timeline shows where")),
        (lost, true) => Some(format!("At least {lost} frames were lost. The timeline shows where")),
    }
}

/// Why `camera` cannot be opened now; `None` when a click may open it.
pub(crate) fn why_not(camera: &CameraInputOwned) -> Option<String> {
    let said = || camera.why.as_ref().map(|why| why.as_str().to_owned());
    match camera.state {
        CameraState::Busy => Some(said().unwrap_or_else(|| "Another program uses this camera".to_owned())),
        CameraState::NoAccess => Some(said().unwrap_or_else(|| "The system does not let Scopewright use cameras".to_owned())),
        CameraState::Absent => Some("The camera is not connected".to_owned()),
        CameraState::Waiting => Some("The camera is not connected: its recording goes on once it is back".to_owned()),
        CameraState::Closed | CameraState::Open | CameraState::Recording | CameraState::Unknown(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rate_has_no_more_digits_than_it_needs() {
        assert_eq!([30_000, 29_970, 7_500].map(rate), ["30", "29.97", "7.5"]);
    }

    #[test]
    fn the_size_an_hour_is_told_from_a_second() {
        let told = hour(Bytes::new(3_600_000));
        assert!(told.contains("GB an hour"), "3.6 MB a second is 12.96 GB an hour: {told}");
    }
}
