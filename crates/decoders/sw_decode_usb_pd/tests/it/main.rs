//! The USB Power Delivery decoder, fed as its host feeds it.

use sw_decode_api::Decoded;
use sw_decode_usb_pd::DECODER;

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
