//! Which way of rights is set up, from the files of a made system.

use std::fs::{self, Permissions};
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::Path;
use sw_os_traffic::{CardName, HELPER, HELPER_FOLDER, POLICY, Request, Source, Way, way_in};

/// The way of a system with the file `path` of each of `files`, and the helper with `mode`.
fn way(files: &[&str], mode: Option<u32>) -> Way {
    let root = tempfile::tempdir().expect("a folder");
    let helper = Path::new(HELPER_FOLDER).join(HELPER);
    for path in files.iter().map(Path::new).chain(mode.map(|_| helper.as_path())) {
        let path = root.path().join(path);
        fs::create_dir_all(path.parent().expect("a folder")).expect("made");
        fs::write(path, "").expect("written");
    }
    if let Some(mode) = mode {
        fs::set_permissions(root.path().join(helper), Permissions::from_mode(mode)).expect("set");
    }
    let owner = fs::metadata(root.path()).expect("told").uid();
    assert_eq!(way_in(root.path(), owner + 1), Way::None, "of somebody else");
    way_in(root.path(), owner)
}

#[test]
fn the_files_of_the_helper_say_how_it_gets_its_rights() {
    let asks = ["usr/bin/pkexec", POLICY];
    assert_eq!(way(&asks, None), Way::None, "not installed");
    assert_eq!(way(&asks, Some(0o755)), Way::Asks);
    assert_eq!(way(&asks[..1], Some(0o755)), Way::None, "nobody asks");
    assert_eq!(way(&[], Some(0o750)), Way::Group);
    assert_eq!(way(&asks, Some(0o775)), Way::None, "its group could write it");
    assert_eq!(way(&[], Some(0o757)), Way::None, "anybody could write it");
}

#[test]
fn a_member_starts_the_helper_and_anybody_else_asks_the_system() {
    let request = Request::new(vec![Source::Card(CardName::new("lo").expect("a name"))]);
    let (program, args) = Way::Group.command(&request).expect("a command");
    assert_eq!((program.to_str(), &args), (Some("/usr/lib/scopewright/scopewright-capture"), &request.to_args()));
    let (program, args) = Way::Asks.command(&request).expect("a command");
    assert_eq!(program.to_str(), Some("/usr/bin/pkexec"));
    assert_eq!(args[..2], ["--disable-internal-agent", "/usr/lib/scopewright/scopewright-capture"]);
    assert_eq!(args[2..], request.to_args());
    assert_eq!([Way::NotInGroup, Way::None].map(|way| way.command(&request)), [None, None]);
}
