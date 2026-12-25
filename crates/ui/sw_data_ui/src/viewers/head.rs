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
    // spirit-level: allow(exact-units-bounds) a file may say any width; the bound found is that of a plot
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

/// A JPEG is a row of segments, and one of them, the frame header, says the sides. A decoder may take a later one, so
/// the largest before the pixels counts.
fn jpeg(head: &[u8]) -> Option<Sides> {
    let of_frame = |(marker, data): (u8, &[u8])| {
        let is_frame = matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc);
        let (width, height) = is_frame.then(|| two(data, 3).zip(two(data, 1))).flatten()?;
        Sides::new(width, height)
    };
    segments(head).filter_map(of_frame).max_by_key(|sides| sides.memory())
}

/// The segments of a JPEG before its pixels: the marker of each, and what it holds as far as `head` goes.
fn segments(head: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    let mut at = JPEG.len();
    core::iter::from_fn(move || {
        loop {
            let marker = marker_at(head, &mut at)?;
            match marker {
                // no length follows these
                0x01 | 0xd0..=0xd7 => {}
                // the end, or the pixels
                0xd9 | 0xda => return None,
                _ => {
                    // the length counts itself, so each turn moves on
                    let length = (two(head, at)? as usize).max(2);
                    let data = head.get(at + 2..head.len().min(at + length)).unwrap_or_default();
                    at += length;
                    return Some((marker, data));
                }
            }
        }
    })
}

/// Whether the camera noted in `file`, a JPEG, that the picture is to be turned or mirrored to stand as it was taken.
pub(super) fn is_turned(file: &[u8]) -> bool {
    let notes = |(marker, data): (u8, &'_ [u8])| (marker == 0xe1).then(|| orientation(data)).flatten();
    file.starts_with(JPEG) && segments(file).find_map(notes).is_some_and(|orientation| matches!(orientation, 2..=8))
}

/// The orientation that `data`, the notes of a camera in the form of Exif, says: 1 for a picture that stands already.
fn orientation(data: &[u8]) -> Option<u16> {
    /// The number the orientation goes by.
    const ORIENTATION: u16 = 0x0112;
    /// How long an entry of the list is, in bytes.
    const ENTRY_BYTES: usize = 12;
    let notes = data.strip_prefix(b"Exif\0\0")?;
    let (order, list) = first_list(notes)?;
    let entries = list.get(2..)?.chunks_exact(ENTRY_BYTES).take(usize::from(order.short(list)?));
    let mut found = entries.filter(|entry| order.short(entry) == Some(ORIENTATION));
    order.short(found.next()?.get(8..)?)
}

/// The first list of what a camera noted, and the order of the bytes in it.
fn first_list(notes: &[u8]) -> Option<(Order, &[u8])> {
    let order = Order::of(notes)?;
    let from = order.long(notes.get(4..)?)?;
    Some((order, notes.get(from as usize..)?))
}

/// The order of the bytes in the numbers a camera noted.
#[derive(Debug, Clone, Copy)]
enum Order {
    Little,
    Big,
}

impl Order {
    /// The order that `notes` name at their start.
    fn of(notes: &[u8]) -> Option<Self> {
        match notes.first_chunk::<2>()? {
            b"II" => Some(Self::Little),
            b"MM" => Some(Self::Big),
            _ => None,
        }
    }

    /// The number in the first two bytes of `bytes`.
    fn short(self, bytes: &[u8]) -> Option<u16> {
        let bytes = *bytes.first_chunk::<2>()?;
        Some(match self {
            Self::Little => u16::from_le_bytes(bytes),
            Self::Big => u16::from_be_bytes(bytes),
        })
    }

    /// The number in the first four bytes of `bytes`.
    fn long(self, bytes: &[u8]) -> Option<u32> {
        let (first, second) = (self.short(bytes)?, self.short(bytes.get(2..)?)?);
        let (high, low) = match self {
            Self::Little => (second, first),
            Self::Big => (first, second),
        };
        Some(u32::from(high) << 16 | u32::from(low))
    }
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
    fn a_camera_says_that_its_picture_is_to_be_turned() {
        let noted = |orientation: u8, little: bool| {
            let mut notes = b"Exif\0\0".to_vec();
            if little {
                notes.extend(b"II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0");
                notes.extend([orientation, 0, 0, 0]);
            } else {
                notes.extend(b"MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01");
                notes.extend([0, orientation, 0, 0]);
            }
            let mut file = JPEG.to_vec();
            file.extend([0xff, 0xe1, 0, notes.len() as u8 + 2]);
            file.extend(&notes);
            file.extend(frame(40, 30));
            file
        };
        for little in [true, false] {
            assert!(is_turned(&noted(6, little)));
            assert!(!is_turned(&noted(1, little)));
            assert!(!is_turned(&noted(200, little)), "no orientation there is");
            assert_eq!(sides_of(&noted(6, little)), sides(40, 30));
        }
        assert!(!is_turned(b"\xff\xd8\xff\xe1\0\x0aExif\0\0II"), "cut");
        assert!(!is_turned(PNG));
    }

    #[test]
    fn a_damaged_head_says_none_and_ends() {
        assert_eq!(sides_of(b"\xff\xd8\xff\xe1\0\0\xff\xe1\0\0"), None);
        assert_eq!(sides_of(b"\xff\xd8\xff\xff\xff"), None);
        assert_eq!(sides_of(b"GIF89a"), None);
        assert_eq!(sides_of(b""), None);
    }
}
