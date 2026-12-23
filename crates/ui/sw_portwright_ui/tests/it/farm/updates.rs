//! Several dongles updated one after the other, with an updater of the test in place of the one no app links yet.

use super::rack::{Rack, click, has, is_off, point, told};
use core::task::{Poll, Waker};
use egui_kittest::kittest::Queryable as _;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_dfu::{Cause, FirmwareUpdater, Release, VersionOwned};
use sw_panel_testkit::shows;
use wire_weaver::call::{BoxFuture, Source};
use ww_si::Bytes;

/// Writes nothing and keeps the order it was asked in.
#[derive(Default)]
struct Updater {
    written: Mutex<Vec<String>>,
    /// The role whose write breaks.
    breaks: Option<&'static str>,
    /// Whether a dongle takes long to come back.
    is_slow: AtomicBool,
    /// Who waits for a slow one.
    waiting: Mutex<Option<Waker>>,
}

impl Updater {
    fn written(&self) -> Vec<String> {
        self.written.lock().expect("no test panics while it is held").clone()
    }
}

/// `updater` for as long as the test runs, as an app links one.
fn linked(updater: Updater) -> &'static Updater {
    Box::leak(Box::new(updater))
}

impl FirmwareUpdater for Updater {
    fn latest(&self) -> BoxFuture<'_, Result<Release, Source>> {
        let release = Release {
            version: VersionOwned::new(0, 25, 0),
            published: "9 Dec 2026".to_owned(),
            notes: Vec::new(),
            takes: None,
        };
        Box::pin(core::future::ready(Ok(release)))
    }

    fn check<'a>(&'a self, _role: &'a str, _release: &'a Release) -> BoxFuture<'a, Result<Bytes<u32>, Cause>> {
        Box::pin(core::future::ready(Ok(Bytes::new(1_000))))
    }

    fn restarted<'a>(&'a self, _role: &'a str) -> BoxFuture<'a, Result<(), Cause>> {
        Box::pin(core::future::ready(Ok(())))
    }

    fn write<'a>(
        &'a self,
        role: &'a str,
        _release: &'a Release,
        written: &'a (dyn Fn(Bytes<u32>) + Send + Sync),
    ) -> BoxFuture<'a, Result<(), Cause>> {
        self.written.lock().expect("no test panics while it is held").push(role.to_owned());
        written(Bytes::new(500));
        let is_broken = self.breaks == Some(role);
        Box::pin(core::future::ready(if is_broken {
            Err(Cause::Updater("The bootloader stopped answering.".into()))
        } else {
            Ok(())
        }))
    }

    fn back<'a>(&'a self, _role: &'a str) -> BoxFuture<'a, Result<VersionOwned, Cause>> {
        Box::pin(core::future::poll_fn(|cx| {
            if self.is_slow.load(Ordering::Relaxed) {
                *self.waiting.lock().expect("no test panics while it is held") = Some(cx.waker().clone());
                return Poll::Pending;
            }
            Poll::Ready(Ok(VersionOwned::new(0, 25, 0)))
        }))
    }
}

#[test]
fn the_first_that_fails_stops_the_rest() {
    let rack = Rack::of(4);
    let updater = linked(Updater { breaks: Some("pw2"), ..Updater::default() });
    let mut h = rack.live(Some(updater));
    rack.until(&mut h, "the release", |h| has(h, "Update 4"));
    click(&mut h, "Update 4");
    h.step();
    assert!(shows(
        &h,
        "Writes firmware 0.25.0 to 4 dongles, one after the other. The first that fails stops the rest."
    ));
    assert!(updater.written().is_empty(), "it asks first");
    click(&mut h, "Update");
    rack.until(&mut h, "the end", |h| shows(h, "Update: 2 of 4 dongles done"));
    rack.until(&mut h, "every outcome", |h| told(h, 3) == ["not started"]);
    assert_eq!([0, 1, 2].map(|index| told(&h, index).concat()), ["done", "done", "failed"]);
    assert!(shows(&h, "The bootloader stopped answering."));
    assert_eq!(updater.written(), ["pw0", "pw1", "pw2"]);
}

#[test]
fn an_update_says_the_step_it_is_at_and_never_done_early() {
    let rack = Rack::of(2);
    let updater = linked(Updater { is_slow: AtomicBool::new(true), ..Updater::default() });
    let mut h = rack.live(Some(updater));
    rack.until(&mut h, "the release", |h| has(h, "Update 2"));
    click(&mut h, "Update 2");
    click(&mut h, "Update");
    rack.until(&mut h, "the step", |h| told(h, 0) == ["starts"]);
    assert_eq!(told(&h, 1), ["waits"]);
    assert!(is_off(&h, "Close") && shows(&h, "Update: 0 of 2 dongles done"));
    updater.is_slow.store(false, Ordering::Relaxed);
    let waiting = updater.waiting.lock().expect("no test panics while it is held").take();
    waiting.expect("the farm waits for the dongle").wake();
    rack.until(&mut h, "the end", |h| shows(h, "Update: 2 of 2 dongles done"));
}

#[test]
fn a_dongle_that_left_before_its_turn_stops_the_updates() {
    let rack = Rack::of(3);
    let updater = linked(Updater::default());
    let mut h = rack.live(Some(updater));
    rack.until(&mut h, "the release", |h| has(h, "Update 3"));
    click(&mut h, "Update 3");
    rack.unplug(1);
    rack.until(&mut h, "the loss", |h| told(h, 1) == ["left"]);
    click(&mut h, "Update");
    rack.until(&mut h, "the end", |h| shows(h, "Update: 1 of 3 dongles done") && told(h, 2) == ["not started"]);
    assert_eq!(told(&h, 1), ["left"]);
    assert_eq!(updater.written(), ["pw0"]);
}

#[test]
fn without_an_updater_the_button_is_off_and_says_why() {
    let rack = Rack::of(2);
    let mut h = rack.live(None);
    assert!(is_off(&h, "Update 0"));
    let at = h.get_by_label("Update 0").rect().center();
    point(&mut h, at);
    assert!(shows(&h, "This version of the app cannot update it yet."));
}
