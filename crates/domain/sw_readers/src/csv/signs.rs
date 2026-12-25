//! Whether a file is a text that reads as a table.

use super::error::sentence;
use eventfull_reader_module::api::{FileHeadOwned, Sure};
use sw_import_csv::{CsvError, Guessed, Sample, guess};

/// What files begin with that are no text, and what they are. Some of them would pass for one.
const BINARY: [(&[u8], &str); 18] = [
    (b"\x89PNG", "a PNG picture"),
    (b"\xFF\xD8\xFF", "a JPEG picture"),
    (b"GIF8", "a GIF picture"),
    (b"II*\0", "a TIFF picture"),
    (b"MM\0*", "a TIFF picture"),
    (b"%PDF-", "a PDF document"),
    (b"%!PS", "a PostScript document"),
    (
        b"PK\x03\x04",
        "a ZIP archive, as spreadsheets of the kind .xlsx and .ods are: save the sheet as CSV",
    ),
    (b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1", "a document of an older office program: save the sheet as CSV"),
    (b"\x1F\x8B", "packed with gzip: unpack it first"),
    (b"\xFD7zXZ\0", "packed with xz: unpack it first"),
    (b"\x28\xB5\x2F\xFD", "packed with Zstandard: unpack it first"),
    (b"7z\xBC\xAF\x27\x1C", "a 7z archive: unpack it first"),
    (b"fLaC", "a FLAC sound"),
    (b"\x7FELF", "a program"),
    (b"SQLite format 3\0", "a SQLite database"),
    (b"\x89HDF\r\n\x1A\n", "an HDF5 file"),
    (b"MATLAB 5.0 MAT-file", "a MATLAB file"),
];

/// How sure the reader is of `file`, and why. It is never sure: any text reads as a table of some kind.
pub(super) fn recognise(file: &FileHeadOwned) -> (Sure, String) {
    if let Some((_, what)) = BINARY.iter().find(|(sign, _)| file.head.starts_with(sign)) {
        return (Sure::No, format!("The file is {what}."));
    }
    let whole = file.head.len() as u64 == file.file.size;
    match guess(Sample { bytes: &file.head, whole }.first_lines()) {
        Ok(guessed) => (Sure::Perhaps, seems(&guessed)),
        Err(error @ (CsvError::NotText { .. } | CsvError::Empty)) => (Sure::No, sentence(&error.to_string())),
        // other settings may read it
        Err(error) => (Sure::Perhaps, format!("The file is a text, but not a plain table: {error}.")),
    }
}

/// What the text looks like: `The file is a text that reads as a table of 3 columns: 3 cells in each of 4 lines.`
fn seems(guessed: &Guessed) -> String {
    let columns = match guessed.choices.columns.len() {
        1 => "1 column".to_owned(),
        many => format!("{many} columns"),
    };
    format!("The file is a text that reads as a table of {columns}: {}.", guessed.why.separator.text)
}
