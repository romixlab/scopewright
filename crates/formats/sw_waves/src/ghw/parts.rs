//! The parts that a signal is shown as: a vector of levels whole, every other scalar by itself.

use super::texts::Texts;
use super::types::{Dimension, Form, Types, places};

/// A part of a signal that is shown as one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Part {
    /// What its name has behind that of the signal: `[7:0]`, `.valid`, `(3)`.
    pub(super) name: String,
    /// The place of the type of its scalars.
    pub(super) scalar: usize,
    /// How many scalars it has, the highest bit first.
    pub(super) scalars: u64,
}

/// A type that is gone through.
#[derive(Debug, Clone)]
struct Step {
    ty: usize,
    name: String,
    /// The next element or field of it.
    next: u64,
}

/// Goes through the parts of a type in the order of their values. It holds only where it is.
#[derive(Debug, Clone)]
pub(super) struct Parts {
    steps: Vec<Step>,
}

impl Parts {
    /// The parts of the type at `ty`, which has all its bounds.
    pub(super) fn of(ty: usize) -> Self {
        Self { steps: vec![Step { ty, name: String::new(), next: 0 }] }
    }

    /// The next part.
    pub(super) fn next(&mut self, types: &Types, texts: &Texts) -> Option<Part> {
        loop {
            let step = self.steps.last_mut()?;
            let form = types.get(step.ty).map(|ty| &ty.form);
            if let Some((bounds, scalar, scalars)) = form.and_then(|form| shown(types, (step.ty, form))) {
                let Step { name, .. } = self.steps.pop()?;
                return (scalars > 0).then(|| Part { name: name + &bounds, scalar, scalars });
            }
            let inside = form.and_then(|form| inside(types, texts, (step, form)));
            step.next += 1;
            match inside {
                Some((ty, name)) => self.steps.push(Step { ty, name, next: 0 }),
                None => drop(self.steps.pop()),
            }
        }
    }
}

/// What a type of this `form` at `ty` is where it is shown as one: its bounds, the place of the type of its scalars, and how
/// many it has. `None` for one that is gone into.
fn shown(types: &Types, (ty, form): (usize, &Form)) -> Option<(String, usize, u64)> {
    match form {
        Form::Enum { .. } | Form::Whole | Form::Real => Some((String::new(), ty, 1)),
        Form::Array { dimensions, element } => {
            let bounds = vector(types, (dimensions, *element))?;
            Some((bounds, *element, places(dimensions)))
        }
        Form::Record { .. } | Form::Open { .. } => None,
    }
}

/// The next element or field in the type of `step`, which has this `form`: the place of its type, and its name.
fn inside(types: &Types, texts: &Texts, (step, form): (&Step, &Form)) -> Option<(usize, String)> {
    match form {
        Form::Array { dimensions, element } if step.next < places(dimensions) => {
            let place = place(types, texts, (dimensions, step.next));
            Some((*element, format!("{}({place})", step.name)))
        }
        Form::Record { fields } => {
            let (name, ty) = fields.get(usize::try_from(step.next).ok()?)?;
            Some((*ty, format!("{}.{}", step.name, texts.get(*name))))
        }
        _ => None,
    }
}

/// The bounds of an array that is shown as one: `[7:0]`; `None` for one that is not a row of levels.
fn vector(types: &Types, (dimensions, element): (&[Dimension], usize)) -> Option<String> {
    let is_level = matches!(types.get(element)?.form, Form::Enum { levels: Some(_), .. });
    match dimensions {
        [only] if is_level => Some(format!("[{}:{}]", only.span.left, only.span.right)),
        _ => None,
    }
}

/// Where the element that is `next` behind the first stands in an array, the last dimension being the fastest: `3`, `1,2`.
fn place(types: &Types, texts: &Texts, (dimensions, next): (&[Dimension], u64)) -> String {
    let mut left = next;
    let mut said = Vec::new();
    for dimension in dimensions.iter().rev() {
        let places = dimension.span.count().get().max(1);
        let at = dimension.span.at(left % places);
        left /= places;
        let literal = match types.get(dimension.numbers).map(|ty| &ty.form) {
            Some(Form::Enum { literals, .. }) => usize::try_from(at).ok().and_then(|at| literals.get(at)),
            _ => None,
        };
        said.push(literal.map_or_else(|| at.to_string(), |literal| texts.get(*literal).to_owned()));
    }
    said.reverse();
    said.join(",")
}

#[cfg(test)]
mod tests {
    use super::{Parts, Texts, Types};
    use crate::bytes::Cursor;
    use crate::ghw::Order;

    /// Reads `types` and goes through the parts of the last one.
    fn parts(types: &[&[u8]]) -> Vec<(String, u64)> {
        let (mut read, mut texts) = (Types::default(), Texts::default());
        let mut cursor = Cursor::new(b"'0'\x00'1'\x00idle\x00run\x00");
        (0..4).for_each(|_| assert!(texts.read(&mut cursor).is_ok()));
        for bytes in types {
            let mut cursor = Cursor::new(bytes);
            assert!(read.read(&mut cursor, (Order::Little, 1), &texts).is_ok(), "{bytes:?}");
        }
        let last = read.find(&mut Cursor::new(&[types.len() as u8])).expect("the last type");
        let mut parts = Parts::of(last);
        core::iter::from_fn(|| parts.next(&read, &texts)).map(|part| (part.name, part.scalars)).collect()
    }

    const BIT: &[u8] = &[22, 0, 2, 1, 2];
    const INTEGER: &[u8] = &[25, 0];
    const BITS: &[u8] = &[31, 0, 1, 1, 2];
    const FALLING: u8 = 25 | 0x80;

    fn named(parts: &[(&str, u64)]) -> Vec<(String, u64)> {
        parts.iter().map(|(name, scalars)| ((*name).to_owned(), *scalars)).collect()
    }

    #[test]
    fn a_vector_is_one_and_an_array_of_them_is_one_for_each() {
        let byte: &[u8] = &[35, 0, 3, FALLING, 7, 0];
        assert_eq!(parts(&[BIT, INTEGER, BITS, byte]), named(&[("[7:0]", 8)]));
        let words: &[u8] = &[31, 0, 4, 1, 2];
        let memory: &[u8] = &[35, 0, 5, 25, 2, 3];
        assert_eq!(parts(&[BIT, INTEGER, BITS, byte, words, memory]), named(&[("(2)[7:0]", 8), ("(3)[7:0]", 8)]));
    }

    #[test]
    fn fields_and_places_have_names() {
        let state: &[u8] = &[23, 0, 2, 3, 4];
        // integers by a state and by a number, in a record with a bit
        let table: &[u8] = &[31, 0, 2, 2, 3, 2];
        let small: &[u8] = &[35, 0, 4, 23, 0, 1, FALLING, 1, 0];
        let record: &[u8] = &[32, 0, 2, 4, 5, 3, 1];
        let named = named(&[
            (".run(idle,1)", 1),
            (".run(idle,0)", 1),
            (".run(run,1)", 1),
            (".run(run,0)", 1),
            (".idle", 1),
        ]);
        assert_eq!(parts(&[BIT, INTEGER, state, table, small, record]), named);
    }

    #[test]
    fn an_array_without_places_has_no_parts() {
        let none: &[u8] = &[35, 0, 3, 25, 5, 1];
        assert!(parts(&[BIT, INTEGER, BITS, none]).is_empty());
    }
}
