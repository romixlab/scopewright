//! What a value of the API looks like in a script: its kind, its fields and variants, and one written out.
//!
//! It reads the JSON Schema `ww_json` makes of a type, because a script's value goes to a command as that JSON. So the
//! help, the completion and the call agree on what a value is.

use crate::table::first_sentence;
use crate::value::Value;
use serde_json::Value as Json;
use ww_quantity::{DynQuantity, parse_quantity};
use ww_si::Count;
use ww_si::units::Item;

/// Most links followed from a type to its definition.
const LINKS_MAX: usize = 16;
/// Deepest nesting of a value written out.
const WRITTEN_DEPTH_MAX: usize = 16;
/// Most elements of a list written out, and most bytes.
const WRITTEN_ITEMS_MAX: Count<Item, u8> = Count::new(64);
/// Most values in one example, over all its levels: lists of lists end there.
pub(crate) const WRITTEN_VALUES_MAX: usize = 1024;
/// Most variants or fields the words name.
const NAMED_MAX: usize = 8;
/// The largest number whose range the words tell; above it the range is only the storage's.
const TOLD_RANGE_MAX: i64 = 65_535;
/// How the descriptions `ww_json` writes for a type itself start; what starts otherwise is a doc comment.
const TYPE_WORDS: [&str; 9] = [
    "A quantity",
    "A position in",
    "A number counted",
    "A sequence number",
    "A f32",
    "A f64",
    "The linear value of a code",
    "At most ",
    "Bytes: ",
];
/// The words Rhai 1.27 keeps for itself: its keywords, its reserved words and its own functions.
#[rustfmt::skip]
const RESERVED: [&str; 62] = [
    "Fn", "_", "as", "async", "await", "break", "call", "case", "catch", "const", "continue", "curry", "debug", "default", "do", "else",
    "eval", "export", "false", "fn", "for", "go", "goto", "if", "import", "in", "is", "is_def_fn", "is_def_var", "is_shared", "let",
    "loop", "match", "module", "new", "nil", "null", "package", "print", "private", "protected", "public", "return", "shared", "spawn",
    "static", "super", "switch", "sync", "this", "thread", "throw", "true", "try", "type_of", "until", "use", "var", "void", "while",
    "with", "yield",
];

/// What a script writes for a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A number with its unit, or a whole number when `q` does not know the unit.
    Quantity,
    /// One of some variants.
    Choice,
    /// Values by name.
    Map,
    /// Values in order.
    List,
    /// Bytes.
    Bytes,
    /// Yes or no.
    Flag,
    /// A whole number.
    Whole,
    /// A number.
    Number,
    /// A text.
    Text,
    /// Nothing a script can write.
    Other,
}

/// One type of a schema document.
#[derive(Debug, Clone, Copy)]
pub struct Shape<'d> {
    doc: &'d Json,
    at: &'d Json,
    docs: &'d str,
    /// Whether `()` may stand for it.
    pub may_be_none: bool,
}

/// A variant of a [Kind::Choice].
#[derive(Debug, Clone, Copy)]
pub struct Variant<'d> {
    /// Its name.
    pub name: &'d str,
    /// What it holds; `None` for a name alone.
    pub inner: Option<Shape<'d>>,
    /// Its doc comment; empty without one.
    pub docs: &'d str,
}

/// A name a map may hold.
#[derive(Debug, Clone, Copy)]
pub struct Member<'d> {
    /// The name.
    pub name: &'d str,
    /// Its value.
    pub shape: Shape<'d>,
    /// Whether it must be there.
    pub is_required: bool,
}

impl<'d> Shape<'d> {
    /// The type the document `doc` is of.
    #[must_use]
    pub fn of(doc: &'d Json) -> Self {
        Self::resolved(doc, doc)
    }

    fn resolved(doc: &'d Json, at: &'d Json) -> Self {
        let mut shape = Self { doc, at, docs: "", may_be_none: false };
        for _ in 0..LINKS_MAX {
            if shape.docs.is_empty() {
                shape.docs = shape.at["description"].as_str().unwrap_or_default();
            }
            let next = if let Some(link) = shape.at["$ref"].as_str() {
                link.strip_prefix("#/$defs/").and_then(|name| doc["$defs"].get(name))
            } else if shape.at["anyOf"][0]["type"] == "null" {
                shape.may_be_none = true;
                shape.at["anyOf"].get(1)
            } else {
                None
            };
            let Some(next) = next else { break };
            shape.at = next;
        }
        shape
    }

    fn inner(self, at: &'d Json) -> Self {
        Self::resolved(self.doc, at)
    }

    /// The form a script writes: the first where there are several, as of a number that is also a text.
    fn form(self) -> &'d Json {
        self.at["anyOf"].get(0).unwrap_or(self.at)
    }

    /// The first sentence of its doc comment; empty without one.
    #[must_use]
    pub fn about(self) -> String {
        if TYPE_WORDS.iter().any(|words| self.docs.starts_with(words)) {
            return String::new();
        }
        first_sentence(&[self.docs.to_owned()])
    }

    /// What a script writes for it.
    #[must_use]
    pub fn kind(self) -> Kind {
        let form = self.form();
        if self.unit().is_some() {
            return Kind::Quantity;
        }
        if self.at["oneOf"].is_array() || form["enum"].is_array() {
            return Kind::Choice;
        }
        match form["type"].as_str() {
            Some("object") => Kind::Map,
            Some("array") => Kind::List,
            Some("boolean") => Kind::Flag,
            Some("integer") => Kind::Whole,
            Some("number") => Kind::Number,
            Some("string") => text_kind(form),
            _ => Kind::Other,
        }
    }

    /// The symbol of its unit.
    fn unit(self) -> Option<&'d str> {
        self.at["x-unit"].as_str()
    }

    /// The names a map in its place may hold: the fields, or the variants that hold something.
    #[must_use]
    pub fn members(self) -> Vec<Member<'d>> {
        if self.kind() == Kind::Choice {
            let held = self.variants().into_iter().filter_map(|variant| {
                let shape = variant.inner?;
                Some(Member { name: variant.name, shape, is_required: false })
            });
            return held.collect();
        }
        let required = self.form()["required"].as_array().map_or(&[][..], Vec::as_slice);
        let fields = self.form()["properties"].as_object().into_iter().flatten();
        fields
            .map(|(name, at)| Member {
                name,
                shape: self.inner(at),
                is_required: required.iter().any(|required| required == name.as_str()),
            })
            .collect()
    }

    /// The member called `name`.
    #[must_use]
    pub fn member(self, name: &str) -> Option<Self> {
        self.members().into_iter().find(|member| member.name == name).map(|member| member.shape)
    }

    /// Its variants, without one only a newer version knows.
    #[must_use]
    pub fn variants(self) -> Vec<Variant<'d>> {
        if let Some(names) = self.form()["enum"].as_array() {
            return names.iter().filter_map(Json::as_str).map(|name| Variant { name, inner: None, docs: "" }).collect();
        }
        let branches = self.at["oneOf"].as_array().into_iter().flatten();
        branches
            .filter_map(|branch| {
                let docs = branch["description"].as_str().unwrap_or_default();
                if let Some(name) = branch["const"].as_str() {
                    return Some(Variant { name, inner: None, docs });
                }
                let (name, inner) = branch["properties"].as_object()?.iter().next()?;
                Some(Variant { name, inner: Some(self.inner(inner)), docs })
            })
            .collect()
    }

    /// The element of a list at `place`, counted from 0.
    #[must_use]
    pub fn element(self, place: usize) -> Option<Self> {
        let form = self.form();
        let one = form["prefixItems"].get(place).or_else(|| form.get("items").filter(|items| items.is_object()))?;
        Some(self.inner(one))
    }

    /// The number of an example, 1 when it is in the range.
    fn number(self) -> &'d str {
        let bound = |name: &str| self.at[name].as_str().and_then(|text| text.split_whitespace().next());
        let is = |text: &str, test: fn(f64) -> bool| text.parse::<f64>().is_ok_and(test);
        let least = bound("x-min").filter(|least| is(least, |least| least > 1.0));
        let most = bound("x-max").filter(|most| is(most, |most| most < 1.0));
        least.or(most).unwrap_or("1")
    }

    /// An example of a quantity; `None` for what is none, or whose unit is a word of its own that `q` does not know:
    /// a script writes that as a whole number.
    #[must_use]
    pub fn quantity(self) -> Option<DynQuantity> {
        let unit = match self.unit()? {
            "any" => "V",
            unit => unit,
        };
        parse_quantity(&format!("{} {unit}", self.number()), None).ok()
    }

    /// An example of a value: what must be there, and no more.
    #[must_use]
    pub fn example(self) -> Value {
        self.example_of(&mut { WRITTEN_VALUES_MAX })
    }

    /// An example as [Self::example] that takes its values from the `left` ones, and ends when none is.
    pub(crate) fn example_of(self, left: &mut usize) -> Value {
        self.example_within(WRITTEN_DEPTH_MAX, left)
    }

    fn example_within(self, depth: usize, left: &mut usize) -> Value {
        let (Some(below), Some(after)) = (depth.checked_sub(1), left.checked_sub(1)) else {
            return Value::Unit;
        };
        *left = after;
        match self.kind() {
            Kind::Quantity => self.quantity().map_or_else(|| Value::Integer(self.number().parse().unwrap_or(1)), Value::Quantity),
            Kind::Choice => self.example_choice(below, left),
            Kind::Map => self.example_map(below, left),
            Kind::List => self.example_list(below, left),
            Kind::Bytes => Value::Text("00".repeat(self.length("minLength", "maxLength", 4) / 2)),
            Kind::Flag => Value::Flag(true),
            Kind::Whole => {
                let bound = |name: &str| self.form()[name].as_i64();
                Value::Integer(1_i64.min(bound("maximum").unwrap_or(1)).max(bound("minimum").unwrap_or(1)))
            }
            Kind::Number => Value::Float(1.0),
            Kind::Text => Value::Text("text".chars().cycle().take(self.length("minLength", "maxLength", 4)).collect()),
            Kind::Other => Value::Unit,
        }
    }

    fn example_map(self, below: usize, left: &mut usize) -> Value {
        let mut fields = Vec::new();
        for member in self.members().into_iter().filter(|member| member.is_required) {
            if *left == 0 {
                break;
            }
            fields.push((member.name.to_owned(), member.shape.example_within(below, left)));
        }
        Value::Map(fields)
    }

    fn example_choice(self, below: usize, left: &mut usize) -> Value {
        let variants = self.variants();
        let Some(variant) = variants.iter().find(|variant| variant.inner.is_none()).or(variants.first()) else {
            return Value::Unit;
        };
        match variant.inner {
            None => Value::Text(variant.name.to_owned()),
            Some(inner) => Value::Map(vec![(variant.name.to_owned(), inner.example_within(below, left))]),
        }
    }

    fn example_list(self, below: usize, left: &mut usize) -> Value {
        let form = self.form();
        let count = form["prefixItems"].as_array().map_or_else(|| self.length("minItems", "maxItems", 1), Vec::len);
        let mut elements = Vec::new();
        for element in (0..count.min(usize::from(WRITTEN_ITEMS_MAX.get()))).map_while(|place| self.element(place)) {
            if *left == 0 {
                break;
            }
            elements.push(element.example_within(below, left));
        }
        Value::List(elements)
    }

    /// `usual`, within the bounds of the type called `least` and `most`.
    fn length(self, least: &str, most: &str, usual: usize) -> usize {
        let bound = |name: &str| self.form()[name].as_u64().and_then(|bound| usize::try_from(bound).ok());
        let length = usual.min(bound(most).unwrap_or(usual)).max(bound(least).unwrap_or(0));
        length.min(usize::from(WRITTEN_ITEMS_MAX.get()))
    }

    /// What it takes, in words: `a quantity in V, from 0 V to 5 V`.
    #[must_use]
    pub fn words(self) -> String {
        let words = self.kind_words();
        if self.may_be_none { format!("{words}, or ()") } else { words }
    }

    fn kind_words(self) -> String {
        match self.kind() {
            Kind::Quantity => self.quantity_words(),
            Kind::Choice => self.choice_words(),
            Kind::Map => format!("a map of {}", listed(self.members().into_iter().map(|member| member.name.to_owned()))),
            Kind::List => "a list".to_owned(),
            Kind::Bytes => "bytes, or their hex digits as a text".to_owned(),
            Kind::Flag => "true or false".to_owned(),
            Kind::Whole => self.whole_words(),
            Kind::Number => "a number".to_owned(),
            Kind::Text => self.text_words(),
            Kind::Other => "nothing a script can write".to_owned(),
        }
    }

    fn text_words(self) -> String {
        match self.form()["maxLength"].as_u64() {
            None => "a text".to_owned(),
            Some(most) => format!("a text of at most {most} bytes"),
        }
    }

    fn quantity_words(self) -> String {
        let range = match (self.at["x-min"].as_str(), self.at["x-max"].as_str()) {
            (Some(least), Some(most)) => format!(", from {least} to {most}"),
            (Some(least), None) => format!(", {least} or more"),
            (None, Some(most)) => format!(", at most {most}"),
            (None, None) => String::new(),
        };
        match self.unit() {
            Some("any") => "a quantity in any unit".to_owned(),
            Some(unit) if self.quantity().is_some() => {
                let what = if self.at["x-quantity"] == "point" {
                    "a point in time"
                } else {
                    "a quantity"
                };
                format!("{what} in {unit}{range}")
            }
            unit => format!("a whole number, each one {}{range}", unit.unwrap_or("item")),
        }
    }

    fn choice_words(self) -> String {
        let variants = self.variants().into_iter().map(|variant| match variant.inner {
            None => written(&Value::Text(variant.name.to_owned())),
            Some(_) => format!("#{{ {}: … }}", key(variant.name)),
        });
        format!("one of {}", listed(variants))
    }

    fn whole_words(self) -> String {
        let bound = |name: &str| self.form()[name].as_i64();
        match (bound("minimum"), bound("maximum")) {
            (Some(least), Some(most)) if most <= TOLD_RANGE_MAX => format!("a whole number from {least} to {most}"),
            _ => "a whole number".to_owned(),
        }
    }
}

/// [Kind::Bytes] for a text of hex digits, whose type is `form`.
fn text_kind(form: &Json) -> Kind {
    let is_hex = form["pattern"].as_str().is_some_and(|pattern| pattern.starts_with("^([0-9a-fA-F]"));
    if is_hex { Kind::Bytes } else { Kind::Text }
}

/// The first of `names`, and how many more there are.
fn listed(names: impl Iterator<Item = String>) -> String {
    let names: Vec<String> = names.collect();
    let shown = names.iter().take(NAMED_MAX).map(String::as_str).collect::<Vec<_>>().join(", ");
    match names.len().saturating_sub(NAMED_MAX) {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

/// Whether `name` is made of the letters, digits and `_` a name in a script is made of.
pub(crate) fn is_name(name: &str) -> bool {
    let is_word = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    is_word && !name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit())
}

/// `name` as the key of a map.
#[must_use]
pub fn key(name: &str) -> String {
    if is_name(name) && !RESERVED.contains(&name) {
        name.to_owned()
    } else {
        quoted(name)
    }
}

/// `text` as a script writes it.
pub(crate) fn quoted(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => quoted.extend(['\\', c]),
            '\n' => quoted.push_str("\\n"),
            _ => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

/// `value` as a script writes it.
#[must_use]
pub fn written(value: &Value) -> String {
    let list = |parts: Vec<String>| parts.join(", ");
    match value {
        Value::Unit => "()".to_owned(),
        Value::Flag(flag) => flag.to_string(),
        Value::Integer(number) => number.to_string(),
        // `{:?}` keeps the `.0` that makes it no whole number
        Value::Float(number) => format!("{number:?}"),
        Value::Text(text) => quoted(text),
        Value::Bytes(bytes) => format!("[{}]", list(bytes.iter().map(u8::to_string).collect())),
        Value::List(values) => format!("[{}]", list(values.iter().map(written).collect())),
        Value::Map(fields) => written_map(fields),
        Value::Quantity(quantity) => format!("q({})", quoted(&quantity.to_string())),
        Value::Time(at) => format!("q(\"{} ns\")", at.raw()),
    }
}

fn written_map(fields: &[(String, Value)]) -> String {
    if fields.is_empty() {
        return "#{}".to_owned();
    }
    let fields = fields.iter().map(|(name, value)| format!("{}: {}", key(name), written(value)));
    format!("#{{ {} }}", fields.collect::<Vec<_>>().join(", "))
}

#[cfg(test)]
mod tests;
