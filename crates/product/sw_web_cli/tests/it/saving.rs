//! Saving a project from the page (PLAT-6): in Chromium on localhost to the file the person chose, with the browser's
//! dialogs replaced by fakes that note what was written; from a dongle's page to a download the app asks the name of.

use crate::browsers::{LOCALHOST, PATIENCE, bundle, device_opens, open, painted, running_dongle};
use sw_web_cli::Server;
use sw_web_testkit::{Backend, Browser, Front, Kind, Page, Seen, Start};
use ww_si::Secs;

/// Notes each download in place of one.
const DOWNLOADS: &str = r#"
  const click = HTMLAnchorElement.prototype.click;
  HTMLAnchorElement.prototype.click = function () {
    if (this.download) told("downloaded " + this.download); else click.call(this);
  };
"#;

/// The browser's save dialog: the person takes the name suggested, or closes the dialog while `closed`. The file notes
/// what is written to it once it is closed, and refuses it while `refused`.
const DIALOG: &str = r#"
  let closed = false, refused = false, written = [];
  const file = name => ({
    name,
    getFile: async () => new File(written, name),
    isSameEntry: async other => { told("compared " + name); return other.name === name; },
    queryPermission: async () => "granted",
    requestPermission: async () => "granted",
    createWritable: async () => {
      let bytes = 0, parts = [];
      return {
        write: async data => { if (refused) throw new Error("the disk is full"); bytes += data.byteLength; parts.push(data.slice()); },
        close: async () => { written = parts; told((bytes > 0 ? "wrote " : "emptied ") + name); },
        abort: async () => told("gave up " + name),
      };
    },
  });
  window.showSaveFilePicker = async options => {
    told((closed ? "closed the dialog of " : "chose ") + options.suggestedName);
    if (closed) throw new DOMException("The user aborted a request.", "AbortError");
    chosen = options.suggestedName;
    return file(chosen);
  };
  let chosen = "";
  window.showOpenFilePicker = async () => { told("opened " + chosen); return [file(chosen)]; };
"#;

/// How long the page gets to do what it must not.
const SETTLES: Secs<u32> = Secs::new(3);

/// Opens the demo on localhost with `before` run in the page; `None` when the browser is missing.
fn demo(before: String, name: &str) -> Option<(Server, Page, Browser)> {
    let (server, index) = bundle();
    let page = Page::start(Start {
        front: Front::Site(index),
        ip: LOCALHOST,
        bundle: server.address(),
        device: None,
        busy: false,
        before: Box::leak(before.into_boxed_str()),
    });
    let mut browser = open(Kind::Chromium, Backend::WebGl, &format!("{}?demo&renderer=webgl", page.url()))?;
    painted(&page, &mut browser, name);
    // The demo is open once its project is unsaved.
    asks(&page, true);
    Some((server, page, browser))
}

/// Waits until the page would ask before it closes, or would not.
fn asks(page: &Page, wanted: bool) {
    let wanted = if wanted { "leaving asks" } else { "leaving is free" };
    for _ in 0..PATIENCE.get() {
        let before = notes(page).len();
        page.leave().expect("the page is there");
        let seen = page.wait(PATIENCE, |seen| seen.notes.iter().skip(before).any(|note| note.starts_with("leaving")));
        let seen = seen.expect("the page answers");
        if seen.notes.iter().skip(before).any(|note| note == wanted) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    panic!("never {wanted}: {:?}", notes(page));
}

fn now(page: &Page) -> Seen {
    page.wait(Secs::new(0), |_| true).unwrap_or_default()
}

/// What the fakes noted, without the answers to [asks].
fn did(seen: &Seen) -> Vec<String> {
    seen.notes.iter().filter(|note| !note.starts_with("leaving")).cloned().collect()
}

fn notes(page: &Page) -> Vec<String> {
    now(page).notes
}

/// Presses `keys` and waits for `count` notes in all.
fn press(page: &Page, keys: &str, count: usize) -> Vec<String> {
    page.key(keys).expect("the page is there");
    let seen = page.wait(PATIENCE, |seen| did(seen).len() >= count);
    did(&seen.unwrap_or_else(|seen| panic!("{keys}: {:?}, {:?}", did(&seen), seen.errors)))
}

/// Checks that `told` is `wanted`, each of one file whose name ends in .wwt: the name suggested holds the day.
fn of_one_file(told: &[String], wanted: &[&str]) {
    let file = told.first().and_then(|first| first.rsplit(' ').next()).unwrap_or_default();
    assert!(file.len() > ".wwt".len() && file.ends_with(".wwt"), "{told:?}");
    let wanted: Vec<String> = wanted.iter().map(|what| format!("{what} {file}")).collect();
    assert_eq!(told, wanted);
}

/// Nothing more is noted for a while than the `told` so far, and no error.
fn rests(page: &Page, told: &[String]) {
    page.wait(SETTLES, |seen| did(seen).len() > told.len() || !seen.errors.is_empty())
        .expect_err("nothing more happens");
}

/// Save as writes the file chosen in the dialog once, and Save writes it again: no dialog and no download.
#[test]
#[ignore = "needs the bundle and a browser: just test-web"]
fn a_save_writes_the_chosen_file_again() {
    let Some((_server, page, _browser)) = demo(format!("{{{DOWNLOADS}{DIALOG}}}"), "save-again") else {
        return;
    };
    let told = press(&page, "Control+Shift+S", 2);
    of_one_file(&told, &["chose", "wrote"]);
    asks(&page, false);
    rests(&page, &told);
    let told = press(&page, "Control+S", 3);
    of_one_file(&told, &["chose", "wrote", "wrote"]);
    rests(&page, &told);
}

/// A file opened in the browser's dialog is written again by Save. Opened once more, it is found to be the same file.
#[test]
#[ignore = "needs the bundle and a browser: just test-web"]
fn an_opened_file_is_written_back_and_known_again() {
    let Some((_server, page, _browser)) = demo(format!("{{{DOWNLOADS}{DIALOG}}}"), "save-opened") else {
        return;
    };
    press(&page, "Control+Shift+S", 2);
    asks(&page, false);
    page.key("Control+W").expect("the page is there");
    rests(&page, &did(&now(&page)));
    let told = press(&page, "Control+O", 3);
    rests(&page, &told);
    let told = press(&page, "Control+S", 4);
    of_one_file(&told, &["chose", "wrote", "opened", "wrote"]);
    rests(&page, &told);
    let told = press(&page, "Control+O", 6);
    of_one_file(&told, &["chose", "wrote", "opened", "wrote", "opened", "compared"]);
    rests(&page, &told);
}

/// A dialog the person closes saves nothing and is no error.
#[test]
#[ignore = "needs the bundle and a browser: just test-web"]
fn a_closed_dialog_saves_nothing() {
    let Some((_server, page, _browser)) = demo(format!("{{{DOWNLOADS}{DIALOG} closed = true;}}"), "save-closed") else {
        return;
    };
    let told = press(&page, "Control+Shift+S", 1);
    of_one_file(&told, &["closed the dialog of"]);
    rests(&page, &told);
    asks(&page, true);
}

/// A write that fails leaves the project unsaved, and downloads nothing in its place.
#[test]
#[ignore = "needs the bundle and a browser: just test-web"]
fn a_refused_write_leaves_the_project_unsaved() {
    let Some((_server, page, _browser)) = demo(format!("{{{DOWNLOADS}{DIALOG} refused = true;}}"), "save-refused") else {
        return;
    };
    let told = press(&page, "Control+Shift+S", 2);
    of_one_file(&told, &["chose", "gave up"]);
    rests(&page, &told);
    asks(&page, true);
    let picture = page.picture().expect("the page draws");
    std::fs::write(sw_web_testkit::pictures().join("save-refused.png"), picture).expect("the picture is kept");
}

/// From a dongle's page, plain http on an address of the network, Save as asks for the name in a window of the app, then
/// downloads once.
#[test]
#[ignore = "needs the bundle and a browser: just test-web"]
fn the_dongles_page_asks_for_the_name_of_the_download() {
    let Some(ip) = sw_web_testkit::network_address() else {
        println!("skipped: a network missing");
        return;
    };
    let (server, _) = bundle();
    let device = "web-save-download";
    let _dongle = running_dongle(device);
    let page = Page::start(Start {
        front: Front::Dongle,
        ip,
        bundle: server.address(),
        device: Some(device.to_owned()),
        busy: false,
        before: Box::leak(format!("{{{DOWNLOADS}}}").into_boxed_str()),
    });
    let Some(mut browser) = open(Kind::Chromium, Backend::WebGl, &format!("{}?here", page.url())) else {
        return;
    };
    painted(&page, &mut browser, "save-download");
    device_opens(&page, "save-download");
    page.key("Control+Shift+S").expect("the page is there");
    page.wait(SETTLES, |seen| !did(seen).is_empty())
        .expect_err("nothing is downloaded before the answer");
    let picture = page.picture().expect("the page draws");
    std::fs::write(sw_web_testkit::pictures().join("save-download.png"), picture).expect("the picture is kept");
    let told = press(&page, "Enter", 1);
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told.iter().all(|note| note.starts_with("downloaded ") && note.ends_with(".wwt")), "{told:?}");
    page.wait(SETTLES, |seen| did(seen).len() > 1).expect_err("one download");
}
