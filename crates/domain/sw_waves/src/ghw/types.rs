//! The types of a file: what the signals are made of.
//!
//! A type names only types before it, so none holds itself. How many scalar parts a type has is counted when it is read, and
//! no list is made of them: a type may have thousands of millions in a few bytes.

use super::Order;
use super::head::{Halt, HeadError};
use super::texts::Texts;
use crate::Level;
use crate::bytes::{Cursor, Fault};
use ww_si::Count;
use ww_si::units::Item;

/// Most literals, fields and dimensions of all types together.
const PARTS_MAX: usize = 1 << 20;
/// Most types one in the other.
const DEPTH_MAX: u8 = 32;
/// Most scalar parts of a type that are counted.
const COUNTED_MAX: u64 = u32::MAX as u64;
/// The bit of a range that falls.
const FALLS: u8 = 0x80;

/// The kinds of types, as the file numbers them.
mod kind {
    pub const TWO: u8 = 22;
    pub const ENUM: u8 = 23;
    pub const WHOLE: u8 = 25;
    pub const LONG: u8 = 26;
    pub const REAL: u8 = 27;
    pub const PHYSICAL: u8 = 28;
    pub const LONG_PHYSICAL: u8 = 29;
    pub const ARRAY: u8 = 31;
    pub const RECORD: u8 = 32;
    pub const PART: u8 = 34;
    pub const PART_ARRAY: u8 = 35;
    pub const OPEN_PART_ARRAY: u8 = 37;
    pub const PART_RECORD: u8 = 38;
    pub const OPEN_PART_RECORD: u8 = 39;
}

/// The places of a dimension of an array.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Span {
    pub(super) left: i64,
    pub(super) right: i64,
    falls: bool,
}

impl Span {
    /// How many places it has.
    pub(super) fn count(self) -> Count<Item, u64> {
        let (left, right) = (i128::from(self.left), i128::from(self.right));
        let places = if self.falls { left - right } else { right - left } + 1;
        Count::new(u64::try_from(places.max(0)).unwrap_or(u64::MAX))
    }

    /// The place that is `steps` behind the first.
    pub(super) fn at(self, steps: u64) -> i64 {
        if self.falls {
            self.left.saturating_sub_unsigned(steps)
        } else {
            self.left.saturating_add_unsigned(steps)
        }
    }
}

/// A dimension of an array.
#[derive(Debug, Clone, Copy)]
pub(super) struct Dimension {
    pub(super) span: Span,
    /// The place of the type of the numbers that its places have.
    pub(super) numbers: usize,
}

/// What a type is.
#[derive(Debug, Clone)]
pub(super) enum Form {
    /// One of a list of literals, by the numbers of their texts.
    Enum {
        literals: Vec<u32>,
        /// The letter of each, where all are levels.
        levels: Option<Vec<u8>>,
    },
    /// A whole number.
    Whole,
    /// A real number.
    Real,
    /// An array whose bounds are not said.
    Open { indices: Vec<usize>, element: usize },
    /// An array of elements of one type.
    Array { dimensions: Vec<Dimension>, element: usize },
    /// Fields, each with the number of its name.
    Record { fields: Vec<(u32, usize)> },
}

/// How a value is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Written {
    /// The place of a literal in a byte.
    Literal,
    /// A whole number of any length.
    Whole,
    /// A real number in eight bytes.
    Real,
}

/// A type.
#[derive(Debug, Clone)]
pub(super) struct Type {
    pub(super) form: Form,
    /// Its scalar parts, at most [COUNTED_MAX]; `None` where bounds are missing.
    pub(super) parts: Option<u64>,
    /// How many types are one in the other.
    depth: u8,
    /// The place of the type without bounds that this one gives bounds to.
    open: Option<usize>,
}

/// The types of a file.
#[derive(Debug, Clone, Default)]
pub(super) struct Types {
    all: Vec<Type>,
    /// The place of each type that has a number, from 1 on. Types with the same values share one.
    numbered: Vec<usize>,
    /// The literals, fields and dimensions of all.
    things: usize,
}

impl Types {
    /// Reads the next type. One that is cut by the end of the piece leaves nothing behind.
    pub(super) fn read(&mut self, cursor: &mut Cursor<'_>, (order, version): (Order, u8), texts: &Texts) -> Result<(), Halt> {
        let before = (self.all.len(), self.things);
        let read = self.read_one(cursor, (order, version), texts);
        if read.is_err() {
            self.all.truncate(before.0);
            self.things = before.1;
        }
        self.numbered.push(read?);
        Ok(())
    }

    /// The place of the next type.
    fn read_one(&mut self, cursor: &mut Cursor<'_>, (order, version): (Order, u8), texts: &Texts) -> Result<usize, Halt> {
        let kind = cursor.byte()?;
        // the name of a type says nothing of its values
        text(cursor, texts)?;
        match kind {
            kind::TWO | kind::ENUM => {
                let literals = list(cursor, |cursor| text(cursor, texts))?;
                let levels = levels(&literals, texts);
                self.add(Form::Enum { literals, levels }, None)
            }
            kind::WHOLE | kind::LONG => self.add(Form::Whole, None),
            kind::REAL => self.add(Form::Real, None),
            kind::PHYSICAL | kind::LONG_PHYSICAL => self.physical(cursor, version, texts),
            kind::ARRAY | kind::RECORD => self.composed(kind, cursor, texts),
            _ => self.based(kind, cursor, order),
        }
    }

    /// Reads a type of whole numbers with a unit. Files of a later version have its units too.
    fn physical(&mut self, cursor: &mut Cursor<'_>, version: u8, texts: &Texts) -> Result<usize, Halt> {
        if version > 0 {
            list(cursor, |cursor| Ok((text(cursor, texts)?, cursor.signed()?)))?;
        }
        self.add(Form::Whole, None)
    }

    /// Reads a type that is made of others: a record, or an array of this `kind`.
    fn composed(&mut self, kind: u8, cursor: &mut Cursor<'_>, texts: &Texts) -> Result<usize, Halt> {
        let form = if kind == kind::RECORD {
            let fields = list(cursor, |cursor| Ok((text(cursor, texts)?, self.find(cursor)?)))?;
            Form::Record { fields }
        } else {
            let element = self.find(cursor)?;
            let indices = list(cursor, |cursor| self.find(cursor))?;
            Form::Open { indices, element }
        };
        self.add(form, None)
    }

    /// Reads a type of this `kind` that is another with bounds, or with some of them.
    fn based(&mut self, kind: u8, cursor: &mut Cursor<'_>, order: Order) -> Result<usize, Halt> {
        match kind {
            kind::PART => {
                let base = self.find(cursor)?;
                span(cursor, order)?;
                Ok(base)
            }
            kind::PART_ARRAY | kind::PART_RECORD => {
                let base = self.find(cursor)?;
                self.bounded(base, (cursor, order))
            }
            kind::OPEN_PART_ARRAY | kind::OPEN_PART_RECORD => self.find(cursor),
            _ => Err(Halt::Error(HeadError::Kind(kind))),
        }
    }

    /// The place of the type whose number comes next.
    pub(super) fn find(&self, cursor: &mut Cursor<'_>) -> Result<usize, Halt> {
        let number = cursor.length()?;
        let place = number.checked_sub(1).and_then(|place| self.numbered.get(place));
        Ok(*place.ok_or(Fault::Damaged)?)
    }

    /// The type at `place`.
    pub(super) fn get(&self, place: usize) -> Option<&Type> {
        self.all.get(place)
    }

    /// The type at `place` with the bounds that come next, those of the types in it among them.
    fn bounded(&mut self, place: usize, (cursor, order): (&mut Cursor<'_>, Order)) -> Result<usize, Halt> {
        let place = self.get(place).and_then(|ty| ty.open).unwrap_or(place);
        let form = match self.get(place).map(|ty| ty.form.clone()) {
            Some(Form::Open { indices, element }) => {
                let mut dimensions = Vec::new();
                for numbers in indices {
                    let span = span(cursor, order)?.ok_or(Fault::Damaged)?;
                    dimensions.push(Dimension { span, numbers });
                }
                Form::Array { dimensions, element: self.whole(element, (&mut *cursor, order))? }
            }
            Some(Form::Record { mut fields }) => {
                for (_, field) in &mut fields {
                    *field = self.whole(*field, (&mut *cursor, order))?;
                }
                Form::Record { fields }
            }
            _ => return Err(Fault::Damaged.into()),
        };
        self.add(form, Some(place))
    }

    /// The type at `place`, with the bounds that come next where it lacks them.
    fn whole(&mut self, place: usize, (cursor, order): (&mut Cursor<'_>, Order)) -> Result<usize, Halt> {
        let is_whole = self.get(place).is_some_and(|ty| ty.parts.is_some());
        if is_whole {
            Ok(place)
        } else {
            self.bounded(place, (cursor, order))
        }
    }

    /// Adds a type of this `form`, which gives bounds to the one at `open`. Its place.
    fn add(&mut self, mut form: Form, open: Option<usize>) -> Result<usize, Halt> {
        if let Form::Record { fields } = &mut form {
            // a field without parts has no value and no number
            fields.retain(|(_, field)| self.get(*field).is_some_and(|ty| ty.parts != Some(0)));
        }
        self.things += things(&form);
        if self.things > PARTS_MAX {
            return Err(Halt::Error(HeadError::TooMany("literals and fields of types", PARTS_MAX as u64)));
        }
        let inside = self.depth(&form);
        if inside >= DEPTH_MAX {
            return Err(Halt::Error(HeadError::TooMany("types one in the other", u64::from(DEPTH_MAX))));
        }
        let parts = self.parts(&form);
        self.all.push(Type { form, parts, depth: inside + 1, open });
        Ok(self.all.len() - 1)
    }

    /// The depth of the deepest type in `form`.
    fn depth(&self, form: &Form) -> u8 {
        let of = |place: &usize| self.get(*place).map_or(0, |ty| ty.depth);
        match form {
            Form::Enum { .. } | Form::Whole | Form::Real => 0,
            Form::Open { element, .. } | Form::Array { element, .. } => of(element),
            Form::Record { fields } => fields.iter().map(|(_, field)| of(field)).max().unwrap_or(0),
        }
    }

    /// The scalar parts of `form`; `None` where bounds are missing.
    fn parts(&self, form: &Form) -> Option<u64> {
        let of = |place: &usize| self.get(*place).and_then(|ty| ty.parts);
        let parts = match form {
            Form::Enum { .. } | Form::Whole | Form::Real => 1,
            Form::Open { .. } => return None,
            Form::Array { dimensions, element } => places(dimensions).saturating_mul(of(element)?),
            Form::Record { fields } => {
                let parts: Option<Vec<u64>> = fields.iter().map(|(_, field)| of(field)).collect();
                parts?.into_iter().fold(0, u64::saturating_add)
            }
        };
        Some(parts.min(COUNTED_MAX))
    }
}

/// How many elements an array with these `dimensions` has.
pub(super) fn places(dimensions: &[Dimension]) -> u64 {
    let counts = dimensions.iter().map(|dimension| dimension.span.count().get());
    // one without places has none, however long the others are
    if counts.clone().any(|count| count == 0) {
        return 0;
    }
    counts.fold(1, u64::saturating_mul)
}

/// The literals, fields and dimensions that `form` holds, and itself.
fn things(form: &Form) -> usize {
    1 + match form {
        Form::Enum { literals, .. } => literals.len(),
        Form::Whole | Form::Real => 0,
        Form::Open { indices, .. } => indices.len(),
        Form::Array { dimensions, .. } => dimensions.len(),
        Form::Record { fields } => fields.len(),
    }
}

/// The number of the text that comes next.
pub(super) fn text(cursor: &mut Cursor<'_>, texts: &Texts) -> Result<u32, Halt> {
    let number = cursor.varint()?;
    Ok(texts.has(number).ok_or(Fault::Damaged)?)
}

/// A list: its length, then each thing in it, which has a byte at least.
fn list<T>(cursor: &mut Cursor<'_>, mut next: impl FnMut(&mut Cursor<'_>) -> Result<T, Halt>) -> Result<Vec<T>, Halt> {
    let said = cursor.length()?;
    if said > PARTS_MAX {
        return Err(Halt::Error(HeadError::TooMany("literals and fields of types", PARTS_MAX as u64)));
    }
    // it grows as it is read: the length is a word of the file
    let mut things = Vec::new();
    for _ in 0..said {
        things.push(next(cursor)?);
    }
    Ok(things)
}

/// A range; `None` for one of real numbers, which no array has.
fn span(cursor: &mut Cursor<'_>, order: Order) -> Result<Option<Span>, Halt> {
    let first = cursor.byte()?;
    let (falls, kind) = (first & FALLS != 0, first & !FALLS);
    let (left, right) = (end(cursor, kind, order)?, end(cursor, kind, order)?);
    Ok(left.zip(right).map(|(left, right)| Span { left, right, falls }))
}

/// An end of a range of this `kind`; `None` for a real number.
fn end(cursor: &mut Cursor<'_>, kind: u8, order: Order) -> Result<Option<i64>, Halt> {
    match kind {
        kind::TWO | kind::ENUM => Ok(Some(i64::from(cursor.byte()?))),
        kind::WHOLE | kind::LONG | kind::PHYSICAL | kind::LONG_PHYSICAL => Ok(Some(cursor.signed()?)),
        kind::REAL => {
            order.real(cursor)?;
            Ok(None)
        }
        _ => Err(Halt::Error(HeadError::Kind(kind))),
    }
}

/// The letter of each of the `literals` where all are levels, as those of `bit`, `std_ulogic` and `boolean` are.
fn levels(literals: &[u32], texts: &Texts) -> Option<Vec<u8>> {
    if let [no, yes] = literals
        && (texts.get(*no), texts.get(*yes)) == ("false", "true")
    {
        return Some(b"01".to_vec());
    }
    let letter = |literal: &u32| match texts.get(*literal).as_bytes() {
        [b'\'', letter, b'\''] => Level::of(*letter).map(|_| *letter),
        _ => None,
    };
    let letters: Option<Vec<u8>> = literals.iter().map(letter).collect();
    letters.filter(|letters| !letters.is_empty())
}

#[cfg(test)]
mod tests {
    use super::{COUNTED_MAX, Cursor, DEPTH_MAX, Form, Halt, HeadError, Order, Span, Texts, Types};

    /// The texts 1 to 5.
    fn texts() -> Texts {
        let mut texts = Texts::default();
        let mut cursor = Cursor::new(b"'0'\x00'1'\x00a\x00false\x00true\x00");
        (0..5).for_each(|_| assert!(texts.read(&mut cursor).is_ok()));
        texts
    }

    /// Reads `types`, each with its bytes.
    fn read(types: &[&[u8]]) -> Result<Types, Halt> {
        let (mut read, texts) = (Types::default(), texts());
        for bytes in types {
            let mut cursor = Cursor::new(bytes);
            read.read(&mut cursor, (Order::Little, 1), &texts)?;
            assert!(cursor.is_empty(), "{bytes:?} are not read whole");
        }
        Ok(read)
    }

    const BIT: &[u8] = &[22, 0, 2, 1, 2];
    const INTEGER: &[u8] = &[25, 0];
    /// An array of bits numbered by integers.
    const BITS: &[u8] = &[31, 0, 1, 1, 2];

    #[test]
    fn bounds_go_down_into_the_types_inside() {
        // a record of a bit and of bits, and the same with the bounds 7 downto 0
        let types = read(&[BIT, INTEGER, BITS, &[32, 0, 2, 3, 1, 3, 3], &[38, 0, 4, 25 | 0x80, 7, 0]]).expect("they read");
        let parts: Vec<_> = types.numbered.iter().map(|place| types.get(*place).expect("a type").parts).collect();
        assert_eq!(parts, [Some(1), Some(1), None, None, Some(9)]);
        let levels = |place: usize| match &types.get(place).expect("a type").form {
            Form::Enum { levels, .. } => levels.clone(),
            _ => None,
        };
        assert_eq!(levels(0), Some(b"01".to_vec()));
    }

    #[test]
    fn a_boolean_is_a_level_and_other_literals_are_not() {
        for (type_bytes, letters) in [(&[22, 0, 2, 4, 5], Some(b"01".to_vec())), (&[23, 0, 2, 1, 3], None)] {
            let types = read(&[type_bytes]).expect("it reads");
            let Form::Enum { levels, .. } = &types.get(0).expect("a type").form else {
                panic!("{types:?}")
            };
            assert_eq!(*levels, letters);
        }
    }

    #[test]
    fn a_large_array_is_counted_and_not_made() {
        let least = [0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x7f];
        let most = [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0];
        let whole = [&[35, 0, 3, 25][..], &least, &most].concat();
        let none = [&[35, 0, 3, 25][..], &most, &least].concat();
        let types = read(&[BIT, INTEGER, BITS, &whole, &none]).expect("they read");
        let parts = |number: usize| types.get(types.numbered[number - 1]).expect("a type").parts;
        assert_eq!((parts(4), parts(5)), (Some(COUNTED_MAX), Some(0)));
    }

    #[test]
    fn types_that_are_not_there_are_refused() {
        for (bytes, why) in [
            (&[34, 0, 9, 25, 0, 1][..], HeadError::Damaged),
            (&[35, 0, 1, 25, 0, 1][..], HeadError::Damaged),
            (&[22, 0, 1, 77][..], HeadError::Damaged),
            (&[99, 0][..], HeadError::Kind(99)),
        ] {
            let halt = read(&[BIT, bytes]).expect_err("it is refused");
            assert!(matches!(&halt, Halt::Error(error) if *error == why), "{halt:?}");
        }
        let halt = read(&[&[22, 0, 2, 1]]).expect_err("a literal is missing");
        assert!(matches!(halt, Halt::Short));
    }

    #[test]
    fn types_lie_in_each_other_only_so_deep() {
        let mut types: Vec<Vec<u8>> = vec![BIT.to_vec()];
        (1..=DEPTH_MAX).for_each(|number| types.push(vec![32, 0, 1, 3, number]));
        let types: Vec<&[u8]> = types.iter().map(Vec::as_slice).collect();
        assert!(read(&types[..types.len() - 1]).is_ok());
        assert!(matches!(read(&types), Err(Halt::Error(HeadError::TooMany(..)))));
    }

    #[test]
    fn a_span_counts_either_way() {
        let falling = Span { left: 7, right: 0, falls: true };
        assert_eq!((falling.count().get(), falling.at(0), falling.at(7)), (8, 7, 0));
        let rising = Span { left: 2, right: 5, falls: false };
        assert_eq!((rising.count().get(), rising.at(3)), (4, 5));
        assert_eq!(Span { left: 5, right: 2, falls: false }.count().get(), 0);
    }
}
