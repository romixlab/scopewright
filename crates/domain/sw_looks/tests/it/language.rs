//! The test's own language of looks: `say WORD` labels each item with the word, `fail at N` fails at the
//! batch of that number, all looks counted, `loop` never ends its first batch.

use eventfull_show_api::{ShownBatchOwned, ShownItemOwned, SummaryOwned};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use sw_decode_api::DecoderKind;
use sw_script::{Checked, Fault, FaultKind, Go, Host, Language, Limits, Look, MadeTrack, Samples, Table, Value};
use sw_script_api::{ScriptUse, TextPlace};
use ww_si::Count;
use ww_si::units::Item;

type GoOn = Arc<dyn Fn() -> Go + Send + Sync>;

/// How often what was called.
#[derive(Default)]
pub struct Counts {
    made: AtomicUsize,
    shown: AtomicUsize,
    loops: Mutex<bool>,
    begun: Condvar,
}

impl Counts {
    /// How many looks were made.
    pub fn made(&self) -> usize {
        self.made.load(Ordering::Acquire)
    }

    /// How many batches they were asked.
    pub fn shown(&self) -> usize {
        self.shown.load(Ordering::Acquire)
    }

    /// Waits until a `loop` is in its batch.
    pub fn wait_for_loop(&self, patience: Duration) {
        let loops = self.loops.lock().expect("kept");
        let (loops, _) = self.begun.wait_timeout_while(loops, patience, |loops| !*loops).expect("kept");
        assert!(*loops, "the look was asked");
    }
}

pub struct Words(pub Arc<Counts>);

struct Word {
    text: String,
    go: GoOn,
    counts: Arc<Counts>,
}

fn fault(kind: FaultKind, line: Option<u32>, message: String) -> Fault {
    let at = line.map(|line| TextPlace { line, column: 1 });
    Fault { kind, at, message }
}

impl Look for Word {
    fn show(&mut self, items: Vec<Value>) -> Result<ShownBatchOwned, Fault> {
        let batch = self.counts.shown.fetch_add(1, Ordering::AcqRel) + 1;
        if self.text == "loop" {
            *self.counts.loops.lock().expect("kept") = true;
            self.counts.begun.notify_all();
            while (self.go)() == Go::On {
                std::thread::yield_now();
            }
            return Err(fault(FaultKind::Stopped, None, "stopped".to_owned()));
        }
        if let Some(bad) = self.text.strip_prefix("fail at ") {
            if bad.parse() == Ok(batch) {
                return Err(fault(FaultKind::Script, Some(2), format!("batch {bad}")));
            }
            return Ok(ShownBatchOwned { items: vec![ShownItemOwned::of("shown"); items.len()] });
        }
        let word = self.text.strip_prefix("say ").expect("a text of the test");
        Ok(ShownBatchOwned { items: vec![ShownItemOwned::of(word); items.len()] })
    }

    fn summary(&mut self, _first: Vec<Value>, _count: Count<Item, u64>) -> Result<SummaryOwned, Fault> {
        Ok(SummaryOwned::default())
    }
}

impl Language for Words {
    fn check(&self, _text: &str, _used_as: ScriptUse, _table: &Table) -> Checked {
        Checked::default()
    }

    fn run(&self, _text: &str, _host: &Arc<dyn Host>, _limits: &Limits) -> Result<(), Fault> {
        Ok(())
    }

    fn analyse(
        &self,
        _text: &str,
        _input: &Arc<dyn Samples>,
        _settings: &Value,
        _limits: &Limits,
        _go: GoOn,
    ) -> Result<Vec<MadeTrack>, Fault> {
        Ok(Vec::new())
    }

    fn decoder(&self, _name: &str, _text: &str, _limits: &Limits, _go: GoOn) -> Result<DecoderKind, Fault> {
        Err(fault(FaultKind::Script, None, "no decoder".to_owned()))
    }

    fn look(&self, text: &str, _limits: &Limits, go: GoOn) -> Result<Box<dyn Look>, Fault> {
        self.0.made.fetch_add(1, Ordering::AcqRel);
        Ok(Box::new(Word { text: text.to_owned(), go, counts: Arc::clone(&self.0) }))
    }
}
