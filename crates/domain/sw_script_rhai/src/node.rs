//! The commands as a script writes them: `session.history.undo()`, `pw0.uart[1].send(data)`.
//!
//! A [Node] is a path and nothing more: what it names is looked up when the script calls, reads or writes it, and the
//! gate rules the call as any other.

use crate::engine::{Failed, Meter, end, fail};
use crate::value::{self, ENDED, span, to_script};
use rhai::{Array, Dynamic, Engine, INT, ImmutableString, Map, NativeCallContext, Position};
use std::any::TypeId;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};
use sw_api_types::{PATH_MAX, SessionSpan, SessionTime};
use sw_script::{Args, Call, Callable, CommandKind, Host, HostError, Names, Next, Op, StreamId, Value};
use sw_script_engine::{NESTED_MAX, is_shallow};
use ww_quantity::DynQuantity;
use ww_si::Count;
use ww_si::units::Byte;

/// The area the devices are in; a script writes `pw0` for `devices.pw0`.
const DEVICES: &str = "devices.";
/// Most arguments of a command.
const ARGS_MAX: usize = 12;
/// Most properties whose last value is kept.
const READS_MAX: usize = 4_096;
/// Most names after a dot taken from the text for devices that connect later.
const NAMES_MAX: usize = 512;
/// Names every value of the language has: a device's own are known only once it is connected.
const COMMON: [&str; 6] = ["next", "open", "send", "to_debug", "to_string", "type_of"];

/// The host with the meter its calls restart.
#[derive(Clone)]
pub struct Reach {
    /// What the script reaches.
    pub host: Arc<dyn Host>,
    /// Its steps.
    pub meter: Arc<Meter>,
    reads: Reads,
}

/// What each property was last read as, and where in the text.
///
/// After a method on a property's value Rhai writes the value back, in case the method changed it: `pw0.mode.len()`
/// would set the mode. A write from the place of the read with the value read is that one, and is not made.
type Reads = Arc<Mutex<BTreeMap<String, (Position, Value)>>>;

impl Reach {
    /// Calls the method at `path` with `args` by their names.
    pub fn call(&self, path: &str, args: Vec<(&str, Value)>, at: Position) -> Result<Value, Failed> {
        let args = args.into_iter().map(|(name, value)| (name.to_owned(), value)).collect();
        let call = Call { path: path.to_owned(), op: Op::Call(Args::Named(args)) };
        self.act(at, |host| host.call(&call))
    }

    /// The way to `host`, which counts in `meter`.
    pub fn new(host: Arc<dyn Host>, meter: Arc<Meter>) -> Self {
        Self { host, meter, reads: Reads::default() }
    }

    /// The commands, read again when `has` finds not what it needs: a device may have connected since.
    fn names_with(&self, has: impl Fn(&Names) -> bool) -> Arc<Names> {
        let names = self.host.names();
        if has(&names) { names } else { self.host.names_again() }
    }

    /// Notes that `path` was read as `value` at `at`.
    fn has_read(&self, path: String, value: &Value, at: Position) {
        let mut reads = self.reads.lock().unwrap_or_else(PoisonError::into_inner);
        if reads.len() >= READS_MAX {
            reads.clear();
        }
        reads.insert(path, (at, value.clone()));
    }

    /// Whether a write of `value` to `path` at `at` only gives back what was read there.
    fn gives_back(&self, path: &str, value: &Value, at: Position) -> bool {
        let read = self.reads.lock().unwrap_or_else(PoisonError::into_inner).remove(path);
        read.is_some_and(|(place, read)| place == at && read == *value)
    }

    /// Does `act`, a command or a wait, at `at`.
    pub fn act<T>(&self, at: Position, act: impl FnOnce(&dyn Host) -> Result<T, HostError>) -> Result<T, Failed> {
        if let Some(place) = crate::engine::place(at) {
            self.host.at(place);
        }
        let done = act(&*self.host);
        self.meter.restart();
        done.map_err(|error| match error {
            HostError::Stopped => end(&self.meter, at),
            HostError::Failed(why) => fail(why, at),
        })
    }
}

/// A path of the API.
#[derive(Clone)]
pub struct Node {
    /// At most [PATH_MAX] bytes.
    path: String,
    reach: Reach,
}

/// A stream a script opened; it closes with its last clone.
#[derive(Clone)]
pub struct Stream(Arc<OpenStream>);

struct OpenStream {
    id: StreamId,
    reach: Reach,
}

impl Drop for OpenStream {
    fn drop(&mut self) {
        self.reach.host.close(self.id);
    }
}

/// The path the name `name` stands for at the start of a chain; `None` when it is no area and no device.
pub fn root(name: &str, is_area: impl Fn(&str) -> bool) -> Option<String> {
    let device = format!("{DEVICES}{name}");
    [name.to_owned(), device].into_iter().find(|path| is_area(path))
}

/// `value` as the app takes it, when it is not nested too deep for that.
fn from_script(value: &Dynamic) -> Result<Value, String> {
    if is_shallow(value) {
        value::from_script(value)
    } else {
        Err(format!("a command takes a value nested at most {NESTED_MAX} deep"))
    }
}

/// `values` as the arguments of `command`: one map with only names of arguments gives them by name.
fn args(command: &Callable, values: &[&mut Dynamic]) -> Result<Args, String> {
    if let [only] = values
        && let Some(map) = only.read_lock::<Map>()
        && !map.is_empty()
        && map.keys().all(|key| command.args.iter().any(|name| *name == key.as_str()))
    {
        let named = map.iter().map(|(name, value)| Ok((name.to_string(), from_script(value)?)));
        return named.collect::<Result<_, String>>().map(Args::Named);
    }
    if values.is_empty() {
        return Ok(Args::None);
    }
    values.iter().map(|value| from_script(value)).collect::<Result<_, _>>().map(Args::Positional)
}

/// Bytes of a command a script holds beside its path.
const HELD: u64 = 96;

/// The bytes `value` holds when it is a command.
pub fn held(value: &Dynamic) -> Option<Count<Byte, u64>> {
    value.read_lock::<Node>().map(|node| Count::new(HELD + node.path.len() as u64))
}

impl Node {
    /// What it names.
    pub fn path(&self) -> &str {
        &self.path
    }

    fn below(&self, name: &str, at: Position) -> Result<Self, Failed> {
        self.longer(&[".", name], at)
    }

    fn indexed(&self, index: INT, at: Position) -> Result<Self, Failed> {
        self.longer(&["[", &index.to_string(), "]"], at)
    }

    /// The node whose path has `parts` more; one longer than any command's is refused before it is made.
    fn longer(&self, parts: &[&str], at: Position) -> Result<Self, Failed> {
        let length = parts.iter().fold(self.path.len(), |sum, part| sum.saturating_add(part.len()));
        if length > PATH_MAX {
            return Err(fail(format!("a path has at most {PATH_MAX} bytes: `{}` with more names no command", self.path), at));
        }
        Ok(Self {
            path: format!("{}{}", self.path, parts.concat()),
            reach: self.reach.clone(),
        })
    }

    /// What the script gets for `self` where nothing follows it: a property's value, or the node itself.
    fn read(self, at: Position) -> Result<Dynamic, Failed> {
        let names = self.reach.names_with(|names| names.command(&self.path).is_some() || names.is_area(&self.path));
        match names.command(&self.path).map(|command| command.kind) {
            Some(CommandKind::Property) => {
                let call = Call { path: self.path, op: Op::Read };
                let value = self.reach.act(at, |host| host.call(&call))?;
                self.reach.has_read(call.path, &value, at);
                Ok(to_script(value))
            }
            None if !names.is_area(&self.path) => Err(fail(format!("`{}` names no command", self.path), at)),
            Some(_) | None => Ok(Dynamic::from(self)),
        }
    }

    /// Writes `value` to the property this names.
    fn write(self, value: &Dynamic, at: Position) -> Result<(), Failed> {
        if value.is::<Self>() {
            // the area a method was called on, given back
            return Ok(());
        }
        let value = from_script(value).map_err(|why| fail(why, at))?;
        if self.reach.gives_back(&self.path, &value, at) {
            return Ok(());
        }
        let call = Call { path: self.path, op: Op::Write(value) };
        self.reach.act(at, |host| host.call(&call)).map(|_| ())
    }

    /// Calls the method `name`, or opens it when it is a stream.
    pub fn call(&self, name: &str, values: &[&mut Dynamic], at: Position) -> Result<Dynamic, Failed> {
        let node = self.below(name, at)?;
        let names = self.reach.names_with(|names| names.command(&node.path).is_some());
        let Some(command) = names.command(&node.path) else {
            return Err(fail(format!("`{}` names no command", node.path), at));
        };
        let args = args(command, values).map_err(|why| fail(why, at))?;
        if command.kind == CommandKind::Stream {
            return node.open(&args, at);
        }
        let call = Call { path: node.path, op: Op::Call(args) };
        self.reach.act(at, |host| host.call(&call)).map(to_script)
    }

    fn open(&self, args: &Args, at: Position) -> Result<Dynamic, Failed> {
        let id = self.reach.act(at, |host| host.open(&self.path, args))?;
        let reach = self.reach.clone();
        Ok(Dynamic::from(Stream(Arc::new(OpenStream { id, reach }))))
    }

    /// Sends `items` to the sink this names.
    fn send(&self, items: &Array, at: Position) -> Result<(), Failed> {
        let items: Result<_, String> = items.iter().map(from_script).collect();
        let call = Call {
            path: self.path.clone(),
            op: Op::Send(items.map_err(|why| fail(why, at))?),
        };
        self.reach.act(at, |host| host.call(&call)).map(|_| ())
    }
}

impl Stream {
    fn next(&self, within: Option<SessionSpan>, at: Position) -> Result<Dynamic, Failed> {
        let OpenStream { id, reach } = &*self.0;
        let until = within.map(|within| {
            let now = reach.host.now().raw();
            SessionTime::new(SessionSpan::new(now.saturating_add(within.get())))
        });
        Ok(match reach.act(at, |host| host.next(*id, until))? {
            Next::Item(item) => to_script(item),
            Next::TimedOut => Dynamic::UNIT,
            Next::Ended => ENDED.into(),
        })
    }
}

/// How many arguments each name of a method or a stream takes at most.
fn counts(names: &Names) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for (path, command) in names.commands() {
        if matches!(command.kind, CommandKind::Method | CommandKind::Stream) {
            // one at least: the arguments by name
            let taken = command.args.len().clamp(1, ARGS_MAX);
            let name = path.rsplit('.').next().unwrap_or(path);
            let most = counts.entry(name.to_owned()).or_insert(taken);
            *most = taken.max(*most);
        }
    }
    counts
}

/// The names `text` calls after a dot: a device that connects while it runs may have them.
fn called(text: &str) -> BTreeSet<&str> {
    let after_dots = text.split('.').skip(1).filter_map(|rest| {
        let rest = rest.trim_start();
        let end = rest.find(|letter: char| !letter.is_ascii_alphanumeric() && letter != '_')?;
        let (name, rest) = rest.split_at(end);
        let is_name = name.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_');
        (is_name && rest.trim_start().starts_with('(') && !COMMON.contains(&name)).then_some(name)
    });
    after_dots.take(NAMES_MAX).collect()
}

/// Gives `engine` the commands `reach` reaches, for the program `text`, whose own functions are `functions`.
pub fn register(engine: &mut Engine, reach: &Reach, text: &str, functions: Vec<String>) {
    engine.register_type_with_name::<Node>("command").register_type_with_name::<Stream>("stream");
    engine.register_fn("to_string", |node: &mut Node| node.path.clone());
    engine.register_fn("to_debug", |node: &mut Node| node.path.clone());
    let mut counts = counts(&reach.host.names());
    counts.extend(called(text).into_iter().map(|name| (name.to_owned(), ARGS_MAX)));
    for (name, most) in counts {
        for count in 0..=most {
            let mut types = vec![TypeId::of::<Node>()];
            types.resize(count + 1, TypeId::of::<Dynamic>());
            let method = name.clone();
            engine.register_raw_fn(name.as_str(), types, move |cx, values| {
                let at = cx.call_position();
                let Some((node, values)) = values.split_first_mut() else {
                    return Err(fail("a method has a command before it", at));
                };
                let node = node.read_lock::<Node>().map(|node| node.clone());
                let node = node.ok_or_else(|| fail("a method has a command before it", at))?;
                node.call(&method, values, at)
            });
        }
    }
    register_reads(engine);
    let naming = reach.clone();
    let functions: BTreeSet<String> = functions.into_iter().collect();
    // shared, because Rhai holds a plain value of this hook for a constant and refuses `pw0.led = true`;
    // the volatile hook is the only way to a name inside a function, which sees no variable of the text around it
    #[expect(deprecated, reason = "Rhai marks this hook as one that may change; its version is pinned")]
    engine.on_var(move |name, _, context| {
        // a name of the script stays what it is, also when a device of that name connects during the run
        if context.scope().contains(name) || functions.contains(name) {
            return Ok(None);
        }
        let within = |names: Arc<Names>| root(name, |path| names.is_area(path));
        let path = within(naming.host.names()).or_else(|| within(naming.host.names_again()));
        Ok(path.map(|path| Dynamic::from(Node { path, reach: naming.clone() }).into_shared()))
    });
}

/// Properties, indices and streams.
fn register_reads(engine: &mut Engine) {
    type Cx<'a> = NativeCallContext<'a>;
    engine.register_indexer_get(|cx: Cx<'_>, node: &mut Node, name: ImmutableString| {
        let at = cx.call_position();
        node.below(&name, at)?.read(at)
    });
    engine.register_indexer_get(|cx: Cx<'_>, node: &mut Node, index: INT| {
        let at = cx.call_position();
        node.indexed(index, at)?.read(at)
    });
    engine.register_indexer_set(|cx: Cx<'_>, node: &mut Node, name: ImmutableString, value: Dynamic| {
        let at = cx.call_position();
        node.below(&name, at)?.write(&value, at)
    });
    engine.register_indexer_set(|cx: Cx<'_>, node: &mut Node, index: INT, value: Dynamic| {
        let at = cx.call_position();
        node.indexed(index, at)?.write(&value, at)
    });
    engine.register_fn("send", |cx: Cx<'_>, node: &mut Node, items: Array| node.send(&items, cx.call_position()));
    engine.register_fn("open", |cx: Cx<'_>, node: &mut Node| node.open(&Args::None, cx.call_position()));
    engine.register_fn("next", |cx: Cx<'_>, stream: &mut Stream| stream.next(None, cx.call_position()));
    engine.register_fn("next", |cx: Cx<'_>, stream: &mut Stream, within: DynQuantity| {
        let at = cx.call_position();
        let within = span(&within).map_err(|why| fail(why, at))?;
        stream.next(Some(within), at)
    });
}

#[cfg(test)]
mod tests {
    use super::called;

    #[test]
    fn the_names_a_text_calls_are_found() {
        let text = "pw1.uart[0].write (data); pw1.led = true; pw1\n  .plug.\n  reset(); q(\"1.5 V\"); x.to_string()";
        assert_eq!(called(text).into_iter().collect::<Vec<_>>(), ["reset", "write"], "calls after a dot, nothing else");
    }
}
