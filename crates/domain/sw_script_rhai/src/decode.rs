//! A decoder (DEC-6): `fn feed(chunk, out)` gets each item of its input, `this` is what it keeps between two.
//!
//! `start()` runs before the first item, `gap(lost, out)` where items are missing, `finish(out)` at the end; each of
//! these may be left out. At an error the decoder stops: what it put before stays, and the error is told.

use crate::bytes;
use crate::engine::{Failed, compile, engine, fail, fault};
use crate::item::item;
use crate::meter::Meter;
use rhai::grain::{Program, Vm};
use rhai::{AST, CallFnOptions, Dynamic, Engine, FuncArgs, INT, ImmutableString, Map, NativeCallContext, Position, Scope};
use std::borrow::Cow;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_api_types::SessionTime;
use sw_decode_api::{About, BadParams, Decoder, DecoderKind, Input, ItemType, MakeDecoder, NotAnItem, Output, Params, Port, Span};
use sw_script::head::{Reads, head};
use sw_script::{Fault, FaultKind, Go, Limits, Value, items};
use ww_api::prelude::SerializeShrinkWrapOwned as _;
use ww_si::Count;
use ww_si::units::Item;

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
/// Most items one call puts.
const PUT_MAX: usize = 10_000;

/// An item of the input, as the script holds it: its fields, and when it was.
#[derive(Clone)]
struct Chunk {
    span: Span,
    fields: Arc<Map>,
}

/// What a call put.
#[derive(Default)]
struct Put {
    items: Vec<(Span, Vec<u8>)>,
    /// The start of the last item of all calls.
    last: Option<i64>,
}

/// Where the script puts its items.
#[derive(Clone, Default)]
struct Out(Arc<Mutex<Put>>);

impl Out {
    fn locked(&self) -> MutexGuard<'_, Put> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn put(&self, span: Span, title: &str, values: &Map, at: Position) -> Result<(), Failed> {
        let item = item(title, values).map_err(|why| fail(why, at))?;
        let bytes = item.to_ww_bytes_owned().map_err(|error| fail(format!("the item does not fit: {error:?}"), at))?;
        let mut put = self.locked();
        if put.items.len() >= PUT_MAX {
            return Err(fail(format!("one call puts at most {PUT_MAX} items"), at));
        }
        if put.last.is_some_and(|last| span.start.get() < last) {
            return Err(fail("an item starts before the one put last: put them in the order of time", at));
        }
        put.last = Some(span.start.get());
        put.items.push((span, bytes));
        Ok(())
    }
}

/// A decoder's text, compiled once for all it makes.
struct Script {
    engine: Engine,
    program: Program<'static>,
    meter: Arc<Meter>,
    functions: Vec<String>,
    reads: Reads,
}

impl Script {
    fn new(text: &str, limits: &Limits) -> Result<Self, Fault> {
        let limits = limits.of_an_item();
        let mut engine = engine(&limits);
        let meter = Meter::install(&mut engine, limits.steps_max, Box::new(|_| Go::On));
        bytes::register(&mut engine, &meter);
        register(&mut engine);
        let (ast, program) = compile(&engine, text)?;
        let functions = functions(&ast);
        if !functions.iter().any(|name| name == FEED) {
            let message = "a decoder has a function `feed(chunk, out)`".to_owned();
            return Err(Fault { kind: FaultKind::Script, at: None, message });
        }
        Ok(Self { engine, program, meter, functions, reads: head(text).reads })
    }

    /// Calls `name` with `this`; one the text does not have does nothing.
    fn call(&self, name: &str, this: &mut Dynamic, args: impl FuncArgs) -> Result<(), Fault> {
        if !self.functions.iter().any(|known| known == name) {
            return Ok(());
        }
        self.meter.begin();
        let options = CallFnOptions::new().eval_ast(false).bind_this_ptr(this);
        let called = Vm::new(&self.engine).call_fn_with_options::<Dynamic>(options, &mut Scope::new(), &self.program, name, args);
        called.map(|_| ()).map_err(|error| fault(error, &self.meter))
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
}

impl MakeDecoder for Maker {
    fn params(&self) -> Params {
        sw_decode_api::no_params()
    }

    fn make(&self, _params: &[u8]) -> Result<Box<dyn Decoder>, BadParams> {
        let script = Script::new(&self.text, &self.limits).map_err(|fault| BadParams(fault.to_string()))?;
        Ok(Box::new(Scripted {
            script,
            this: Map::new().into(),
            out: Out::default(),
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
        let Some(Value::Map(fields)) = items::read(self.script.reads, input.item) else {
            return Err(NotAnItem);
        };
        let fields: Map = fields.into_iter().map(|(name, value)| (name.into(), crate::value::to_script(value))).collect();
        let chunk = Chunk { span: input.span, fields: Arc::new(fields) };
        self.call(FEED, Some(Dynamic::from(chunk)), out);
        Ok(())
    }

    fn gap(&mut self, _port: &str, lost: Option<Count<Item, u64>>, out: &mut dyn Output) {
        let lost = lost.map_or(Dynamic::UNIT, |lost| INT::try_from(lost.get()).unwrap_or(INT::MAX).into());
        self.call(GAP, Some(lost), out);
    }

    fn finish(&mut self, out: &mut dyn Output) {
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

/// The decoder `text` as a kind called `name`.
pub fn kind(name: &str, text: &str, limits: &Limits) -> Result<DecoderKind, Fault> {
    // read here once, so that a wrong text is told before anything is decoded
    let script = Script::new(text, limits)?;
    let Some(item) = items::item_type(script.reads) else {
        let message = "a script reads no I2C transactions yet".to_owned();
        return Err(Fault { kind: FaultKind::Script, at: None, message });
    };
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
    Ok(DecoderKind::made(about, Arc::new(Maker { text: text.to_owned(), limits: *limits })))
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
