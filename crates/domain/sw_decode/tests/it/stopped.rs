//! A decoder in the app that crashes, hangs or floods is stopped with a reason, and one without its worker says so.

use crate::{Written, push, recipe};
use std::sync::Arc;
use sw_decode::{ANSWER_MAX, AppError, DecodeError, DecoderKind, Host, Pass, Place, Recipe};
use sw_decode_api::{About, BadParams, Decoder, Input, ItemType, NotAnItem, Output, Port, no_params};
use sw_link::{EngineError, PUTS_MAX};
use ww_si::units::Item;
use ww_si::{Count, Millis};

const TEXT: ItemType = ItemType { krate: "sw_items", path: "Text" };

/// Hangs on `hang`, writes more than one step may on anything else.
struct Bad;

impl Decoder for Bad {
    fn feed(&mut self, input: Input<'_>, out: &mut dyn Output) -> Result<(), NotAnItem> {
        if input.item == b"hang" {
            loop {
                std::thread::park();
            }
        }
        (0..=PUTS_MAX).for_each(|_| out.put("out", input.span, input.item));
        Ok(())
    }

    fn gap(&mut self, _port: &'static str, _lost: Option<Count<Item, u64>>, _out: &mut dyn Output) {}

    fn finish(&mut self, _out: &mut dyn Output) {}
}

fn make(_params: &[u8]) -> Result<Box<dyn Decoder>, BadParams> {
    Ok(Box::new(Bad))
}

fn about(id: &'static str) -> About {
    About {
        id,
        name: "Bad",
        description: "Hangs or floods.",
        inputs: &[Port { name: "in", item: TEXT }],
        outputs: &[Port { name: "out", item: TEXT }],
    }
}

/// How a pass of a [Bad] decoder called `id` over the item `what` fails, and its recipe.
fn failure(id: &'static str, what: &str) -> (DecodeError, Recipe) {
    let kind: &'static DecoderKind = Box::leak(Box::new(DecoderKind { about: about(id), params: no_params, make }));
    let bad = Recipe {
        kind,
        host: Arc::new(Host::new(Place::App, Millis::new(3_000))),
        ..recipe()
    };
    let mut written = Written::new();
    push(&mut written.a, 10, what);
    let (captures, run, tracks) = written.close();
    let mut pass = Pass::begin(&captures, &bad, (run, &tracks[..1]), 2).expect("it begins");
    let error = pass.step(None).expect_err("it fails");
    pass.finish().expect("its tracks close");
    (error, bad)
}

#[test]
fn a_decoder_that_hangs_is_left_behind_and_not_started_again() {
    let (error, bad) = failure("hangs", "hang");
    assert_eq!(error.to_string(), "the decoder hangs: no answer for 3s");
    let again = bad.check().expect_err("its thread still hangs");
    assert!(matches!(again, DecodeError::App(AppError::HungBefore)), "{again:?}");
    let other = Recipe { host: bad.host, ..recipe() };
    assert!(other.check().is_ok(), "another decoder still runs");
}

#[test]
fn a_decoder_that_floods_is_stopped() {
    let (error, bad) = failure("floods", "flood");
    assert!(matches!(error, DecodeError::Engine(EngineError::TooMuch)), "{error:?}");
    assert!(bad.check().is_ok(), "it left nothing behind");
}

#[test]
fn a_decoder_whose_worker_is_missing_runs_in_the_app_and_says_why() {
    assert_eq!(recipe().check().expect("it starts"), None, "it was to run in the app");
    let folder = std::env::current_exe().expect("this program has a path");
    let missing = Recipe {
        host: Arc::new(Host::new(Place::Worker(folder.with_file_name("no_such_worker")), ANSWER_MAX)),
        ..recipe()
    };
    let why = missing.check().expect("it starts in the app").expect("no worker runs it");
    assert!(why.contains("did not start"), "{why}");
}
