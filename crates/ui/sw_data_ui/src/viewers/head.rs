//! How large a picture is, from its first bytes alone: nothing is decoded to know it.

use ww_si::units::Pixel;
use ww_si::{Bytes, Count};

/// What a PNG begins with.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
/// What a JPEG begins with.
const JPEG: &[u8] = b"\xff\xd8";
/// The bytes a pixel takes once it is shown: red, green, blue and alpha.
const PIXEL_BYTES: u64 = 4;

/// The sides of a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Sides {
    /// From left to right.
    pub(super) width: Count<Pixel, u32>,
    /// From top to bottom.
    pub(super) height: Count<Pixel, u32>,
}

impl Sides {
    fn new(width: u32, height: u32) -> Option<Self> {
        (width > 0 && height > 0).then(|| Self { width: Count::new(width), height: Count::new(height) })
    }

    /// The longer one.
    pub(super) fn longer(self) -> Count<Pixel, u32> {
        self.width.max(self.height)
    }

    /// What its pixels take in memory.
    pub(super) fn memory(self) -> Bytes<u64> {
        let pixels = u64::from(self.width.get()).saturating_mul(u64::from(self.height.get()));
        Bytes::new(pixels.saturating_mul(PIXEL_BYTES))
    }
}

impl core::fmt::Display for Sides {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{} × {} px", self.width.get(), self.height.get())
    }
}

/// The sides that `head`, the first bytes of a PNG or a JPEG, says; `None` where it says none.
pub(super) fn sides_of(head: &[u8]) -> Option<Sides> {
    if head.starts_with(PNG) {
        return png(head);
    }
    head.starts_with(JPEG).then(|| jpeg(head)).flatten()
}

/// A PNG's first chunk is its header, which begins with the sides.
fn png(head: &[u8]) -> Option<Sides> {
    (head.get(12..16)? == b"IHDR").then_some(())?;
    Sides::new(four(head, 16)?, four(head, 20)?)
}

/// A JPEG is a row of segments, and one of them, the frame header, says the sides. A decoder may take a later one, so the
/// largest before the pixels counts.
fn jpeg(head: &[u8]) -> Option<Sides> {
    let mut largest: Option<Sides> = None;
    let mut at = JPEG.len();
    while let Some(marker) = marker_at(head, &mut at) {
        match marker {
            // no length follows these
            0x01 | 0xd0..=0xd7 => continue,
            // the end, or the pixels
            0xd9 | 0xda => break,
            0xc4 | 0xc8 | 0xcc => {}
            0xc0..=0xcf => {
                let sides = two(head, at + 5).zip(two(head, at + 3)).and_then(|(width, height)| Sides::new(width, height));
                largest = [largest, sides].into_iter().flatten().max_by_key(|sides| sides.memory());
            }
            _ => {}
        }
        let Some(length) = two(head, at) else { break };
        // the length counts itself, so each turn moves on
        at += (length as usize).max(2);
    }
    largest
}

/// The marker at `at`, which then stands behind it; `None` at the end, and where no marker is.
fn marker_at(head: &[u8], at: &mut usize) -> Option<u8> {
    (*head.get(*at)? == 0xff).then_some(())?;
    // any number of 0xff may stand before the marker
    while *head.get(*at)? == 0xff {
        *at += 1;
    }
    let marker = *head.get(*at)?;
    *at += 1;
    Some(marker)
}

fn two(head: &[u8], at: usize) -> Option<u32> {
    let bytes = head.get(at..)?.first_chunk::<2>()?;
    Some(u32::from(u16::from_be_bytes(*bytes)))
}

fn four(head: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(*head.get(at..)?.first_chunk::<4>()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sides(width: u32, height: u32) -> Option<Sides> {
        Sides::new(width, height)
    }

    /// A frame header of a JPEG.
    fn frame(width: u16, height: u16) -> Vec<u8> {
        let mut segment = vec![0xff, 0xc0, 0, 11, 8];
        segment.extend(height.to_be_bytes());
        segment.extend(width.to_be_bytes());
        segment.extend([1, 1, 0x11, 0]);
        segment
    }

    #[test]
    fn a_png_says_its_sides_in_its_first_chunk() {
        let mut head = PNG.to_vec();
        head.extend(b"\0\0\0\x0dIHDR");
        head.extend(9_000_u32.to_be_bytes());
        head.extend(40_u32.to_be_bytes());
        assert_eq!(sides_of(&head), sides(9_000, 40));
        assert_eq!(sides_of(&head[..20]), None, "cut");
    }

    #[test]
    fn a_jpeg_says_them_behind_its_other_segments() {
        let mut head = JPEG.to_vec();
        head.extend([0xff, 0xe1, 0, 6, 0xff, 0xc0, 1, 2]);
        head.extend([0xff, 0xff]);
        head.extend(&frame(640, 480)[1..]);
        assert_eq!(sides_of(&head), sides(640, 480), "a small picture inside another segment does not count");
        head.extend(frame(5_000, 4_000));
        assert_eq!(sides_of(&head), sides(5_000, 4_000), "the largest counts");
    }

    #[test]
    fn a_damaged_head_says_none_and_ends() {
        assert_eq!(sides_of(b"\xff\xd8\xff\xe1\0\0\xff\xe1\0\0"), None);
        assert_eq!(sides_of(b"\xff\xd8\xff\xff\xff"), None);
        assert_eq!(sides_of(b"GIF89a"), None);
        assert_eq!(sides_of(b""), None);
    }
}
