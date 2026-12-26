//! What may be written at a place of a text: the commands and the functions, the arguments by name and their values.

mod cursor;
pub(crate) mod words;

use crate::complete::cursor::{Cursor, Frame, Open, cursor};
use crate::complete::words::{After, words};
use crate::help::shape::{Kind, Shape, WRITTEN_VALUES_MAX, is_name, key, written};
use crate::help::{SAFE, arguments_doc, in_order, is_writable, value_doc};
use crate::table::{ANY_INDEX, Below, Command, CommandKind, Table, first_sentence};
use crate::value::Value;
use std::collections::BTreeSet;
use sw_script_api::{ScriptUse, TextPlace};
use ww_si::Count;
use ww_si::units::Item;

/// Most completions offered at once.
pub(crate) const OFFERED_MAX: usize = 64;
/// Most values in the examples of all variants of one choice.
const OFFERED_VALUES_MAX: usize = 16 * WRITTEN_VALUES_MAX;

/// What may be written at a place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offered {
    /// Where the part begun starts: an entry's name replaces the text from here to the place.
    pub from: TextPlace,
    /// The first `OFFERED_MAX`, by [Completion::kind] and then by name.
    pub entries: Vec<Completion>,
    /// How many more there are.
    pub more: Count<Item, u64>,
}

/// One thing that may be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion {
    /// What replaces the part begun: a name, or a value as a script writes it.
    pub name: String,
    /// What it is.
    pub kind: Offer,
    /// The arguments of a call, as `(track, at)`; what a value or a key takes, in words; empty for the rest.
    pub takes: String,
    /// The first sentence of its docs.
    pub summary: String,
}

/// What a [Completion] is, in the order they are offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Offer {
    /// The name of an argument or a field, in a map.
    Key,
    /// A value of the argument, field or property.
    Value,
    /// An area of commands, a device or an array of areas.
    Area,
    /// A command.
    Command(CommandKind),
    /// A function of the language.
    Function,
}

impl Offer {
    fn rank(self) -> u8 {
        match self {
            Self::Key => 0,
            Self::Value => 1,
            Self::Area => 2,
            Self::Command(_) => 3,
            Self::Function => 4,
        }
    }
}

/// What may be written at `at` in `text`, a script used as `used_as`.
#[must_use]
pub fn complete(text: &str, at: TextPlace, used_as: ScriptUse, table: &Table) -> Offered {
    let Some(cursor) = cursor(text, at) else {
        return Offered { from: at, entries: Vec::new(), more: Count::new(0) };
    };
    // an analysis, a decoder and a look have no commands
    let has_commands = used_as == ScriptUse::Program;
    let is_key = cursor.is_start && cursor.frames.last().is_some_and(|frame| frame.open == Open::Map && frame.key.is_none());
    let mut found = if cursor.is_start && has_commands {
        wanted(&cursor, table)
    } else {
        Vec::new()
    };
    found.retain(|offer| fits(offer, &cursor));
    if !cursor.is_text && !is_key {
        found.extend(names(cursor.begun, used_as, table));
    }
    found.sort_by(|a, b| (a.kind.rank(), &a.name, &a.takes).cmp(&(b.kind.rank(), &b.name, &b.takes)));
    found.dedup();
    let more = found.len().saturating_sub(OFFERED_MAX);
    found.truncate(OFFERED_MAX);
    Offered {
        from: from(at, &cursor),
        entries: found,
        more: Count::new(u64::try_from(more).unwrap_or(u64::MAX)),
    }
}

/// Where an entry goes in: behind the last dot of a path, at the quote of a text.
fn from(at: TextPlace, cursor: &Cursor<'_>) -> TextPlace {
    let begun = if cursor.is_text { cursor.begun } else { split(cursor.begun).1 };
    let letters = u32::try_from(begun.chars().count()).unwrap_or(u32::MAX);
    TextPlace { line: at.line, column: at.column.saturating_sub(letters).max(1) }
}

/// The area before the last dot of `path` and the name begun behind it.
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('.').unwrap_or(("", path))
}

/// Whether the key or value `offer` starts as what is begun does, with or without its quote or its brackets.
fn fits(offer: &Completion, cursor: &Cursor<'_>) -> bool {
    let letters = |text: &str| text.trim_start_matches(['"', '#', '{', ' ']).to_owned();
    // within a text only a text fits, and a key, which may be written in quotes
    let is_text = offer.kind == Offer::Key || offer.name.starts_with('"');
    (is_text || !cursor.is_text) && letters(&offer.name).starts_with(&letters(cursor.begun))
}

/// The keys or the values that fit where `cursor` is, by the types of the command around it.
fn wanted(cursor: &Cursor<'_>, table: &Table) -> Vec<Completion> {
    // the brackets of a list or a map lie within a call, or within a value given to a property
    let holds = |frame: &Frame<'_>| !matches!(frame.open, Open::List | Open::Map);
    let Some(at) = cursor.frames.iter().rposition(holds) else {
        return Vec::new();
    };
    let (around, within) = (&cursor.frames[at], &cursor.frames[at + 1..]);
    match around.open {
        Open::Block => {
            let Some(command) = around.assigned.and_then(|path| table.command(&table.rooted(path))) else {
                return Vec::new();
            };
            if !is_writable(command) {
                return Vec::new();
            }
            value_doc(command).map_or_else(Vec::new, |doc| offers(vec![Shape::of(&doc)], within))
        }
        Open::Call(SAFE) => safe(cursor, within, table),
        Open::Call(path) => {
            let path = table.rooted(path);
            if let Some(command) = table.command(&path) {
                arguments_doc(command).map_or_else(Vec::new, |doc| offers(arguments(command, Shape::of(&doc), around, within), within))
            } else {
                sent(&path, within, table)
            }
        }
        Open::Index | Open::List | Open::Map => Vec::new(),
    }
}

/// The types that fit the argument at the place of `call`. A map in the first place may also hold all by name.
fn arguments<'d>(command: &Command, takes: Shape<'d>, call: &Frame<'_>, within: &[Frame<'_>]) -> Vec<Shape<'d>> {
    let by_name = (call.place == 0 && within.first().is_some_and(|frame| frame.open == Open::Map)).then_some(takes);
    let in_place = in_order(command, takes).get(call.place).map(|member| member.shape);
    by_name.into_iter().chain(in_place).collect()
}

/// What fits in the map given to `safe`: the properties of the devices that can be written, and the values of each.
fn safe(cursor: &Cursor<'_>, within: &[Frame<'_>], table: &Table) -> Vec<Completion> {
    let Some((map, within)) = within.split_first().filter(|(map, _)| map.open == Open::Map) else {
        return Vec::new();
    };
    if let Some(path) = map.key {
        let doc = table.command(&table.rooted(path)).filter(|command| is_writable(command)).and_then(value_doc);
        return doc.map_or_else(Vec::new, |doc| offers(vec![Shape::of(&doc)], within));
    }
    if !cursor.is_text && cursor.begun.contains('.') {
        // a path without its quotes is no key
        return Vec::new();
    }
    let properties = table.iter().filter(|command| command.is_of_device && is_writable(command));
    let offers = properties.filter_map(|command| {
        let path = command.path.strip_prefix("devices.")?.replace(ANY_INDEX, "[0]");
        let doc = value_doc(command).filter(|_| !map.keys.contains(&path.as_str()))?;
        Some(Completion {
            name: key(&path),
            kind: Offer::Key,
            takes: Shape::of(&doc).words(),
            summary: command.about(),
        })
    });
    offers.collect()
}

/// What fits in the list given to the `send` of a sink.
fn sent(path: &str, within: &[Frame<'_>], table: &Table) -> Vec<Completion> {
    let sink = path.strip_suffix(".send").and_then(|sink| table.command(sink));
    let (Some(command), Some((list, within))) = (sink.filter(|command| command.kind == CommandKind::Sink), within.split_first()) else {
        return Vec::new();
    };
    if list.open != Open::List {
        return Vec::new();
    }
    value_doc(command).map_or_else(Vec::new, |doc| offers(vec![Shape::of(&doc)], within))
}

/// What fits in the innermost of `within`, each a list or a map in the value of the one before; the first is in a value of
/// one of `shapes`.
fn offers(mut shapes: Vec<Shape<'_>>, within: &[Frame<'_>]) -> Vec<Completion> {
    for frame in within {
        if frame.open == Open::List {
            shapes = shapes.into_iter().filter_map(|shape| shape.element(frame.place)).collect();
        } else if let Some(key) = frame.key {
            shapes = shapes.into_iter().filter_map(|shape| shape.member(key)).collect();
        } else {
            // a map without a key is the innermost: its next key is being written
            return shapes.into_iter().flat_map(|shape| keys(shape, frame)).collect();
        }
    }
    shapes.into_iter().flat_map(values).collect()
}

/// The keys of a map of type `shape`, without those `written_so_far` has.
fn keys(shape: Shape<'_>, written_so_far: &Frame<'_>) -> Vec<Completion> {
    let is_one_of = shape.kind() == Kind::Choice;
    if is_one_of && !written_so_far.keys.is_empty() {
        // a variant is the only key
        return Vec::new();
    }
    let members = shape.members().into_iter().filter(|member| !written_so_far.keys.contains(&member.name));
    members
        .map(|member| Completion {
            name: key(member.name),
            kind: Offer::Key,
            takes: member.shape.words(),
            summary: member.shape.about(),
        })
        .collect()
}

/// The values of `shape` that can be told: a quantity in its unit, each variant, a map with what it needs.
fn values(shape: Shape<'_>) -> Vec<Completion> {
    let value = |value: &Value, takes: String, summary: String| Completion { name: written(value), kind: Offer::Value, takes, summary };
    let mut found = match shape.kind() {
        Kind::Quantity | Kind::Map => vec![value(&shape.example(), shape.words(), shape.about())],
        Kind::Flag => [false, true].map(|flag| value(&Value::Flag(flag), String::new(), shape.about())).into(),
        Kind::Choice => {
            let mut left = OFFERED_VALUES_MAX;
            let variants = shape.variants().into_iter().filter_map(|variant| {
                let example = match variant.inner {
                    None => Value::Text(variant.name.to_owned()),
                    // no offer is better than half of one
                    Some(_) if left < WRITTEN_VALUES_MAX => return None,
                    Some(inner) => Value::Map(vec![(variant.name.to_owned(), inner.example_of(&mut left))]),
                };
                Some(value(&example, String::new(), first_sentence(&[variant.docs.to_owned()])))
            });
            variants.collect()
        }
        Kind::List | Kind::Bytes | Kind::Whole | Kind::Number | Kind::Text | Kind::Other => Vec::new(),
    };
    if shape.may_be_none {
        found.push(value(&Value::Unit, String::new(), "Nothing.".to_owned()));
    }
    found
}

/// The commands, areas and functions whose name goes on from `begun`.
fn names(begun: &str, used_as: ScriptUse, table: &Table) -> Vec<Completion> {
    let mut found = if used_as == ScriptUse::Program {
        commands(begun, table)
    } else {
        Vec::new()
    };
    // the app may have the command itself
    let is_known = |name: &str| found.iter().any(|offer| offer.name == name && matches!(offer.kind, Offer::Command(_)));
    let mut of_language = functions(begun, used_as, table);
    of_language.retain(|offer| !is_known(&offer.name));
    found.extend(of_language);
    let (_, name) = split(begun);
    // a role in brackets is found by its own letters too
    let role = |offer: &Completion| offer.name.strip_prefix("devices[\"").is_some_and(|role| role.starts_with(name));
    found.retain(|offer| offer.name.starts_with(name) || role(offer));
    found
}

/// What the table has where `begun` stands.
fn commands(begun: &str, table: &Table) -> Vec<Completion> {
    match split(begun) {
        _ if !begun.contains('.') => at_top(table),
        // a dot behind something that is no name
        ("", _) => Vec::new(),
        (area, _) => below(&table.rooted(area), table),
    }
}

/// The functions of the language that may stand where `begun` does.
fn functions(begun: &str, used_as: ScriptUse, table: &Table) -> Vec<Completion> {
    let (area, _) = split(begun);
    let is_top = !begun.contains('.');
    let is_variable = is_variable(area, used_as, table);
    let offers = words(used_as).filter_map(|word| {
        let name = match word.after {
            After::Name(before) if is_top => format!("{before}.{}", word.name),
            After::Nothing if is_top => word.name.to_owned(),
            After::Name(before) if before == area => word.name.to_owned(),
            After::Variable if is_variable => word.name.to_owned(),
            _ => return None,
        };
        Some(Completion {
            name,
            kind: Offer::Function,
            takes: word.arguments.to_owned(),
            summary: word.about.to_owned(),
        })
    });
    offers.collect()
}

/// Whether `area`, which stands before a dot, is a variable of the script: no path of the table and no parameter.
fn is_variable(area: &str, used_as: ScriptUse, table: &Table) -> bool {
    let path = table.rooted(area);
    let is_path = used_as == ScriptUse::Program && (table.is_area(&path) || table.command(&path).is_some());
    let is_parameter = words(used_as).any(|word| matches!(word.after, After::Name(before) if before == area));
    !area.is_empty() && !is_path && !is_parameter
}

/// The areas of the app and the roles of the devices.
fn at_top(table: &Table) -> Vec<Completion> {
    let areas = table.below("");
    let known: BTreeSet<&str> = areas.iter().map(|below| below.name).collect();
    let roles = table.roles().into_iter().filter(|role| !known.contains(role.name));
    let mut found: Vec<_> = areas.iter().map(|below| named(below, below.name, table)).collect();
    found.extend(roles.map(|role| {
        let path = format!("devices.{}", role.name);
        let spelled = table.spelled(&path);
        let mut offer = named(&role, &path, table);
        if spelled != path {
            offer.name = spelled;
        }
        offer
    }));
    found
}

/// What may stand after a dot behind `path`, an area or a command.
fn below(path: &str, table: &Table) -> Vec<Completion> {
    // after a dot no role in brackets can be written
    let below = table.below(path).into_iter().filter(|below| is_name(below.name));
    let mut found: Vec<_> = below.map(|below| named(&below, &format!("{path}.{}", below.name), table)).collect();
    found.extend(table.command(path).and_then(opened));
    found
}

/// The entry of `below`, whose path is `path`.
fn named(below: &Below<'_>, path: &str, table: &Table) -> Completion {
    let kind = match below.command {
        Some(command) if !below.is_area => Offer::Command(command.kind),
        _ => Offer::Area,
    };
    let is_call = |command: &&Command| matches!(command.kind, CommandKind::Method | CommandKind::Stream) && opened(command).is_none();
    Completion {
        name: below.name.to_owned(),
        kind,
        takes: below
            .command
            .filter(is_call)
            .map(|command| format!("({})", command.args().join(", ")))
            .unwrap_or_default(),
        summary: below.command.map_or_else(|| table.area_about(path).to_owned(), Command::about),
    }
}

/// What a script calls on the path of a sink, or of a stream that takes no arguments.
fn opened(command: &Command) -> Option<Completion> {
    let (name, takes, summary) = match (command.kind, &command.item.kind) {
        (CommandKind::Sink, _) => ("send", "(items)", "Sends the items of a list."),
        (CommandKind::Stream, ww_self::ApiItemKindOwned::Stream { .. }) => ("open", "()", "Opens the stream: next() gives its items."),
        _ => return None,
    };
    Some(Completion {
        name: name.to_owned(),
        kind: Offer::Function,
        takes: takes.to_owned(),
        summary: summary.to_owned(),
    })
}

#[cfg(test)]
mod tests;
