//! Signals without noise: what a character holds, in every setting.

use crate::made::{BASE, BIT, START, Sender, decode, params, run, sent, state};
use sw_decode_api::Span;
use sw_decode_uart_lines::{DECODER, Parity, StopBits, UartParams};
use sw_items::lines::LineNoteWhatOwned;
use sw_lines::{Levels, LineStep, encode};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Nanos};

fn every_byte() -> Vec<u8> {
    (0..=u8::MAX).collect()
}

fn not_read(words: u64) -> LineNoteWhatOwned {
    LineNoteWhatOwned::NotRead {
        line: MaxLen::new("rx".to_owned()).expect("a short name"),
        words: Count::new(words),
    }
}

#[test]
fn every_setting_reads_its_own_signal() {
    for bits in 5..=8_u8 {
        let bytes: Vec<u8> = every_byte().iter().map(|byte| byte >> (8 - bits)).collect();
        for parity in [Parity::None, Parity::Even, Parity::Odd] {
            for stop in [StopBits::One, StopBits::Two] {
                for inverted in [false, true] {
                    let params = UartParams { bits: Count::new(bits), parity, stop, inverted, ..params() };
                    let told = decode(params, None, &sent(params, &bytes));
                    assert_eq!(told.bytes().as_ref(), Some(&bytes), "{params:?}");
                    assert!(told.notes.is_empty(), "{params:?}: {:?}", told.notes);
                }
            }
        }
    }
}

#[test]
fn a_character_spans_its_start_bit_to_its_stop_bit() {
    let told = decode(params(), None, &sent(params(), b"ok"));
    let spans: Vec<_> = told.characters.iter().map(|(span, _)| *span).collect();
    let span = |start: i64| Span { start: Nanos::new(start), end: Nanos::new(start + 10 * BIT) };
    assert_eq!(spans, [span(START), span(START + 10 * BIT)]);
    assert!(told.characters.iter().all(|(_, chunk)| chunk.end.is_none()), "no device timed it");
}

#[test]
fn a_sender_that_is_some_percent_off_reads_well() {
    let longest = UartParams { parity: Parity::Even, ..params() };
    for (params, bits) in [(params(), [960, 980, 1_020, 1_040]), (longest, [970, 980, 1_020, 1_030])] {
        for bit in bits {
            let mut sender = Sender { bit, ..Sender::new(params) };
            sender.bytes(&every_byte());
            let told = decode(params, None, &sender.changes);
            assert_eq!(told.bytes(), Some(every_byte()), "bits of {bit} ns, {params:?}");
            let ends_first = |pair: &[(Span, _)]| pair[0].0.end <= pair[1].0.start;
            assert!(told.characters.windows(2).all(ends_first), "bits of {bit} ns: one ends before the next starts");
        }
    }
}

#[test]
fn a_wrong_parity_bit_is_told() {
    let odd = UartParams { parity: Parity::Odd, ..params() };
    let even = UartParams { parity: Parity::Even, ..params() };
    assert_eq!(decode(even, None, &sent(odd, b"AC")).lines(), ["41 parity", "43 parity"]);
    assert_eq!(decode(odd, None, &sent(even, b"AC")).lines(), ["41 parity", "43 parity"]);
}

#[test]
fn a_low_stop_bit_is_a_framing_error_and_the_next_one_starts_after_the_line_was_high() {
    let mut sender = Sender::new(params());
    for level in [false, true, false, false, false, false, false, true, false, false] {
        sender.bit(Some(level));
    }
    // low for two bits more, which start nothing
    sender.now += 2 * BIT;
    sender.rest(1);
    sender.bytes(b"B");
    assert_eq!(decode(params(), None, &sender.changes).lines(), ["41 framing", "42"]);
}

#[test]
fn a_line_held_low_is_one_break() {
    for parity in [Parity::None, Parity::Odd] {
        let params = UartParams { parity, ..params() };
        let mut sender = Sender::new(params);
        sender.bytes(b"A");
        sender.set(Some(false));
        sender.now += 40 * BIT;
        sender.rest(2);
        sender.bytes(b"B");
        assert_eq!(decode(params, None, &sender.changes).lines(), ["41", "00 break", "42"]);
    }
}

#[test]
fn a_line_recorded_from_the_middle_of_a_character_reads_well_once_it_rested() {
    let mut sender = Sender::new(params());
    sender.bytes(&[0xF0]);
    sender.rest(5);
    sender.bytes(b"ok");
    let low = sender.changes[1].1;
    let mut cut = vec![(START + 2 * BIT, low)];
    cut.extend_from_slice(&sender.changes[2..]);
    assert_eq!(decode(params(), None, &cut).lines(), ["6F", "6B"], "low at the begin is no start");

    let mut sender = Sender::new(params());
    sender.bytes(&[0x55]);
    sender.rest(12);
    sender.bytes(b"ok");
    let told = decode(params(), None, &sender.changes[4..]).lines();
    assert!(told.ends_with(&["6F".to_owned(), "6B".to_owned()]), "{told:?}");
}

#[test]
fn a_pulse_shorter_than_half_a_bit_is_no_start() {
    let mut sender = Sender::new(params());
    sender.set(Some(false));
    sender.now += 300;
    sender.set(Some(true));
    // the start comes before the middle of the bit that the pulse seemed to begin
    sender.now += 200;
    sender.bytes(b"A");
    let told = decode(params(), None, &sender.changes);
    assert_eq!(told.lines(), ["41"]);
    assert_eq!(told.characters[0].0.start, Nanos::new(START + 500));
}

#[test]
fn a_character_with_an_unknown_level_is_left_out_and_counted() {
    for unknown in 0..10_usize {
        let mut sender = Sender::new(params());
        sender.bytes(b"A");
        for (nth, level) in sender.frame(b'x').into_iter().enumerate() {
            sender.bit(Some(level));
            if nth == unknown {
                // known at its begin for longer than the filter, so the start bit has its edge
                sender.now -= 7 * BIT / 10;
                sender.set(None);
                sender.now += 7 * BIT / 10;
            }
        }
        sender.rest(1);
        sender.bytes(b"B");
        let told = decode(params(), None, &sender.changes);
        assert_eq!(told.lines(), ["41", "42"], "bit {unknown}");
        assert_eq!(told.notes, [not_read(1)], "bit {unknown}");
    }
}

#[test]
fn a_character_cut_by_a_gap_is_counted_and_the_next_one_reads() {
    let mut sender = Sender::new(params());
    sender.bytes(b"A");
    sender.bit(Some(false));
    sender.bit(Some(true));
    let head = (BASE, 1, None);
    let mut items = vec![
        encode(head, &[], Some(state(0, sender.changes[0].1))),
        encode(head, &sender.changes[1..], None),
    ];
    let to = sender.now + 50 * BIT;
    items.push(encode(head, &[], Some(LineStep::Gap { from: sender.now, to })));
    let rests = Levels::new(1, 0);
    items.push(encode(head, &[], Some(state(to, rests))));
    let mut later = Sender {
        now: to + BIT,
        changes: vec![(to, rests)],
        ..Sender::new(params())
    };
    later.bytes(b"B");
    items.push(encode(head, &later.changes[1..], None));
    items.push(encode(head, &[], Some(LineStep::Held { to: later.now })));
    let told = run(params(), &items);
    assert_eq!(told.lines(), ["41", "42"]);
    assert_eq!(told.notes, [not_read(1)]);
}

#[test]
fn the_decoder_says_why_it_refuses_nine_bits() {
    let wide = UartParams { bits: Count::new(9), ..params() };
    let refused = DECODER.make(&wide.encode()).err().expect("it is refused").to_string();
    assert!(refused.contains("characters of 9 bits are not decoded"), "{refused}");
    assert!(DECODER.make(&DECODER.params().initial).is_ok(), "its own parameters");
}
