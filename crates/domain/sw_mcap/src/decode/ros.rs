//! The types of ROS 2 messages, from the text of their `.msg` files as a schema in `ros2msg` has them: the message first,
//! then each type it uses behind a line of `=` and `MSG: package/Type`.

use crate::container::Schema;
use std::collections::BTreeMap;
use ww_si::Bytes;

/// Most types of a schema.
const TYPES_MAX: usize = 4_096;
/// Most fields of a type.
const FIELDS_MAX: usize = 2_048;

/// What a field holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Bool,
    /// A whole number of so many bytes with a sign.
    Signed(Bytes<u8>),
    Unsigned(Bytes<u8>),
    F32,
    F64,
    Text,
    Moment,
    Lasts,
    /// The place of its type.
    Type(usize),
}

impl Kind {
    /// A byte. A list of them is told as bytes.
    pub(super) const BYTE: Self = Self::Unsigned(Bytes::new(1));

    /// The bytes of a number or a flag; none for what is made of several values.
    pub(super) const fn size(self) -> Option<Bytes<u8>> {
        match self {
            Self::Bool => Some(Bytes::new(1)),
            Self::Signed(size) | Self::Unsigned(size) => Some(size),
            Self::F32 => Some(Bytes::new(4)),
            Self::F64 => Some(Bytes::new(8)),
            Self::Text | Self::Moment | Self::Lasts | Self::Type(_) => None,
        }
    }
}

/// The types that every message may use, by their names.
const PLAIN: [(&str, Kind); 14] = [
    ("bool", Kind::Bool),
    ("int8", Kind::Signed(Bytes::new(1))),
    ("uint8", Kind::BYTE),
    ("byte", Kind::BYTE),
    ("char", Kind::BYTE),
    ("int16", Kind::Signed(Bytes::new(2))),
    ("uint16", Kind::Unsigned(Bytes::new(2))),
    ("int32", Kind::Signed(Bytes::new(4))),
    ("uint32", Kind::Unsigned(Bytes::new(4))),
    ("int64", Kind::Signed(Bytes::new(8))),
    ("uint64", Kind::Unsigned(Bytes::new(8))),
    ("float32", Kind::F32),
    ("float64", Kind::F64),
    ("string", Kind::Text),
];

/// How many values a field holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Many {
    One,
    /// As many as the type says.
    Fixed(u32),
    /// As many as the message says.
    Counted,
}

#[derive(Debug)]
pub(super) struct Field {
    pub(super) name: String,
    pub(super) kind: Kind,
    pub(super) many: Many,
}

/// The types of a schema, that of the messages first.
#[derive(Debug)]
pub(crate) struct Types(pub(super) Vec<Vec<Field>>);

/// A type in the text: its package, its name and its lines.
struct Section<'t> {
    package: &'t str,
    name: &'t str,
    lines: Vec<&'t str>,
}

/// `package/msg/Type` or `package/Type` as package and type.
fn parts(name: &str) -> (&str, &str) {
    let (package, _) = name.split_once('/').unwrap_or(("", name));
    (package, name.rsplit('/').next().unwrap_or(name))
}

impl<'t> Section<'t> {
    fn of(name: &'t str) -> Self {
        let (package, name) = parts(name.trim());
        Self { package, name, lines: Vec::new() }
    }
}

impl Types {
    /// The types that `schema` defines.
    pub(super) fn of(schema: &Schema) -> Result<Self, String> {
        let text = str::from_utf8(&schema.data).map_err(|error| format!("its schema is no text: {error}"))?;
        let mut sections = vec![Section::of(&schema.name)];
        for line in text.lines() {
            // what stands behind # is a comment
            let line = line.split('#').next().unwrap_or_default().trim();
            if let Some(name) = line.strip_prefix("MSG:") {
                sections.push(Section::of(name));
            } else if let Some(section) = sections.last_mut().filter(|_| !line.is_empty() && !line.starts_with("==")) {
                section.lines.push(line);
            }
        }
        if sections.len() > TYPES_MAX {
            return Err(format!("its schema has more than {TYPES_MAX} types"));
        }
        let mut places = BTreeMap::new();
        for (place, section) in sections.iter().enumerate() {
            places.entry((section.package, section.name)).or_insert(place);
        }
        let types = sections.iter().map(|section| fields(section, &places));
        types.collect::<Result<_, _>>().map(Self)
    }
}

/// The fields of the type `section`.
fn fields(section: &Section<'_>, places: &BTreeMap<(&str, &str), usize>) -> Result<Vec<Field>, String> {
    let mut fields = Vec::new();
    for line in &section.lines {
        let unread = || format!("the line {:?} of its schema is not read", line.chars().take(80).collect::<String>());
        let (kind, rest) = line.split_once(char::is_whitespace).ok_or_else(unread)?;
        let rest = rest.trim_start();
        let name = rest.split(|c: char| c.is_whitespace() || c == '=').next().unwrap_or_default();
        // `NAME=1` is a constant, `name 1` a field with the value it has at first
        if rest.get(name.len()..).is_some_and(|rest| rest.trim_start().starts_with('=')) {
            continue;
        }
        let (kind, many) = many(kind).ok_or_else(unread)?;
        let kind = kind_of(kind, section.package, places).ok_or_else(|| format!("its schema does not define {kind}"))?;
        if fields.len() >= FIELDS_MAX {
            return Err(format!("a type of its schema has more than {FIELDS_MAX} fields"));
        }
        fields.push(Field { name: name.to_owned(), kind, many });
    }
    Ok(fields)
}

/// The type of one value, and how many there are: `float64[9]`, `Point[]`, `string<=10[<=3]`.
fn many(kind: &str) -> Option<(&str, Many)> {
    let Some((one, count)) = kind.strip_suffix(']').and_then(|kind| kind.rsplit_once('[')) else {
        return Some((kind, Many::One));
    };
    let many = if count.is_empty() || count.starts_with("<=") {
        Many::Counted
    } else {
        Many::Fixed(count.parse().ok()?)
    };
    Some((one, many))
}

/// What `kind` in a type of `package` holds; none for a type that is not defined.
fn kind_of(kind: &str, package: &str, places: &BTreeMap<(&str, &str), usize>) -> Option<Kind> {
    // the most characters a text may have say nothing of how it is written
    let kind = kind.split("<=").next().unwrap_or(kind);
    if let Some((_, plain)) = PLAIN.iter().find(|(name, _)| *name == kind) {
        return Some(*plain);
    }
    let place = match parts(kind) {
        ("", "Header") => ("std_msgs", "Header"),
        ("", name) => (package, name),
        place => place,
    };
    match place {
        ("builtin_interfaces", "Time") => Some(Kind::Moment),
        ("builtin_interfaces", "Duration") => Some(Kind::Lasts),
        place => places.get(&place).copied().map(Kind::Type),
    }
}
