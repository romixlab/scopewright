//! The side of the process: it runs one script for the app, then ends.

use crate::convert::flat;
use crate::flags::Flags;
use crate::line::{Line, Told, listen};
use crate::remote::{RemoteHost, RemoteSamples};
use crate::words::{cut, fault, nanos, read_limits, within};
use core::fmt;
use std::error::Error;
use std::io::{BufReader, BufWriter, Read, Write};
use std::sync::Arc;
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};
use sw_link::frame::{self, FrameError};
use sw_link::script::{
    BadScriptOwned, Badness, FlatOwned, FromScriptOwned, HoldsOwned, LookSaidOwned, MADE_MAX, MadeItemOwned, POINTS_MAX, Point,
    PurposeOwned, SpreadPoint, ToScriptOwned, VERSION,
};
use sw_link::{Engine, EngineError, PART_TIME_MAX, StepOwned};
use sw_script::{Fault, FaultKind, Go, Host, Language, Limits, Look, MadeData, MadeTrack, Samples, Spread, Value};
use ww_api::prelude::*;
use ww_si::{Bytes, Count};

/// The argument of the worker's program that makes it run one script.
pub const SCRIPT_ARG: &str = "script";
/// The stack of the script's thread, in bytes: a value within the limits of a script nests deep, and the language works
/// through one by recursion. Only what is used takes memory.
pub(crate) const STACK_SIZE: Bytes<u32> = Bytes::new(256 * 1_024 * 1_024);

/// Holds the process to this much more memory than it has now.
type LimitMemory = Box<dyn FnOnce(Bytes<u64>) -> Result<(), Box<dyn Error + Send + Sync>>>;

/// What only the program around [serve] can do.
pub struct Leash {
    /// Holds the process to this much more memory than it has now.
    pub limit_memory: LimitMemory,
    /// Ends the process: the app is gone, and the script may not look for a long time.
    pub app_gone: Box<dyn FnOnce() + Send>,
}

impl fmt::Debug for Leash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Leash")
    }
}

/// Why no script ran.
#[derive(Debug)]
pub enum ServeError {
    /// The app could not be read.
    Frame(FrameError),
    /// The app did not open with a script.
    NoStart,
    /// There is no thread for it.
    Thread(std::io::Error),
    /// The language crashed; the panic's own message is on the standard error.
    Crashed,
}

impl fmt::Display for ServeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Frame(error) => write!(f, "{error}"),
            Self::NoStart => f.write_str("no script came"),
            Self::Thread(error) => write!(f, "there is no thread: {error}"),
            Self::Crashed => f.write_str("the script's thread crashed"),
        }
    }
}

impl Error for ServeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Frame(error) => Some(error),
            Self::Thread(error) => Some(error),
            Self::NoStart | Self::Crashed => None,
        }
    }
}

/// What the app gave to run.
struct Script {
    text: String,
    limits: Limits,
    purpose: PurposeOwned,
}

/// Runs the one script the app at the other end of `from` and `to` gives, with `language`; returns once it ended.
///
/// The memory limit is set before the text is read by the language, after all threads are there.
///
/// # Errors
///
/// [ServeError] when no script ran, or it crashed the language.
pub fn serve(
    language: Arc<dyn Language>,
    from: impl Read + Send + 'static,
    to: impl Write + Send + 'static,
    leash: Leash,
) -> Result<(), ServeError> {
    let mut from = BufReader::new(from);
    let start = frame::read(&mut from).map_err(ServeError::Frame)?.ok_or(ServeError::NoStart)?;
    let Ok(ToScriptOwned::Start { contract, text, limits, purpose }) = ToScriptOwned::from_ww_bytes_owned(&start) else {
        return Err(ServeError::NoStart);
    };
    let flags = Arc::new(Flags::default());
    let (tell, told) = sync_channel(1);
    let line = Arc::new(Line::new(Box::new(BufWriter::new(to)), told, Arc::clone(&flags)));
    if contract != VERSION {
        refuse(&line, &format!("the app speaks version {contract} of the messages, this program {VERSION}"));
        return Ok(());
    }
    let Leash { limit_memory, app_gone } = leash;
    let listener = std::thread::Builder::new().name("script-line".to_owned());
    let listening = listener.spawn(move || {
        listen(&mut from, &flags, &tell);
        drop(tell);
        app_gone();
    });
    listening.map_err(ServeError::Thread)?;
    let script = Script { text: text.into_inner(), limits: read_limits(limits), purpose };
    let memory = Bytes::new(limits.memory_max.get());
    let (go, gone) = sync_channel(1);
    let runner = std::thread::Builder::new().name("script".to_owned()).stack_size(STACK_SIZE.get() as usize);
    let ran = Arc::clone(&line);
    let running = runner.spawn(move || {
        if gone.recv().is_ok() {
            run(&*language, script, &ran);
        }
    });
    let running = running.map_err(ServeError::Thread)?;
    if let Err(error) = limit_memory(memory) {
        refuse(&line, &error.to_string());
        return Ok(());
    }
    // it waits for this one word, so it is there
    go.send(()).ok();
    running.join().or(Err(ServeError::Crashed))
}

fn refuse(line: &Line, why: &str) {
    line.say(&FromScriptOwned::Refused { reason: cut(why) });
}

/// The script's thread.
fn run(language: &dyn Language, script: Script, line: &Arc<Line>) {
    let Script { text, limits, purpose } = script;
    let asked = Arc::clone(line);
    let go: GoOn = Arc::new(move || asked.flags.go());
    let ended = match purpose {
        PurposeOwned::Program { names } => {
            line.say(&FromScriptOwned::Ready);
            let host: Arc<dyn Host> = Arc::new(RemoteHost::new(Arc::clone(line), names));
            language.run(&text, &host, &limits)
        }
        PurposeOwned::Settings => {
            line.say(&FromScriptOwned::Ready);
            language.settings(&text, &limits, go).and_then(|settings| {
                let settings = flat(&settings).map_err(|error| bad(error.to_string()))?;
                line.try_say(&FromScriptOwned::Settings { settings }).map_err(|error| bad(error.to_string()))
            })
        }
        PurposeOwned::Analysis { settings, unit } => {
            line.say(&FromScriptOwned::Ready);
            let input: Arc<dyn Samples> = Arc::new(RemoteSamples { line: Arc::clone(line), unit: unit.into_inner() });
            let settings = crate::convert::value(settings).unwrap_or(Value::Unit);
            let made = language.analyse(&text, &input, &settings, &limits, go);
            made.and_then(|tracks| tracks.into_iter().try_for_each(|track| send(line, track)))
        }
        PurposeOwned::Decoder { name, params } => {
            let made = language.decoder(&name, &text, &limits, go);
            let made = made.and_then(|kind| Engine::new(Arc::new(kind), &params).map_err(|error| bad(error.to_string())));
            match made {
                Ok(engine) => return decode(engine, line),
                Err(fault) => Err(fault),
            }
        }
        PurposeOwned::Look => match language.look(&text, &limits, go) {
            Ok(look) => show(look, line),
            Err(fault) => Err(fault),
        },
        PurposeOwned::Unknown(_) => return refuse(line, "this program does not know what the script is to be"),
    };
    line.say(&FromScriptOwned::Ended { fault: ended.err().as_ref().map(fault) });
}

/// What is asked whether the script goes on.
type GoOn = Arc<dyn Fn() -> Go + Send + Sync>;

fn bad(message: String) -> Fault {
    Fault { kind: FaultKind::Script, at: None, message }
}

/// Sends `track` in parts.
fn send(line: &Line, track: MadeTrack) -> Result<(), Fault> {
    let name = MaxLen::new(track.name).ok().ok_or_else(|| bad("the name of a track is too long".to_owned()))?;
    match track.data {
        MadeData::Series { unit, points, spread } => {
            line.say(&FromScriptOwned::Track { name, holds: HoldsOwned::Series { unit: cut(&unit) } });
            for part in points.chunks(POINTS_MAX) {
                let points = part.iter().map(|(at, value)| Point { at: nanos(*at), value: *value }).collect();
                let points = MaxLen::new(points).unwrap_or_else(|_| unreachable!("a part has no more"));
                line.say(&FromScriptOwned::Points { points });
            }
            for part in spread.chunks(POINTS_MAX) {
                let point = |spread: &Spread| SpreadPoint {
                    at: nanos(spread.at),
                    mean: spread.mean,
                    deviation: spread.deviation,
                };
                let spreads = MaxLen::new(part.iter().map(point).collect()).unwrap_or_else(|_| unreachable!("a part has no more"));
                line.say(&FromScriptOwned::Spreads { spreads });
            }
        }
        MadeData::Items(items) => {
            line.say(&FromScriptOwned::Track { name, holds: HoldsOwned::Items });
            let mut items = items.into_iter().map(|(span, item)| MadeItemOwned { within: within(span), item }).peekable();
            while items.peek().is_some() {
                let part = items.by_ref().take(MADE_MAX).collect();
                send_items(line, part)?;
            }
        }
    }
    Ok(())
}

/// Sends `items`, at most [MADE_MAX], in as many messages as their size asks for.
fn send_items(line: &Line, mut items: Vec<MadeItemOwned>) -> Result<(), Fault> {
    let message = FromScriptOwned::Items {
        items: MaxLen::new(items.clone()).unwrap_or_else(|_| unreachable!("the caller gives no more")),
    };
    match line.try_say(&message) {
        Ok(()) => Ok(()),
        Err(error) if items.len() < 2 => Err(bad(error.to_string())),
        Err(_) => {
            let rest = items.split_off(items.len() / 2);
            send_items(line, items)?;
            send_items(line, rest)
        }
    }
}

/// Feeds the decoder what the app says, until it is finished, stops or the app is gone.
fn decode(mut engine: Engine, line: &Line) {
    line.say(&FromScriptOwned::Ready);
    while let Some(told) = line.told() {
        let goes_on = match told {
            Told::Feed(batch) => {
                let since = Instant::now();
                let fed = engine
                    .feed_part_while(&batch, || since.elapsed() < Duration::from(PART_TIME_MAX))
                    .map(|(step, rest)| (step, rest.len()));
                step(line, fed)
            }
            Told::Finish => {
                step(line, engine.finish().map(|step| (step, 0)));
                return;
            }
            // no decoder asks, so nothing is answered, and nobody asks it as a look
            Told::Answer(_) | Told::Show(_) | Told::Sum(..) => return,
        };
        if !goes_on {
            return;
        }
    }
}

/// Answers what the app asks the look, until it fails or the app is gone.
fn show(mut look: Box<dyn Look>, line: &Line) -> Result<(), Fault> {
    line.say(&FromScriptOwned::Ready);
    while let Some(told) = line.told() {
        let said = match told {
            Told::Show(items) => LookSaidOwned::Items { shown: look.show(items_of(items)?)? },
            Told::Sum(first, count) => LookSaidOwned::Summary { summary: look.summary(items_of(first)?, count)? },
            // it is no decoder, and asks nothing
            Told::Answer(_) | Told::Feed(_) | Told::Finish => break,
        };
        line.try_say(&FromScriptOwned::Look { said }).map_err(|error| bad(error.to_string()))?;
    }
    Ok(())
}

/// The items of a message to a look.
fn items_of(items: FlatOwned) -> Result<Vec<Value>, Fault> {
    match crate::convert::value(items).map_err(|error| bad(error.to_string()))? {
        Value::List(items) => Ok(items),
        _ => Err(bad("the app gave a look no list of items".to_owned())),
    }
}

/// Says what a decoder `made` and how many items it left; `false` when it stopped with that.
fn step(line: &Line, made: Result<(StepOwned, usize), EngineError>) -> bool {
    let (step, left, why) = match made {
        Ok((step, left)) => (step, left, None),
        Err(EngineError::Stopped { why, step }) => (*step, 0, Some(why)),
        Err(error) => {
            let puts = MaxLen::new(Vec::new()).unwrap_or_else(|_| unreachable!("it is empty"));
            (StepOwned { puts, refused: Count::new(0) }, 0, Some(error.to_string()))
        }
    };
    let goes_on = why.is_none();
    let fault = why.map(|why| BadScriptOwned { kind: Badness::Script, at: None, why: cut(&why) });
    let left = Count::new(u32::try_from(left).unwrap_or(u32::MAX));
    line.say(&FromScriptOwned::Stepped { step, left, fault });
    goes_on
}
