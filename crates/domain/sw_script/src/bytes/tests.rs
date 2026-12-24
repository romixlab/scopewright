//! The functions over bytes: published values, limits, and any input at all.

use super::*;

/// What every catalogue gives the check value of a CRC for.
const CHECK: &[u8] = b"123456789";
/// No limit a test meets.
const FREE: usize = usize::MAX;

/// Numbers that look random and are the same in every run (xorshift).
struct Numbers(u64);

impl Numbers {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// One below `end`, which is not 0.
    fn below(&mut self, end: usize) -> usize {
        (self.next() % end as u64) as usize
    }

    /// Up to 40 bytes, most of them ones the functions look for.
    fn data(&mut self) -> Vec<u8> {
        const LIKELY: [u8; 10] = [0, b'\n', b'\r', b'a', SLIP_END, SLIP_ESC, SLIP_ESC_END, SLIP_ESC_ESC, 2, 0xFF];
        let length = self.below(41);
        (0..length)
            .map(|_| {
                let any = self.next() as u8;
                LIKELY.get(self.below(14)).copied().unwrap_or(any)
            })
            .collect()
    }

    /// A number near an edge, or any.
    fn integer(&mut self) -> i64 {
        const EDGES: [i64; 14] = [i64::MIN, i64::MIN + 1, -1, 0, 1, 7, 8, 32, 33, 63, 64, 255, 256, i64::MAX];
        let any = self.next() as i64;
        EDGES.get(self.below(18)).copied().unwrap_or(any)
    }
}

fn lines(rest: &mut Vec<u8>) -> Vec<String> {
    take_lines(rest, FREE, FREE).expect("no line is too long")
}

#[test]
fn whole_lines_are_taken_and_the_rest_stays() {
    let mut rest = b"one\r\ntwo\n\nend".to_vec();
    assert_eq!(lines(&mut rest), ["one", "two", ""], "both line ends are cut off");
    assert_eq!(rest, b"end", "the unfinished line stays");
    assert!(lines(&mut rest).is_empty(), "no whole line");
}

#[test]
fn a_line_split_over_three_chunks_comes_whole() {
    let mut rest = Vec::new();
    let taken: Vec<_> = [b"$GP".as_slice(), b"GLL,1\r", b"\nnext"]
        .into_iter()
        .map(|chunk| {
            rest.extend_from_slice(chunk);
            lines(&mut rest)
        })
        .collect();
    assert_eq!(taken, [vec![], vec![], vec!["$GPGLL,1".to_owned()]], "it comes with its line end");
    assert_eq!(rest, b"next", "what follows stays");
}

#[test]
fn nothing_and_only_a_line_end_are_no_trouble() {
    assert!(lines(&mut Vec::new()).is_empty(), "nothing has no line");
    let mut rest = b"\n".to_vec();
    assert_eq!(lines(&mut rest), [""], "one empty line");
    assert!(rest.is_empty(), "its end is taken too");
}

#[test]
fn a_megabyte_without_a_line_end_stays() {
    let mut rest = vec![b'a'; 1_000_000];
    assert!(lines(&mut rest).is_empty(), "no line ends");
    assert_eq!(rest.len(), 1_000_000, "all of it stays");
}

#[test]
fn lines_over_a_limit_stay_for_the_next_call() {
    let mut rest = b"a\nbb\nccc\nd".to_vec();
    assert_eq!(take_lines(&mut rest, 2, FREE), Ok(vec!["a".to_owned(), "bb".to_owned()]), "two lines");
    assert_eq!(take_lines(&mut rest, 2, FREE), Ok(vec!["ccc".to_owned()]), "the third comes next");
    assert_eq!(rest, b"d", "the unfinished line stays");

    let mut rest = b"aa\nbb\ncc\n".to_vec();
    assert_eq!(take_lines(&mut rest, FREE, 5), Ok(vec!["aa".to_owned(), "bb".to_owned()]), "four bytes of five");
    assert_eq!(rest, b"cc\n", "the line that did not fit stays");
}

#[test]
fn a_line_longer_than_a_text_is_an_error_and_stays() {
    let mut rest = b"abcdef\nx\n".to_vec();
    assert_eq!(take_lines(&mut rest, FREE, 5), Err(BytesError::LineTooLong { max: 5 }), "it is told");
    assert_eq!(rest, b"abcdef\nx\n", "nothing is lost");
}

#[test]
fn any_split_of_a_text_gives_the_same_lines() {
    let mut numbers = Numbers(0x5EED);
    for round in 0..500 {
        let data = numbers.data();
        let mut whole = data.clone();
        let expected = lines(&mut whole);

        let (mut rest, mut found, mut left) = (Vec::new(), Vec::new(), data.as_slice());
        while !left.is_empty() {
            let (chunk, after) = left.split_at(1 + numbers.below(left.len()));
            rest.extend_from_slice(chunk);
            found.append(&mut lines(&mut rest));
            left = after;
        }
        assert_eq!(found, expected, "round {round}: the lines of {data:?}");
        assert_eq!(rest, whole, "round {round}: the rest of {data:?}");
    }
}

#[test]
fn bytes_are_cut_off_only_when_all_are_there() {
    let mut rest = b"abcde".to_vec();
    assert_eq!(take(&mut rest, 2), Ok(Some(b"ab".to_vec())), "the front");
    assert_eq!(take(&mut rest, 4), Ok(None), "three are left");
    assert_eq!(take(&mut rest, i64::MAX), Ok(None), "far too many");
    assert_eq!(rest, b"cde", "nothing was cut");
    assert_eq!(take(&mut rest, 0), Ok(Some(Vec::new())), "none are always there");
    assert_eq!(take(&mut rest, -1), Err(BytesError::Negative(-1)), "no length");
    assert_eq!(take(&mut rest, 3), Ok(Some(b"cde".to_vec())), "all that is left");
    assert!(rest.is_empty(), "the buffer is empty");
}

#[test]
fn a_cut_up_to_a_byte_takes_that_byte_too() {
    let mut rest = vec![1, 2, 0, 3];
    assert_eq!(take_until(&mut rest, 0), Some(vec![1, 2, 0]), "with the zero");
    assert_eq!(take_until(&mut rest, 0), None, "there is no other");
    assert_eq!(rest, [3], "the rest stays");
}

#[test]
fn find_gives_the_first_place_from_a_start() {
    assert_eq!(find(b"abcabc", b"ca", 0), Ok(Some(2)), "two bytes");
    assert_eq!(find(b"abcabc", b"a", 1), Ok(Some(3)), "after the start");
    assert_eq!(find(b"abc", b"x", 0), Ok(None), "not there");
    assert_eq!(find(b"abc", b"abcd", 0), Ok(None), "longer than the data");
    assert_eq!(find(b"abc", b"a", 9), Ok(None), "a start after the end");
    assert_eq!(find(b"abc", b"", 3), Ok(Some(3)), "nothing is at the start");
    assert_eq!(find(b"abc", b"a", -1), Err(BytesError::Outside { at: -1, len: 1, of: 3 }), "no place");
}

#[test]
fn find_gives_the_place_that_a_look_at_each_place_gives() {
    // every run of `length` bytes that are 0 or 1: they repeat themselves in all ways
    let runs =
        |length: u32| (0..1_u32 << length).map(move |bits| (0..length).map(|bit| u8::from(bits >> bit & 1 == 1)).collect::<Vec<_>>());
    for wanted in (1..=5).flat_map(runs) {
        for data in runs(9) {
            let place = data.windows(wanted.len()).position(|window| window == wanted);
            assert_eq!(find(&data, &wanted, 0), Ok(place), "{wanted:?} in {data:?}");
        }
    }
}

#[test]
fn a_number_outside_the_data_says_its_place_and_the_length() {
    assert_eq!(array::<2>(&[1, 2, 3], 1), Ok([2, 3]), "the last two");
    let error = array::<2>(&[1, 2, 3], 2).expect_err("one byte is missing");
    assert_eq!(error.to_string(), "2 bytes at 2 are outside the data, which has 3 bytes", "the message");
    array::<1>(&[1], -1).expect_err("before the data");
    array::<4>(&[1], i64::MAX).expect_err("far after it");
}

#[test]
fn a_field_of_bits_goes_on_in_the_next_bytes() {
    let data = [0b1010_0110, 0b0000_0011, 0xFF];
    assert_eq!(field(&data, 0, 1, 2), Ok(0b11), "inside a byte");
    assert_eq!(field(&data, 0, 6, 4), Ok(0b1110), "over two bytes, the later one higher");
    assert_eq!(field(&data, 0, 8, 8), Ok(3), "from the next byte");
    assert_eq!(field(&data, 1, 0, 16), Ok(0xFF03), "a little-endian number");
    assert_eq!(field(&[0xFF; 9], 0, 7, 63), Ok(i64::MAX), "the widest, over nine bytes");
}

#[test]
fn a_field_outside_the_data_or_too_wide_is_an_error() {
    let outside = BytesError::BitsOutside { at: 0, from: 1, width: 8, of: 1 };
    assert_eq!(field(&[0], 0, 1, 8), Err(outside), "one bit is missing");
    for width in [i64::MIN, -1, 0, 64, i64::MAX] {
        assert_eq!(field(&[0; 16], 0, 0, width), Err(BytesError::FieldWidth(width)), "no width: {width}");
    }
    field(&[0], i64::MAX, i64::MAX, 1).expect_err("far outside");
    field(&[0], 0, -1, 1).expect_err("before the data");
}

#[test]
fn xor_is_the_checksum_of_a_gps_sentence() {
    assert_eq!(xor(b"GPGLL,4916.45,N,12311.12,W,225444,A"), 0x31, "the published sentence");
}

#[test]
fn the_sum_of_bytes_keeps_its_low_byte() {
    assert_eq!(sum8(CHECK), 0xDD, "477 without its high byte");
    assert_eq!(sum8(&[]), 0, "nothing");
}

#[test]
fn the_named_crcs_give_their_published_check_values() {
    assert_eq!(crc8(CHECK), 0xF4, "CRC-8/SMBUS");
    assert_eq!(crc16_modbus(CHECK), 0x4B37, "CRC-16/MODBUS");
    assert_eq!(crc16_ccitt(CHECK), 0x29B1, "CRC-16/IBM-3740");
    assert_eq!(crc32(CHECK), 0xCBF4_3926, "CRC-32/ISO-HDLC");
}

#[test]
fn any_other_crc_gives_its_published_check_value() {
    let ones = i64::from(u32::MAX);
    let known = [
        ("CRC-3/GSM", Crc::new(3, 0x3, 0, false, 0x7), 0x4),
        ("CRC-5/USB", Crc::new(5, 0x05, 0x1F, true, 0x1F), 0x19),
        ("CRC-7/MMC", Crc::new(7, 0x09, 0, false, 0), 0x75),
        ("CRC-8/MAXIM-DOW", Crc::new(8, 0x31, 0, true, 0), 0xA1),
        ("CRC-15/CAN", Crc::new(15, 0x4599, 0, false, 0), 0x059E),
        ("CRC-16/KERMIT", Crc::new(16, 0x1021, 0, true, 0), 0x2189),
        ("CRC-16/XMODEM", Crc::new(16, 0x1021, 0, false, 0), 0x31C3),
        ("CRC-24/OPENPGP", Crc::new(24, 0x86_4CFB, 0xB7_04CE, false, 0), 0x21_CF02),
        ("CRC-32/ISCSI", Crc::new(32, 0x1EDC_6F41, ones, true, ones), 0xE306_9283),
    ];
    for (name, crc, check) in known {
        assert_eq!(crc.expect("its values fit").checksum(CHECK), check, "{name}");
    }
}

#[test]
fn a_crc_whose_values_do_not_fit_is_refused() {
    for width in [i64::MIN, -1, 0, 33, i64::MAX] {
        assert_eq!(Crc::new(width, 0, 0, false, 0), Err(BytesError::CrcWidth(width)), "no width: {width}");
    }
    assert_eq!(Crc::new(8, 0x100, 0, false, 0), Err(BytesError::CrcValue { name: "poly", width: 8 }), "9 bits");
    assert_eq!(Crc::new(8, 7, -1, false, 0), Err(BytesError::CrcValue { name: "init", width: 8 }), "a sign");
    let above = 1_i64 << 32;
    assert_eq!(
        Crc::new(32, 7, 0, false, above),
        Err(BytesError::CrcValue { name: "xor_out", width: 32 }),
        "33 bits"
    );
}

#[test]
fn a_cobs_frame_gives_its_data() {
    assert_eq!(cobs_decode(&[3, 0x11, 0x22, 2, 0x33, 0]), Some(vec![0x11, 0x22, 0, 0x33]), "with its end");
    assert_eq!(cobs_decode(&[1, 1]), Some(vec![0]), "a zero, without its end");
    assert_eq!(cobs_decode(&[1, 0]), Some(Vec::new()), "no data");
    let full: Vec<u8> = (1..=254).collect();
    let frame: Vec<u8> = [&[0xFF], full.as_slice(), &[2, 9]].concat();
    assert_eq!(cobs_decode(&frame), Some([full.as_slice(), &[9]].concat()), "a full block stands for no zero");
}

#[test]
fn a_broken_cobs_frame_gives_nothing() {
    assert_eq!(cobs_decode(&[]), None, "nothing");
    assert_eq!(cobs_decode(&[0]), None, "only an end");
    assert_eq!(cobs_decode(&[5, 1, 2]), None, "a block that goes past the end");
    assert_eq!(cobs_decode(&[3, 1, 0, 2, 5]), None, "a zero inside");
}

#[test]
fn a_slip_frame_gives_its_data() {
    let frame = [SLIP_END, 1, SLIP_ESC, SLIP_ESC_END, SLIP_ESC, SLIP_ESC_ESC, 2, SLIP_END];
    assert_eq!(slip_decode(&frame), Some(vec![1, SLIP_END, SLIP_ESC, 2]), "its escapes are resolved");
    assert_eq!(slip_decode(&[1, 2]), Some(vec![1, 2]), "without its ends");
    assert_eq!(slip_decode(&[SLIP_END, SLIP_END]), Some(Vec::new()), "no data");
}

#[test]
fn a_broken_slip_frame_gives_nothing() {
    assert_eq!(slip_decode(&[1, SLIP_ESC, 7]), None, "an escape of nothing known");
    assert_eq!(slip_decode(&[1, SLIP_ESC]), None, "an escape cut off");
    assert_eq!(slip_decode(&[1, SLIP_END, 2]), None, "two frames");
}

#[test]
fn hex_goes_both_ways() {
    assert_eq!(hex(&[0x00, 0x0A, 0xFF]), "000aff", "two digits each");
    assert_eq!(from_hex("00 0A\nff"), Ok(vec![0x00, 0x0A, 0xFF]), "capitals and spaces");
    assert_eq!(from_hex(""), Ok(Vec::new()), "nothing");
    let every: Vec<u8> = (0..=u8::MAX).collect();
    assert_eq!(from_hex(&hex(&every)), Ok(every), "every byte");
}

#[test]
fn a_text_that_is_no_hex_says_where() {
    assert_eq!(from_hex("0x12"), Err(BytesError::NotHex { found: 'x', at: 1 }), "a prefix");
    assert_eq!(from_hex("ab\u{e9}"), Err(BytesError::NotHex { found: '\u{e9}', at: 2 }), "a letter");
    assert_eq!(from_hex("abc"), Err(BytesError::HalfAByte), "three digits");
}

#[test]
fn bad_bytes_of_a_text_are_shown() {
    assert_eq!(text("25 \u{b0}C".as_bytes()), "25 \u{b0}C", "good text stays");
    assert_eq!(text(&[b'a', 0xFF, 0xC3, b'b']), "a\\xff\\xc3b", "each bad byte");
    let mut rest = vec![0xFE, b'\n'];
    assert_eq!(lines(&mut rest), ["\\xfe"], "a line shows them too");
}

#[test]
fn no_function_panics_for_any_bytes_and_numbers() {
    let mut numbers = Numbers(0xB17E5);
    for _ in 0..20_000 {
        let (data, wanted) = (numbers.data(), numbers.data());
        let (a, b, c) = (numbers.integer(), numbers.integer(), numbers.integer());
        let limit = numbers.below(6);
        returns((take_lines(&mut data.clone(), limit, limit), take(&mut data.clone(), a)));
        returns((find(&data, &wanted, a), field(&data, a, b, c)));
        returns((array::<1>(&data, a), array::<8>(&data, b)));
        returns((cobs_decode(&data), slip_decode(&data), from_hex(&text(&data))));
        returns((xor(&data), sum8(&data), crc8(&data), crc16_modbus(&data), crc16_ccitt(&data), crc32(&data)));
        returns(Crc::new(a, b, c, a > b, 0).map(|crc| crc.checksum(&data)));
        returns(byte(b).map(|last| take_until(&mut data.clone(), last)));
    }
}

/// Takes an answer that no test here looks at: the function that gave it did not panic.
fn returns(answer: impl fmt::Debug) {
    assert!(!format!("{answer:?}").is_empty(), "it answers");
}
