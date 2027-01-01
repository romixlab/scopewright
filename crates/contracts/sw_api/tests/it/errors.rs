//! The texts of the contracts' errors: a caller reads the whole of each.

use std::path::Path;

/// The names of the variants in `source` whose message would lose text. `display` takes a message from the first line of a
/// variant's doc alone, so one that goes on to a second line needs a `#[display("...")]` with all of it.
fn cut_short(source: &str) -> Vec<String> {
    let (mut cut, mut is_shown) = (Vec::new(), false);
    // of the item or the variant that comes next
    let (mut doc_lines, mut has_text) = (0, false);
    for line in source.lines() {
        let text = line.trim_start();
        let is_outer = text.len() == line.len();
        if text.starts_with("///") {
            doc_lines += 1;
        } else if text.starts_with("#[display(") {
            has_text = true;
        } else if is_outer && text.starts_with("#[derive_shrink_wrap") {
            is_shown = false;
        }
        is_shown |= text == "display" || text == "display," || (is_outer && text.contains(", display)"));
        if text.starts_with(|first: char| first.is_ascii_uppercase()) {
            if is_shown && line.len() - text.len() == 4 && doc_lines > 1 && !has_text {
                cut.push(text.trim_end_matches([',', '{', ' ']).to_owned());
            }
            (doc_lines, has_text) = (0, false);
        } else if !text.starts_with("///") && !text.starts_with('#') {
            (doc_lines, has_text) = (0, false);
        }
        is_shown &= line != "}";
    }
    cut
}

/// Adds what [cut_short] finds in the Rust files under `folder` to `cut`, with their files.
fn look(folder: &Path, cut: &mut Vec<String>) {
    for entry in std::fs::read_dir(folder).expect("a folder of the repository") {
        let path = entry.expect("readable").path();
        if path.is_dir() {
            look(&path, cut);
        } else if path.extension().is_some_and(|end| end == "rs") {
            let source = std::fs::read_to_string(&path).expect("a source file");
            cut.extend(cut_short(&source).into_iter().map(|name| format!("{}: {name}", path.display())));
        }
    }
}

#[test]
fn no_error_of_a_contract_loses_the_end_of_its_text() {
    let mut cut = Vec::new();
    look(&Path::new(env!("CARGO_MANIFEST_DIR")).join(".."), &mut cut);
    assert!(cut.is_empty(), "give each a #[display(\"...\")] with the whole text: {cut:#?}");
}

#[test]
fn a_message_on_two_lines_is_found() {
    let made = |text: &str| {
        format!(
            "#[derive_shrink_wrap(\n    owned,\n    display\n)]\npub enum Why {{\n    /// It goes on\n    /// here.\n{text}    Long,\n    /// Short.\n    Short,\n}}\n"
        )
    };
    assert_eq!(cut_short(&made("")), ["Long"]);
    assert!(cut_short(&made("    #[display(\"It goes on here.\")]\n")).is_empty());
}
