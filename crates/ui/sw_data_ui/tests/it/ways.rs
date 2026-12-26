//! Files on their way in.

use crate::bench::api;
use std::path::PathBuf;
use sw_data_ui::Ways;

/// A name that leads elsewhere or hides its end never reaches the session; a good one does, and its answer is told by
/// the file's name.
#[test]
fn each_file_that_is_not_taken_in_is_named_with_the_reason() {
    let (api, manual) = api();
    let mut ways = Ways::new(api);
    // no such folder is there on any system
    let folder = PathBuf::from("/no folder of this name");
    ways.take([folder.join("gpj.\u{202e}exe"), folder.join("setup photo.jpg")]);
    let refused = ways.poll();
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert!(refused.iter().all(|why| why.ends_with("the name holds U+202E, which is not seen")), "{refused:?}");
    manual.settle();
    let refused = ways.poll();
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert_eq!(refused, ["setup photo.jpg was not taken in: No file at that path"]);
    assert!(ways.poll().is_empty(), "each once");
}
