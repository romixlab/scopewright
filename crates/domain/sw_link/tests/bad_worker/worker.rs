//! A worker whose decoders misbehave, for the tests of the host's side.

use std::process::ExitCode;
use sw_decode_api::{About, BadParams, Decoder, DecoderKind, Input, ItemType, NotAnItem, Output, Port, no_params};
use sw_link::PUTS_MAX;
use ww_si::Count;
use ww_si::units::Item;

const TEXT: ItemType = ItemType { krate: "sw_items", path: "Text" };

/// Crashes on `crash`, hangs on `hang`, writes more than a message holds on `flood`; other items it gives back.
struct Bad;

impl Decoder for Bad {
    fn feed(&mut self, input: Input<'_>, out: &mut dyn Output) -> Result<(), NotAnItem> {
        match input.item {
            b"crash" => panic!("the test's crash"),
            b"hang" => loop {
                std::thread::park();
            },
            b"flood" => (0..=PUTS_MAX).for_each(|_| out.put("out", input.span, input.item)),
            item => out.put("out", input.span, item),
        }
        Ok(())
    }

    fn gap(&mut self, _port: &'static str, _lost: Option<Count<Item, u64>>, _out: &mut dyn Output) {}

    fn finish(&mut self, _out: &mut dyn Output) {}
}

/// Crashes with any parameters.
fn make(params: &[u8]) -> Result<Box<dyn Decoder>, BadParams> {
    assert!(params.is_empty(), "the test's crash");
    Ok(Box::new(Bad))
}

static BAD: DecoderKind = DecoderKind {
    about: About {
        id: "bad",
        name: "Bad",
        description: "Misbehaves as its items say.",
        inputs: &[Port { name: "in", item: TEXT }],
        outputs: &[Port { name: "out", item: TEXT }],
    },
    params: no_params,
    make,
};

fn main() -> ExitCode {
    match sw_link::serve(&[&BAD], &mut std::io::stdin().lock(), &mut std::io::stdout().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_gone) => ExitCode::FAILURE,
    }
}
