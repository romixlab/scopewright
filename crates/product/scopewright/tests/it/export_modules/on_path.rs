//! The page of programs on PATH (DATA-24): where each lies, what hides another, which folders do not count, and the switch.

use super::{MODULE, click, is_disabled, shape, until};
use crate::settled::TestSession;
use crate::ui::{NO_DEMO, Settled, app_started, setting_switch};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use eventfull_module_host::{Relay, Standing};
use scopewright::{Layered, Sources};
use std::path::{Path, PathBuf};
use vc_settings::Files;
use wire_weaver::shrink_wrap::SerializeShrinkWrapOwned as _;

/// The folder `name` of `root`, which nobody else can write to.
fn bin(root: &Path, name: &str) -> PathBuf {
    let folder = root.join(name);
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    #[cfg(unix)]
    std::fs::set_permissions(&folder, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("a folder of the test");
    folder
}

/// Puts the file `name` into `folder` as a program; to start it would fail. With a shape file where it `is_shaped`.
fn put(folder: &Path, name: &str, is_shaped: bool) {
    let program = folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&program, "no program").expect("written");
    #[cfg(unix)]
    std::fs::set_permissions(&program, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("a file of the test");
    if is_shaped {
        let mut file = program.into_os_string();
        file.push(".shape");
        std::fs::write(file, shape().to_ww_bytes_owned().expect("it has a wire form")).expect("written");
    }
}

/// The settings of a person whose file is `file`.
fn layered(file: PathBuf) -> Layered {
    let tool = sw_settings::tool("0.0.0");
    let files = Files { user: Some(file), ..Files::default() };
    let sets = [NO_DEMO].map(|(key, value)| (key.to_owned(), value.to_owned())).into();
    let sources = Sources::new(&tool, files, |_: &str| None, sets);
    Layered::load(tool, sources)
}

/// The app on `root` with the PATH `entries` and its Settings window open at the page, and its session.
fn page(root: &Path, entries: &[&Path]) -> (Harness<'static, Settled>, TestSession) {
    let limits = sw_commands::Limits::default();
    let session = TestSession::on_files("roman", [1; 16], root.to_owned(), limits).expect("an untitled project");
    let relay = Relay {
        program: env!("CARGO_BIN_EXE_scopewright").into(),
        command: scopewright::export_modules::RELAY.into(),
    };
    let path = std::env::join_paths(entries).expect("no name has a separator");
    session.commands().search_programs_on_path(path);
    session.commands().use_export_programs(relay);
    let mut h = app_started(session.clone(), layered(root.join("settings").join("scopewright.toml")));
    h.set_size(egui::vec2(1100.0, 1600.0));
    h.state_mut().app_mut().show_page(scopewright::pages::Page::Captures);
    h.state_mut().app_mut().open_settings("export_programs");
    until(&mut h, "the page is read", |h| {
        h.query_by_label("Look again").is_some() && !is_disabled(h, "Look again")
    });
    (h, session)
}

/// How many programs are listed.
fn count(session: &TestSession) -> usize {
    session.commands().module_programs().programs().programs.len()
}

#[test]
fn the_page_says_where_a_program_lies_what_it_hides_and_which_folders_do_not_count() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (one, two) = (bin(root.path(), "one"), bin(root.path(), "two"));
    put(&one, "scopewright-tones", true);
    put(&two, "scopewright-tones", true);
    let (mut h, session) = page(root.path(), &[&one, &two, Path::new("relative")]);
    let shown = session.commands().module_programs().programs();
    let [row] = &*shown.programs else {
        panic!("one program: {:?}", shown.programs)
    };
    let (file, standing) = row.module.as_ref().expect("its files read");
    assert_eq!((file.shape.module.as_str(), standing), (MODULE, &Standing::New));
    h.get_by_label("New, not started");
    h.get_by_label_contains(&format!("on PATH, in {}", row.folder()));

    click(&mut h, "Hidden programs on PATH: 1");
    until(&mut h, "the fold is open", |h| {
        h.query_by_label_contains(&format!("is hidden by {}", row.path)).is_some()
    });
    click(&mut h, "Folders of PATH that do not count: 1");
    until(&mut h, "the fold is open", |h| {
        h.query_by_label_contains("relative: it is not a whole path").is_some()
    });
}

#[cfg(unix)]
#[test]
fn the_page_says_where_a_link_leads() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (folder, kept) = (bin(root.path(), "bin"), bin(root.path(), "kept"));
    put(&kept, "tones", true);
    std::os::unix::fs::symlink(kept.join("tones"), folder.join("scopewright-tones")).expect("a link");
    let (h, session) = page(root.path(), &[&folder]);
    let shown = session.commands().module_programs().programs();
    let real = shown.programs.first().and_then(|row| row.real.clone()).expect("it is a link");
    h.get_by_label("New, not started");
    h.get_by_label_contains(&format!("as a link to {real}"));
}

#[test]
fn a_program_without_a_shape_file_is_listed_and_can_not_be_allowed() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let folder = bin(root.path(), "bin");
    put(&folder, "scopewright-tones", false);
    let (h, _session) = page(root.path(), &[&folder]);
    h.get_by_label("Not usable");
    h.get_by_label_contains("It has to be allowed before it can say what it does");
    assert!(is_disabled(&h, "Allow…"));
}

#[test]
fn the_switch_takes_the_programs_on_path_out_and_is_kept() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let folder = bin(root.path(), "bin");
    put(&folder, "scopewright-tones", true);
    let (mut h, session) = page(root.path(), &[&folder]);
    assert_eq!(count(&session), 1);
    setting_switch(&h).click();
    until(&mut h, "no program is listed", |_| count(&session) == 0);
    let kept = std::fs::read_to_string(root.path().join("settings").join("scopewright.toml")).expect("the person's file");
    assert!(kept.contains("path_programs = false"), "{kept}");
    setting_switch(&h).click();
    until(&mut h, "it is listed again", |_| count(&session) == 1);
}
