//! One decoder served over byte streams in memory: what a host asks and what comes back.

mod fuzzed;
mod script;
mod worker;

use std::sync::Arc;
use sw_decode_api::{About, BadParams, Decoder, DecoderKind, Input, ItemType, NotAnItem, Output, Port, Span, no_params};
use sw_link::{AnswerOwned, Engine, RequestOwned, WorkOwned, frame, serve};
use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Count, Nanos};

const TEXT: ItemType = ItemType::of(&sw_items::ITEMS, "Text");

/// Gives each item back, tells a gap as `gap`, the end as `end`; an empty item is none.
struct Echo;

impl Decoder for Echo {
    fn feed(&mut self, input: Input<'_>, out: &mut dyn Output) -> Result<(), NotAnItem> {
        if input.item.is_empty() {
            return Err(NotAnItem);
        }
        out.put("out", input.span, input.item);
        Ok(())
    }

    fn gap(&mut self, _port: &str, _lost: Option<Count<Item, u64>>, out: &mut dyn Output) {
        out.put("out", Span::at(Nanos::new(0)), b"gap");
    }

    fn finish(&mut self, out: &mut dyn Output) {
        out.put("out", Span::at(Nanos::new(9)), b"end");
    }
}

fn make(params: &[u8]) -> Result<Box<dyn Decoder>, BadParams> {
    if params.is_empty() {
        Ok(Box::new(Echo))
    } else {
        Err(BadParams("it takes none".to_owned()))
    }
}

static INPUTS: [Port; 1] = [Port::linked("in", TEXT)];
static OUTPUTS: [Port; 1] = [Port::linked("out", TEXT)];

static ECHO: DecoderKind =
    DecoderKind::linked(About::linked(("echo", "Echo"), "Gives each item back.", (&INPUTS, &OUTPUTS)), no_params, make);

fn open(contract: u32, decoder: &str, params: &[u8]) -> RequestOwned {
    RequestOwned::Open {
        contract,
        decoder: MaxLen::new(decoder.to_owned()).expect("a short id"),
        params: MaxLen::new(params.to_vec()).expect("short parameters"),
    }
}

fn item(at: i64, bytes: &[u8]) -> WorkOwned {
    let item = MaxLen::new(bytes.to_vec()).expect("a short item");
    WorkOwned::Item { port: 0, start: Nanos::new(at), end: Nanos::new(at), item }
}

fn feed(batch: Vec<WorkOwned>) -> RequestOwned {
    RequestOwned::Feed { batch: MaxLen::new(batch).expect("a short batch") }
}

#[test]
fn a_part_ends_when_its_time_is_over_and_takes_one_item_at_least() {
    let batch: Vec<_> = (0..3).map(|at| item(at, b"slow")).collect();
    let mut engine = Engine::new(Arc::new(ECHO.clone()), &[]).expect("it takes no parameters");
    let (step, rest) = engine.feed_part_while(&batch, || false).expect("it goes on");
    assert_eq!((step.puts.len(), rest.len()), (1, 2), "its host hears of the first before it goes on");
    let (step, rest) = engine.feed_part_while(rest, || true).expect("it goes on");
    assert_eq!((step.puts.len(), rest.len()), (2, 0), "in time it takes all");
}

/// What a worker with [ECHO] answers to `requests`.
fn answers(requests: &[RequestOwned]) -> Vec<AnswerOwned> {
    let mut asked = Vec::new();
    for request in requests {
        frame::write(&mut asked, &request.to_ww_bytes_owned().expect("it serializes")).expect("memory takes it");
    }
    let mut answered = Vec::new();
    serve(&[&ECHO], &mut asked.as_slice(), &mut answered).expect("the messages are well formed");
    let mut left = answered.as_slice();
    core::iter::from_fn(|| frame::read(&mut left).expect("whole frames"))
        .map(|message| AnswerOwned::from_ww_bytes_owned(&message).expect("an answer"))
        .collect()
}

/// The texts `answer` wrote and how many items it refused.
fn stepped(answer: &AnswerOwned) -> (Vec<String>, u64) {
    let AnswerOwned::Stepped { step } = answer else {
        panic!("no step: {answer:?}")
    };
    let texts = step.puts.iter().map(|put| String::from_utf8_lossy(&put.item).into_owned());
    (texts.collect(), step.refused.get())
}

#[test]
fn a_worker_feeds_its_decoder_and_ends_it() {
    let batch = vec![item(1, b"a"), item(2, b""), WorkOwned::Gap { port: 0, lost: None }, item(3, b"b")];
    let all = answers(&[open(sw_decode_api::VERSION, "echo", &[]), feed(batch), RequestOwned::Finish]);
    let [ready, fed, ended] = all.as_slice() else {
        panic!("three answers: {all:?}")
    };
    assert_eq!(*ready, AnswerOwned::Ready);
    assert_eq!(stepped(fed), (vec!["a".to_owned(), "gap".to_owned(), "b".to_owned()], 1));
    assert_eq!(stepped(ended), (vec!["end".to_owned()], 0));
}

#[test]
fn a_worker_says_why_it_opens_nothing_and_ends() {
    let cases = [
        (open(sw_decode_api::VERSION + 1, "echo", &[]), "version"),
        (open(sw_decode_api::VERSION, "morse", &[]), "no decoder morse"),
        (open(sw_decode_api::VERSION, "echo", &[1]), "it takes none"),
        (RequestOwned::Finish, "no decoder is made"),
    ];
    for (request, why) in cases {
        let all = answers(&[request, RequestOwned::Finish]);
        let [AnswerOwned::Refused { reason }] = all.as_slice() else {
            panic!("one refusal: {all:?}")
        };
        assert!(reason.as_str().contains(why), "{reason:?} says {why}");
    }
}

#[test]
fn an_input_the_decoder_lacks_is_refused() {
    let wrong = WorkOwned::Gap { port: 7, lost: Some(Count::new(1)) };
    let all = answers(&[open(sw_decode_api::VERSION, "echo", &[]), feed(vec![wrong])]);
    assert!(matches!(all.last(), Some(AnswerOwned::Refused { .. })), "{all:?}");
}

#[test]
fn a_request_of_a_newer_app_is_refused_and_ends_the_decoder() {
    let all = answers(&[
        open(sw_decode_api::VERSION, "echo", &[]),
        RequestOwned::Unknown(15),
        RequestOwned::Finish,
    ]);
    let [AnswerOwned::Ready, AnswerOwned::Refused { reason }] = all.as_slice() else {
        panic!("ready, then a refusal: {all:?}")
    };
    assert!(reason.as_str().contains("does not know"), "{reason:?}");
}

#[test]
fn work_of_a_newer_app_counts_as_not_read() {
    let mut engine = Engine::new(Arc::new(ECHO.clone()), &[]).expect("it is made");
    let step = engine.feed(&[WorkOwned::Unknown(15), item(1, b"a")]).expect("it goes on");
    assert_eq!((step.puts.len(), step.refused.get()), (1, 1));
}

#[test]
fn a_frame_cut_short_or_too_long_is_an_error() {
    let mut whole = Vec::new();
    frame::write(&mut whole, b"four").expect("memory takes it");
    assert_eq!(frame::read(&mut whole.as_slice()).expect("whole"), Some(b"four".to_vec()));
    assert!(frame::read(&mut &whole[..whole.len() - 1]).is_err(), "the last byte is missing");
    assert!(frame::read(&mut &whole[..2]).is_err(), "the length is cut");
    assert!(frame::read(&mut [0xff; 8].as_slice()).is_err(), "longer than any message");
    assert_eq!(frame::read(&mut [].as_slice()).expect("a clean end"), None);
}
