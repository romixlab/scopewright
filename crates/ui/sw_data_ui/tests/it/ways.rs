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
    ways.take([PathBuf::from("/tmp/gpj.\u{202e}exe"), PathBuf::from("/tmp/setup photo.jpg")]);
    let refused = ways.poll();
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert!(refused.iter().all(|why| why.ends_with("the name holds U+202E, which is not seen")), "{refused:?}");
    manual.settle();
    let refused = ways.poll();
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert!(
        refused
            .iter()
            .all(|why| why.contains("setup photo.jpg was not taken in") && why.contains("data.import")),
        "{refused:?}"
    );
    assert!(ways.poll().is_empty(), "each once");
}
