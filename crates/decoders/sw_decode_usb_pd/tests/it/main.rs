//! The USB Power Delivery decoder, fed as its host feeds it.

mod broken;
mod corpus;
mod fuzzed;
mod lists;
mod parts;
mod receipts;
mod requests;
mod wire;

use sw_decode_api::{Decoded, Input, NotAnItem, Span};
use sw_decode_usb_pd::{DECODER, FRAMES};
use ww_si::Nanos;

#[test]
fn without_input_it_writes_nothing() {
    let mut decoder = (DECODER.make)(&(DECODER.params)().initial).expect("its own parameters");
    let mut written: Vec<Decoded> = Vec::new();
    decoder.finish(&mut written);
    assert_eq!(written, []);
}

#[test]
fn unknown_parameters_are_refused() {
    assert!((DECODER.make)(&[0xff; 64]).is_err());
}

#[test]
fn bytes_that_are_no_record_are_refused() {
    let mut decoder = (DECODER.make)(&[]).expect("no parameters");
    let mut written: Vec<Decoded> = Vec::new();
    let input = Input {
        port: FRAMES.name,
        span: Span::at(Nanos::new(0)),
        item: &[],
    };
    assert_eq!(decoder.feed(input, &mut written), Err(NotAnItem));
    assert_eq!(written, []);
}
