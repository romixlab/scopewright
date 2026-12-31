//! A worker whose decoders misbehave, for the tests of the host's side.

use std::process::ExitCode;
use sw_decode_api::{About, BadParams, Decoder, DecoderKind, Input, ItemType, NotAnItem, Output, Port, no_params};
use sw_link::PUTS_MAX;
use ww_si::Count;
use ww_si::units::Item;

const TEXT: ItemType = ItemType::of(&sw_items::ITEMS, "Text");

/// Crashes on `crash`, hangs on `hang`, fills its memory on `fill`, writes more than a message holds on `flood`; other items it gives back.
struct Bad;

impl Decoder for Bad {
    fn feed(&mut self, input: Input<'_>, out: &mut dyn Output) -> Result<(), NotAnItem> {
        match input.item {
            b"crash" => panic!("the test's crash"),
            b"hang" => loop {
                std::thread::park();
            },
            b"fill" => {
                let mut all = Vec::new();
                loop {
                    all.push(std::hint::black_box(vec![1_u8; 1 << 20]));
                }
            }
            b"flood" => (0..=PUTS_MAX).for_each(|_| out.put("out", input.span, input.item)),
            item => out.put("out", input.span, item),
        }
        Ok(())
    }

    fn gap(&mut self, _port: &str, _lost: Option<Count<Item, u64>>, _out: &mut dyn Output) {}

    fn finish(&mut self, _out: &mut dyn Output) {}
}

/// Crashes with any parameters.
fn make(params: &[u8]) -> Result<Box<dyn Decoder>, BadParams> {
    assert!(params.is_empty(), "the test's crash");
    Ok(Box::new(Bad))
}

static INPUTS: [Port; 1] = [Port::linked("in", TEXT)];
static OUTPUTS: [Port; 1] = [Port::linked("out", TEXT)];

static BAD: DecoderKind =
    DecoderKind::linked(About::linked(("bad", "Bad"), "Misbehaves as its items say.", (&INPUTS, &OUTPUTS)), no_params, make);

fn main() -> ExitCode {
    if sw_process::confine().and_then(|confined| confined.limit_memory(sw_link::MEMORY_MAX)).is_err() {
        return ExitCode::FAILURE;
    }
    match sw_link::serve(&[&BAD], &mut std::io::stdin().lock(), &mut std::io::stdout().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_gone) => ExitCode::FAILURE,
    }
}
