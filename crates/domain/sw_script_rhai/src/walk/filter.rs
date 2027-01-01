//! A filter over the fields of an item (TL-380), as one expression: `id == 0x123 && EngineSpeed > 3000`.
//!
//! Its tree is taken apart into the tests of `sw_filter`, leaf by leaf, and those are answered in one walk over an item without
//! running anything. A leaf that is no such test runs as an expression of its own ([leaf]), only for the items the tests do
//! not settle.
//!
//! - `speed > 3000`, also `3000 < speed`: a field against a value. Bytes and addresses are texts: `data == "02:04"`.
//! - `port in [80, 443]`, `port in 8000..=8010`: one of several, or a range.
//! - `name.contains("oto")`, `"oto" in name`: a part of a text, or of bytes.
//! - `extended`, `!extended`: a flag that is set, or a field that is there.
//! - `&&`, `||`, `!` and parentheses join them.

mod leaf;

use crate::engine::{engine, place, read};
use crate::functions;
use rhai::{ASTFlags, Expr, FnCallExpr, Position, Stmt};
use sw_filter::{
    Asks, Builder, Compare, DEPTH_MAX, Filter, FilterError, Kind, Literal, Named, Names, Span, TEXT_MAX, Test, bytes, expected,
};
use sw_script::Limits;
use sw_script_api::TextPlace;
use ww_si::Bytes;

/// What a part is called that is neither a test nor an expression over fields.
const NOT_YET: &str = "statements, functions of its own and texts with values in them";

/// The filter `text` over items with the fields `names`; an empty one passes every item.
pub fn filter(text: &str, names: &dyn Names) -> Result<Filter, FilterError> {
    if text.len() > TEXT_MAX {
        let at = bytes_of(text.floor_char_boundary(TEXT_MAX));
        return Err(FilterError::wrong(at, format!("a filter has at most {TEXT_MAX} bytes")));
    }
    if text.trim().is_empty() {
        return Ok(Filter::default());
    }
    let ast = read(&engine(&Limits::default()), text).map_err(|fault| {
        let at = fault.at.map_or(Bytes::new(0), |at| byte_at(text, at));
        FilterError::wrong(at, fault.message)
    })?;
    if !functions::names(&ast).is_empty() {
        return Err(FilterError::wrong(Bytes::new(0), "a filter is one expression, without functions"));
    }
    let mut reader = Reader { text, names, built: Builder::default(), depth: 0 };
    let test = reader.only(ast.statements())?;
    Ok(reader.built.build(test))
}

/// An expression as it is taken apart.
struct Reader<'t> {
    text: &'t str,
    names: &'t dyn Names,
    built: Builder,
    /// How many tests the one at hand lies in.
    depth: usize,
}

/// A field, and the call at the end of its name where there is one.
struct Path<'e> {
    name: String,
    call: Option<&'e FnCallExpr>,
}

impl Reader<'_> {
    /// The test that the one expression of `statements` is.
    fn only(&mut self, statements: &[Stmt]) -> Result<Test, FilterError> {
        let (at, why) = match statements {
            [Stmt::Expr(expr)] => return self.test(expr),
            [Stmt::FnCall(call, at)] => return self.test(&Expr::FnCall(call.clone(), *at)),
            [_] => (Bytes::new(0), "a filter is one expression, as id == 5, with == for equal"),
            [] => (Bytes::new(0), "a filter is one expression, and this is none"),
            [_, second, ..] => (self.at(second.position()), "a filter is one expression: join two with &&"),
        };
        Err(FilterError::wrong(at, why))
    }

    /// The test that `expr` is.
    fn test(&mut self, expr: &Expr) -> Result<Test, FilterError> {
        let at = start_of(expr);
        if self.depth >= DEPTH_MAX {
            return Err(self.wrong(at, format!("at most {DEPTH_MAX} parentheses and '!' lie in one another")));
        }
        self.depth += 1;
        let test = match expr {
            Expr::And(parts, _) => self.each(parts).map(Test::All),
            Expr::Or(parts, _) => self.each(parts).map(Test::Any),
            Expr::FnCall(call, at) => match (call.name.as_str(), call.args.as_slice()) {
                ("!", [inner]) => self.test(inner).map(|test| Test::Not(Box::new(test))),
                _ => self.call(call, *at).or_else(|error| self.run(expr, error)),
            },
            other => self.leaf(other).or_else(|error| self.run(other, error)),
        }?;
        self.depth -= 1;
        Ok(test)
    }

    fn each(&mut self, parts: &[Expr]) -> Result<Vec<Test>, FilterError> {
        parts.iter().map(|part| self.test(part)).collect()
    }

    /// `expr` as an expression that runs, where `error` says that it is no test of one field.
    fn run(&mut self, expr: &Expr, error: FilterError) -> Result<Test, FilterError> {
        match error {
            FilterError::NotYet { .. } => leaf::test(self, expr),
            FilterError::Wrong { .. } => Err(error),
        }
    }

    /// The test an operator or a call at `at` is.
    fn call(&mut self, call: &FnCallExpr, at: Position) -> Result<Test, FilterError> {
        match (call.name.as_str(), call.args.as_slice()) {
            // `x in set`, which the parser turns into this call
            ("contains", [set, one]) => self.contains(set, one, at),
            (sign, [left, right]) => {
                let compare = compare(sign).ok_or_else(|| self.not_yet(at))?;
                self.compared(compare, left, right, at)
            }
            _ => Err(self.not_yet(at)),
        }
    }

    /// The test that a name is, alone or with a call at its end.
    fn leaf(&mut self, expr: &Expr) -> Result<Test, FilterError> {
        let at = start_of(expr);
        let path = path(expr).ok_or_else(|| self.not_yet(at))?;
        let named = self.named(&path.name, at)?;
        match path.call {
            None => {
                self.count(at)?;
                Ok(self.built.check(&path.name, named, Asks::There))
            }
            Some(call) => match (call.name.as_str(), call.args.as_slice()) {
                ("contains", [part]) => self.part(&path.name, named, part, at),
                _ => Err(self.not_yet(at)),
            },
        }
    }

    /// `left` against `right`, one a field and the other a value.
    fn compared(&mut self, compare: Compare, left: &Expr, right: &Expr, at: Position) -> Result<Test, FilterError> {
        let (compare, field, value) = match (path(left), path(right)) {
            (Some(field), None) => (compare, (field, left), right),
            (None, Some(field)) => (compare.turned(), (field, right), left),
            _ => return Err(self.not_yet(at)),
        };
        let (Path { name, call: None }, expr) = field else {
            return Err(self.not_yet(at));
        };
        let named = self.named(&name, start_of(expr))?;
        let kind = named.with_value(&name).map_err(|why| self.wrong(start_of(expr), why))?;
        let value = self.literal(value, kind)?;
        Ok(self.built.check(&name, named, Asks::Is(compare, value)))
    }

    /// `one in set`: a field in a list or a range, or a value in a field.
    fn contains(&mut self, set: &Expr, one: &Expr, at: Position) -> Result<Test, FilterError> {
        if let Some(Path { name, call: None }) = path(set) {
            let named = self.named(&name, start_of(set))?;
            return self.part(&name, named, one, at);
        }
        let Some(Path { name, call: None }) = path(one) else {
            return Err(self.not_yet(at));
        };
        let named = self.named(&name, start_of(one))?;
        let kind = named.with_value(&name).map_err(|why| self.wrong(start_of(one), why))?;
        let spans = match set {
            Expr::Array(values, _) if values.is_empty() => return Err(self.wrong(at, "a list without a value passes nothing")),
            Expr::Array(values, _) => values.iter().map(|value| self.span(value, kind)).collect::<Result<_, _>>()?,
            range => vec![self.span(range, kind)?],
        };
        Ok(self.built.check(&name, named, Asks::In(spans)))
    }

    /// The field `name` with `part` in it.
    fn part(&mut self, name: &str, named: Named, part: &Expr, at: Position) -> Result<Test, FilterError> {
        let kind = named.with_value(name).map_err(|why| self.wrong(at, why))?;
        let at_part = start_of(part);
        if path(part).is_some() || matches!(part, Expr::FnCall(..)) {
            return Err(self.not_yet(at_part));
        }
        let looked_for = match kind {
            // a part of a MAC address is no address
            Kind::Bytes | Kind::Mac => {
                self.count(at_part)?;
                text(part).and_then(bytes).ok_or_else(|| self.wrong(at_part, expected(Kind::Bytes)))?
            }
            Kind::Text | Kind::Any => {
                self.count(at_part)?;
                let text = text(part).ok_or_else(|| self.wrong(at_part, expected(Kind::Text)))?;
                text.as_bytes().to_vec()
            }
            _ => return Err(self.wrong(at, format!("contains looks in texts, bytes and MAC addresses, which {name} is not"))),
        };
        Ok(self.built.check(name, named, Asks::Contains(looked_for)))
    }

    /// A value of a list, or a range.
    fn span(&mut self, expr: &Expr, kind: Kind) -> Result<Span, FilterError> {
        let Expr::FnCall(call, at) = expr else {
            return self.literal(expr, kind).map(Span::One);
        };
        let (low, high, is_open) = match (call.name.as_str(), call.args.as_slice()) {
            ("..=", [low, high]) => (low, high, false),
            ("..", [low, high]) => (low, high, true),
            _ => return Err(self.not_yet(*at)),
        };
        let (low, high) = (self.literal(low, kind)?, self.literal(high, kind)?);
        if low.is_network() || high.is_network() {
            return Err(self.wrong(*at, "a range goes from one address to another, not from or to a network"));
        }
        let high = if is_open {
            high.before(kind)
                .ok_or_else(|| self.wrong(*at, "a range of these ends with ..=, its last one included"))?
        } else {
            high
        };
        if low.is_over(&high) {
            return Err(self.wrong(*at, "this range ends before it begins"));
        }
        Ok(Span::Range(low, high))
    }

    /// The value `expr` writes for a field of `kind`.
    fn literal(&mut self, expr: &Expr, kind: Kind) -> Result<Literal, FilterError> {
        let at = start_of(expr);
        self.count(at)?;
        let literal = match expr {
            Expr::IntegerConstant(number, _) => whole((*number).into(), kind),
            Expr::FloatConstant(number, _) if matches!(kind, Kind::Real | Kind::Any) => Literal::real(**number),
            Expr::BoolConstant(set, _) if matches!(kind, Kind::Flag | Kind::Any) => Some(Literal::Whole((*set).into())),
            Expr::StringConstant(text, _) if matches!(kind, Kind::Text | Kind::Any) => Some(Literal::Bytes(text.as_bytes().to_vec())),
            Expr::StringConstant(text, _) if matches!(kind, Kind::Bytes | Kind::Mac | Kind::Ipv4 | Kind::Ipv6) => Literal::read(text, kind),
            Expr::FloatConstant(..) | Expr::BoolConstant(..) | Expr::StringConstant(..) => None,
            Expr::CharConstant(..) => None,
            _ => return Err(self.not_yet(at)),
        };
        literal.ok_or_else(|| self.wrong(at, expected_here(kind)))
    }

    /// What `name`, which stands at `at`, stands for.
    fn named(&self, name: &str, at: Position) -> Result<Named, FilterError> {
        self.names.find(name).ok_or_else(|| self.wrong(at, format!("no field is called {name}")))
    }

    fn count(&mut self, at: Position) -> Result<(), FilterError> {
        let at = self.at(at);
        self.built.count(at)
    }

    fn at(&self, position: Position) -> Bytes<u32> {
        place(position).map_or(Bytes::new(0), |at| byte_at(self.text, at))
    }

    fn wrong(&self, at: Position, why: impl Into<String>) -> FilterError {
        FilterError::wrong(self.at(at), why)
    }

    fn not_yet(&self, at: Position) -> FilterError {
        FilterError::NotYet { at: self.at(at), what: NOT_YET }
    }
}

/// Where `expr` begins in the text. An operator stands at its sign, after the value on its left.
fn start_of(expr: &Expr) -> Position {
    let first = match expr {
        Expr::FnCall(call, _) => call.args.first(),
        Expr::And(parts, _) | Expr::Or(parts, _) => parts.first(),
        Expr::Dot(both, ..) | Expr::Index(both, ..) => Some(&both.lhs),
        _ => None,
    };
    let own = expr.start_position();
    // the name of a function stands before its first value
    first.map(start_of).filter(|first| !first.is_none() && *first < own).unwrap_or(own)
}

/// The comparison `sign` is.
fn compare(sign: &str) -> Option<Compare> {
    Some(match sign {
        "==" => Compare::Equal,
        "!=" => Compare::Unequal,
        "<" => Compare::Less,
        ">" => Compare::Greater,
        "<=" => Compare::AtMost,
        ">=" => Compare::AtLeast,
        _ => return None,
    })
}

/// The whole `number` as a value of `kind`.
fn whole(number: i128, kind: Kind) -> Option<Literal> {
    let fits = match kind {
        Kind::Natural => number >= 0,
        Kind::Flag => (0..=1).contains(&number),
        Kind::Whole | Kind::Real | Kind::Any => true,
        Kind::Mac | Kind::Ipv4 | Kind::Ipv6 | Kind::Bytes | Kind::Text | Kind::Group => false,
    };
    fits.then_some(Literal::Whole(number))
}

/// What a value of `kind` looks like in this language, where bytes and addresses are texts.
fn expected_here(kind: Kind) -> &'static str {
    match kind {
        Kind::Mac => "a MAC address in quotes is expected, as \"02:00:5e:10:00:01\"",
        Kind::Ipv4 => "an IPv4 address or network in quotes is expected, as \"192.0.2.1\" or \"192.0.2.0/24\"",
        Kind::Ipv6 => "an IPv6 address or network in quotes is expected, as \"2001:db8::1\" or \"2001:db8::/32\"",
        Kind::Bytes => "bytes in quotes are expected, two hex digits each, as \"02:04\"",
        _ => expected(kind),
    }
}

/// The text `expr` writes.
fn text(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::StringConstant(text, _) => Some(text.as_str()),
        _ => None,
    }
}

/// The dotted name `expr` is, with the call at its end.
fn path(expr: &Expr) -> Option<Path<'_>> {
    let mut path = Path { name: String::new(), call: None };
    follow(expr, &mut path).then_some(path)
}

/// Adds `expr` to `path`; whether it is a part of a name.
fn follow<'e>(expr: &'e Expr, path: &mut Path<'e>) -> bool {
    match expr {
        _ if path.call.is_some() => false,
        Expr::Variable(variable, ..) => add(&variable.1, path),
        Expr::Property(property, _) => add(&property.2, path),
        Expr::MethodCall(call, _) => {
            path.call = Some(call);
            true
        }
        Expr::Dot(both, flags, _) if !flags.contains(ASTFlags::NEGATED) => follow(&both.lhs, path) && follow(&both.rhs, path),
        _ => false,
    }
}

fn add(name: &str, path: &mut Path<'_>) -> bool {
    if !path.name.is_empty() {
        path.name.push('.');
    }
    path.name.push_str(name);
    true
}

/// The byte of `text` at `place`, which counts letters.
fn byte_at(text: &str, place: TextPlace) -> Bytes<u32> {
    let before = place.line.saturating_sub(1) as usize;
    let start: usize = text.split_inclusive('\n').take(before).map(str::len).sum();
    let line = text.get(start..).unwrap_or_default();
    let letters = place.column.saturating_sub(1) as usize;
    bytes_of(start + line.char_indices().nth(letters).map_or(line.len(), |(at, _)| at))
}

/// `at`, which a filter's length bounds.
fn bytes_of(at: usize) -> Bytes<u32> {
    Bytes::new(u32::try_from(at).unwrap_or(u32::MAX))
}
