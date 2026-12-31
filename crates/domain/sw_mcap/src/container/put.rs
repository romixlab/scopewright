//! The parts of a record, written.

use super::HEAD_BYTES;

/// Adds the record of `kind` whose content `fill` adds.
pub(super) fn record(out: &mut Vec<u8>, kind: u8, fill: impl FnOnce(&mut Vec<u8>)) {
    out.push(kind);
    let length_at = out.len();
    out.extend([0; HEAD_BYTES - 1]);
    let start = out.len();
    fill(out);
    let length = out.len() - start;
    patch(out, length_at, length as u64);
}

/// Adds what `fill` adds, its length in bytes before it.
fn sized(out: &mut Vec<u8>, fill: impl FnOnce(&mut Vec<u8>)) {
    let length_at = out.len();
    out.extend([0; 4]);
    let start = out.len();
    fill(out);
    // a map or a list of a file that is written here is far below 4 GiB
    let length = u32::try_from(out.len() - start).expect("lists of a file are short");
    patch32(out, length_at, length);
}

fn patch(out: &mut [u8], at: usize, value: u64) {
    if let Some(place) = out.get_mut(at..at + 8) {
        place.copy_from_slice(&value.to_le_bytes());
    }
}

fn patch32(out: &mut [u8], at: usize, value: u32) {
    if let Some(place) = out.get_mut(at..at + 4) {
        place.copy_from_slice(&value.to_le_bytes());
    }
}

pub(super) fn u16(out: &mut Vec<u8>, value: u16) {
    out.extend(value.to_le_bytes());
}

pub(super) fn u32(out: &mut Vec<u8>, value: u32) {
    out.extend(value.to_le_bytes());
}

pub(super) fn u64(out: &mut Vec<u8>, value: u64) {
    out.extend(value.to_le_bytes());
}

pub(super) fn text(out: &mut Vec<u8>, text: &str) {
    sized(out, |out| out.extend(text.as_bytes()));
}

pub(super) fn bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    sized(out, |out| out.extend(bytes));
}

/// Adds a map or a list: what `put` adds for each of `entries`.
pub(super) fn each<T>(out: &mut Vec<u8>, entries: impl IntoIterator<Item = T>, put: impl Fn(&mut Vec<u8>, T)) {
    sized(out, |out| entries.into_iter().for_each(|entry| put(out, entry)));
}

/// Adds a map of texts.
pub(super) fn texts<'a>(out: &mut Vec<u8>, entries: impl IntoIterator<Item = (&'a String, &'a String)>) {
    each(out, entries, |out, (name, value)| {
        text(out, name);
        text(out, value);
    });
}
