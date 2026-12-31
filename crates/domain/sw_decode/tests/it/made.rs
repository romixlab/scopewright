//! A kind made at run time runs like a linked one, and a decoder that stops itself keeps what it wrote before.

use crate::{TEXT, Written, push, read_all, recipe, texts};
use std::borrow::Cow;
use std::sync::Arc;
use sw_decode::{ANSWER_MAX, DecodeError, DecoderKind, Host, MakeDecoder, Pass, Place, Recipe};
use sw_decode_api::{About, BadParams, Decoder, Input, NotAnItem, Output, Params, Port};
use sw_link::EngineError;
use ww_si::Count;
use ww_si::units::Item;

/// Writes each item after `mark`, as a text of a person would say; it stops itself at the item `stop`.
struct Marking {
    mark: String,
    stopped: Option<String>,
}

impl Decoder for Marking {
    fn feed(&mut self, input: Input<'_>, out: &mut dyn Output) -> Result<(), NotAnItem> {
        if input.item == b"stop" {
            out.put("marked", input.span, b"half");
            self.stopped = Some("line 3: no such field".to_owned());
            return Ok(());
        }
        let text = [self.mark.as_bytes(), input.item].concat();
        out.put("marked", input.span, &text);
        Ok(())
    }

    fn gap(&mut self, _port: &str, _lost: Option<Count<Item, u64>>, _out: &mut dyn Output) {}

    fn finish(&mut self, _out: &mut dyn Output) {}

    fn stopped(&mut self) -> Option<String> {
        self.stopped.take()
    }
}

/// Makes [Marking] with a mark known only at run time.
struct Maker(String);

impl MakeDecoder for Maker {
    fn params(&self) -> Params {
        sw_decode_api::no_params()
    }

    fn make(&self, _params: &[u8]) -> Result<Box<dyn Decoder>, BadParams> {
        Ok(Box::new(Marking { mark: self.0.clone(), stopped: None }))
    }
}

/// The kind `script:NAME`, that marks each item with `mark`.
fn made(name: &str, mark: &str) -> DecoderKind {
    let port = |name: &str| Port { name: Cow::Owned(name.to_owned()), ..Port::linked("", TEXT) };
    let about = About {
        id: Cow::Owned(format!("script:{name}")),
        name: Cow::Owned(name.to_owned()),
        description: Cow::Borrowed("Marks each item."),
        inputs: Cow::Owned(vec![port("in")]),
        outputs: Cow::Owned(vec![port("marked")]),
        lines: &[],
    };
    DecoderKind::made(about, Arc::new(Maker(mark.to_owned())))
}

#[test]
fn a_made_kind_decodes_in_the_app_though_a_worker_is_set() {
    let kind = made("marker", "> ");
    assert!(!kind.is_linked());
    let folder = std::env::current_exe().expect("this program has a path");
    let worker = Place::Worker(folder.with_file_name("no_such_worker"));
    let recipe = Recipe {
        kind: Arc::new(kind),
        host: Arc::new(Host::new(worker, ANSWER_MAX)),
        ..recipe()
    };
    assert_eq!(recipe.check().expect("it starts"), None, "no worker was to run it");
    let mut written = Written::new();
    push(&mut written.a, 10, "one");
    push(&mut written.a, 20, "two");
    let (captures, run, tracks) = written.close();
    let mut pass = Pass::begin(&captures, &recipe, (run, &tracks[..1]), 2).expect("it begins");
    let output = pass.run();
    read_all(&mut pass, None);
    pass.finish().expect("it ends");
    assert_eq!(texts(&captures, output), ["> one", "> two"]);
}

#[test]
fn a_decoder_that_stops_itself_keeps_its_items_and_says_why() {
    let recipe = Recipe { kind: Arc::new(made("marker", "> ")), ..recipe() };
    let mut written = Written::new();
    for (at, item) in [(10, "one"), (20, "stop"), (30, "three")] {
        push(&mut written.a, at, item);
    }
    let (captures, run, tracks) = written.close();
    let mut pass = Pass::begin(&captures, &recipe, (run, &tracks[..1]), 2).expect("it begins");
    let output = pass.run();
    let error = pass.step(None).expect_err("it stops itself");
    assert!(
        matches!(&error, DecodeError::Engine(EngineError::Stopped { why, .. }) if why == "line 3: no such field"),
        "{error:?}"
    );
    pass.finish().expect("its tracks close");
    assert_eq!(texts(&captures, output), ["> one", "half"], "nothing after the stop");
}
