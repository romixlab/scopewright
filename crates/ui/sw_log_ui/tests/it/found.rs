//! The Log panel finds the firmware file by the build id: in scratch folders, and in a release that the test makes up.

use crate::log::{Picks, log, open};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use sw_across::Across;
use sw_log::fixture::elf;
use sw_log::log::INFO;
use sw_log::released::{Progress, Released, Vendor};
use sw_log::search::Roots;
use sw_log_ui::pick::use_picker;
use sw_log_ui::sources::{fetch_by_itself, look_at};
use sw_panel_testkit::{Bench, Opened, shows, until};
use sw_tree::typed::Device;
use wire_weaver::call::{BoxFuture, Source};
use wire_weaver::prelude::MaxLen;
use ww_log::{DefmtEncoding, DefmtInfoOwned};
use ww_si::Bytes;

/// The build the dongle runs.
const BUILD: u8 = 7;
const GET: &str = "Get it from the release";

/// A release with one file, which counts how often it is fetched.
#[derive(Debug, Clone)]
struct Release {
    elf: Arc<[u8]>,
    fetches: Arc<AtomicU32>,
}

impl Release {
    fn of(build: u8) -> Self {
        Self { elf: file(build).into(), fetches: Arc::default() }
    }

    fn fetches(&self) -> u32 {
        self.fetches.load(Ordering::SeqCst)
    }
}

impl Vendor for Release {
    fn offer(&self, _device: Device) -> BoxFuture<'static, Result<Arc<dyn Released>, String>> {
        let released: Arc<dyn Released> = Arc::new(self.clone());
        Box::pin(std::future::ready(Ok(released)))
    }
}

impl Released for Release {
    fn name(&self) -> &str {
        "dongle-1.2.3.elf"
    }

    fn site(&self) -> &str {
        "example.org/dongle"
    }

    fn size_max(&self) -> Bytes<u64> {
        Bytes::new(64 << 20)
    }

    fn fetch(&self, _progress: &Progress) -> Result<Vec<u8>, Source> {
        self.fetches.fetch_add(1, Ordering::SeqCst);
        Ok(self.elf.to_vec())
    }
}

/// The firmware file of the build `build`.
fn file(build: u8) -> Vec<u8> {
    elf(&[build; 20], "raw", &[("defmt_info", "sample {=u32}")]).expect("the file is made")
}

/// A panel of a dongle that logged one line, and the folders it looks at.
struct Desk {
    h: Harness<'static, Opened>,
    scratch: tempfile::TempDir,
    bench: Bench,
}

impl Desk {
    /// `named` lies in a folder that `WW_ELF_PATH` names.
    fn new(named: Option<&[u8]>, release: &Release) -> Self {
        let bench = Bench::start();
        let build_id = MaxLen::new(vec![BUILD; 20]).expect("a short build id");
        bench.mock.answer(INFO, &DefmtInfoOwned { encoding: DefmtEncoding::Raw, build_id });
        log(&bench, &[1, 0, 10, 0, 0, 0]);
        let scratch = tempfile::tempdir().expect("a scratch folder");
        let folder = scratch.path().join("built");
        fs::create_dir(&folder).expect("the folder");
        if let Some(elf) = named {
            fs::write(folder.join("app"), elf).expect("the file");
        }
        let roots = Roots {
            variable: Some(folder.into_os_string()),
            cache: Some(scratch.path().join("cache")),
            ..Roots::default()
        };
        let h = open(&bench);
        look_at(&Across::of(&h.ctx), roots, Arc::new(release.clone()));
        Self { h, scratch, bench }
    }

    /// Where the cache keeps the file of the dongle's build.
    fn kept(&self) -> PathBuf {
        self.scratch.path().join(format!("cache/{}.elf", "07".repeat(20)))
    }

    fn until(&mut self, text: &str) {
        until(&mut self.h, text, |h| shows(h, text));
    }

    /// Clicks the button `label` once it can be used.
    fn click(&mut self, label: &str) {
        until(&mut self.h, label, |h| !h.get_by_label(label).accesskit_node().is_disabled());
        self.h.get_by_label(label).click();
    }
}

#[test]
fn a_file_on_this_pc_is_found_without_a_click() {
    let release = Release::of(BUILD);
    let mut desk = Desk::new(Some(&file(BUILD)), &release);
    desk.until("sample 10");
    assert!(shows(&desk.h, "Found through WW_ELF_PATH: "));
    assert!(shows(&desk.h, "The same build as the device runs."));
    assert!(desk.h.get_by_label(GET).accesskit_node().is_disabled(), "there is nothing to get");
    assert_eq!(release.fetches(), 0);
}

#[test]
fn the_released_file_is_fetched_by_a_click_alone_and_kept() {
    let release = Release::of(BUILD);
    let mut desk = Desk::new(Some(&file(8)), &release);
    desk.until(&format!("None of build {} was found on this PC.", "07".repeat(20)));
    desk.until("dongle-1.2.3.elf from example.org/dongle, at most 64 MiB");
    assert_eq!(release.fetches(), 0, "nothing is fetched before the click");
    desk.click(GET);
    desk.until("sample 10");
    assert!(shows(&desk.h, "From the release on example.org/dongle. Kept as "));
    assert_eq!(release.fetches(), 1);
    assert_eq!(fs::read(desk.kept()).expect("it is kept"), file(BUILD));
}

#[test]
fn a_released_file_of_another_build_is_refused_and_not_kept() {
    let release = Release::of(8);
    let mut desk = Desk::new(None, &release);
    desk.click(GET);
    desk.until("The device runs another build than this file.");
    assert!(!shows(&desk.h, "sample 10"));
    assert!(!desk.kept().exists());
}

#[test]
fn with_the_setting_the_released_file_is_fetched_once_by_itself() {
    // another build: it is refused, and not fetched again and again
    let release = Release::of(8);
    let mut desk = Desk::new(None, &release);
    desk.until("dongle-1.2.3.elf from example.org/dongle");
    assert_eq!(release.fetches(), 0);
    fetch_by_itself(&Across::of(&desk.h.ctx), true);
    desk.until("The device runs another build than this file.");
    desk.bench.unplug();
    desk.until("Not connected.");
    desk.bench.plug();
    until(&mut desk.h, "the dongle to be back", |h| !shows(h, "Not connected."));
    desk.until("None of build");
    assert_eq!(release.fetches(), 1);
}

#[test]
fn a_picked_file_is_kept_for_the_next_time() {
    let mut desk = Desk::new(None, &Release::of(BUILD));
    let picked = desk.scratch.path().join("picked.elf");
    fs::write(&picked, file(BUILD)).expect("the file");
    use_picker(&desk.h.ctx, Arc::new(Picks(picked)));
    desk.click("Open file");
    desk.until("The lines are read with picked.elf.");
    desk.until("sample 10");
    assert_eq!(fs::read(desk.kept()).expect("it is kept"), file(BUILD));
}

#[test]
fn a_place_that_cannot_be_looked_at_is_told() {
    let release = Release::of(BUILD);
    let mut desk = Desk::new(None, &release);
    let gone = desk.scratch.path().join("gone");
    let roots = Roots { variable: Some(gone.into_os_string()), ..Roots::default() };
    desk.until("None of build");
    desk.bench.unplug();
    desk.until("Not connected.");
    look_at(&Across::of(&desk.h.ctx), roots, Arc::new(release));
    desk.bench.plug();
    desk.until("gone was not searched: ");
}
