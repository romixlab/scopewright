//! The boxes of an MP4 file: a length, a name, and what is inside, which may be boxes again.

use super::CONTAINER;
use crate::error::SoundFileError;
use crate::input::{Input, be32, be64, field};
use exact_units::Bytes;

/// Most boxes looked at in one box.
const BOXES_MAX: usize = 1024;

/// A box: its name, and where its inside begins and ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Found {
    pub(super) name: [u8; 4],
    from: Bytes<u64>,
    to: Bytes<u64>,
}

impl Found {
    /// A file of `len`, whose boxes stand in none.
    pub(super) const fn whole(len: Bytes<u64>) -> Self {
        Self { name: [0; 4], from: Bytes::new(0), to: len }
    }

    /// The same without the first `len` bytes of its inside.
    pub(super) fn after(self, len: u64) -> Self {
        Self { from: Bytes::new(self.from.get().saturating_add(len)), ..self }
    }

    /// Bytes of its inside.
    fn len(self) -> u64 {
        self.to.get().saturating_sub(self.from.get())
    }
}

/// The box at `at` of `input`, inside one that ends at `to`; none where that is over.
fn at(input: &mut Input, at: u64, to: u64) -> Result<Option<Found>, SoundFileError> {
    if at.saturating_add(8) > to {
        return Ok(None);
    }
    let Some(head) = input.array::<8>(Bytes::new(at))? else {
        return Ok(None);
    };
    let (Some(len), Some(name)) = (be32(&head, 0), field(&head, 4)) else {
        return Ok(None);
    };
    let (head_len, len) = match len {
        // it goes on to the end
        0 => (8, to - at),
        1 => {
            let Some(len) = input.array::<8>(Bytes::new(at.saturating_add(8)))?.and_then(|len| be64(&len, 0)) else {
                return Ok(None);
            };
            (16, len)
        }
        len => (8, u64::from(len)),
    };
    if len < head_len {
        return Ok(None);
    }
    let end = at.saturating_add(len).min(to);
    Ok(Some(Found {
        name,
        from: Bytes::new((at + head_len).min(end)),
        to: Bytes::new(end),
    }))
}

/// The boxes inside `within`: at most [BOXES_MAX].
pub(super) fn boxes(input: &mut Input, within: Found) -> Result<Vec<Found>, SoundFileError> {
    let (mut next, mut all) = (within.from.get(), Vec::new());
    while all.len() < BOXES_MAX {
        let Some(found) = at(input, next, within.to.get())? else { break };
        next = found.to.get();
        all.push(found);
    }
    Ok(all)
}

/// The first box called `name` inside `within`.
pub(super) fn child(input: &mut Input, within: Found, name: [u8; 4]) -> Result<Option<Found>, SoundFileError> {
    let mut next = within.from.get();
    for _ in 0..BOXES_MAX {
        let Some(found) = at(input, next, within.to.get())? else { break };
        if found.name == name {
            return Ok(Some(found));
        }
        next = found.to.get();
    }
    Ok(None)
}

/// The first `max` bytes of the inside of `found`.
pub(super) fn read(input: &mut Input, found: Found, max: Bytes<u32>) -> Result<Vec<u8>, SoundFileError> {
    let mut bytes = Vec::new();
    input.read(found.from, Bytes::new(found.len().min(u64::from(max.get())) as u32), &mut bytes)?;
    Ok(bytes)
}

/// The inside of the first box called `name` in `within`: an error for one longer than `max`.
pub(super) fn read_child(input: &mut Input, within: Found, name: [u8; 4], max: Bytes<u32>) -> Result<Option<Vec<u8>>, SoundFileError> {
    let Some(found) = child(input, within, name)? else {
        return Ok(None);
    };
    if found.len() > u64::from(max.get()) {
        return Err(SoundFileError::TooLong { container: CONTAINER, max });
    }
    read(input, found, max).map(Some)
}

/// The first box called `name` in `bytes`, which hold boxes.
pub(super) fn inside(bytes: &[u8], name: [u8; 4]) -> Option<&[u8]> {
    let mut rest = bytes;
    loop {
        let len = be32(rest, 0)? as usize;
        let found = rest.get(8..len.min(rest.len()))?;
        if field(rest, 4) == Some(name) {
            return Some(found);
        }
        rest = rest.get(len..)?;
    }
}

#[cfg(test)]
mod tests {
    use super::{Found, boxes, child, inside};
    use crate::input::Input;
    use std::io::Cursor;

    #[test]
    fn boxes_are_walked_and_a_length_that_lies_ends_them() {
        let bytes = b"\0\0\0\x0aaaaaxy\0\0\0\x01bbbb\0\0\0\0\0\0\0\x11z\0\0\0\xffccccq";
        let mut input = Input::new(Box::new(Cursor::new(bytes))).expect("opens");
        let whole = Found::whole(input.len());
        let all = boxes(&mut input, whole).expect("reads");
        assert_eq!(
            all.iter().map(|found| (found.name, found.len())).collect::<Vec<_>>(),
            [(*b"aaaa", 2), (*b"bbbb", 1), (*b"cccc", 1)]
        );
        assert_eq!(child(&mut input, whole, *b"bbbb").expect("reads"), all.get(1).copied());
        let mut input = Input::new(Box::new(Cursor::new(b"\0\0\0\x07aaaa\0\0\0\x08bbbb"))).expect("opens");
        assert_eq!(boxes(&mut input, whole).expect("reads"), [], "shorter than its head");
    }

    #[test]
    fn boxes_in_bytes_are_found() {
        let bytes = b"\0\0\0\x09aaaax\0\0\0\xffbbbbyz";
        assert_eq!((inside(bytes, *b"aaaa"), inside(bytes, *b"bbbb")), (Some(&b"x"[..]), Some(&b"yz"[..])));
        assert_eq!((inside(bytes, *b"cccc"), inside(b"\0\0\0\0aaaa", *b"bbbb")), (None, None));
    }
}
