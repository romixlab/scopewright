//! The shelf of saved layouts on a scratch folder, and the text form of a layout.

mod text;

use sw_layouts::{Layout, LayoutName, LayoutsError, Shelf, Source, Widget};

fn name(name: &str) -> LayoutName {
    LayoutName::new(name).expect("a layout name")
}

fn terminal() -> Layout {
    let source = Source::Device { role: "pw0".to_owned(), path: "uart[0]".to_owned() };
    let widget = Widget { kind: "terminal".to_owned(), source: Some(source), instance: 0 };
    Layout {
        widgets: vec![widget],
        roles: Vec::new(),
        shell: serde_json::json!({"tiles": "one"}),
    }
}

fn shelf() -> (tempfile::TempDir, Shelf) {
    let root = tempfile::tempdir().expect("a scratch folder");
    let shelf = Shelf::new(root.path().join("layouts"));
    (root, shelf)
}

#[test]
fn a_saved_layout_lists_and_loads() {
    let (_root, shelf) = shelf();
    assert!(shelf.names().expect("an empty shelf").is_empty(), "no folder yet: no layouts");
    shelf.add(&name("UART debug"), &terminal()).expect("a new name");
    std::fs::write(shelf.folder().join("notes.txt"), "not a layout").expect("a stray file");
    assert_eq!(shelf.names().expect("readable"), vec![name("UART debug")], "only layout files list");
    assert_eq!(shelf.read(&name("UART debug")).expect("saved"), terminal());
}

#[test]
fn a_new_name_never_replaces_a_layout() {
    let (_root, shelf) = shelf();
    shelf.add(&name("a"), &terminal()).expect("a new name");
    assert!(matches!(shelf.add(&name("a"), &Layout::default()), Err(LayoutsError::Exists)));
    assert_eq!(shelf.read(&name("a")).expect("saved"), terminal(), "the first stays");
    shelf.replace(&name("a"), &Layout::default()).expect("replace takes an existing name");
    assert_eq!(shelf.read(&name("a")).expect("saved"), Layout::default());
    assert!(matches!(shelf.replace(&name("b"), &Layout::default()), Err(LayoutsError::Unknown)));
}

#[test]
fn rename_and_delete_keep_to_existing_names() {
    let (_root, shelf) = shelf();
    shelf.add(&name("a"), &terminal()).expect("a new name");
    shelf.add(&name("b"), &Layout::default()).expect("a new name");
    assert!(matches!(shelf.rename(&name("a"), &name("b")), Err(LayoutsError::Exists)));
    shelf.rename(&name("a"), &name("c")).expect("a free name");
    assert_eq!(shelf.names().expect("readable"), vec![name("b"), name("c")]);
    shelf.delete(&name("c")).expect("saved");
    assert!(matches!(shelf.delete(&name("c")), Err(LayoutsError::Unknown)));
    assert!(matches!(shelf.read(&name("c")), Err(LayoutsError::Unknown)));
}

#[test]
fn an_exported_file_imports_under_its_file_name() {
    let (root, shelf) = shelf();
    shelf.add(&name("a"), &terminal()).expect("a new name");
    let file = root.path().join("For Anna.json");
    shelf.export(&name("a"), &file).expect("a new file");
    assert!(matches!(shelf.export(&name("a"), &file), Err(LayoutsError::Exists)), "never over a file");
    assert_eq!(shelf.import(&file).expect("a layout file"), name("For Anna"));
    assert_eq!(shelf.read(&name("For Anna")).expect("imported"), terminal());

    let stray = root.path().join("stray.json");
    std::fs::write(&stray, "{}").expect("a stray file");
    assert!(matches!(shelf.import(&stray), Err(LayoutsError::Format(_))), "no layout, no import");
}
