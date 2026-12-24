//! The size of values.

use crate::node::Node;
use rhai::{Array, Blob, Dynamic, FnPtr, Map};
use std::collections::BTreeSet;
use ww_si::Count;
use ww_si::units::Byte;

/// Deepest nesting of lists, maps and captured values.
const DEPTH_MAX: u32 = 2_000;
/// Bytes of a value that holds nothing: its own, and its part of what a list keeps free.
pub const PLAIN: u64 = 32;
/// Bytes of an entry of a map beside its value: its name and its part of the tree.
pub const ENTRY: u64 = 80;
/// Bytes of a map that is not empty beside its entries: it takes room for eleven at once.
pub const MAP: u64 = 450;

/// Bytes of a command a script holds beside its path.
const NODE: u64 = 96;

/// Why values are not walked to their end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// They hold more than asked for.
    Large,
    /// They are nested deeper than [DEPTH_MAX].
    Deep,
}

/// The size of values, walked through lists, maps and what closures captured. A captured value counts once.
pub struct Walk {
    pub bytes: u64,
    max: u64,
    /// The captured values seen, by their address: a closure can capture itself.
    // spirit-level: allow(exact-units-plain-number) addresses, compared and nothing else
    seen: BTreeSet<usize>,
    /// The values met.
    // spirit-level: allow(exact-units-plain-number) a count of values, turned into steps
    pub values: u64,
    /// Whether a function or a captured value was met: what it holds can change from elsewhere.
    pub is_open: bool,
}

impl Walk {
    pub fn new(bytes: u64, max: u64) -> Self {
        Self { bytes, max, seen: BTreeSet::new(), values: 0, is_open: false }
    }

    /// Adds a variable, and gives its bytes; `is_open` is about it alone.
    pub fn variable(&mut self, value: &Dynamic) -> Result<u64, Refused> {
        let before = self.bytes;
        self.is_open = false;
        self.value(value, 0)?;
        Ok(self.bytes - before)
    }

    pub fn add(&mut self, bytes: u64) -> Result<(), Refused> {
        self.bytes = self.bytes.saturating_add(bytes);
        if self.bytes > self.max { Err(Refused::Large) } else { Ok(()) }
    }

    fn value(&mut self, value: &Dynamic, depth: u32) -> Result<(), Refused> {
        if depth > DEPTH_MAX {
            return Err(Refused::Deep);
        }
        self.values += 1;
        self.add(PLAIN)?;
        if value.is_shared() {
            self.is_open = true;
            // one that is being written now is passed over: the next walk sees it
            let Some(inner) = value.read_lock::<Dynamic>() else { return Ok(()) };
            if self.seen.insert(std::ptr::from_ref::<Dynamic>(&inner).addr()) {
                self.value(&inner, depth + 1)?;
            }
            return Ok(());
        }
        if let Some(list) = value.read_lock::<Array>() {
            return list.iter().try_for_each(|item| self.value(item, depth + 1));
        }
        if let Some(map) = value.read_lock::<Map>() {
            self.add(if map.is_empty() { 0 } else { MAP })?;
            return map.iter().try_for_each(|(name, item)| {
                self.add(ENTRY + name.len() as u64)?;
                self.value(item, depth + 1)
            });
        }
        if let Some(function) = value.read_lock::<FnPtr>() {
            self.is_open = true;
            return function.iter_curry().try_for_each(|captured| self.value(captured, depth + 1));
        }
        self.add(plain(value))
    }
}

/// The bytes a text, a run of bytes or a command holds; 0 for every other value.
pub fn plain(value: &Dynamic) -> u64 {
    let text = value.as_immutable_string_ref().map(|text| text.len());
    let length = text.ok().or_else(|| value.read_lock::<Blob>().map(|bytes| bytes.len()));
    let bytes = length.unwrap_or(0) as u64;
    value.read_lock::<Node>().map_or(bytes, |node| NODE + node.path().len() as u64)
}

/// The bytes `value` holds, when at most `max`.
pub fn size(value: &Dynamic, max: Count<Byte, u64>) -> Result<Count<Byte, u64>, Refused> {
    let mut walk = Walk::new(0, max.get());
    walk.value(value, 0)?;
    Ok(Count::new(walk.bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_map_counts_the_room_it_takes() {
        let map: Dynamic = Map::from([("a".into(), Dynamic::from(1_i64))]).into();
        assert!(size(&map, Count::new(10_000)).expect("it fits").get() >= MAP, "a node of the tree");
        assert!(size(&Map::new().into(), Count::new(MAP)).is_ok(), "an empty one has none");
    }

    #[test]
    fn a_size_counts_what_is_nested_and_ends_at_its_most() {
        let text: Dynamic = "x".repeat(1_000).into();
        let list: Dynamic = vec![text.clone(), vec![text].into()].into();
        let size = |max| super::size(&list, Count::new(max));
        assert!(size(10_000).expect("it fits").get() >= 2_000, "both texts count");
        assert_eq!(size(1_500), Err(Refused::Large), "the second text is too much");
    }

    #[test]
    fn a_value_nested_too_deep_is_refused() {
        let test = || {
            let nested = (0..=DEPTH_MAX).fold(Dynamic::UNIT, |inner, _| Dynamic::from_array(vec![inner]));
            assert_eq!(size(&nested, Count::new(u64::MAX)), Err(Refused::Deep), "it ends at the depth");
        };
        // on a stack as a run's own thread has
        let thread = std::thread::Builder::new().stack_size(64 * 1024 * 1024).spawn(test);
        thread.expect("a thread starts").join().expect("the test passes");
    }
}
