//! Files in other encodings than UTF-8, and files that are damaged.

use crate::fuzzed::read;
use sw_import_csv::{CsvError, Encoding, Sample, Sureness, guess, preview};

const TEXT: &str = "Größe;Name\r\n1,5;\"µ; 😀\"\r\n2,5;ok\r\n";

fn utf_16(text: &str, bytes: fn(u16) -> [u8; 2]) -> Vec<u8> {
    text.encode_utf16().flat_map(bytes).collect()
}

fn whole(bytes: &[u8]) -> Sample<'_> {
    Sample { bytes, whole: true }
}

#[test]
fn one_text_reads_the_same_in_every_unicode_encoding() {
    let marked = format!("\u{feff}{TEXT}");
    let files = [
        (Encoding::Utf8, TEXT.as_bytes().to_vec(), "the bytes are UTF-8 text"),
        (Encoding::Utf8, marked.as_bytes().to_vec(), "the file begins with the mark of UTF-8"),
        (Encoding::Utf16Le, utf_16(&marked, u16::to_le_bytes), "the file begins with the mark of UTF-16 LE"),
        (Encoding::Utf16Be, utf_16(&marked, u16::to_be_bytes), "the file begins with the mark of UTF-16 BE"),
        (
            Encoding::Utf16Le,
            utf_16(TEXT, u16::to_le_bytes),
            "31 of 33 characters have a zero byte where UTF-16 LE has one",
        ),
        (
            Encoding::Utf16Be,
            utf_16(TEXT, u16::to_be_bytes),
            "31 of 33 characters have a zero byte where UTF-16 BE has one",
        ),
    ];
    for (encoding, bytes, why) in files {
        let guessed = guess(whole(&bytes)).expect("a table");
        assert_eq!((guessed.choices.dialect.encoding, guessed.why.encoding.text.as_str()), (encoding, why));
        assert_eq!(guessed.choices.columns[0].name, "Größe");
        let table = read([bytes.as_slice()], &guessed.choices);
        assert_eq!(table.columns, [["1.5", "2.5"], ["µ; 😀", "ok"]]);
        assert_eq!(table.end.as_ref().map(|r| r.not_text.value), Ok(0));
        // a cut anywhere, also inside of a character, a pair or a mark
        for cut in 0..=bytes.len() {
            let (a, b) = bytes.split_at(cut);
            assert_eq!(read([a, b], &guessed.choices), table, "{encoding} cut at {cut}");
        }
    }
}

#[test]
fn windows_1252_is_guessed_where_the_bytes_are_no_utf_8() {
    let bytes = b"Temp (\xb0C),Preis\n20.5,5 \x80\n21.5,\x81\n";
    let guessed = guess(whole(bytes)).expect("a table");
    assert_eq!(guessed.choices.dialect.encoding, Encoding::Windows1252);
    let why = &guessed.why.encoding;
    assert_eq!(why.text, "3 bytes are no UTF-8, as in files of older programs; 1 byte is no character of it");
    assert_eq!((why.sure, why.other.is_some()), (Sureness::Likely, true));
    assert_eq!(guessed.choices.columns[0].unit, "°C");
    let table = read([bytes.as_slice()], &guessed.choices);
    assert_eq!(table.columns[1], ["5 €", "\u{fffd}"]);
    let report = table.end.expect("read");
    assert_eq!((report.not_text.value, report.first_not_text.map(|l| l.get())), (1, Some(3)));
}

#[test]
fn bytes_that_are_no_text_are_counted_and_do_not_end_the_import() {
    // a stray byte, a character cut off by the next, and one cut off by the end
    let bytes = b"\xc2\xb5,\xc3\xa4\xc3\xb6\xc3\xbc\xc3\x9f\n1,a\xffb\n2,\xe2\x82c\n3,\xf0\x9f\x98";
    let guessed = guess(whole(bytes)).expect("a table");
    assert_eq!(guessed.choices.dialect.encoding, Encoding::Utf8);
    let table = read([bytes.as_slice()], &guessed.choices);
    assert_eq!(table.columns[1], ["a\u{fffd}b", "\u{fffd}c", "\u{fffd}"]);
    let report = table.end.clone().expect("read");
    assert_eq!((report.not_text.value, report.first_not_text.map(|l| l.get())), (6, Some(2)));
    assert_eq!(preview(whole(bytes), &guessed.choices).expect("a preview").not_text.value, 6);
    for cut in 0..=bytes.len() {
        let (a, b) = bytes.split_at(cut);
        assert_eq!(read([a, b], &guessed.choices), table, "cut at {cut}");
    }
}

#[test]
fn half_a_pair_of_utf_16_and_an_odd_byte_are_counted() {
    let units = [0xFEFF, u16::from(b'a'), 0x0A, 0xD83D, u16::from(b'x'), 0x0A, 0xDE00, 0x0A, 0xD83D];
    let mut bytes: Vec<u8> = units.iter().flat_map(|unit| unit.to_le_bytes()).collect();
    bytes.push(0x41);
    let mut choices = guess(whole("a\nb\n".as_bytes())).expect("a table").choices;
    choices.dialect.encoding = Encoding::Utf16Le;
    let table = read([bytes.as_slice()], &choices);
    assert_eq!(table.columns, [["a", "\u{fffd}x", "\u{fffd}", "\u{fffd}"]]);
    assert_eq!(table.end.as_ref().map(|r| r.not_text.value), Ok(7));
    for cut in 0..=bytes.len() {
        let (a, b) = bytes.split_at(cut);
        assert_eq!(read([a, b], &choices), table, "cut at {cut}");
    }
}

#[test]
fn a_file_that_is_no_text_is_refused() {
    let picture = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x04\0\0\0\x03\0\x08\x06\0\0\0";
    let refused = guess(whole(picture)).expect_err("no text");
    assert!(matches!(refused, CsvError::NotText { .. }), "{refused:?}");
}
