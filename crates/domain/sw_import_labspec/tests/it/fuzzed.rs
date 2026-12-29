//! Any bytes as a file, for the fuzz target `labspec`, the replay of its corpus and the other tests.

use eventfull_dataset::TableSource;
use sw_import_labspec::{CodePage, Spectrum, read};

/// Reads a file in both code pages.
///
/// # Panics
///
/// When the code page changes more than texts, or a spectrum holds more than its file can say: what the fuzzer looks
/// for.
pub fn check(file: &[u8]) -> Option<Spectrum> {
    let western = read(file, CodePage::Windows1252);
    let cyrillic = read(file, CodePage::Windows1251);
    assert_eq!(western.is_ok(), cyrillic.is_ok(), "the code page decides whether a file is read");
    let (western, cyrillic) = (western.ok()?, cyrillic.ok()?);
    assert_eq!(western.undecided, cyrillic.undecided, "the code page changes how many bytes depend on it");
    assert_eq!(western.letters, cyrillic.letters, "the code page changes the words that tell it");
    if western.undecided.get() == 0 {
        // NaN is not itself, so the text of both is compared
        assert_eq!(
            format!("{western:?}"),
            format!("{cyrillic:?}"),
            "the code page changes a text that does not depend on it"
        );
    }
    assert_eq!(western.x.values.len(), western.y.values.len(), "a point without a place");
    assert!(western.x.values.iter().all(|v| v.is_finite()), "a place that is no number");
    let kept: usize = western.blocks.iter().map(|b| b.bytes.len()).sum();
    assert!(kept + western.y.values.len() * 4 < file.len(), "more bytes than the file has");
    for table in &western.tables {
        assert!(table.columns.iter().all(|c| c.cells.len() <= table.rows.len()), "a cell without a row");
    }
    assert!(western.fields().len() < file.len(), "more fields than the file has bytes");
    // names may be ones no table has: refused, never a panic
    if let Ok(table) = western.table() {
        assert_eq!(table.row_count().get(), western.y.values.len() as u64, "a row that is no point");
    }
    Some(western)
}
