//! Waits a script writes in one word: `track.next(at_most)` and `session.wait_error(role, at_most)`.
//!
//! Both are made of `capture.wait_item`, asked again until their time is over, and go on where the last one ended: what
//! came while the script did something else is not missed. A stop wakes them as it wakes any command.

use crate::engine::{Failed, fail};
use crate::node::{Node, Reach};
use crate::value::{ENDED, from_script, span, to_script};
use rhai::{Dynamic, Engine, ImmutableString, Map, NativeCallContext, Position};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use sw_api_types::{SessionSpan, SessionTime};
use sw_script::decimal::Decimal;
use sw_script::{Args, Call, Op, Value};
use ww_quantity::{DynQuantity, parse_quantity, whole_number};
use ww_si::Prefix;

/// The path of the wait for an error, which the check of a text knows too.
pub const WAIT_ERROR: &str = "session.wait_error";
/// The longest wait of one `capture.wait_item`.
const WAIT_MAX: SessionSpan = SessionSpan::new(60_000_000_000);
/// Most tracks of one `capture.wait_item`.
const TRACKS_MAX: usize = 16;
/// Tracks of a page of `capture.tracks`.
const PAGE: i64 = 100;
/// Most pages of tracks looked through for a role.
const PAGES_MAX: usize = 10;
/// Most tracks and roles one script follows.
const FOLLOWED_MAX: usize = 256;
/// Longest name of a role, in bytes.
const ROLE_MAX: usize = 128;
/// Nanoseconds in a millisecond.
const MILLI: i64 = 1_000_000;

/// The fields of an answer.
type Fields = Vec<(String, Value)>;

/// Where a wait goes on.
#[derive(Default)]
struct Cursor {
    /// The item answered last: another may start at the same time.
    place: Option<Value>,
    /// From when on items count; `None` from the call.
    after: Option<Value>,
}

/// The waits of one program.
#[derive(Clone)]
struct Waits {
    reach: Reach,
    /// Where each track and each role goes on.
    cursors: Arc<Mutex<BTreeMap<String, Cursor>>>,
}

/// One wait: for what, and how long.
struct Wait<'a> {
    /// What its cursor is kept under.
    key: String,
    tracks: Vec<Value>,
    /// Which items count.
    is_wanted: &'a dyn Fn(&Fields) -> bool,
    at_most: SessionSpan,
    at: Position,
}

/// The field `name` of `fields`.
fn field<'a>(fields: &'a Fields, name: &str) -> Option<&'a Value> {
    fields.iter().find(|(field, _)| field == name).map(|(_, value)| value)
}

fn map(fields: impl IntoIterator<Item = (&'static str, Value)>) -> Value {
    Value::Map(fields.into_iter().map(|(name, value)| (name.to_owned(), value)).collect())
}

/// `value` of an answer as a time: answers have it as a text.
fn time(value: &Value) -> Option<SessionTime> {
    let text = match value {
        Value::Time(at) => return Some(*at),
        Value::Text(text) => text,
        _ => return None,
    };
    let quantity = parse_quantity(text, None).ok()?;
    let second = parse_quantity("1 s", None).ok()?.unit;
    // exact where it can be: a float loses nanoseconds after some months
    let nanos = quantity.convert(&second).ok().and_then(|same| Decimal::of(&same)?.at(-9));
    let exact = nanos.and_then(|nanos| i64::try_from(nanos).ok()).map(SessionSpan::new);
    exact.or_else(|| span(&quantity).ok()).map(SessionTime::new)
}

/// `at` moved by `by` nanoseconds.
fn later(at: SessionTime, by: i64) -> SessionTime {
    SessionTime::new(SessionSpan::new(at.raw().saturating_add(by)))
}

/// Whether an item tells an error: a field named so that says one, or its line.
fn is_error(item: &Fields) -> bool {
    let says_one = |value: &Value| !matches!(value, Value::Text(text) if ["", "0", "no", "none", "false", "ok"].contains(&text.as_str()));
    let is_one = |entry: &Value| {
        let Value::Map(entry) = entry else { return false };
        let name = match field(entry, "name") {
            Some(Value::Text(name)) => name.as_str(),
            _ => "",
        };
        (name.ends_with("error") || name.ends_with("errors")) && field(entry, "value").is_some_and(says_one)
    };
    let in_fields = matches!(field(item, "fields"), Some(Value::List(fields)) if fields.iter().any(is_one));
    in_fields || matches!(field(item, "line"), Some(Value::Text(line)) if line.to_lowercase().contains("error"))
}

/// An item as the script gets it: with `start` and `end` as times, and its line also as `text`.
fn item(mut fields: Fields) -> Dynamic {
    let start = field(&fields, "at").and_then(time).map(Value::Time);
    let end = field(&fields, "end").and_then(time).map(Value::Time);
    let text = field(&fields, "line").cloned();
    fields.retain(|(name, _)| name != "end" && name != "at");
    let more = [("at", start.clone()), ("start", start), ("end", end), ("text", text)];
    fields.extend(more.map(|(name, value)| (name.to_owned(), value.unwrap_or(Value::Unit))));
    to_script(Value::Map(fields))
}

impl Waits {
    fn call(&self, path: &str, args: Vec<(&str, Value)>, at: Position) -> Result<Value, Failed> {
        let args = args.into_iter().map(|(name, value)| (name.to_owned(), value)).collect();
        let call = Call { path: path.to_owned(), op: Op::Call(Args::Named(args)) };
        self.reach.act(at, |host| host.call(&call))
    }

    /// The next item of `wait`, `()` when none came in its time, or [ENDED].
    fn wait(&self, wait: &Wait<'_>) -> Result<Dynamic, Failed> {
        let mut cursors = self.cursors.lock().unwrap_or_else(PoisonError::into_inner);
        if cursors.len() >= FOLLOWED_MAX && !cursors.contains_key(&wait.key) {
            return Err(fail(format!("a script follows at most {FOLLOWED_MAX} tracks and roles"), wait.at));
        }
        let mut cursor = cursors.remove(&wait.key).unwrap_or_default();
        drop(cursors);
        // the first wait counts from its call, also over several asks
        cursor.after.get_or_insert_with(|| Value::Time(self.reach.host.now()));
        let found = self.search(wait, &mut cursor);
        self.cursors.lock().unwrap_or_else(PoisonError::into_inner).insert(wait.key.clone(), cursor);
        Ok(match found? {
            Asked::Item(found) => item(found),
            Asked::TimedOut => Dynamic::UNIT,
            Asked::Ended => ENDED.into(),
        })
    }

    /// Asks until an item comes that `wait` wants, its time is over or the tracks ended.
    fn search(&self, wait: &Wait<'_>, cursor: &mut Cursor) -> Result<Asked, Failed> {
        let end = later(self.reach.host.now(), wait.at_most.get().max(0));
        let mut left = wait.at_most.get().max(0);
        loop {
            let ask = left.min(WAIT_MAX.get());
            match self.following(wait, cursor, ask)? {
                Asked::Item(found) if (wait.is_wanted)(&found) => return Ok(Asked::Item(found)),
                Asked::Item(_) => {}
                Asked::Ended => return Ok(Asked::Ended),
                Asked::TimedOut => left -= ask,
            }
            left = left.min(end.raw().saturating_sub(self.reach.host.now().raw()));
            if left <= 0 {
                return Ok(Asked::TimedOut);
            }
        }
    }

    /// The item after `cursor`, wanted or not, which `cursor` then stands at. Waits at most `at_most` nanoseconds.
    fn following(&self, wait: &Wait<'_>, cursor: &mut Cursor, at_most: i64) -> Result<Asked, Failed> {
        let beside = match cursor.place.take() {
            Some(place) => self.beside(&place, wait)?,
            None => None,
        };
        let asked = match beside {
            Some(found) => Asked::Item(found),
            None => self.ask(wait, cursor, at_most)?,
        };
        if let Asked::Item(found) = &asked {
            let start = field(found, "at").and_then(time);
            let start = start.ok_or_else(|| fail("the item has no time", wait.at))?;
            cursor.place = field(found, "item").cloned();
            cursor.after = Some(Value::Time(later(start, 1)));
        }
        Ok(asked)
    }

    /// The next item that starts at the same time as the one at `place`: after it on its track, else the first on a track
    /// that `wait` names later. Of those that start at once `capture.wait_item` gives only the one of the first track.
    fn beside(&self, place: &Value, wait: &Wait<'_>) -> Result<Option<Fields>, Failed> {
        let Value::Map(fields) = place else { return Ok(None) };
        let (Some(track), Some(start)) = (field(fields, "track"), field(fields, "at").and_then(time)) else {
            return Ok(None);
        };
        if let Some(found) = self.starting(track, (start, place), wait.at)? {
            return Ok(Some(found));
        }
        for other in wait.tracks.iter().skip_while(|named| !is_same(named, track)).skip(1) {
            if let Some(found) = self.starting(other, (start, &Value::Unit), wait.at)? {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }

    /// The first item of `track` that starts at `start`, after the place `after` where that is one.
    fn starting(&self, track: &Value, (start, after): (SessionTime, &Value), at: Position) -> Result<Option<Fields>, Failed> {
        let query = map([
            ("track", track.clone()),
            ("range", map([("start", Value::Time(start)), ("end", Value::Time(later(start, 1)))])),
            ("filter", every_item()),
            ("after", after.clone()),
            ("limit", Value::Integer(1)),
            ("detail", Value::Text("Fields".to_owned())),
        ]);
        let Value::Map(page) = self.call("capture.items", vec![("query", query)], at)? else {
            return Ok(None);
        };
        let first = page.into_iter().find(|(name, _)| name == "items").map(|(_, items)| items);
        let first = first.and_then(|items| {
            if let Value::List(items) = items {
                items.into_iter().next()
            } else {
                None
            }
        });
        let Some(Value::Map(first)) = first else { return Ok(None) };
        // an item that starts later is the next wait's
        Ok(Some(first).filter(|first| field(first, "at").and_then(time) == Some(start)))
    }

    /// Asks once for the next item, for at most `at_most` nanoseconds.
    fn ask(&self, wait: &Wait<'_>, cursor: &mut Cursor, at_most: i64) -> Result<Asked, Failed> {
        let second = parse_quantity("1 s", None).map_err(|why| fail(why, wait.at))?.unit;
        let millis = whole_number(i128::from(at_most.saturating_add(MILLI - 1) / MILLI));
        let spec = map([
            ("tracks", Value::List(wait.tracks.clone())),
            ("filter", every_item()),
            ("after", cursor.after.clone().unwrap_or(Value::Unit)),
            ("at_most", Value::Quantity(DynQuantity::new(Prefix::Milli, millis, second))),
            ("detail", Value::Text("Fields".to_owned())),
        ]);
        let waited = self.call("capture.wait_item", vec![("wait", spec)], wait.at)?;
        let answer = match waited {
            Value::Text(ended) if ended == ENDED => return Ok(Asked::Ended),
            Value::Map(answer) => answer.into_iter().next(),
            _ => None,
        };
        match answer {
            Some((name, Value::Map(item))) if name == "Item" => Ok(Asked::Item(item)),
            Some((name, Value::Map(over))) if name == "TimedOut" => {
                if let Some(until) = field(&over, "until") {
                    cursor.after = Some(until.clone());
                }
                Ok(Asked::TimedOut)
            }
            _ => Err(fail("the wait ended in a way this script does not know", wait.at)),
        }
    }

    /// The tracks of points and spans that come from `role`: a device's role, a part of a source's path, or of a track's
    /// name.
    fn tracks_of(&self, role: &str, at: Position) -> Result<Vec<Value>, Failed> {
        let mut found = Vec::new();
        let mut after = Value::Unit;
        for _ in 0..PAGES_MAX {
            let filter = map([("tape", Value::Unit), ("source", Value::Unit), ("name", Value::Unit)]);
            let asked = vec![("filter", filter), ("after", after), ("limit", Value::Integer(PAGE))];
            let Value::Map(page) = self.call("capture.tracks", asked, at)? else {
                break;
            };
            if let Some(Value::List(tracks)) = field(&page, "tracks") {
                let maps = tracks.iter().filter_map(|track| if let Value::Map(track) = track { Some(track) } else { None });
                found.extend(maps.filter(|track| is_of(track, role)).filter_map(|track| field(track, "track").cloned()));
            }
            after = field(&page, "next").cloned().unwrap_or(Value::Unit);
            if after == Value::Unit {
                break;
            }
        }
        match found.len() {
            0 => Err(fail(format!("no track comes from `{role}`"), at)),
            1..=TRACKS_MAX => Ok(found),
            many => Err(fail(format!("{many} tracks come from `{role}`, at most {TRACKS_MAX}: name one of them"), at)),
        }
    }
}

/// Whether `one` and `other` are the same track.
fn is_same(one: &Value, other: &Value) -> bool {
    let (Value::Map(one), Value::Map(other)) = (one, other) else {
        return false;
    };
    ["run", "track"].iter().all(|name| field(one, name) == field(other, name))
}

/// How a wait ended, or one `capture.wait_item` of it.
enum Asked {
    Item(Fields),
    TimedOut,
    Ended,
}

/// The filter every item passes.
fn every_item() -> Value {
    map([("types", Value::List(Vec::new())), ("text", Value::Unit), ("field", Value::Unit)])
}

/// Whether `track` has items to wait for and comes from `role`.
fn is_of(track: &Fields, role: &str) -> bool {
    let text = |fields: &Fields, name: &str| match field(fields, name) {
        Some(Value::Text(text)) => text.clone(),
        _ => String::new(),
    };
    let from_source = match field(track, "source") {
        Some(Value::Map(source)) => text(source, "role") == role || text(source, "path").contains(role),
        _ => false,
    };
    let kind = text(track, "kind");
    (kind == "Points" || kind == "Spans") && (from_source || text(track, "name").contains(role))
}

/// The track `map` is, as commands take it: one as `capture.tracks` lists it, or its `track` alone. Its ids stay as the
/// app gave them.
fn track_of(map: &Map) -> Option<Value> {
    let inner = map.get("track").and_then(|track| track.read_lock::<Map>());
    let of = |map: &Map| {
        let part = |name: &'static str| Some((name, from_script(map.get(name)?).ok()?));
        Some(self::map([part("run")?, part("track")?]))
    };
    inner.map_or_else(|| of(map), |inner| of(&inner))
}

/// Gives `engine` the waits, over the commands `reach` reaches.
pub fn register(engine: &mut Engine, reach: &Reach) {
    type Cx<'a> = NativeCallContext<'a>;
    let waits = Waits { reach: reach.clone(), cursors: Arc::default() };
    let next = waits.clone();
    engine.register_fn("next", move |cx: Cx<'_>, track: &mut Map, at_most: DynQuantity| {
        let at = cx.call_position();
        let track = track_of(track).ok_or_else(|| fail("this map is no track: take one from capture.tracks", at))?;
        next.wait(&Wait {
            key: format!("track {}", track.to_json()),
            tracks: vec![track],
            is_wanted: &|_| true,
            at_most: span(&at_most).map_err(|why| fail(why, at))?,
            at,
        })
    });
    if reach.host.names().command(WAIT_ERROR).is_some() {
        // the app has the command itself
        return;
    }
    engine.register_fn("wait_error", move |cx: Cx<'_>, session: &mut Node, role: ImmutableString, at_most: DynQuantity| {
        let at = cx.call_position();
        if session.path() != "session" {
            return Err(fail(format!("`{}.wait_error` names no command", session.path()), at));
        }
        if role.is_empty() || role.len() > ROLE_MAX {
            return Err(fail("wait_error takes the name of a device, a source or a track", at));
        }
        waits.wait(&Wait {
            key: format!("errors of {role}"),
            tracks: waits.tracks_of(&role, at)?,
            is_wanted: &is_error,
            at_most: span(&at_most).map_err(|why| fail(why, at))?,
            at,
        })
    });
}
