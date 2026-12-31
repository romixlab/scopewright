//! Messages of ROS 2 in CDR, the common data representation of DDS: each value at a place that its size divides, counted from
//! behind the four bytes that say the byte order.

use super::ros::{Field, Kind, Many, Types};
use super::{Fault, Leaf, Walk, is_long};
use ww_si::units::Item;
use ww_si::{Bytes, Count, Nanos, Secs, prefix};

/// The bytes before the values.
const HEAD_BYTES: usize = 4;
const CUT: Fault = "it is cut";

/// The values of a message that are not read yet.
struct Values<'b> {
    all: &'b [u8],
    at: usize,
    is_little: bool,
}

/// Tells the values of `data`, a message of the first of `types`.
pub(super) fn decode(types: &Types, data: &[u8], walk: &mut Walk<'_>) -> Result<(), Fault> {
    let (head, all) = data.split_at_checked(HEAD_BYTES).ok_or(CUT)?;
    let is_little = match head {
        [0, 0, ..] => false,
        [0, 1, ..] => true,
        _ => return Err("it is in a form of CDR that is not read"),
    };
    message(types, 0, &mut Values { all, at: 0, is_little }, walk)
}

/// Tells the fields of a message of the type at `place`.
fn message(types: &Types, place: usize, values: &mut Values<'_>, walk: &mut Walk<'_>) -> Result<(), Fault> {
    for field in types.0.get(place).into_iter().flatten() {
        walk.at(&field.name, |walk| tell(types, field, values, walk))?;
    }
    Ok(())
}

/// Tells `field`, which the path is at.
fn tell(types: &Types, field: &Field, values: &mut Values<'_>, walk: &mut Walk<'_>) -> Result<(), Fault> {
    // also a list of none costs something, so that a schema of such lists ends
    walk.spend()?;
    let count = match field.many {
        Many::One => return value(types, field.kind, values, walk),
        Many::Fixed(count) => count,
        Many::Counted => values.u32().ok_or(CUT)?,
    };
    let length = Count::new(count.into());
    let count = usize::try_from(count).unwrap_or(usize::MAX);
    if field.kind == Kind::BYTE {
        walk.leaf(Leaf::Bytes(values.bytes(count).ok_or(CUT)?));
        return Ok(());
    }
    if is_long(length) {
        walk.long(length);
        return pass(types, (field.kind, count), values, walk);
    }
    for index in 0..count {
        walk.at_index(index, |walk| value(types, field.kind, values, walk))?;
    }
    Ok(())
}

/// Tells one value of `kind`.
fn value(types: &Types, kind: Kind, values: &mut Values<'_>, walk: &mut Walk<'_>) -> Result<(), Fault> {
    walk.spend()?;
    let leaf = match kind {
        Kind::Type(place) => return walk.deeper(|walk| message(types, place, values, walk)),
        Kind::Text => Leaf::Text(values.text()?),
        Kind::Moment => values.time().map(|_| Leaf::Moment).ok_or(CUT)?,
        Kind::Lasts => values.time().map(Leaf::Lasts).ok_or(CUT)?,
        plain => values.plain(plain).ok_or(CUT)?,
    };
    walk.leaf(leaf);
    Ok(())
}

/// Passes over `count` values of `kind` without telling them.
fn pass(types: &Types, (kind, count): (Kind, usize), values: &mut Values<'_>, walk: &mut Walk<'_>) -> Result<(), Fault> {
    let Some(size) = kind.size() else {
        // the walk counts them, so a count that lies ends it
        let mut silent = Walk {
            path: String::new(),
            depth: walk.depth,
            left: walk.left,
            sink: &mut Silent,
        };
        let done = (0..count).try_for_each(|_| value(types, kind, values, &mut silent));
        walk.left = silent.left;
        return done;
    };
    values.align(size);
    let length = count.checked_mul(size.get().into()).ok_or(CUT)?;
    values.bytes(length).map(|_| ()).ok_or(CUT)
}

/// Takes values that nobody wants.
struct Silent;

impl super::Sink for Silent {
    fn leaf(&mut self, _path: &str, _leaf: Leaf<'_>) {}

    fn long(&mut self, _path: &str, _length: Count<Item, u64>) {}
}

impl<'b> Values<'b> {
    /// Goes to the next place that `size` divides.
    fn align(&mut self, size: Bytes<u8>) {
        self.at = self.at.next_multiple_of(size.get().into());
    }

    /// The next `count` bytes.
    // spirit-level: allow(exact-units-plain-number) the length of a slice, which `get` takes as a usize
    fn bytes(&mut self, count: usize) -> Option<&'b [u8]> {
        let end = self.at.checked_add(count)?;
        let bytes = self.all.get(self.at..end)?;
        self.at = end;
        Some(bytes)
    }

    /// The next number or flag, which is of `kind`; none where the message is cut, and for what is made of several values.
    fn plain(&mut self, kind: Kind) -> Option<Leaf<'b>> {
        let size = kind.size()?;
        let word = self.word(size)?;
        Some(match kind {
            Kind::Bool => Leaf::Flag(word != 0),
            Kind::Signed(_) => {
                // up to the top and back, which copies the sign
                let above = u64::BITS - u32::from(size.get()) * u8::BITS;
                Leaf::Whole(((word << above).cast_signed() >> above).into())
            }
            Kind::F32 => Leaf::Number(f32::from_bits(word as u32).into()),
            Kind::F64 => Leaf::Number(f64::from_bits(word)),
            _ => Leaf::Whole(word.into()),
        })
    }

    /// The next `size` bytes as a number without a sign, in the byte order of the message.
    fn word(&mut self, size: Bytes<u8>) -> Option<u64> {
        self.align(size);
        let bytes = self.bytes(size.get().into())?;
        let add = |word: u64, byte: &u8| word << 8 | u64::from(*byte);
        Some(if self.is_little {
            bytes.iter().rev().fold(0, add)
        } else {
            bytes.iter().fold(0, add)
        })
    }

    fn u32(&mut self) -> Option<u32> {
        self.word(Bytes::new(4)).map(|word| word as u32)
    }

    /// Seconds with a sign, then nanoseconds.
    fn time(&mut self) -> Option<Nanos<i64>> {
        let whole = Secs::new(self.u32()?.cast_signed()).to::<prefix::Nano, i64>()?;
        whole.checked_add(Nanos::new(self.u32()?.into()))
    }

    /// A text, whose length counts the zero at its end.
    fn text(&mut self) -> Result<&'b str, Fault> {
        let length = self.u32().and_then(|length| usize::try_from(length).ok()).ok_or(CUT)?;
        let bytes = self.bytes(length).ok_or(CUT)?;
        str::from_utf8(bytes.strip_suffix(&[0]).unwrap_or(bytes)).or(Err("a text is no UTF-8"))
    }
}

#[cfg(test)]
mod tests {
    use crate::container::Schema;
    use crate::decode::Decoder;
    use crate::decode::seen::seen;

    const TEXT: &str = "\
# a comment
std_msgs/Header header
uint8 OK=0
bool on
float64 x 1.5   # with the value it has at first
geometry_msgs/Point[] points
float32[2] pair
int16[] many
uint8[] raw
string<=5 name
================================================================================
MSG: std_msgs/Header
builtin_interfaces/Time stamp
string frame_id
================================================================================
MSG: geometry_msgs/Point
int8 z
";

    fn schema(text: &str) -> Schema {
        Schema {
            name: "my_msgs/msg/All".to_owned(),
            encoding: "ros2msg".to_owned(),
            data: text.as_bytes().to_vec(),
        }
    }

    /// The message by hand, each value where its size puts it.
    fn data() -> Vec<u8> {
        let mut data = vec![0, 1, 0, 0];
        data.extend([5, 0, 0, 0, 6, 0, 0, 0]);
        data.extend([3, 0, 0, 0, b'a', b'b', 0]);
        // on, at 15; x at 16
        data.push(1);
        data.extend(2.5_f64.to_le_bytes());
        // one point, then to a whole word
        data.extend([1, 0, 0, 0, 0xff, 0, 0, 0]);
        data.extend(0.5_f32.to_le_bytes());
        data.extend(1_f32.to_le_bytes());
        data.extend([17, 0, 0, 0]);
        data.extend([0; 34]);
        // to a whole word
        data.extend([0, 0]);
        data.extend([2, 0, 0, 0, 7, 8, 0, 0]);
        data.extend([3, 0, 0, 0, b'o', b'k', 0]);
        data
    }

    #[test]
    fn each_value_is_read_where_its_size_puts_it() {
        let decoder = Decoder::of(Some(&schema(TEXT)), "cdr").expect("a decoder");
        let expected = [
            "header.stamp Moment",
            "header.frame_id Text(\"ab\")",
            "on Flag(true)",
            "x Number(2.5)",
            "points[0].z Whole(-1)",
            "pair[0] Number(0.5)",
            "pair[1] Number(1.0)",
            "many has 17",
            "raw Bytes([7, 8])",
            "name Text(\"ok\")",
        ];
        assert_eq!(seen(&decoder, &data()), (expected.map(str::to_owned).to_vec(), true));
    }

    #[test]
    fn a_cut_message_ends_where_it_is_cut() {
        let decoder = Decoder::of(Some(&schema(TEXT)), "cdr").expect("a decoder");
        let data = data();
        for end in 0..data.len() {
            assert!(!seen(&decoder, data.get(..end).expect("a part")).1, "cut at {end}");
        }
    }

    #[test]
    fn a_count_that_lies_ends_the_message() {
        let decoder = Decoder::of(Some(&schema("Empty[4000000000] all\n====\nMSG: my_msgs/Empty\n")), "cdr").expect("a decoder");
        assert_eq!(seen(&decoder, &[0, 1, 0, 0]), (vec!["all has 4000000000".to_owned()], false));
        assert!(Decoder::of(Some(&schema("Other x\n")), "cdr").is_err(), "it is not defined");
    }
}
