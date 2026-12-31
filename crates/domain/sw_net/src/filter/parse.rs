//! The text of a filter.

use super::check::{Asks, Check};
use super::value::{Compare, Literal, Span, bytes, expected};
use super::{Filter, FilterError, Test};
use sw_dissect::{DISSECTORS, ValueKind};
use sw_net_api::PACKET_FILTER_MAX;
use ww_si::{Bytes, Index};

/// Most parentheses and `not` in one another: each is a call within a call.
const DEPTH_MAX: usize = 32;
/// Most comparisons of one filter; each value of a set is one, and each name alone.
const COMPARISONS_MAX: usize = 128;

/// What stands between a name and its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Operator {
    Compare(Compare),
    In,
    Contains,
    Matches,
}

/// The operators, each longer sign before the one it begins with.
const OPERATORS: [(&str, Operator); 16] = [
    ("==", Operator::Compare(Compare::Equal)),
    ("!=", Operator::Compare(Compare::Unequal)),
    ("<=", Operator::Compare(Compare::AtMost)),
    (">=", Operator::Compare(Compare::AtLeast)),
    ("<", Operator::Compare(Compare::Less)),
    (">", Operator::Compare(Compare::Greater)),
    ("eq", Operator::Compare(Compare::Equal)),
    ("ne", Operator::Compare(Compare::Unequal)),
    ("le", Operator::Compare(Compare::AtMost)),
    ("ge", Operator::Compare(Compare::AtLeast)),
    ("lt", Operator::Compare(Compare::Less)),
    ("gt", Operator::Compare(Compare::Greater)),
    ("in", Operator::In),
    ("contains", Operator::Contains),
    ("matches", Operator::Matches),
    ("~", Operator::Matches),
];

/// Reads the filter `text`.
pub(super) fn filter(text: &str) -> Result<Filter, FilterError> {
    if text.len() > PACKET_FILTER_MAX {
        let end = text.floor_char_boundary(PACKET_FILTER_MAX);
        return Err(wrong(place(end), format!("a filter has at most {PACKET_FILTER_MAX} bytes")));
    }
    let mut parser = Parser {
        text,
        rest: text.trim_start(),
        depth: 0,
        comparisons: 0,
        checks: Vec::new(),
    };
    if parser.rest.is_empty() {
        return Ok(Filter::default());
    }
    let test = parser.any()?;
    if !parser.rest.is_empty() {
        let why = if parser.rest.starts_with(')') {
            "this parenthesis closes none"
        } else {
            "'and', 'or' or the end is expected"
        };
        return Err(wrong(parser.here(), why));
    }
    Ok(Filter { test: Some(test), checks: parser.checks })
}

/// A filter as it is read, by one method for each part of the grammar.
struct Parser<'t> {
    text: &'t str,
    /// The end of the text that is not read yet, without the space it began with.
    rest: &'t str,
    /// How many parentheses and `not` the rest is in.
    depth: usize,
    /// How many comparisons were read.
    comparisons: usize,
    checks: Vec<Check>,
}

impl Parser<'_> {
    /// Tests joined by `or`.
    fn any(&mut self) -> Result<Test, FilterError> {
        self.joined(["||", "or"], Self::all, Test::Any)
    }

    /// Tests joined by `and`.
    fn all(&mut self) -> Result<Test, FilterError> {
        self.joined(["&&", "and"], Self::one, Test::All)
    }

    /// Parts read by `part` with one of `signs` between two, which `join` makes one test of.
    fn joined(
        &mut self,
        signs: [&str; 2],
        part: fn(&mut Self) -> Result<Test, FilterError>,
        join: fn(Vec<Test>) -> Test,
    ) -> Result<Test, FilterError> {
        let first = part(self)?;
        let mut tests = Vec::new();
        while signs.iter().any(|sign| self.eat(sign)) {
            tests.push(part(self)?);
        }
        if tests.is_empty() {
            return Ok(first);
        }
        tests.insert(0, first);
        Ok(join(tests))
    }

    /// One test: a `not` with its test, parentheses, or what is asked of one name.
    fn one(&mut self) -> Result<Test, FilterError> {
        let at = self.here();
        if self.eat("!") || self.eat("not") {
            return Ok(Test::Not(Box::new(self.within(at, Self::one)?)));
        }
        if !self.eat("(") {
            return self.check();
        }
        let test = self.within(at, Self::any)?;
        if self.eat(")") {
            Ok(test)
        } else if self.rest.is_empty() {
            Err(wrong(at, "this parenthesis is never closed"))
        } else {
            Err(wrong(self.here(), "'and', 'or' or a closing parenthesis is expected"))
        }
    }

    /// What `read` reads, one deeper; the parenthesis or `not` it is in stands at `at`.
    fn within(&mut self, at: Bytes<u32>, read: fn(&mut Self) -> Result<Test, FilterError>) -> Result<Test, FilterError> {
        if self.depth >= DEPTH_MAX {
            return Err(wrong(at, format!("at most {DEPTH_MAX} parentheses and 'not' lie in one another")));
        }
        self.depth += 1;
        let test = read(self)?;
        self.depth -= 1;
        Ok(test)
    }

    /// A name, and what it has to be.
    fn check(&mut self) -> Result<Test, FilterError> {
        let at = self.here();
        let (name, rest) = split(self.rest, is_of_name);
        let kind = named(name, at)?;
        self.rest = rest.trim_start();
        let asks = if self.ends_test() {
            self.count(at)?;
            Asks::There
        } else {
            self.asks(name, kind)?
        };
        let nth = Index::new(u16::try_from(self.checks.len()).expect("at most COMPARISONS_MAX: each was counted"));
        self.checks.push(Check { name: name.to_owned(), asks });
        Ok(Test::Passes(nth))
    }

    /// Whether a test may end here, after a name alone.
    fn ends_test(&self) -> bool {
        let word = split(self.rest, is_of_name).0;
        self.rest.is_empty() || [")", "&&", "||"].iter().any(|sign| self.rest.starts_with(sign)) || ["and", "or"].contains(&word)
    }

    /// The operator after `name`, which holds a `kind` or is a layer, and what follows it.
    fn asks(&mut self, name: &str, kind: Option<ValueKind>) -> Result<Asks, FilterError> {
        let at = self.here();
        let operator = OPERATORS.iter().find_map(|(sign, operator)| self.eat(sign).then_some(*operator));
        let operator = operator.ok_or_else(|| wrong(at, "a comparison is expected, as ==, < or in"))?;
        if operator == Operator::Matches {
            return Err(FilterError::NotYet { at, what: "patterns (matches)" });
        }
        let kind = with_value(name, kind).map_err(|why| wrong(at, why))?;
        match operator {
            Operator::Compare(compare) => self.compared(compare, kind),
            Operator::In => self.set(kind).map(Asks::In),
            Operator::Contains if matches!(kind, ValueKind::Bytes | ValueKind::Mac) => {
                self.value(bytes, expected(ValueKind::Bytes)).map(Asks::Contains)
            }
            Operator::Contains if kind == ValueKind::Text => self.quoted().map(Asks::Contains),
            Operator::Contains | Operator::Matches => {
                Err(wrong(at, format!("contains looks in texts, bytes and MAC addresses, which {name} is not")))
            }
        }
    }

    /// The value of a comparison.
    fn compared(&mut self, compare: Compare, kind: ValueKind) -> Result<Asks, FilterError> {
        let value = self.literal(kind)?;
        if self.rest.starts_with("..") {
            return Err(wrong(self.here(), "a range stands in a set, as in {8000..8010}"));
        }
        Ok(Asks::Is(compare, value))
    }

    /// A set: values and ranges of `kind` in braces, a comma between two.
    fn set(&mut self, kind: ValueKind) -> Result<Vec<Span>, FilterError> {
        if !self.eat("{") {
            return Err(wrong(self.here(), "a set is expected, as {80, 443, 8000..8010}"));
        }
        let mut spans = vec![self.span(kind)?];
        while !self.eat("}") {
            if !self.eat(",") {
                return Err(wrong(self.here(), "a comma or the closing brace of the set is expected"));
            }
            spans.push(self.span(kind)?);
        }
        Ok(spans)
    }

    /// One value or one range of a set.
    fn span(&mut self, kind: ValueKind) -> Result<Span, FilterError> {
        let at = self.here();
        let low = self.literal(kind)?;
        if !self.eat("..") {
            return Ok(Span::One(low));
        }
        let high = self.literal(kind)?;
        if [&low, &high].iter().any(|end| matches!(end, Literal::Network { .. })) {
            return Err(wrong(at, "a range goes from one address to another, not from or to a network"));
        }
        if high < low {
            return Err(wrong(at, "this range ends before it begins"));
        }
        Ok(Span::Range(low, high))
    }

    /// A value of `kind`.
    fn literal(&mut self, kind: ValueKind) -> Result<Literal, FilterError> {
        if kind == ValueKind::Text {
            return self.quoted().map(Literal::Bytes);
        }
        self.value(|text| Literal::read(text, kind), expected(kind))
    }

    /// The text in quotes that is next, in UTF-8. After a backslash an `n` ends a line, and any other letter is itself.
    fn quoted(&mut self) -> Result<Vec<u8>, FilterError> {
        let at = self.here();
        self.count(at)?;
        let inside = self.rest.strip_prefix('"').ok_or_else(|| wrong(at, expected(ValueKind::Text)))?;
        let mut text = String::new();
        let mut letters = inside.chars();
        while let Some(letter) = letters.next() {
            match letter {
                '"' => {
                    self.rest = letters.as_str().trim_start();
                    return Ok(text.into_bytes());
                }
                '\\' => text.extend(letters.next().map(|letter| if letter == 'n' { '\n' } else { letter })),
                letter => text.push(letter),
            }
        }
        Err(wrong(at, "this quote is never closed"))
    }

    /// The value `read` makes of the next word; `why` says what is expected where it makes none.
    fn value<T>(&mut self, read: impl Fn(&str) -> Option<T>, why: &str) -> Result<T, FilterError> {
        let at = self.here();
        self.count(at)?;
        let (word, _) = split(self.rest, is_of_value);
        // two dots are the sign of a range
        let word = word.split_once("..").map_or(word, |(low, _)| low);
        let value = read(word).ok_or_else(|| wrong(at, why))?;
        self.rest = self.rest.split_at(word.len()).1.trim_start();
        Ok(value)
    }

    /// Counts a comparison, which stands at `at`.
    fn count(&mut self, at: Bytes<u32>) -> Result<(), FilterError> {
        if self.comparisons >= COMPARISONS_MAX {
            return Err(wrong(at, format!("a filter has at most {COMPARISONS_MAX} comparisons, each value of a set is one")));
        }
        self.comparisons += 1;
        Ok(())
    }

    /// Goes past `sign` where the rest begins with it; a word has to end there too.
    fn eat(&mut self, sign: &str) -> bool {
        let rest = if sign.starts_with(|letter: char| letter.is_ascii_alphabetic()) {
            let (word, rest) = split(self.rest, is_of_name);
            (word == sign).then_some(rest)
        } else {
            self.rest.strip_prefix(sign)
        };
        if let Some(rest) = rest {
            self.rest = rest.trim_start();
        }
        rest.is_some()
    }

    /// Where the rest begins in the text.
    fn here(&self) -> Bytes<u32> {
        place(self.text.len().saturating_sub(self.rest.len()))
    }
}

/// What the field called `name`, which stands at `at`, holds; `None` for a layer.
fn named(name: &str, at: Bytes<u32>) -> Result<Option<ValueKind>, FilterError> {
    let kind = sw_dissect::fields().find(|field| field.is_called(name)).map(|field| field.kind);
    let is_layer = name == "frame" || DISSECTORS.iter().any(|dissector| dissector.name == name);
    if is_layer || kind.is_some() {
        return Ok(kind);
    }
    let why = if name.is_empty() {
        "the name of a field is expected".to_owned()
    } else {
        format!("no field is called {name}")
    };
    Err(wrong(at, why))
}

/// The kind of value the field `name` has, or why it has none; `kind` is `None` for a layer.
fn with_value(name: &str, kind: Option<ValueKind>) -> Result<ValueKind, String> {
    match kind {
        None => Err(format!("{name} is a layer, which has no value")),
        Some(ValueKind::Group) => Err(format!("{name} is a group of fields, which has no value")),
        Some(kind) => Ok(kind),
    }
}

/// Whether a name may hold `letter`; a word such as `and` ends where a name does.
fn is_of_name(letter: char) -> bool {
    letter.is_ascii_alphanumeric() || matches!(letter, '.' | '_' | '-')
}

/// Whether a value may hold `letter`.
fn is_of_value(letter: char) -> bool {
    letter.is_ascii_alphanumeric() || matches!(letter, '.' | ':' | '/' | '-')
}

/// `text` up to the first letter that is not `within`, and the rest.
fn split(text: &str, within: fn(char) -> bool) -> (&str, &str) {
    text.split_at(text.find(|letter| !within(letter)).unwrap_or(text.len()))
}

/// The place `at`; a filter is far shorter than its type reaches.
fn place(at: usize) -> Bytes<u32> {
    Bytes::new(u32::try_from(at).unwrap_or(u32::MAX))
}

/// Says that the text is no filter for what stands at `at`.
fn wrong(at: Bytes<u32>, why: impl Into<String>) -> FilterError {
    FilterError::Wrong { at, why: why.into() }
}
