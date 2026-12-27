//! Any bytes as the two files, for the fuzz target `board` and the replay of its corpus.

use sw_pcb::{Area, Picture, Point, read};

/// Reads bytes as a snapshot and, after the first byte 0, a picture file.
///
/// # Panics
///
/// When a picture has a place that cannot be drawn: what the fuzzer looks for.
pub fn check(data: &[u8]) -> Option<Picture> {
    let text = std::str::from_utf8(data).ok()?;
    let picture = match text.split_once('\0') {
        Some((board, names)) => read(board, Some(names)),
        None => read(text, None),
    };
    let picture = picture.ok()?;
    let is_place = |p: &Point| p.x.is_finite() && p.y.is_finite();
    let is_area = |area: &Area| is_place(&area.min) && is_place(&area.max) && area.min.x <= area.max.x && area.min.y <= area.max.y;
    assert!(picture.outline.len() > 2, "a board without an inside");
    assert!(picture.outline.iter().all(is_place), "an edge at no place");
    assert!(picture.cutouts.iter().flatten().all(is_place), "a cutout at no place");
    assert!(picture.holes.iter().all(|hole| is_place(&hole.at)), "a hole at no place");
    assert!(picture.small.iter().all(is_area), "a small part at no place");
    for part in &picture.parts {
        assert!(is_area(&part.body), "{} is at no place", part.reference);
        assert!(
            part.outline.iter().chain(part.lines.iter().flatten()).all(is_place),
            "{} has a line at no place",
            part.reference
        );
        assert!(part.pins.iter().all(|pin| !pin.pads.is_empty()), "{} has a pin without a pad", part.reference);
        assert!(part.pins.iter().flat_map(|pin| &pin.pads).all(is_area), "{} has a pad at no place", part.reference);
    }
    Some(picture)
}
