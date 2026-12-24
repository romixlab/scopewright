//! How each source's next recording is laid out, held and kept in its file (TL-296).

use std::path::Path;
use sw_api::sw_session_api::{TakeLayoutOwned, TakeOnto, TakeSpread};
use sw_devices::{TAKE_LAYOUTS_MAX, TakeLayouts, TakeLayoutsError};
use wire_weaver::shrink_wrap::MaxLen;
use ww_si::exact_units::Index;

/// Every choice other than the default.
fn changed() -> TakeLayoutOwned {
    TakeLayoutOwned {
        spread: TakeSpread::Apart,
        onto: TakeOnto::New,
        off: MaxLen::new(vec![Index::new(0), Index::new(3)]).expect("two channels"),
    }
}

/// The layouts kept in `file`, as after a start of the app.
fn started(file: &Path) -> TakeLayouts {
    let layouts = TakeLayouts::default();
    layouts.keep_in(file.to_owned()).expect("the file reads");
    layouts
}

#[test]
fn a_layout_is_kept_over_a_restart_by_the_devices_key() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = root.path().join("library").join("sources.json");
    let first = started(&file);
    assert_eq!(first.of("card-a"), TakeLayoutOwned::default(), "none set");

    first.set("card-a", changed()).expect("kept");

    let again = started(&file);
    assert_eq!(again.of("card-a"), changed());
    assert_eq!(again.of("card-b"), TakeLayoutOwned::default(), "another device's is its own");
}

#[test]
fn two_processes_keep_each_others_layouts() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = root.path().join("sources.json");
    let (one, other) = (started(&file), started(&file));

    one.set("card-a", changed()).expect("kept");
    other.set("card-b", changed()).expect("kept");

    let again = started(&file);
    assert_eq!([again.of("card-a"), again.of("card-b")], [changed(), changed()]);
}

#[test]
fn a_file_that_does_not_read_is_told_and_left_as_it_is() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = root.path().join("sources.json");
    let later = r#"{"format":"scopewright-sources","version":2,"sources":{}}"#;
    for text in ["not json", "{}", later] {
        std::fs::write(&file, text).expect("written");
        let layouts = TakeLayouts::default();

        let read = layouts.keep_in(file.clone());
        let set = layouts.set("card-a", changed());

        assert!(matches!(read, Err(TakeLayoutsError::NotLayouts(_))), "{text}: {read:?}");
        assert!(matches!(set, Err(TakeLayoutsError::NotLayouts(_))), "{text}: not kept, and it says so: {set:?}");
        assert_eq!(layouts.of("card-a"), changed(), "holds until the process ends");
        assert_eq!(std::fs::read_to_string(&file).expect("reads"), text, "not written over");
    }
}

#[test]
fn one_source_past_the_most_is_refused() {
    let layouts = TakeLayouts::default();
    for at in 0..TAKE_LAYOUTS_MAX {
        layouts.set(&format!("card-{at}"), changed()).expect("within the limit");
    }

    let refused = layouts.set("one-more", changed());

    assert!(matches!(refused, Err(TakeLayoutsError::TooMany)), "{refused:?}");
    assert_eq!(layouts.of("one-more"), TakeLayoutOwned::default());
    layouts.set("card-0", TakeLayoutOwned::default()).expect("one that is held changes");
}
