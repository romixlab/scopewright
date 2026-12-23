//! An access on its way into an item.

use crate::ACCESSES;
use alloc::string::String;
use sw_decode_api::{Output, Span};
use sw_items::registers::{Direction, PROBLEM_MAX, RegisterAccess, Space, TEXT_MAX};
use ww_api::prelude::*;

/// Longest item in bytes: the names, texts and data at their limits, and what surrounds them.
const ITEM_MAX: usize = 1024;

const _: () = assert!(
    matches!(MaxSize::buffer_len_of(<RegisterAccess<'static> as SerializeShrinkWrap>::MAX_SIZE), Some(longest) if longest <= ITEM_MAX),
    "ITEM_MAX holds the longest item"
);

/// One access, as the decoder made it out.
pub(crate) struct Access<'a> {
    /// Which way the bytes went.
    pub direction: Direction,
    /// What `address` counts.
    pub space: Space,
    /// The register's address or the command's number, when known.
    pub address: Option<u16>,
    /// Its name in the map.
    pub name: Option<&'static str>,
    /// The bytes moved.
    pub data: &'a [u8],
    /// What they say.
    pub text: Option<String>,
    /// What was wrong.
    pub problem: Option<String>,
}

impl Access<'_> {
    /// Writes it to `out` as the item of `span`.
    pub(crate) fn put(&self, span: Span, out: &mut dyn Output) {
        // a part moves at most as many bytes as an item holds, and the buffer holds the longest item
        let Ok(data) = MaxLen::new(RefVec::new_bytes(self.data)) else {
            return;
        };
        let item = RegisterAccess {
            direction: self.direction,
            space: self.space,
            address: self.address,
            name: self.name.and_then(|name| MaxLen::new(name).ok()),
            data,
            text: self.text.as_deref().map(|text| MaxLen::new_unchecked(clipped(text, TEXT_MAX))),
            problem: self.problem.as_deref().map(|problem| MaxLen::new_unchecked(clipped(problem, PROBLEM_MAX))),
        };
        let mut buf = [0u8; ITEM_MAX];
        if let Ok(bytes) = item.to_ww_bytes(&mut buf) {
            out.put(&ACCESSES.name, span, bytes);
        }
    }
}

/// `text` cut to at most `max` bytes, between two characters.
fn clipped(text: &str, max: usize) -> &str {
    text.get(..text.floor_char_boundary(max)).unwrap_or(text)
}
