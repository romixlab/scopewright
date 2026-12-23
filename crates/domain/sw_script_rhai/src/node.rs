//! The commands as a script writes them: `session.history.undo()`, `pw0.uart[1].send(data)`.
//!
//! A [Node] is a path and nothing more: what it names is looked up when the script calls, reads or writes it, and the
//! gate rules the call as any other.

use crate::engine::{Failed, end, fail};
use crate::meter::Meter;
use crate::value::{from_script, span, to_script};
use rhai::{Array, Dynamic, Engine, INT, ImmutableString, Map, NativeCallContext, Position};
use std::any::TypeId;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use sw_api_types::{SessionSpan, SessionTime};
use sw_script::{Args, Call, Command, CommandKind, Host, HostError, Op, StreamId, Table, Value};
use ww_quantity::DynQuantity;

/// The area the devices are in; a script writes `pw0` for `devices.pw0`.
const DEVICES: &str = "devices.";
/// Most arguments of a command.
const ARGS_MAX: usize = 12;
/// Most properties whose last value is kept.
const READS_MAX: usize = 4_096;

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
    /// The way to `host`, which counts in `meter`.
    pub fn new(host: Arc<dyn Host>, meter: Arc<Meter>) -> Self {
        Self { host, meter, reads: Reads::default() }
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
pub fn root(name: &str, table: &Table) -> Option<String> {
    let device = format!("{DEVICES}{name}");
    [name.to_owned(), device].into_iter().find(|path| table.is_area(path))
}

/// `values` as the arguments of `command`: one map with only names of arguments gives them by name.
fn args(command: &Command, values: &[&mut Dynamic]) -> Result<Args, String> {
    let names = command.args();
    if let [only] = values
        && let Some(map) = only.read_lock::<Map>()
        && !map.is_empty()
        && map.keys().all(|key| names.contains(&key.as_str()))
    {
        let named = map.iter().map(|(name, value)| Ok((name.to_string(), from_script(value)?)));
        return named.collect::<Result<_, String>>().map(Args::Named);
    }
    if values.is_empty() {
        return Ok(Args::None);
    }
    values.iter().map(|value| from_script(value)).collect::<Result<_, _>>().map(Args::Positional)
}

impl Node {
    fn below(&self, name: &str) -> Self {
        Self { path: format!("{}.{name}", self.path), reach: self.reach.clone() }
    }

    fn indexed(&self, index: INT) -> Self {
        Self {
            path: format!("{}[{index}]", self.path),
            reach: self.reach.clone(),
        }
    }

    /// What the script gets for the bare name of `self`: a property's value, or the node itself.
    fn read(self, at: Position) -> Result<Dynamic, Failed> {
        let table = self.reach.host.table().clone();
        match table.command(&self.path).map(|command| command.kind) {
            Some(CommandKind::Property) => {
                let call = Call { path: self.path, op: Op::Read };
                let value = self.reach.act(at, |host| host.call(&call))?;
                self.reach.has_read(call.path, &value, at);
                Ok(to_script(value))
            }
            None if !table.is_area(&self.path) => Err(fail(format!("`{}` names no command", self.path), at)),
            Some(_) | None => Ok(Dynamic::from(self)),
        }
    }

    fn write(&self, name: &str, value: &Dynamic, at: Position) -> Result<(), Failed> {
        if value.is::<Self>() {
            // the area a method was called on, given back
            return Ok(());
        }
        let value = from_script(value).map_err(|why| fail(why, at))?;
        let path = self.below(name).path;
        if self.reach.gives_back(&path, &value, at) {
            return Ok(());
        }
        let call = Call { path, op: Op::Write(value) };
        self.reach.act(at, |host| host.call(&call)).map(|_| ())
    }

    /// Calls the method `name`, or opens it when it is a stream.
    fn call(&self, name: &str, values: &[&mut Dynamic], at: Position) -> Result<Dynamic, Failed> {
        let node = self.below(name);
        let table = self.reach.host.table().clone();
        let Some(command) = table.command(&node.path) else {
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
        let item = reach.act(at, |host| host.next(*id, until))?;
        Ok(item.map_or(Dynamic::UNIT, to_script))
    }
}

/// How many arguments each name of a method or a stream takes at most.
fn names(table: &Table) -> BTreeMap<String, usize> {
    let mut names = BTreeMap::new();
    for command in table.iter() {
        if matches!(command.kind, CommandKind::Method | CommandKind::Stream) {
            // one at least: the arguments by name
            let count = command.args().len().clamp(1, ARGS_MAX);
            let most = names.entry(command.item.ident.to_string()).or_insert(count);
            *most = count.max(*most);
        }
    }
    names
}

/// Gives `engine` the commands `reach` reaches.
pub fn register(engine: &mut Engine, reach: &Reach) {
    engine.register_type_with_name::<Node>("command").register_type_with_name::<Stream>("stream");
    engine.register_fn("to_string", |node: &mut Node| node.path.clone());
    engine.register_fn("to_debug", |node: &mut Node| node.path.clone());
    for (name, most) in names(reach.host.table()) {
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
    let table_reach = reach.clone();
    // shared, because Rhai holds a plain value of this hook for a constant and refuses `pw0.led = true`;
    // shared, because Rhai holds a plain value of this hook for a constant and refuses `pw0.led = true`;
    // the volatile hook is the only way to a name inside a function, which sees no variable of the text around it
    #[expect(deprecated, reason = "Rhai marks this hook as one that may change; its version is pinned")]
    engine.on_var(move |name, _, _| {
        let path = root(name, table_reach.host.table());
        Ok(path.map(|path| Dynamic::from(Node { path, reach: table_reach.clone() }).into_shared().into_shared()))
    });
}

/// Properties, indices and streams.
fn register_reads(engine: &mut Engine) {
    type Cx<'a> = NativeCallContext<'a>;
    engine.register_indexer_get(|cx: Cx<'_>, node: &mut Node, name: ImmutableString| node.below(&name).read(cx.call_position()));
    engine.register_indexer_get(|node: &mut Node, index: INT| node.indexed(index));
    engine.register_indexer_set(|cx: Cx<'_>, node: &mut Node, name: ImmutableString, value: Dynamic| {
        node.write(&name, &value, cx.call_position())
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
