//! Messages as values with a path, whatever they are written in.

mod cdr;
mod json;
mod proto;
mod ros;

use crate::container::Schema;
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// Most values of a list that are told one by one. A longer list is no set of graphs: an image, the points of a scan.
pub(crate) const ELEMENTS_MAX: usize = 16;
/// How deep a message may be in another.
const DEPTH_MAX: usize = 16;
/// Most values of a message that are looked at.
const VALUES_MAX: u32 = 1 << 20;

/// A value of a message.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Leaf<'a> {
    Number(f64),
    Whole(i128),
    Flag(bool),
    /// A value of an enumeration, with the name it has there.
    Named(i64, Option<&'a str>),
    Text(&'a str),
    Bytes(&'a [u8]),
    /// A moment, which is no number to draw.
    Moment,
    /// How long something lasts.
    Lasts(Nanos<i64>),
}

/// Who takes the values of a message.
pub(crate) trait Sink {
    /// Takes the value at `path`: `pose.position.x`, `ranges[3]`; empty for a message that is one value.
    fn leaf(&mut self, path: &str, leaf: Leaf<'_>);

    /// Is told that `path` is a [long](is_long) list of `length` values, which are not told.
    fn long(&mut self, path: &str, length: Count<Item, u64>);
}

/// Whether a list of `length` values is not told value by value.
pub(crate) fn is_long(length: Count<Item, u64>) -> bool {
    length.get() > ELEMENTS_MAX as u64
}

/// Why a message does not read.
pub(crate) type Fault = &'static str;

/// How the messages of a channel are read.
#[derive(Debug)]
pub(crate) enum Decoder {
    Proto(proto::Types),
    Json,
    Ros(ros::Types),
}

impl Decoder {
    /// The decoder of messages written in `encoding` whose type `schema` defines.
    ///
    /// # Errors
    ///
    /// Why they are not read, as the end of a sentence.
    pub(crate) fn of(schema: Option<&Schema>, encoding: &str) -> Result<Self, String> {
        let of_type = |wanted: &str| {
            schema
                .filter(|schema| schema.encoding == wanted)
                .ok_or_else(|| format!("its messages in {encoding} have no schema in {wanted}"))
        };
        match encoding {
            "json" => Ok(Self::Json),
            "protobuf" => proto::Types::of(of_type("protobuf")?).map(Self::Proto),
            "cdr" => ros::Types::of(of_type("ros2msg")?).map(Self::Ros),
            "" => Err("the file does not say how its messages are written".to_owned()),
            other => Err(format!("messages in {:?} are not read", other.chars().take(32).collect::<String>())),
        }
    }

    /// Gives the values of `data` to `sink`. Those before a fault are given.
    ///
    /// # Errors
    ///
    /// The message does not read to its end.
    pub(crate) fn decode(&self, data: &[u8], sink: &mut dyn Sink) -> Result<(), Fault> {
        let mut walk = Walk { path: String::new(), depth: 0, left: VALUES_MAX, sink };
        match self {
            Self::Proto(types) => types.decode(data, &mut walk),
            Self::Json => json::decode(data, &mut walk),
            Self::Ros(types) => cdr::decode(types, data, &mut walk),
        }
    }
}

/// The way through a message.
struct Walk<'s> {
    path: String,
    depth: usize,
    /// Values that may still be looked at.
    left: u32,
    sink: &'s mut dyn Sink,
}

impl Walk<'_> {
    /// Gives `leaf`, which is at the path.
    fn leaf(&mut self, leaf: Leaf<'_>) {
        self.sink.leaf(&self.path, leaf);
    }

    /// Says that the path is a long list of `length` values.
    fn long(&mut self, length: Count<Item, u64>) {
        self.sink.long(&self.path, length);
    }

    /// Counts a value.
    fn spend(&mut self) -> Result<(), Fault> {
        self.left = self.left.checked_sub(1).ok_or("it has too many values")?;
        Ok(())
    }

    /// Does `work` at the field `name` of the path.
    fn at(&mut self, name: &str, work: impl FnOnce(&mut Self) -> Result<(), Fault>) -> Result<(), Fault> {
        let before = self.path.len();
        if before > 0 {
            self.path.push('.');
        }
        self.path.push_str(name);
        let done = work(self);
        self.path.truncate(before);
        done
    }

    /// Does `work` at the place `index` of the list at the path.
    // spirit-level: allow(exact-units-plain-number) the place in a list of any kind of value
    fn at_index(&mut self, index: usize, work: impl FnOnce(&mut Self) -> Result<(), Fault>) -> Result<(), Fault> {
        let before = self.path.len();
        self.path.push_str(&format!("[{index}]"));
        let done = work(self);
        self.path.truncate(before);
        done
    }

    /// Does `work` one message deeper.
    fn deeper(&mut self, work: impl FnOnce(&mut Self) -> Result<(), Fault>) -> Result<(), Fault> {
        if self.depth >= DEPTH_MAX {
            return Err("its messages lie too deep in each other");
        }
        self.depth += 1;
        let done = work(self);
        self.depth -= 1;
        done
    }
}

/// Counts the values of a message, for the fuzz target.
struct Counting(u64);

impl Sink for Counting {
    fn leaf(&mut self, _path: &str, _leaf: Leaf<'_>) {
        self.0 += 1;
    }

    fn long(&mut self, _path: &str, length: Count<Item, u64>) {
        assert!(is_long(length), "a list of {length} is told value by value");
    }
}

/// How many values the message `data` has by `schema`; none where it does not read.
pub(crate) fn values_of(schema: &Schema, encoding: &str, data: &[u8]) -> Option<Count<Item, u64>> {
    let mut counting = Counting(0);
    Decoder::of(Some(schema), encoding).ok()?.decode(data, &mut counting).ok()?;
    Some(Count::new(counting.0))
}

/// Every value of a message by its path, for the tests of the decoders.
#[cfg(test)]
pub(crate) mod seen {
    use super::{Decoder, Leaf, Sink};
    use ww_si::Count;
    use ww_si::units::Item;

    #[derive(Debug, Default)]
    pub(crate) struct Seen(pub(crate) Vec<String>);

    impl Sink for Seen {
        fn leaf(&mut self, path: &str, leaf: Leaf<'_>) {
            self.0.push(format!("{path} {leaf:?}"));
        }

        fn long(&mut self, path: &str, length: Count<Item, u64>) {
            self.0.push(format!("{path} has {}", length.get()));
        }
    }

    /// What `decoder` tells of `data`, and whether it read to the end.
    pub(crate) fn seen(decoder: &Decoder, data: &[u8]) -> (Vec<String>, bool) {
        let mut seen = Seen::default();
        let is_whole = decoder.decode(data, &mut seen).is_ok();
        (seen.0, is_whole)
    }
}
