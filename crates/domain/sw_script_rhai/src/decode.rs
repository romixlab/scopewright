//! A decoder (DEC-6): `fn feed(chunk, out)` gets each item of its input, `this` is what it keeps between two.
//!
//! `start()` runs before the first item, `gap(lost, out)` where items are missing, `finish(out)` at the end; each of
//! these may be left out. At an error the decoder stops: what it put before stays, and the error is told. The host is
//! asked before each call and as one runs whether the decoder goes on, so a script that loops ends when it is detached.

use crate::bytes;
use crate::engine::{Failed, compile, engine, fail, fault};
use crate::item::item;
use crate::memory::{Looks, Memory, compile_watched};
use crate::meter::Meter;
use rhai::grain::{Program, Vm};
use rhai::{AST, CallFnOptions, Dynamic, Engine, EvalAltResult, FuncArgs, INT, ImmutableString, Map, NativeCallContext, Position, Scope};
use std::borrow::Cow;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_api_types::SessionTime;
use sw_decode_api::{About, BadParams, Decoder, DecoderKind, Input, ItemType, MakeDecoder, NotAnItem, Output, Params, Port, Span};
use sw_script::head::{Reads, head};
use sw_script::{Fault, FaultKind, Go, Limits, Steps, Value, items};
use ww_api::prelude::SerializeShrinkWrapOwned as _;
use ww_si::Count;
use ww_si::units::{Byte, Item};

/// The function a decoder has.
pub const FEED: &str = "feed";
/// The functions it may have.
const START: &str = "start";
const GAP: &str = "gap";
const FINISH: &str = "finish";
/// Its input.
const IN: &str = "in";
/// Its output.
const OUT: &str = "items";
/// Most items a decoder puts for one item of its input.
const PUT_MAX: Count<Item, u64> = Count::new(10_000);
/// Most bytes of them.
const PUT_BYTES_MAX: Count<Byte, u64> = Count::new(4 << 20);
/// Bytes of text or data in an item that count as one step.
const STEP_BYTES: usize = 8;
/// Why a decoder ends at an item that used up its steps.
const TOO_LONG: &str = "one item took too long";
/// Why a decoder ends that its host stopped.
const STOPPED: &str = "stopped";

/// What is asked whether a decoder goes on.
type GoOn = Arc<dyn Fn() -> Go + Send + Sync>;

/// An item of the input, as the script holds it: its fields, and when it was.
#[derive(Clone)]
struct Chunk {
    span: Span,
    fields: Arc<Map>,
}

/// What a decoder put.
#[derive(Default)]
struct Put {
    /// Those of the call under way.
    items: Vec<(Span, Vec<u8>)>,
    /// How many it put for this item of the input, which may take several calls.
    count: Count<Item, u64>,
    /// Their bytes.
    bytes: Count<Byte, u64>,
    /// The start of the last item of all calls.
    last: Option<i64>,
}

/// Where the script puts its items, and what counts their work.
#[derive(Clone)]
struct Out {
    put: Arc<Mutex<Put>>,
    meter: Arc<Meter>,
}

impl Out {
    fn locked(&self) -> MutexGuard<'_, Put> {
        self.put.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts anew: what is put next is for another item of the input.
    fn begin(&self) {
        let mut put = self.locked();
        (put.count, put.bytes) = (Count::new(0), Count::new(0));
    }

    fn put(&self, span: Span, title: &str, values: &Map, at: Position) -> Result<(), Failed> {
        // paid also when the item is refused then: a script may catch that and try again
        if !self.meter.spend(work(title, values)) {
            return Err(EvalAltResult::ErrorTerminated(().into(), at).into());
        }
        if self.locked().count >= PUT_MAX {
            let most = PUT_MAX.get();
            return Err(fail(format!("a decoder puts at most {most} items for one item of its input"), at));
        }
        let item = item(title, values).map_err(|why| fail(why, at))?;
        let bytes = item.to_ww_bytes_owned().map_err(|error| fail(format!("the item does not fit: {error:?}"), at))?;
        let mut put = self.locked();
        let held = put.bytes.saturating_add(Count::new(u64::try_from(bytes.len()).unwrap_or(u64::MAX)));
        if held > PUT_BYTES_MAX {
            let most = PUT_BYTES_MAX.get();
            return Err(fail(format!("a decoder puts at most {most} bytes for one item of its input"), at));
        }
        if put.last.is_some_and(|last| span.start.get() < last) {
            return Err(fail("an item starts before the one put last: put them in the order of time", at));
        }
        put.last = Some(span.start.get());
        put.count = put.count.saturating_add(Count::new(1));
        put.bytes = held;
        put.items.push((span, bytes));
        Ok(())
    }
}

/// The work of an item called `title` with the fields `values`, as steps of the script.
fn work(title: &str, values: &Map) -> Steps {
    let size = |value: &Dynamic| {
        let text = value.as_immutable_string_ref().map_or(0, |text| text.len());
        text + value.as_blob_ref().map_or(0, |blob| blob.len())
    };
    let bytes = values.values().map(size).fold(title.len(), usize::saturating_add);
    let steps = values.len().saturating_add(bytes.div_ceil(STEP_BYTES));
    Steps::new(u64::try_from(steps).unwrap_or(u64::MAX))
}

/// A decoder's text, compiled once for all it makes.
struct Script {
    engine: Engine,
    program: Program<'static>,
    meter: Arc<Meter>,
    memory: Arc<Memory>,
    looks: Looks,
    go: GoOn,
    functions: Vec<String>,
    reads: Reads,
}

impl Script {
    fn new(text: &str, limits: &Limits, go: &GoOn) -> Result<Self, Fault> {
        let limits = limits.of_an_item();
        let mut engine = engine(&limits);
        let look = Arc::clone(go);
        let meter = Meter::install(&mut engine, limits.steps_max, Box::new(move |_| look()));
        bytes::register(&mut engine, &meter);
        register(&mut engine);
        let (ast, _) = compile(&engine, text)?;
        let functions = functions(&ast);
        if !functions.iter().any(|name| name == FEED) {
            let message = "a decoder has a function `feed(chunk, out)`".to_owned();
            return Err(Fault { kind: FaultKind::Script, at: None, message });
        }
        let (program, memory, looks) = compile_watched(&mut engine, text, &limits, &meter)?;
        Ok(Self {
            engine,
            program,
            meter,
            memory,
            looks,
            go: Arc::clone(go),
            functions,
            reads: head(text).reads,
        })
    }

    /// Calls `name` with `this`; one the text does not have does nothing.
    fn call(&self, name: &str, this: &mut Dynamic, args: impl FuncArgs) -> Result<(), Fault> {
        if !self.functions.iter().any(|known| known == name) {
            return Ok(());
        }
        // a short call ends before the meter asks
        if (self.go)() == Go::End {
            return Err(Fault { kind: FaultKind::Stopped, at: None, message: STOPPED.to_owned() });
        }
        self.meter.begin();
        let options = CallFnOptions::new().eval_ast(false).bind_this_ptr(this);
        let called = Vm::new(&self.engine).call_fn_with_options::<Dynamic>(options, &mut Scope::new(), &self.program, name, args);
        // what the function gives back is nobody's
        called.map(drop).map_err(|error| {
            let fault = self.looks.fault(fault(error, &self.meter));
            if self.meter.is_out_of_steps() {
                Fault { message: TOO_LONG.to_owned(), ..fault }
            } else {
                fault
            }
        })?;
        // no look sees `this`
        if self.memory.keeps(this) {
            return Ok(());
        }
        Err(Fault {
            kind: FaultKind::Limit,
            at: None,
            message: self.meter.why().to_owned(),
        })
    }
}

/// The names of the functions of `ast`.
pub fn functions(ast: &AST) -> Vec<String> {
    ast.iter_functions().map(|function| function.name.to_owned()).collect()
}

/// Makes the decoders of one text. Each compiles the text anew: a meter counts one script.
struct Maker {
    text: String,
    limits: Limits,
    go: GoOn,
}

impl MakeDecoder for Maker {
    fn params(&self) -> Params {
        sw_decode_api::no_params()
    }

    fn make(&self, _params: &[u8]) -> Result<Box<dyn Decoder>, BadParams> {
        let script = Script::new(&self.text, &self.limits, &self.go).map_err(|fault| BadParams(fault.to_string()))?;
        let out = Out { put: Arc::default(), meter: Arc::clone(&script.meter) };
        Ok(Box::new(Scripted {
            script,
            this: Map::new().into(),
            out,
            has_started: false,
            state: State::Runs,
        }))
    }
}

/// Whether a decoder goes on.
enum State {
    Runs,
    /// It stopped, and why was not taken yet.
    Failed(String),
    Stopped,
}

/// A decoder at work.
struct Scripted {
    script: Script,
    this: Dynamic,
    out: Out,
    has_started: bool,
    state: State,
}

impl Scripted {
    /// Calls the function `name` with `args` and the output, and writes what it put, also before an error.
    fn call(&mut self, name: &str, first: Option<Dynamic>, out: &mut dyn Output) {
        if !matches!(self.state, State::Runs) {
            return;
        }
        let mut called = Ok(());
        if !self.has_started {
            self.has_started = true;
            called = self.script.call(START, &mut self.this, ());
        }
        let args: Vec<Dynamic> = first.into_iter().chain([Dynamic::from(self.out.clone())]).collect();
        let called = called.and_then(|()| self.script.call(name, &mut self.this, args));
        for (span, item) in self.out.locked().items.drain(..) {
            out.put(OUT, span, &item);
        }
        if let Err(fault) = called {
            self.state = State::Failed(fault.to_string());
        }
    }
}

impl Decoder for Scripted {
    fn feed(&mut self, input: Input<'_>, out: &mut dyn Output) -> Result<(), NotAnItem> {
        let chunks = items::read(self.script.reads, input.item).ok_or(NotAnItem)?;
        self.out.begin();
        for chunk in chunks {
            let Value::Map(fields) = chunk else { return Err(NotAnItem) };
            let fields: Map = fields.into_iter().map(|(name, value)| (name.into(), crate::value::to_script(value))).collect();
            let chunk = Chunk { span: input.span, fields: Arc::new(fields) };
            self.call(FEED, Some(Dynamic::from(chunk)), out);
        }
        Ok(())
    }

    fn gap(&mut self, _port: &str, lost: Option<Count<Item, u64>>, out: &mut dyn Output) {
        let lost = lost.map_or(Dynamic::UNIT, |lost| INT::try_from(lost.get()).unwrap_or(INT::MAX).into());
        self.out.begin();
        self.call(GAP, Some(lost), out);
    }

    fn finish(&mut self, out: &mut dyn Output) {
        self.out.begin();
        self.call(FINISH, None, out);
    }

    fn stopped(&mut self) -> Option<String> {
        match std::mem::replace(&mut self.state, State::Stopped) {
            State::Failed(why) => Some(why),
            State::Runs => {
                self.state = State::Runs;
                None
            }
            State::Stopped => None,
        }
    }
}

/// The decoder `text` as a kind called `name`, whose decoders run while `go` says to go on.
pub fn kind(name: &str, text: &str, limits: &Limits, go: GoOn) -> Result<DecoderKind, Fault> {
    // read here once, so that a wrong text is told before anything is decoded
    let script = Script::new(text, limits, &go)?;
    let item = items::item_type(script.reads);
    let port = |name: &'static str, item: ItemType| Port { name: Cow::Borrowed(name), item };
    let about = About {
        id: Cow::Owned(format!("script:{name}")),
        name: Cow::Owned(name.to_owned()),
        description: Cow::Borrowed("A decoder written as a script."),
        inputs: Cow::Owned(vec![port(IN, item)]),
        outputs: Cow::Owned(vec![port(
            OUT,
            ItemType::linked(sw_items::ITEMS_CRATE, sw_items::script::SCRIPT_ITEM_PATH),
        )]),
    };
    let maker = Maker { text: text.to_owned(), limits: *limits, go };
    Ok(DecoderKind::made(about, Arc::new(maker)))
}

fn register(engine: &mut Engine) {
    type Cx<'a> = NativeCallContext<'a>;
    engine.register_type_with_name::<Chunk>("chunk").register_type_with_name::<Out>("output");
    engine.register_get("start", |chunk: &mut Chunk| SessionTime::new(chunk.span.start));
    engine.register_get("end", |chunk: &mut Chunk| SessionTime::new(chunk.span.end));
    engine.register_indexer_get(|cx: Cx<'_>, chunk: &mut Chunk, name: ImmutableString| {
        let field = chunk.fields.get(name.as_str()).cloned();
        field.ok_or_else(|| fail(format!("an item of this input has no `{name}`"), cx.call_position()))
    });
    engine.register_fn("put", |cx: Cx<'_>, out: &mut Out, chunk: Chunk, title: ImmutableString, values: Map| {
        out.put(chunk.span, &title, &values, cx.call_position())
    });
    engine.register_fn("put", |cx: Cx<'_>, out: &mut Out, from: Chunk, to: Chunk, title: ImmutableString, values: Map| {
        out.put(from.span.until(to.span), &title, &values, cx.call_position())
    });
}
