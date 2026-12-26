//! The size of what `map` and `zip` give: Rhai does not hold it to its limits.

use crate::limits::Limits;
use rhai::{Array, Blob, Dynamic, FnPtr, Map};
use std::collections::BTreeSet;
use ww_si::Count;
use ww_si::units::Byte;

/// Deepest nesting of lists, maps and captured values.
const DEPTH_MAX: u32 = 2_000;
/// Bytes of a value that holds nothing: its own, and its part of what a list keeps free.
const PLAIN: u64 = 32;
/// Bytes of an entry of a map beside its value: its name and its part of the tree.
const ENTRY: u64 = 80;
/// Bytes of a map that is not empty beside its entries: it takes room for eleven at once.
const MAP: u64 = 450;

/// The bytes a value holds beside its own, when it is of a type of the engine's caller; `None` for every other.
pub type HeldBytes = fn(&Dynamic) -> Option<Count<Byte, u64>>;

/// Why values are not walked to their end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// They hold more than asked for.
    Large,
    /// They are nested deeper than [DEPTH_MAX].
    Deep,
}

/// The most bytes one list or map holds within `limits`: Rhai counts what is nested in it too.
pub fn value_max(limits: &Limits) -> Count<Byte, u64> {
    let items = u64::from(limits.list_max.get()) * PLAIN;
    let entries = u64::from(limits.map_max.get()) * (PLAIN + ENTRY + MAP);
    Count::new(items + entries + u64::from(limits.text_max.get()))
}

/// The size of a value, walked through lists, maps and what closures captured. A captured value counts once.
struct Walk {
    held: Count<Byte, u64>,
    max: Count<Byte, u64>,
    /// What a value of a type of the caller holds.
    of_caller: HeldBytes,
    /// The captured values seen, by their address: a closure can capture itself.
    seen: BTreeSet<usize>,
}

impl Walk {
    fn add(&mut self, more: u64) -> Result<(), Refused> {
        self.held = self.held.saturating_add(Count::new(more));
        if self.held > self.max { Err(Refused::Large) } else { Ok(()) }
    }

    fn value(&mut self, value: &Dynamic, depth: u32) -> Result<(), Refused> {
        if depth > DEPTH_MAX {
            return Err(Refused::Deep);
        }
        self.add(PLAIN)?;
        if value.is_shared() {
            return self.shared(value, depth + 1);
        }
        if let Some(list) = value.read_lock::<Array>() {
            return list.iter().try_for_each(|item| self.value(item, depth + 1));
        }
        if let Some(map) = value.read_lock::<Map>() {
            return self.map(&map, depth + 1);
        }
        if let Some(function) = value.read_lock::<FnPtr>() {
            return function.iter_curry().try_for_each(|captured| self.value(captured, depth + 1));
        }
        self.add((self.of_caller)(value).map_or_else(|| plain(value), Count::get))
    }

    fn shared(&mut self, value: &Dynamic, depth: u32) -> Result<(), Refused> {
        // one that is being written now is passed over
        let Some(inner) = value.read_lock::<Dynamic>() else { return Ok(()) };
        let is_new = self.seen.insert(std::ptr::from_ref::<Dynamic>(&inner).addr());
        if is_new { self.value(&inner, depth) } else { Ok(()) }
    }

    fn map(&mut self, map: &Map, depth: u32) -> Result<(), Refused> {
        self.add(if map.is_empty() { 0 } else { MAP })?;
        map.iter().try_for_each(|(name, item)| {
            self.add(ENTRY + name.len() as u64)?;
            self.value(item, depth)
        })
    }
}

/// The bytes a text or a run of bytes holds; 0 for every other value.
fn plain(value: &Dynamic) -> u64 {
    let text = value.as_immutable_string_ref().map(|text| text.len());
    let length = text.ok().or_else(|| value.read_lock::<Blob>().map(|bytes| bytes.len()));
    length.unwrap_or(0) as u64
}

/// The bytes `value` holds, when at most `max`.
pub fn size(value: &Dynamic, max: Count<Byte, u64>, of_caller: HeldBytes) -> Result<Count<Byte, u64>, Refused> {
    let mut walk = Walk { held: Count::new(0), max, of_caller, seen: BTreeSet::new() };
    walk.value(value, 0)?;
    Ok(walk.held)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_map_counts_the_room_it_takes() {
        let map: Dynamic = Map::from([("a".into(), Dynamic::from(1_i64))]).into();
        assert!(size(&map, Count::new(10_000), |_| None).expect("it fits").get() >= MAP, "a node of the tree");
        assert!(size(&Map::new().into(), Count::new(MAP), |_| None).is_ok(), "an empty one has none");
    }

    #[test]
    fn a_size_counts_what_is_nested_and_ends_at_its_most() {
        let text: Dynamic = "x".repeat(1_000).into();
        let list: Dynamic = vec![text.clone(), vec![text].into()].into();
        let size = |max| super::size(&list, Count::new(max), |_| None);
        assert!(size(10_000).expect("it fits").get() >= 2_000, "both texts count");
        assert_eq!(size(1_500), Err(Refused::Large), "the second text is too much");
    }

    #[test]
    fn a_value_nested_too_deep_is_refused() {
        let test = || {
            let nested = (0..=DEPTH_MAX).fold(Dynamic::UNIT, |inner, _| Dynamic::from_array(vec![inner]));
            assert_eq!(size(&nested, Count::new(u64::MAX), |_| None), Err(Refused::Deep), "it ends at the depth");
        };
        // on a stack as a run's own thread has
        let thread = std::thread::Builder::new().stack_size(64 * 1024 * 1024).spawn(test);
        thread.expect("a thread starts").join().expect("the test passes");
    }

    #[test]
    fn a_value_of_a_type_of_the_caller_counts_what_the_caller_says() {
        #[derive(Clone)]
        struct Path(Vec<u8>);
        let path = Dynamic::from(Path(vec![0; 1_000]));
        let held: HeldBytes = |value| Some(Count::new(value.read_lock::<Path>()?.0.len() as u64));
        assert!(size(&path, Count::new(10_000), held).expect("it fits").get() >= 1_000, "what it holds");
        assert_eq!(size(&path, Count::new(500), held), Err(Refused::Large), "it ends at its most");
    }
}
