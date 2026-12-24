//! A decoder written as a script: each one made runs in a process of its own.

use crate::child::{Child, Ends, TICK, died, garbled, hangs, stopped};
use crate::words::{cut, read_fault};
use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_decode_api::{About, BadParams, Decoder, DecoderKind, Input, ItemType, MakeDecoder, NotAnItem, Output, Params, Port, Span, Taken};
use sw_items::script::{SCRIPT_ITEM_PATH, ScriptItemOwned};
use sw_link::script::{FromScriptOwned, PurposeOwned, ToScriptOwned};
use sw_link::{ANSWER_MAX, BATCH_MAX, PutOwned, StepOwned, WorkOwned};
use sw_script::head::head;
use sw_script::{Fault, FaultKind, Go, Limits, items};
use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::Item;

/// Its input.
const IN: &str = "in";
/// Its output.
const OUT: &str = "items";

type GoOn = Arc<dyn Fn() -> Go + Send + Sync>;

/// Makes the decoders of one text.
struct Maker {
    program: Option<PathBuf>,
    name: String,
    text: String,
    limits: Limits,
    go: GoOn,
}

/// The decoder `text` as a kind called `name`. A process reads the text here once, so that a wrong one is told before
/// anything is decoded.
pub(crate) fn kind(program: Option<PathBuf>, name: &str, text: &str, limits: &Limits, go: GoOn) -> Result<DecoderKind, Fault> {
    let maker = Maker {
        program,
        name: name.to_owned(),
        text: text.to_owned(),
        limits: *limits,
        go,
    };
    drop(maker.start(&[])?);
    let port = |name: &'static str, item: ItemType| Port { name: Cow::Borrowed(name), item };
    let about = About {
        id: Cow::Owned(format!("script:{name}")),
        name: Cow::Owned(name.to_owned()),
        description: Cow::Borrowed("A decoder written as a script."),
        inputs: Cow::Owned(vec![port(IN, items::item_type(head(text).reads))]),
        outputs: Cow::Owned(vec![port(OUT, ItemType::linked(sw_items::ITEMS_CRATE, SCRIPT_ITEM_PATH))]),
    };
    Ok(DecoderKind::made(about, Arc::new(maker)))
}

impl Maker {
    /// A process with the decoder made in it.
    fn start(&self, params: &[u8]) -> Result<Remote, Fault> {
        let params = MaxLen::new(params.to_vec()).ok().ok_or_else(|| died("the parameters are too long"))?;
        let purpose = PurposeOwned::Decoder { name: cut(&self.name), params };
        let child = Child::start(self.program.as_deref(), (&self.text, &self.limits, purpose), || {})?;
        let mut remote = Remote {
            child: Some(child),
            go: Arc::clone(&self.go),
            last: None,
            why: None,
        };
        match remote.hear()? {
            FromScriptOwned::Ready => Ok(remote),
            FromScriptOwned::Ended { fault: Some(fault) } => Err(read_fault(fault)),
            _ => Err(garbled("a decoder does not start like that")),
        }
    }
}

impl MakeDecoder for Maker {
    fn params(&self) -> Params {
        sw_decode_api::no_params()
    }

    fn make(&self, params: &[u8]) -> Result<Box<dyn Decoder>, BadParams> {
        let remote = self.start(params).map_err(|fault| BadParams(fault.to_string()))?;
        Ok(Box::new(remote))
    }
}

/// A decoder at work in its process.
struct Remote {
    /// `None` once it stopped.
    child: Option<Child>,
    go: GoOn,
    /// The start of the item it put last, in nanoseconds of session time.
    // spirit-level: allow(exact-units-plain-number) compared with the start of the next item alone
    last: Option<i64>,
    /// Why it stopped, until that is taken.
    why: Option<String>,
}

/// What a decoder said beside the items it wrote.
#[derive(Clone, Copy)]
struct Answered {
    /// How many items of a batch, its last ones, it did not take.
    left: Count<Item, u32>,
    /// How many it could not read.
    refused: Count<Item, u64>,
}

impl Remote {
    /// The next message, for at most as long as a decoder may take for one answer.
    fn hear(&mut self) -> Result<FromScriptOwned, Fault> {
        let child = self.child.as_mut().ok_or_else(stopped)?;
        let mut ends = Ends::default();
        let patience = Duration::from(ANSWER_MAX);
        let until = Instant::now() + patience;
        loop {
            if let Some(said) = child.hear(TICK)? {
                return Ok(said);
            }
            if (self.go)() == Go::End {
                ends.tell(child, false)?;
            }
            if ends.is_late() {
                return Err(Fault { kind: FaultKind::Stopped, ..hangs() });
            }
            if Instant::now() > until {
                return Err(died(format_args!("the decoder gave no answer for {patience:?}, so the app ended its process")));
            }
        }
    }

    /// Says `message` and writes what the decoder made of it; gives how many items it left and could not read.
    fn step(&mut self, message: &ToScriptOwned, out: &mut dyn Output) -> Result<Answered, Fault> {
        if (self.go)() == Go::End {
            return Err(stopped());
        }
        self.child.as_mut().ok_or_else(stopped)?.say(message)?;
        let FromScriptOwned::Stepped { step, left, fault } = self.hear()? else {
            return Err(garbled("a decoder does not answer that"));
        };
        let StepOwned { puts, refused } = step;
        for put in puts.into_inner() {
            self.put(&put, out)?;
        }
        fault.map_or(Ok(Answered { left, refused }), |fault| Err(read_fault(fault)))
    }

    /// Writes `put`, once it is an item of the output that does not start before the last.
    fn put(&mut self, put: &PutOwned, out: &mut dyn Output) -> Result<(), Fault> {
        let is_item = put.port == 0 && ScriptItemOwned::from_ww_bytes_owned(&put.item).is_ok();
        let is_in_order = self.last.is_none_or(|last| put.start.get() >= last) && put.end.get() >= put.start.get();
        if !is_item || !is_in_order {
            return Err(garbled("a decoder writes what is no item of its output"));
        }
        self.last = Some(put.start.get());
        out.put(OUT, Span { start: put.start, end: put.end }, &put.item);
        Ok(())
    }

    /// Does [Self::step], and stops the decoder at a fault. One that stopped does nothing.
    fn tell(&mut self, message: &ToScriptOwned, out: &mut dyn Output) -> Answered {
        let nothing = Answered { left: Count::new(0), refused: Count::new(0) };
        if self.child.is_none() {
            return nothing;
        }
        self.step(message, out).unwrap_or_else(|fault| {
            self.stop(&fault);
            nothing
        })
    }

    fn stop(&mut self, why: &Fault) {
        self.child = None;
        self.why = Some(why.to_string());
    }

    /// Feeds it `batch`, which is not empty; gives how many it took and could not read.
    fn feed_batch(&mut self, batch: MaxLen<Vec<WorkOwned>, BATCH_MAX>, out: &mut dyn Output) -> Taken {
        let all = u32::try_from(batch.len()).unwrap_or(u32::MAX);
        let Answered { left, refused } = self.tell(&ToScriptOwned::Feed { batch }, out);
        // it says so itself, and one that takes nothing would be fed for ever
        if left.get() >= all {
            self.stop(&garbled("a decoder takes one item at least"));
            return Taken { taken: Count::new(all), refused };
        }
        Taken { taken: Count::new(all - left.get()), refused }
    }
}

/// `input` as the process is told it; `None` when it is longer than any item.
fn work(input: &Input<'_>) -> Option<WorkOwned> {
    let item = MaxLen::new(input.item.to_vec()).ok()?;
    Some(WorkOwned::Item { port: 0, start: input.span.start, end: input.span.end, item })
}

impl Decoder for Remote {
    fn feed(&mut self, input: Input<'_>, out: &mut dyn Output) -> Result<(), NotAnItem> {
        if self.feed_many(&[input], out).refused.get() > 0 {
            Err(NotAnItem)
        } else {
            Ok(())
        }
    }

    fn feed_many(&mut self, inputs: &[Input<'_>], out: &mut dyn Output) -> Taken {
        let batch: Vec<_> = inputs.iter().take(BATCH_MAX).map_while(work).collect();
        match MaxLen::new(batch) {
            Ok(batch) if !batch.is_empty() => self.feed_batch(batch, out),
            // the first is no item, or there is none
            _ => {
                let first = inputs.len().min(1) as u32;
                Taken { taken: Count::new(first), refused: Count::new(u64::from(first)) }
            }
        }
    }

    fn gap(&mut self, _port: &str, lost: Option<Count<Item, u64>>, out: &mut dyn Output) {
        let batch = MaxLen::new(vec![WorkOwned::Gap { port: 0, lost }]).unwrap_or_else(|_| unreachable!("it is one"));
        self.tell(&ToScriptOwned::Feed { batch }, out);
    }

    fn finish(&mut self, out: &mut dyn Output) {
        self.tell(&ToScriptOwned::Finish, out);
        self.child = None;
    }

    fn stopped(&mut self) -> Option<String> {
        self.why.take()
    }
}
