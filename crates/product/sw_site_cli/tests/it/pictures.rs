//! Pictures that Git LFS keeps: a clone without them works, and nothing is published without them.

use crate::{problems, release, sources};
use sw_site_cli::build;

/// What Git LFS leaves in the place of a file.
const POINTER: &str =
    "version https://git-lfs.github.com/spec/v1\noid sha256:4d7a214614ab2935c943f9e0ff69d22eadbb8f32b1258daaa5e2ca24d17e2393\nsize 12345\n";

#[test]
fn only_a_preview_is_made_with_pointers_and_it_names_them() {
    let mut sources = sources();
    let name = sources.pictures.keys().next().expect("a picture").clone();
    sources.pictures.insert(name.clone(), POINTER.as_bytes().to_vec());
    let wanted = format!("site/pictures: holds only the pointers of Git LFS to {name}: `git lfs pull` fetches the files");
    assert_eq!(problems(&sources), [wanted]);
    let site = build(&sources, &release(), None, true).expect("a preview");
    assert_eq!(site.missing, [name]);
    assert!(!site.files.values().any(|bytes| bytes == POINTER.as_bytes()), "a pointer is no picture");
}
