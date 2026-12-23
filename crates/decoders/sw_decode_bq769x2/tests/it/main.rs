//! The BQ769x2 decoder, fed as its host feeds it.

mod script;

use script::{CHIP, call, decoder, read, write};
use sw_decode_api::{Decoded, Decoder, Input, Span};
use sw_decode_bq769x2::{ACCESSES, DECODER, TRANSACTIONS};
use sw_items::i2c::{I2cOutcome, I2cPart};
use sw_items::registers::{Direction, RegisterAccess, Space};
use ww_api::prelude::*;
use ww_si::Nanos;

/// A decoder with what it wrote.
struct Bench {
    decoder: Box<dyn Decoder>,
    out: Vec<Decoded>,
}

impl Bench {
    fn new() -> Self {
        Self { decoder: decoder(), out: Vec::new() }
    }

    /// Feeds one call of these parts that went well, and tells what it became.
    fn done(&mut self, parts: &[I2cPart<'_>]) -> Vec<String> {
        self.ended(parts, I2cOutcome::Done)
    }

    /// Feeds one call of these parts, and tells what it became.
    fn ended(&mut self, parts: &[I2cPart<'_>], outcome: I2cOutcome<'_>) -> Vec<String> {
        self.feed(&call(CHIP, parts, outcome));
        self.told()
    }

    fn feed(&mut self, item: &[u8]) {
        let span = Span::at(Nanos::new(7));
        let input = Input { port: &TRANSACTIONS.name, span, item };
        self.decoder.feed(input, &mut self.out).expect("a call");
    }

    /// What was written since the last time, a line per item.
    fn told(&mut self) -> Vec<String> {
        self.out.drain(..).map(|decoded| line(&decoded)).collect()
    }
}

/// An item as one line: "R 14 Cell 1 Voltage [74 0e] 3.700 V", with "!" before what was wrong.
fn line(decoded: &Decoded) -> String {
    assert_eq!(decoded.port, ACCESSES.name);
    assert_eq!(decoded.span, Span::at(Nanos::new(7)), "an item has the span of its call");
    let item = RegisterAccess::from_ww_bytes(&decoded.item).expect("an access");
    let direction = if item.direction == Direction::Read { "R" } else { "W" };
    let address = match (item.space, item.address) {
        (_, None) => "?".to_owned(),
        (Space::Command, Some(number)) => format!("#{number:04x}"),
        (_, Some(address)) => format!("{address:02x}"),
    };
    let name = item.name.as_ref().map(|name| format!(" {}", **name)).unwrap_or_default();
    let bytes: Vec<String> = item.data.as_slice().iter().map(|byte| format!("{byte:02x}")).collect();
    let text = item.text.as_ref().map(|text| format!(" {}", **text)).unwrap_or_default();
    let problem = item.problem.as_ref().map(|problem| format!(" !{}", **problem)).unwrap_or_default();
    format!("{direction} {address}{name} [{}]{text}{problem}", bytes.join(" "))
}

#[test]
fn without_input_it_writes_nothing() {
    let mut written: Vec<Decoded> = Vec::new();
    decoder().finish(&mut written);
    assert_eq!(written, []);
}

#[test]
fn unknown_parameters_are_refused() {
    assert!(DECODER.make(&[0xff; 64]).is_err());
}

#[test]
fn a_read_of_a_register_has_its_name_and_value() {
    let mut bench = Bench::new();
    assert_eq!(bench.done(&[write(&[0x14]), read(&[0x74, 0x0e])]), ["R 14 Cell 1 Voltage [74 0e] 3.700 V"]);
}

#[test]
fn a_long_read_is_split_into_its_registers() {
    let mut bench = Bench::new();
    let told = bench.done(&[write(&[0x02]), read(&[0x04, 0x00, 0x20])]);
    assert_eq!(
        told,
        [
            "R 02 Safety Alert A [04] CUV",
            "R 03 Safety Status A [00] no bit set",
            "R 04 Safety Alert B [20] OTD"
        ]
    );
}

#[test]
fn bytes_the_map_does_not_know_become_one_item() {
    let mut bench = Bench::new();
    let told = bench.done(&[write(&[0x08]), read(&[1, 2, 0x80])]);
    assert_eq!(told, ["R 08 [01 02]", "R 0a PF Alert A [80] CUDEP"]);
}

#[test]
fn half_a_register_has_a_name_and_no_value() {
    let mut bench = Bench::new();
    assert_eq!(bench.done(&[write(&[0x14]), read(&[0x74])]), ["R 14 Cell 1 Voltage [74]"]);
}

#[test]
fn a_read_alone_goes_on_where_the_last_access_ended() {
    let mut bench = Bench::new();
    assert_eq!(bench.done(&[write(&[0x14])]), [""; 0]);
    assert_eq!(bench.done(&[read(&[0x74, 0x0e])]), ["R 14 Cell 1 Voltage [74 0e] 3.700 V"]);
    assert_eq!(bench.done(&[read(&[0x75, 0x0e])]), ["R 16 Cell 2 Voltage [75 0e] 3.701 V"]);
}

#[test]
fn after_a_gap_a_read_alone_says_its_register_is_not_known() {
    let mut bench = Bench::new();
    bench.done(&[write(&[0x14])]);
    bench.decoder.gap(&TRANSACTIONS.name, None, &mut bench.out);
    let told = bench.done(&[read(&[0x74, 0x0e])]);
    assert_eq!(told, ["R ? [74 0e] !which register it read is not known: its address was sent before"]);
}

#[test]
fn a_write_to_the_alarm_status_clears_bits() {
    let mut bench = Bench::new();
    assert_eq!(bench.done(&[write(&[0x62, 0x82, 0x00])]), ["W 62 Alarm Status [82 00] clears FULLSCAN, ADSCAN"]);
    assert_eq!(bench.done(&[write(&[0x66, 0x02, 0x00])]), ["W 66 Alarm Enable [02 00] ADSCAN"]);
}

#[test]
fn a_subcommand_has_its_name_and_its_data() {
    let mut bench = Bench::new();
    assert_eq!(bench.done(&[write(&[0x3e, 0x01, 0x00])]), ["W #0001 DEVICE_NUMBER []"]);
    assert_eq!(bench.done(&[write(&[0x3e]), read(&[0xff, 0xff])]), ["R #0001 DEVICE_NUMBER [] not finished yet"]);
    assert_eq!(bench.done(&[write(&[0x3e]), read(&[0x01, 0x00])]), ["R #0001 DEVICE_NUMBER [] finished"]);
    assert_eq!(bench.done(&[write(&[0x40]), read(&[0x52, 0x76])]), ["R #0001 DEVICE_NUMBER [52 76]"]);
    // the checksum is the sum of the number and the two data bytes, inverted
    assert_eq!(bench.done(&[write(&[0x60]), read(&[0x36, 0x06])]), ["R 60 Checksum and length [36 06] right"]);
}

#[test]
fn a_subcommand_sent_in_two_writes_is_one() {
    let mut bench = Bench::new();
    assert_eq!(bench.done(&[write(&[0x3e, 0x20])]), ["W 3e [20]"]);
    assert_eq!(bench.done(&[write(&[0x3f, 0x00])]), ["W #0020 DSGTEST []"]);
}

#[test]
fn a_write_to_the_data_memory_keeps_its_address_and_checksum() {
    let mut bench = Bench::new();
    assert_eq!(bench.done(&[write(&[0x3e, 0x34, 0x92, 0x0d])]), ["W #9234 []", "W #9234 [0d]"]);
    // the checksum is the sum of the number and the one data byte, inverted
    assert_eq!(bench.done(&[write(&[0x60, 0x2c, 0x05])]), ["W 60 Checksum and length [2c 05] right"]);
}

#[test]
fn the_write_of_the_manuals_example_is_read_as_the_manual_says() {
    // section 13.1, page 123: Cell 1 Gain (0x9180) becomes 0x307A; checksum 0x44, length 0x06
    let mut bench = Bench::new();
    assert_eq!(bench.done(&[write(&[0x3e, 0x80, 0x91])]), ["W #9180 []"]);
    assert_eq!(bench.done(&[write(&[0x40, 0x7a, 0x30])]), ["W #9180 [7a 30]"]);
    assert_eq!(bench.done(&[write(&[0x60, 0x44, 0x06])]), ["W 60 Checksum and length [44 06] right"]);
}

#[test]
fn a_write_to_control_status_sends_a_subcommand() {
    // section 6.1, page 53: it behaves as 0x3E and 0x3F do, then reads 0xFFA5 once
    let mut bench = Bench::new();
    assert_eq!(bench.done(&[write(&[0x00, 0x12, 0x00])]), ["W #0012 RESET []"]);
    let told = bench.done(&[write(&[0x00]), read(&[0xa5, 0xff])]);
    assert_eq!(told, ["R 00 Control Status [a5 ff] answers the write before"]);
    assert_eq!(bench.done(&[write(&[0x00]), read(&[0x04, 0x00])]), ["R 00 Control Status [04 00] DEEPSLEEP"]);
}

#[test]
fn data_after_a_joint_read_of_checksum_and_length_has_no_subcommand() {
    // section 3.1, page 14: such a read can load the block after it
    let mut bench = Bench::new();
    bench.done(&[write(&[0x3e, 0x01, 0x00])]);
    bench.done(&[write(&[0x40]), read(&[0x52, 0x76])]);
    bench.done(&[write(&[0x60]), read(&[0x36, 0x06])]);
    assert_eq!(bench.done(&[write(&[0x40]), read(&[0x52, 0x76])]), ["R 40 [52 76]"]);
}

#[test]
fn a_wrong_checksum_is_told() {
    let mut bench = Bench::new();
    bench.done(&[write(&[0x3e, 0x34, 0x92, 0x0d])]);
    let told = bench.done(&[write(&[0x60, 0x2d, 0x05])]);
    assert_eq!(told, ["W 60 Checksum and length [2d 05] !the checksum is 0x2d, not 0x2c"]);
    let told = bench.done(&[write(&[0x60, 0x2c, 0x40])]);
    assert_eq!(told, ["W 60 Checksum and length [2c 40] !a length of 64 is not between 4 and 36"]);
}

#[test]
fn a_checksum_whose_data_was_not_seen_is_not_judged() {
    let mut bench = Bench::new();
    bench.done(&[write(&[0x3e, 0x01, 0x00])]);
    let told = bench.done(&[write(&[0x60]), read(&[0x36, 0x06])]);
    assert_eq!(told, ["R 60 Checksum and length [36 06] not checked: its data was not seen"]);
}

#[test]
fn data_from_the_middle_says_so() {
    let mut bench = Bench::new();
    bench.done(&[write(&[0x3e, 0x75, 0x00])]);
    assert_eq!(bench.done(&[write(&[0x44]), read(&[0x74, 0x0e])]), ["R #0075 DASTATUS5 [74 0e] from byte 4 on"]);
}

#[test]
fn a_call_that_failed_says_why_and_forgets_the_register() {
    let mut bench = Bench::new();
    let told = bench.ended(&[write(&[0x14]), read(&[])], I2cOutcome::Nack { part: 0, byte: Some(0) });
    assert_eq!(told, ["R 14 Cell 1 Voltage [] !the chip did not answer"]);
    let told = bench.done(&[read(&[0x74, 0x0e])]);
    assert_eq!(told, ["R ? [74 0e] !which register it read is not known: its address was sent before"]);
    let told = bench.ended(&[write(&[0x3e, 0x10, 0x00])], I2cOutcome::Nack { part: 0, byte: Some(2) });
    assert_eq!(told, ["W #0010 SHUTDOWN [] !the chip refused byte 2"]);
    let error = MaxLen::new("arbitration lost").expect("a short text");
    let told = bench.ended(&[write(&[0x66, 1, 0])], I2cOutcome::Failed { error });
    assert_eq!(told, ["W 66 Alarm Enable [] !arbitration lost"]);
}

#[test]
fn another_chip_on_the_bus_is_not_decoded() {
    let mut bench = Bench::new();
    bench.done(&[write(&[0x14])]);
    bench.feed(&call(0x48, &[write(&[0x00]), read(&[1, 2])], I2cOutcome::Done));
    assert_eq!(bench.told(), [""; 0]);
    assert_eq!(bench.done(&[read(&[0x74, 0x0e])]), ["R 14 Cell 1 Voltage [74 0e] 3.700 V"], "its register stays");
}

#[test]
fn bytes_that_are_no_call_are_refused() {
    let mut out: Vec<Decoded> = Vec::new();
    let input = Input {
        port: &TRANSACTIONS.name,
        span: Span::at(Nanos::new(0)),
        item: &[],
    };
    assert!(decoder().feed(input, &mut out).is_err());
    assert_eq!(out, []);
}

/// Every input the fuzz target `bq769x2` starts from, without the fuzzer. Each holds calls the decoder makes something
/// of, so a seed that no longer reaches it is found too.
#[test]
fn replays_bq769x2_corpus() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fuzz/corpus/bq769x2");
    let mut seeds = 0;
    for entry in std::fs::read_dir(folder).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        let bytes = std::fs::read(&path).expect("a seed");
        assert!(!script::run(&bytes).is_empty(), "{} reaches nothing", path.display());
        seeds += 1;
    }
    assert!(seeds > 0, "the corpus is empty");
}
