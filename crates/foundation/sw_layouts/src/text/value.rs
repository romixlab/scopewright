//! The fields a widget saved, as nodes: each field is a node with its value, or with its own fields in a block.
//!
//! Every JSON value has a form here and comes back as it was:
//!
//! - `name "text"`, `name 12`, `name 0.5`, `name #true`, `name #null`;
//! - `name 1 2 3` for a list of short values, a block of nodes called `-` for any other list, `name empty=list`;
//! - a block of nodes for fields, `name empty=fields`;
//! - `name number="18446744073709551615"` for a number of more digits than KDL numbers have here;
//! - `name track="pw0/uart[0]"` for a track, with `at=` where the name alone finds another one;
//! - `entry "a name" ...` for a field whose name is no plain word.

use super::{TrackAt, Tracks};
use serde_json::{Map, Number, Value};
use ww_kdl::{Decimal, Entry, LineError, Node, Shown, Writer};

/// The node of a field whose name is no plain word.
const ENTRY: &str = "entry";
/// The node of an item of a list.
const ITEM: &str = "-";
/// The longest list written in one line.
const INLINE_MAX: usize = 16;

/// The fields of a JSON object.
pub(super) type Fields = Map<String, Value>;

/// What a node without a value stands for.
#[derive(Clone, Copy)]
enum Empty {
    List,
    Fields,
}

const EMPTY: [(&str, Empty); 2] = [("list", Empty::List), ("fields", Empty::Fields)];

/// Writes each of `fields` as a node.
pub(super) fn write_fields<'v>(out: &mut Writer, fields: impl IntoIterator<Item = (&'v String, &'v Value)>, tracks: &dyn Tracks) {
    for (name, value) in fields {
        if is_plain(name) {
            out.node(name);
        } else {
            out.node(ENTRY).argument(Shown::Text(name));
        }
        write_value(out, value, tracks);
    }
}

/// Whether `name` can start a node as it is.
fn is_plain(name: &str) -> bool {
    let starts = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
    let taken = matches!(name, ENTRY | "true" | "false" | "null" | "inf" | "nan");
    starts && !taken && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
}

/// Ends the node just started with `value`.
fn write_value(out: &mut Writer, value: &Value, tracks: &dyn Tracks) {
    match value {
        Value::Array(items) => write_list(out, items, tracks),
        Value::Object(fields) => write_object(out, fields, tracks),
        Value::Number(number) if decimal(number).is_none() => {
            out.property("number", Shown::Text(&number.to_string())).end();
        }
        short => {
            if let Some(shown) = shown(short) {
                out.argument(shown);
            }
            out.end();
        }
    }
}

/// `value` as one word; `None` for one that takes a block or a property.
fn shown(value: &Value) -> Option<Shown<'_>> {
    match value {
        Value::Null => Some(Shown::Null),
        Value::Bool(on) => Some(Shown::Flag(*on)),
        Value::String(text) => Some(Shown::Text(text)),
        Value::Number(number) => decimal(number).map(|number| Shown::Number(number, None)),
        Value::Array(_) | Value::Object(_) => None,
    }
}

fn write_list(out: &mut Writer, items: &[Value], tracks: &dyn Tracks) {
    if items.is_empty() {
        out.property("empty", Shown::Word("list")).end();
        return;
    }
    let short: Option<Vec<Shown<'_>>> = items.iter().map(shown).collect();
    if let Some(short) = short.filter(|short| (2..=INLINE_MAX).contains(&short.len())) {
        for word in short {
            out.argument(word);
        }
        out.end();
        return;
    }
    out.open();
    for item in items {
        out.node(ITEM);
        write_value(out, item, tracks);
    }
    out.close();
}

fn write_object(out: &mut Writer, fields: &Fields, tracks: &dyn Tracks) {
    let track = track_in(fields);
    if let Some(track) = track {
        write_track(out, track, tracks);
    }
    let is_of_track = |name: &str| track.is_some() && matches!(name, "record" | "nonce" | "track");
    let mut rest = fields.iter().filter(|(name, _)| !is_of_track(name)).peekable();
    if rest.peek().is_some() {
        out.open();
        write_fields(out, rest, tracks);
        out.close();
    } else {
        if track.is_none() {
            out.property("empty", Shown::Word("fields"));
        }
        out.end();
    }
}

/// Names `track`, and says which one it is where the name alone finds another.
fn write_track(out: &mut Writer, track: TrackAt, tracks: &dyn Tracks) {
    let name = tracks.name_of(track);
    if let Some(name) = &name {
        out.property("track", Shown::Text(name));
    }
    let is_found = name.is_some_and(|name| tracks.find(&name).unwrap_or_else(|| TrackAt::missing(&name)) == track);
    if !is_found {
        out.property("at", Shown::Text(&track.to_string()));
    }
}

/// The track that `fields` name.
fn track_in(fields: &Fields) -> Option<TrackAt> {
    let record = fields.get("record")?.as_array()?.iter();
    let record: Option<Vec<u8>> = record.map(|byte| byte.as_u64().and_then(|byte| u8::try_from(byte).ok())).collect();
    Some(TrackAt {
        record: record?.try_into().ok()?,
        nonce: fields.get("nonce")?.as_u64()?,
        track: fields.get("track")?.as_u64()?,
    })
}

/// `number` as KDL numbers go here, when it comes back as it was.
pub(super) fn decimal(number: &Number) -> Option<Decimal> {
    let text = if number.is_f64() {
        // the widgets keep their shares and sizes as `f32`, whose own digits are fewer
        let text = (number.as_f64()? as f32).to_string();
        if text.contains('.') { text } else { format!("{text}.0") }
    } else {
        number.to_string()
    };
    Decimal::parse(&text).filter(|decimal| of_decimal(*decimal) == *number)
}

/// The number written as `decimal`: a whole one without a decimal point, else the `f32` nearest to it.
fn of_decimal(decimal: Decimal) -> Number {
    if decimal.decimals == 0 {
        return Number::from(decimal.digits);
    }
    let near = decimal.to_string().parse::<f32>().map(f64::from);
    near.ok().and_then(Number::from_f64).expect("nine digits are a finite number")
}

/// The number [Number]'s own text says.
fn exact(text: &str) -> Option<Number> {
    let whole = text.parse::<u64>().map(Number::from).or_else(|_| text.parse::<i64>().map(Number::from));
    whole.ok().or_else(|| text.parse::<f64>().ok().and_then(Number::from_f64))
}

/// The number of `entry`, which has no unit; one of many digits stands in quotation marks.
pub(super) fn number(entry: &Entry<'_>) -> Result<Number, LineError> {
    if entry.is_text() {
        return exact(entry.text()?).ok_or_else(|| entry.wants("a number"));
    }
    let quantity = entry.quantity()?;
    if quantity.unit.is_some() {
        return Err(entry.wants("a number without a unit"));
    }
    Ok(of_decimal(quantity.number))
}

fn scalar(entry: &Entry<'_>) -> Result<Value, LineError> {
    Ok(if entry.is_null() {
        Value::Null
    } else if entry.is_flag() {
        Value::Bool(entry.flag()?)
    } else if entry.is_text() {
        Value::String(entry.text()?.to_owned())
    } else {
        Value::Number(number(entry)?)
    })
}

/// The fields that `nodes` are.
pub(super) fn read_fields<'t>(nodes: impl Iterator<Item = Node<'t>>, tracks: &dyn Tracks) -> Result<Fields, LineError> {
    let mut fields = Fields::new();
    for node in nodes {
        add_field(&mut fields, node, tracks)?;
    }
    Ok(fields)
}

/// The fields in the block of `node`, which says nothing else.
pub(super) fn read_held(node: Node<'_>, tracks: &dyn Tracks) -> Result<Fields, LineError> {
    node.words()?.finish()?;
    read_fields(node.children(), tracks)
}

fn add_field(fields: &mut Fields, node: Node<'_>, tracks: &dyn Tracks) -> Result<(), LineError> {
    let is_entry = node.name() == ENTRY;
    let name = if is_entry {
        node.words()?.required_argument("the name of the field")?.text()?
    } else {
        node.name()
    };
    let value = read_value(node, usize::from(is_entry), tracks)?;
    if fields.contains_key(name) {
        return Err(node.refuse(format!("`{name}` is there twice")));
    }
    fields.insert(name.to_owned(), value);
    Ok(())
}

/// How a node says its value.
enum Way<'t> {
    /// With the nodes in its block.
    Block,
    /// As a track: its name, and where the app had it.
    Track(Option<Entry<'t>>, Option<Entry<'t>>),
    /// As a number of many digits, in quotation marks.
    Number(Entry<'t>),
    /// As an empty list, or no fields.
    Empty(Entry<'t>),
    /// With its arguments, one or more.
    Plain(Vec<Entry<'t>>),
}

/// How `node` says its value, its first `skipped` arguments being none of it; refuses a second way beside the first.
fn way_of(node: Node<'_>, skipped: usize) -> Result<Way<'_>, LineError> {
    let mut words = node.words()?;
    let arguments: Vec<Entry<'_>> = std::iter::from_fn(|| words.argument("the value")).skip(skipped).collect();
    let (number, empty) = (words.property("number"), words.property("empty"));
    let (track, at) = (words.property("track"), words.property("at"));
    words.finish()?;
    let mut ways = Vec::new();
    ways.extend((!arguments.is_empty()).then_some(Way::Plain(arguments)));
    ways.extend(number.map(Way::Number));
    ways.extend(empty.map(Way::Empty));
    ways.extend((track.is_some() || at.is_some()).then_some(Way::Track(track, at)));
    if ways.len() > 1 {
        return Err(node.refuse(format!("`{}` has two values", node.name())));
    }
    Ok(ways.pop().unwrap_or(Way::Block))
}

/// The value of `node`, whose first `skipped` arguments are none of it.
fn read_value(node: Node<'_>, skipped: usize, tracks: &dyn Tracks) -> Result<Value, LineError> {
    let way = way_of(node, skipped)?;
    if !matches!(way, Way::Block | Way::Track(..)) {
        node.has_no_children()?;
    }
    match way {
        Way::Block => read_block(node, tracks),
        Way::Track(name, at) => read_track(node, (name, at), tracks),
        Way::Number(number) => exact(number.text()?).map(Value::Number).ok_or_else(|| number.wants("the digits of a number")),
        Way::Empty(empty) => read_empty(&empty),
        Way::Plain(arguments) => read_plain(&arguments),
    }
}

fn read_empty(empty: &Entry<'_>) -> Result<Value, LineError> {
    Ok(match empty.one_of(&EMPTY)? {
        Empty::List => Value::Array(Vec::new()),
        Empty::Fields => Value::Object(Fields::new()),
    })
}

/// One argument as it is, several as a list.
fn read_plain(arguments: &[Entry<'_>]) -> Result<Value, LineError> {
    match arguments {
        [one] => scalar(one),
        several => several.iter().map(scalar).collect::<Result<_, _>>().map(Value::Array),
    }
}

/// The list or the fields in the block of `node`.
fn read_block(node: Node<'_>, tracks: &dyn Tracks) -> Result<Value, LineError> {
    let Some(first) = node.children().next() else {
        return Err(node.refuse(format!("`{}` has no value: `empty=list` or `empty=fields` says that it is empty", node.name())));
    };
    if first.name() != ITEM {
        return read_fields(node.children(), tracks).map(Value::Object);
    }
    let item = |item: Node<'_>| {
        if item.name() != ITEM {
            return Err(item.refuse(format!("every item of a list is called `{ITEM}`")));
        }
        read_value(item, 0, tracks)
    };
    node.children().map(item).collect::<Result<_, _>>().map(Value::Array)
}

/// The track `node` names, with the other fields in its block: the very one `at` says while the project has it, else the
/// one of that name.
fn read_track(node: Node<'_>, (name, at): (Option<Entry<'_>>, Option<Entry<'_>>), tracks: &dyn Tracks) -> Result<Value, LineError> {
    let name = name.map(|name| name.text()).transpose()?;
    let own = match at {
        Some(at) => Some(TrackAt::parse(at.text()?).ok_or_else(|| at.wants("a track as the app wrote it"))?),
        None => None,
    };
    let here = own.filter(|own| tracks.holds(*own)).or_else(|| tracks.find(name?));
    let track = here.or(own).unwrap_or_else(|| TrackAt::missing(name.unwrap_or_default()));
    let mut fields = read_fields(node.children(), tracks)?;
    let its = [
        ("record", Value::from(track.record.to_vec())),
        ("nonce", track.nonce.into()),
        ("track", track.track.into()),
    ];
    for (field, value) in its {
        if fields.insert(field.to_owned(), value).is_some() {
            return Err(node.refuse(format!("`track=` says `{field}` already")));
        }
    }
    Ok(Value::Object(fields))
}
