//! Charts from their descriptions: what is told, the formats, the files.

use serde_json::{Map, Value, json};
use std::path::Path;
use sw_charts::{Figure, FileError, Files, Format, NoFiles, ReadError, description, kinds, read_text};

/// A line through points of the file `iv.csv`.
const OF_A_FILE: &str = r#"{"chart":1,"kind":"fit","title":"A resistor","data":{"csv":"iv.csv"},"input":{"x":"I","y":"U"}}"#;

/// Every kind is described with an example that draws, and what is read of it is told.
#[test]
fn the_example_of_every_description_draws() {
    for kind in kinds() {
        let told = description(kind.name).expect("it has that name");
        assert_eq!(told["kind"]["name"], kind.name);
        assert!(told["document"].is_array(), "the fields that every description has: {told}");
        assert!(told.get("kinds").is_none(), "only the one asked for");
        let figure = Figure::read(&told["kind"]["example"].to_string(), &NoFiles).expect(kind.name);
        assert!(figure.draw(Format::Svg).expect(kind.name).bytes.starts_with(b"<svg"));
        assert!(!figure.text().is_empty(), "{} reads nothing", kind.name);
    }
    assert_eq!(description("pie"), None);
}

#[test]
fn each_format_is_what_its_extension_says() {
    let figure = Figure::read(kinds()[0].example, &NoFiles).expect("an example");
    for (path, starts) in [
        ("a", b"<svg".as_slice()),
        ("a.SVG", b"<svg"),
        ("a.pdf", b"%PDF-"),
        ("b.c/a.png", b"\x89PNG"),
    ] {
        let format = Format::of(Path::new(path)).expect(path);
        assert!(figure.draw(format).expect(path).bytes.starts_with(starts), "{path}");
    }
    assert_eq!(Format::of(Path::new("a.jpg")), None);
}

/// A long answer loses rows of its lists, never its values, and says how many.
#[test]
fn an_answer_is_cut_to_its_length_and_says_so() {
    let example = kinds()
        .iter()
        .find(|kind| kind.name == "chromatogram")
        .expect("a kind with a list of peaks")
        .example;
    let figure = Figure::read(example, &NoFiles).expect("an example");
    let first = Map::from_iter([("path".to_owned(), json!("/a.svg"))]);
    let whole: Value = serde_json::from_str(&figure.json(&first, usize::MAX).expect("it fits")).expect("JSON");
    assert_eq!(whole["path"], "/a.svg");
    let rows = |told: &Value| told["read"]["tables"][0]["rows"].as_array().expect("its rows").len();
    let length_max = whole.to_string().len() - 1;
    let cut = figure.json(&first, length_max).expect("less fits");
    assert!(cut.len() <= length_max);
    let cut: Value = serde_json::from_str(&cut).expect("JSON");
    assert_eq!(cut["read"]["facts"], whole["read"]["facts"]);
    let left_out = cut["read"]["tables"][0]["left_out"].as_u64().expect("it is said");
    assert_eq!(usize::try_from(left_out).expect("a few") + rows(&cut), rows(&whole));
    assert_eq!(figure.json(&first, 10), None);
}

#[test]
fn a_file_is_read_where_the_caller_says() {
    let folder = tempfile::tempdir().expect("a folder");
    std::fs::write(folder.path().join("iv.csv"), "I (mA),U (V)\n1,0.5\n2,1.1\n3,1.4\n4,2.0\n").expect("written");
    let files = Files(|name: &str| Ok(folder.path().join(name)));
    let figure = Figure::read(OF_A_FILE, &files).expect("a chart");
    assert!(figure.text().contains("b: 480 V/A"), "{}", figure.text());
    let refused = Files(|_: &str| Err(FileError("not here".to_owned())));
    let error = Figure::read(OF_A_FILE, &refused).expect_err("no file").to_string();
    assert!(error.contains("not here"), "{error}");
}

#[test]
fn only_a_text_of_its_length_is_read() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("a.csv");
    std::fs::write(&file, "1234").expect("written");
    assert_eq!(read_text(&file, 4).expect("it fits"), "1234");
    assert!(matches!(read_text(&file, 3), Err(ReadError::TooLong { length_max: 3 })));
    assert!(matches!(read_text(folder.path(), 9), Err(ReadError::NoFile)));
    assert!(matches!(read_text(&folder.path().join("b"), 9), Err(ReadError::Disk(_))));
    std::fs::write(&file, [0xff, 0xfe]).expect("written");
    assert!(matches!(read_text(&file, 9), Err(ReadError::NoText(_))));
}
