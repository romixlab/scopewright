//! Any bytes as a link, for the fuzz target `place` and the replay of its corpus.

use sw_address::{ADDRESS_MAX, NAME_MAX, NOTES_MAX, Place, System, check_path, read};

/// Reads bytes as a link; the place it names.
///
/// # Panics
///
/// When a limit is passed, when a link written of the place names another one, or when a path is let through that leads to
/// another computer: what the fuzzer looks for.
pub fn check(data: &[u8]) -> Option<Place> {
    let text = std::str::from_utf8(data).ok()?;
    let read_first = read(text).ok()?;
    assert!(read_first.notes.len() <= NOTES_MAX, "too many notes");
    let place = read_first.place;
    assert!(place.name.len() <= NAME_MAX, "a name too long");
    let written = place.text();
    assert!(written.len() <= ADDRESS_MAX, "a link too long");
    assert!(written.bytes().all(|byte| byte.is_ascii_graphic()), "a link that a chat breaks: {written}");
    let again = read(&written).expect("a link written is read");
    assert_eq!(again.place, place, "the place changed on the way");
    if let Some(path) = &place.path {
        for system in [System::Unix, System::Windows] {
            let is_far = path.starts_with(r"\\") || path.starts_with("//");
            assert!(!is_far || check_path(path, system).is_err(), "a path to another computer: {path}");
        }
    }
    Some(place)
}
