//! Saves of the app in a browser page (PLAT-6): the window that asks for a download's name, the browser's save dialog,
//! and what the notices say of both.

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use sw_api::sw_api_types::SessionId;
use sw_commands::{PageFile, PageFiles};
use sw_session_ui::{ASK_DISCARD, ASK_SAVE, ASK_TITLE, Ask, DOWNLOAD, NAME_CANCEL, NAME_FIELD, NAME_TITLE, NoDialog, Picker, Saves};
use wire_weaver::call::BoxFuture;

use crate::keep::{asks, texts, unsaved, until, with_data};
use crate::settled::TestSession;
use crate::ui::{Settled, app_on};

/// A page: how it saves, and what happened in it.
struct Page {
    saves: Saves,
    held: Mutex<Held>,
}

#[derive(Default)]
struct Held {
    /// What the save dialog answers: the name suggested, or that the person closed it.
    closes: bool,
    /// Why a write fails.
    fails: Option<&'static str>,
    chosen: Option<String>,
    kept: HashSet<SessionId>,
    /// Each dialog, write and download, oldest first.
    did: Vec<String>,
}

impl Page {
    fn new(saves: Saves) -> Arc<Self> {
        Arc::new(Self { saves, held: Mutex::default() })
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().expect("not poisoned")
    }

    fn did(&self) -> Vec<String> {
        self.held().did.clone()
    }
}

impl Picker for Page {
    fn pick(&self, _ask: Ask, _from: Option<PathBuf>) -> BoxFuture<'static, Result<Vec<PathBuf>, String>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn save(&self, suggested: PathBuf) -> BoxFuture<'static, Result<Option<PathBuf>, String>> {
        let mut held = self.held();
        held.did.push("dialog".to_owned());
        let answer = (!held.closes).then_some(suggested);
        held.chosen = answer.as_ref().and_then(|path| path.to_str()).map(str::to_owned);
        Box::pin(async move { Ok(answer) })
    }

    fn saves(&self) -> Saves {
        self.saves
    }
}

impl PageFiles for Page {
    fn take(&self, _name: &str) -> Option<Arc<[u8]>> {
        None
    }

    fn give(&self, name: &str, _bytes: Vec<u8>) -> Result<(), String> {
        self.held().did.push(format!("downloaded {name}"));
        Ok(())
    }

    fn writes(&self, file: PageFile<'_>) -> bool {
        match file {
            PageFile::Chosen(name) => self.held().chosen.as_deref() == Some(name),
            PageFile::Kept(session) => self.held().kept.contains(&session),
        }
    }

    fn allow(&self, _file: PageFile<'_>, _ask: bool) -> BoxFuture<'static, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }

    fn write(&self, _file: PageFile<'_>, _bytes: Vec<u8>) -> BoxFuture<'static, Result<(), String>> {
        let mut held = self.held();
        let answer = held.fails.map_or(Ok(()), |why| Err(why.to_owned()));
        if answer.is_ok() {
            held.did.push("wrote".to_owned());
        }
        Box::pin(async move { answer })
    }

    fn holder(&self, _name: &str) -> Option<SessionId> {
        None
    }

    fn keep(&self, session: SessionId, _name: &str) {
        self.held().kept.insert(session);
    }

    fn forget(&self, session: SessionId) {
        self.held().kept.remove(&session);
    }
}

/// The app in `page` over a session with unsaved data.
fn app_in(page: &Arc<Page>) -> (TestSession, Harness<'static, Settled>) {
    let session = TestSession::on_clock("roman", [1; 16], Arc::new(crate::agents::StillClock));
    with_data(&session);
    // As the page does: its files are there before the first frame.
    session.commands().use_page_files(page.clone());
    let mut h = app_on(session.clone());
    h.state_mut().app_mut().use_picker(page.clone());
    until(&mut h, "the bottom bar shows the session in RAM", |h| h.query_by_label_contains("RAM").is_some());
    (session, h)
}

fn plain_http() -> Arc<Page> {
    Page::new(Saves::Download(NoDialog::PlainHttp))
}

fn save_as(h: &mut Harness<'static, Settled>) {
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::S);
}

/// Opens the name window and types `name` in place of the one suggested.
fn name(h: &mut Harness<'static, Settled>, name: &str) {
    if h.query_by_label(NAME_TITLE).is_none() {
        save_as(h);
        until(h, "the name window", |h| h.query_by_label(NAME_TITLE).is_some());
        h.run_steps(2);
    }
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(egui::Event::Text(name.to_owned()));
    h.run_steps(2);
}

#[test]
fn a_download_asks_for_its_name_once() {
    let page = plain_http();
    let (session, mut h) = app_in(&page);
    save_as(&mut h);
    until(&mut h, "the name window", |h| h.query_by_label(NAME_TITLE).is_some());
    h.run_steps(2);
    assert!(h.query_by_label_contains("plain http").is_some(), "it says why there is no dialog");
    let suggested = h.get_by_label(NAME_FIELD).accesskit_node().value().unwrap_or_default();
    assert!(
        !suggested.is_empty() && !suggested.ends_with(".wwt"),
        "the suggested name is filled in: {suggested:?}"
    );
    assert_eq!(page.did(), Vec::<String>::new(), "nothing goes out before the answer");
    // the suggested name holds the date of today
    name(&mut h, "pw0-2026-12-24");
    crate::picture::picture(&mut h, "page_download_name");
    name(&mut h, "bench 1");
    h.get_by_label(DOWNLOAD).click();
    until(&mut h, "the notice", |h| h.query_by_label_contains("Downloaded bench 1.wwt").is_some());
    assert_eq!(page.did(), ["downloaded bench 1.wwt"]);
    assert!(h.query_by_label(NAME_TITLE).is_none(), "the window is closed");
    assert!(!unsaved(&session), "a download counts as saved");

    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    until(&mut h, "the second download", |_| page.did().len() > 1);
    h.run_steps(10);
    assert_eq!(page.did(), ["downloaded bench 1.wwt", "downloaded bench 1.wwt"], "Save asks nothing");
}

#[test]
fn a_name_that_is_no_file_name_is_refused_with_the_reason() {
    let page = plain_http();
    let (session, mut h) = app_in(&page);
    for (typed, why) in [("a/b", "cannot hold /"), (" ", "Give the file a name"), (".x", "start with a dot")] {
        name(&mut h, typed);
        assert!(h.query_by_label_contains(why).is_some(), "{typed}: {}", texts(&h));
        assert!(h.get_by_label(DOWNLOAD).accesskit_node().is_disabled(), "{typed}");
    }
    h.get_by_label(NAME_CANCEL).click();
    until(&mut h, "the window closes", |h| h.query_by_label(NAME_TITLE).is_none());
    h.run_steps(10);
    assert_eq!(page.did(), Vec::<String>::new(), "Cancel saves nothing");
    assert!(unsaved(&session));
}

#[test]
fn the_browsers_dialog_gives_a_file_that_save_writes_again() {
    let page = Page::new(Saves::PageFile);
    let (session, mut h) = app_in(&page);
    save_as(&mut h);
    until(&mut h, "the notice", |h| h.query_by_label_contains("Saved to").is_some());
    assert!(h.query_by_label(NAME_TITLE).is_none(), "the app asks for no name");
    assert!(!unsaved(&session));
    h.run_steps(10);
    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    until(&mut h, "the second write", |_| page.did().len() > 2);
    assert_eq!(page.did(), ["dialog", "wrote", "wrote"]);
}

/// A session in `page` that was saved once and whose next save failed, with the list of messages open. The page goes on failing.
fn failed_save(page: &Arc<Page>) -> (TestSession, Harness<'static, Settled>) {
    let (session, mut h) = app_in(page);
    save_as(&mut h);
    until(&mut h, "the first save", |h| h.query_by_label_contains("Saved to").is_some());
    h.run_steps(10);
    page.held().fails = Some("the disk is full");
    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    until(&mut h, "the failure", |h| h.query_by_label_contains("the disk is full").is_some());
    h.get_by_label_contains("Messages: ").click();
    until(&mut h, "the list of messages", |h| h.query_by_label("Save as…").is_some());
    // The list grows to its place in its first frames.
    h.run_steps(10);
    (session, h)
}

/// Waits until the message that starts with `start` says that a later save worked, and offers nothing any more.
fn assert_ended(h: &mut Harness<'static, Settled>, start: &str) {
    until(h, "the end of the failure", |h| h.query_by_label_contains("A later save worked").is_some());
    h.run_steps(10);
    assert!(h.query_by_label_contains(start).is_some(), "the message stays in the list");
    assert!(h.query_by_label("Save as…").is_none(), "there is nothing to save elsewhere any more");
}

#[test]
fn a_failed_save_offers_save_as() {
    let page = Page::new(Saves::PageFile);
    let (_session, mut h) = failed_save(&page);
    page.held().fails = None;
    h.get_by_label("Save as…").click();
    until(&mut h, "the dialog again", |_| page.did() == ["dialog", "wrote", "dialog", "wrote"]);
}

#[test]
fn a_failed_save_ends_once_a_save_works() {
    let page = Page::new(Saves::PageFile);
    let (_session, mut h) = failed_save(&page);
    page.held().fails = None;
    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    assert_ended(&mut h, "Save failed: ");
}

#[test]
fn a_failed_save_ends_once_save_as_works() {
    let page = Page::new(Saves::PageFile);
    let (_session, mut h) = failed_save(&page);
    page.held().fails = None;
    h.get_by_label("Save as…").click();
    until(&mut h, "the second save", |_| page.did() == ["dialog", "wrote", "dialog", "wrote"]);
    // the offer closed the list
    h.run_steps(10);
    h.get_by_label_contains("Messages: ").click();
    assert_ended(&mut h, "Save failed: ");
}

#[test]
fn a_close_saves_through_the_browsers_dialog_and_waits_when_it_is_closed() {
    let page = Page::new(Saves::PageFile);
    let (session, mut h) = app_in(&page);
    page.held().closes = true;
    h.key_press_modifiers(Modifiers::COMMAND, Key::W);
    asks(&mut h);
    h.get_by_label(ASK_SAVE).click();
    until(&mut h, "the dialog", |_| page.did() == ["dialog"]);
    h.run_steps(10);
    assert!(h.query_by_label(ASK_TITLE).is_some(), "the ask stays open");
    assert!(!h.get_by_label(ASK_DISCARD).accesskit_node().is_disabled(), "it takes another answer");
    assert!(unsaved(&session));

    page.held().closes = false;
    h.get_by_label(ASK_SAVE).click();
    until(&mut h, "the ask closes", |h| h.query_by_label(ASK_TITLE).is_none());
    assert_eq!(page.did(), ["dialog", "dialog", "wrote"]);
}

#[test]
fn a_close_of_a_download_page_downloads_at_once() {
    let page = Page::new(Saves::Download(NoDialog::Browser));
    let (_session, mut h) = app_in(&page);
    h.key_press_modifiers(Modifiers::COMMAND, Key::W);
    asks(&mut h);
    h.get_by_label(ASK_SAVE).click();
    until(&mut h, "the ask closes", |h| h.query_by_label(ASK_TITLE).is_none());
    let did = page.did();
    assert!(matches!(did.as_slice(), [one] if one.starts_with("downloaded ")), "{did:?}");
}
