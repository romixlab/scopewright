//! The counts of a pass (DEC-6) over real tracks, on a clock the test moves.

use crate::{TEXT, Written, push, read_all};
use std::borrow::Cow;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use sw_decode::{ANSWER_MAX, Arrived, Counts, DecoderKind, Host, MakeDecoder, Pass, Place, Recipe, arrived};
use sw_decode_api::{About, BadParams, Decoder, Input, NotAnItem, Output, Params, Port, no_params};
use sw_late_testkit::LateTrack;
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
        lines: &[],
    };
    let recipe = Recipe {
        kind: Arc::new(DecoderKind::made(about, Arc::new(Slow { clock: Arc::clone(&clock) }))),
        params: Vec::new(),
        host: Arc::new(Host::new(Place::App, ANSWER_MAX)),
        name: "decoder-1".to_owned(),
        wires: Vec::new(),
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

#[test]
fn it_is_behind_by_how_long_the_oldest_item_waits() {
    let mut written = Written::new();
    push(&mut written.a, 0, "a1");
    let (_, counts, mut pass) = counted(&written, 2 * SECOND);
    let behind = |written: &Written, now: i64| {
        let inputs = (written.run(), &written.tracks[..1]);
        let arrived = arrived(&written.captures, inputs, (Nanos::new(now), counts.decoded_to())).expect("it reads");
        counts.rate(&arrived).behind.get()
    };
    assert_eq!(behind(&written, 2 * SECOND), 2_000_000_000, "nothing is decoded: the item waits since it came");
    read_all(&mut pass, Some(Nanos::new(2 * SECOND)));
    assert_eq!(behind(&written, 9 * SECOND), 0, "it decoded all there is, however long nothing came");

    push(&mut written.a, 10 * SECOND, "a2");
    assert_eq!(behind(&written, 10 * SECOND), 0, "the next one came just now");
    push(&mut written.a, 12 * SECOND, "a3");
    assert_eq!(behind(&written, 13 * SECOND), 3_000_000_000, "the oldest of the two waits longest");
    read_all(&mut pass, Some(Nanos::new(14 * SECOND)));
    assert_eq!(behind(&written, 14 * SECOND), 0, "it caught up");
}

#[test]
fn over_a_run_that_closed_it_is_behind_by_what_is_left() {
    let mut written = Written::new();
    push(&mut written.a, SECOND, "a1");
    push(&mut written.a, 4 * SECOND, "a2");
    push(&mut written.a, 13 * SECOND, "a3");
    let (captures, run, tracks) = written.close();
    let behind = |decoded_to: Option<i64>| {
        let reach = (Nanos::new(99 * SECOND), decoded_to.map(Nanos::new));
        arrived(&captures, (run, &tracks[..1]), reach).expect("it reads").behind.get()
    };
    assert_eq!(behind(None), 12_000_000_000, "nothing is decoded: all of it");
    assert_eq!(behind(Some(SECOND)), 9_000_000_000, "two items are left");
    assert_eq!(behind(Some(13 * SECOND)), 0, "all is decoded");
}

#[test]
fn an_item_that_came_late_counts_as_one_that_waits() {
    let mut made = LateTrack::of_texts();
    made.push_late(5, b"first");
    let reach = (Nanos::new(100), None);
    let live = arrived(&made.captures, (made.run, &[made.track]), reach).expect("it reads");
    assert_eq!((live.behind.get(), live.bytes.get()), (95, 9), "since the late one, and its bytes too");
    let closed = made.close();
    let left = arrived(&closed.captures, (closed.run, &[closed.track]), reach).expect("it reads");
    assert_eq!(left.behind.get(), 35, "from the late one to the last");
}
