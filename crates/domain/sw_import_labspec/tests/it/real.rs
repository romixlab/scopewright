//! Files that LabSpec wrote, beside the same spectra it exported as text. They are not part of the repository.

use std::path::{Path, PathBuf};

use eventfull_dataset::TableSource;
use sw_import_labspec::{CodePage, read};

/// Names the folder with the files.
const FOLDER: &str = "SW_LABSPEC_FILES";

/// The `.ngs` files of `folder` that have a `.txt` beside them.
fn pairs(folder: &Path) -> Vec<(PathBuf, PathBuf)> {
    let files = std::fs::read_dir(folder).expect("the folder of real files");
    let spectra = files.map(|f| f.expect("a real file").path()).filter(|p| p.extension().is_some_and(|e| e == "ngs"));
    spectra
        .map(|p| (p.with_extension("txt"), p))
        .filter(|(text, _)| text.exists())
        .map(|(text, p)| (p, text))
        .collect()
}

/// The two columns of an export.
fn exported(text: &str) -> (Vec<f32>, Vec<f32>) {
    let number = |cell: Option<&str>| cell.and_then(|c| c.parse::<f32>().ok()).expect("a number");
    let row = |line: &str| {
        let mut cells = line.split_whitespace();
        (number(cells.next()), number(cells.next()))
    };
    text.lines().filter(|line| !line.trim().is_empty()).map(row).unzip()
}

#[test]
fn real_files_equal_their_export() {
    let Some(folder) = std::env::var_os(FOLDER) else {
        println!("skipped: {FOLDER} missing");
        return;
    };
    let pairs = pairs(Path::new(&folder));
    assert!(!pairs.is_empty(), "no .ngs file with a .txt beside it in {FOLDER}");
    for (at, (file, text)) in pairs.iter().enumerate() {
        let bytes = std::fs::read(file).expect("a real file");
        let spectrum = read(&bytes, CodePage::default()).unwrap_or_else(|e| panic!("file {at}: {e}"));
        let (x, y) = exported(&std::fs::read_to_string(text).expect("an export"));
        assert_eq!(spectrum.y.values.len(), y.len(), "file {at}: points");
        assert!(spectrum.x.values == x, "file {at}: another place of a point");
        assert!(spectrum.y.values == y, "file {at}: another intensity");
        assert!(spectrum.settings.laser.is_some(), "file {at}: no laser");
        assert!(spectrum.settings.exposure.is_some(), "file {at}: no exposure");
        assert!(spectrum.history.iter().all(|step| step.at.is_some()), "file {at}: a step without a time");
        let table = spectrum.table().unwrap_or_else(|e| panic!("file {at}: {e}"));
        assert_eq!(table.row_count().get(), y.len() as u64, "file {at}: rows");
        println!(
            "file {at}: {} points equal, {} fields, {} steps, {} unknown blocks, {} bytes that depend on the code page",
            y.len(),
            spectrum.fields().len(),
            spectrum.history.len(),
            spectrum.blocks.len(),
            spectrum.undecided.get()
        );
    }
}
