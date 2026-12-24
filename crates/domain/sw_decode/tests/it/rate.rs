//! The counts of a pass (DEC-6) over real tracks, on a clock the test moves.

use crate::{TEXT, Written, push, read_all};
use std::borrow::Cow;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use sw_decode::{ANSWER_MAX, Arrived, Counts, DecoderKind, Host, MakeDecoder, Pass, Place, Recipe};
use sw_decode_api::{About, BadParams, Decoder, Input, NotAnItem, Output, Params, Port, no_params};
use ww_si::units::Item;
use ww_si::{Count, Nanos};

const MILLI: i64 = 1_000_000;
const SECOND: i64 = 1_000 * MILLI;

/// Gives each item back, 30 ms of `clock` later.
#[derive(Clone)]
struct Slow {
    clock: Arc<AtomicI64>,
}

impl MakeDecoder for Slow {
    fn params(&self) -> Params {
        no_params()
    }

    fn make(&self, _params: &[u8]) -> Result<Box<dyn Decoder>, BadParams> {
        Ok(Box::new(self.clone()))
    }
}

impl Decoder for Slow {
    fn feed(&mut self, input: Input<'_>, out: &mut dyn Output) -> Result<(), NotAnItem> {
        self.clock.fetch_add(30 * MILLI, Ordering::Relaxed);
        out.put("out", input.span, input.item);
        Ok(())
    }

    fn gap(&mut self, _port: &str, _lost: Option<Count<Item, u64>>, _out: &mut dyn Output) {}

    fn finish(&mut self, _out: &mut dyn Output) {}
}

/// A clock at `at`, the counts that read it, and a pass of [Slow] over `a` of `written` that adds to them.
fn counted(written: &Written, at: i64) -> (Arc<AtomicI64>, Arc<Counts>, Pass) {
    let clock = Arc::new(AtomicI64::new(at));
    let read = Arc::clone(&clock);
    let counts = Arc::new(Counts::new(Arc::new(move || Nanos::new(read.load(Ordering::Relaxed)))));
    let port = |name: &'static str| Cow::Owned(vec![Port::linked(name, TEXT)]);
    let about = About {
        id: Cow::Borrowed("slow"),
        name: Cow::Borrowed("Slow"),
        description: Cow::Borrowed("Takes its time."),
        inputs: port("a"),
        outputs: port("out"),
    };
    let recipe = Recipe {
        kind: Arc::new(DecoderKind::made(about, Arc::new(Slow { clock: Arc::clone(&clock) }))),
        params: Vec::new(),
        host: Arc::new(Host::new(Place::App, ANSWER_MAX)),
        name: "decoder-1".to_owned(),
    };
    let mut pass = Pass::begin(&written.captures, &recipe, (written.run(), &written.tracks[..1]), 2).expect("it begins");
    pass.count_into(Arc::clone(&counts));
    (clock, counts, pass)
}

#[test]
fn the_time_that_writes_what_it_made_is_not_in_the_decoder() {
    let mut written = Written::new();
    push(&mut written.a, 10, "a1");
    let (clock, counts, mut pass) = counted(&written, 2 * SECOND);
    let at_write = Arc::clone(&clock);
    pass.pay_with(move |_| {
        at_write.fetch_add(10 * MILLI, Ordering::Relaxed);
        Ok(())
    });
    read_all(&mut pass, Some(Nanos::new(10 * SECOND)));
    // the tenth of a second under way is not told yet
    clock.fetch_add(100 * MILLI, Ordering::Relaxed);
    let rate = counts.rate(&Arrived::default());
    assert_eq!(rate.in_decoder.get(), 750, "30 ms of 40 ms");
}
