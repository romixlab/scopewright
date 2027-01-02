//! The app in real browsers. Each test needs the bundle (`just web`) and a browser; without the browser it is skipped.

use portwright_mock::MockDevice;
use portwright_mock::scene::Scene;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;
use sw_hub_testkit::NetworkDevice;
use sw_web_cli::{MANIFEST, START_PAGE, Server};
use sw_web_testkit::{Backend, Browser, Front, Kind, Page, Seen, Start};
use ww_si::{Millis, Secs};

pub(crate) const LOCALHOST: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

/// How long a browser may take from its start to the app's first picture: it compiles the bundle on a busy CPU.
pub(crate) const PATIENCE: Secs<u32> = Secs::new(120);

/// Pictures that differ, without a hand on the app, before a value counts as live: more than the panels take to open.
const LIVE_PICTURES: usize = 40;

/// How often the pretend dongle's clock moves on: the shortest time between two readings of a panel.
const CLOCK_STEP: Millis<u64> = Millis::new(50);

/// The last frames a failure tells of.
const TOLD_FRAMES: usize = 12;

pub(crate) fn bundle() -> (Server, String) {
    let folder = sw_web_testkit::bundle();
    assert!(folder.join(MANIFEST).exists(), "the bundle is built: just web");
    let index = std::fs::read_to_string(folder.join(START_PAGE)).expect("the bundle has a start page");
    (Server::start(SocketAddr::new(LOCALHOST, 0), &folder).expect("a free port"), index)
}

/// Opens the app's own page with `query`; `None` when the browser is missing.
fn site(kind: Kind, backend: Backend, query: &str, busy: bool) -> Option<(Server, Page, Browser)> {
    let (server, index) = bundle();
    let start = Start {
        front: Front::Site(index),
        ip: LOCALHOST,
        bundle: server.address(),
        device: None,
        busy,
        before: "",
    };
    let page = Page::start(start);
    let browser = open(kind, backend, &format!("{}{query}", page.url()))?;
    Some((server, page, browser))
}

pub(crate) fn open(kind: Kind, backend: Backend, url: &str) -> Option<Browser> {
    let browser = Browser::open(kind, backend, url);
    if browser.is_none() {
        assert!(std::env::var_os("CI").is_none(), "{kind:?} or its display is missing, and CI skips no browser");
        println!("skipped: {kind:?} or its display (Xvfb) missing");
    }
    browser
}

/// Waits for the app's first picture and keeps it as `name`.png; no error was told by then.
pub(crate) fn painted(page: &Page, browser: &mut Browser, name: &str) -> Seen {
    let seen = page.wait(PATIENCE, |seen| seen.painted() || !seen.errors.is_empty());
    keep(page, name);
    let seen = seen.unwrap_or_else(|seen| panic!("no picture: {} frames, {:?}; {}", seen.last(), seen.errors, browser.state()));
    assert_eq!(seen.errors, Vec::<String>::new());
    seen
}

/// Keeps the picture of the canvas, to look at after a failure.
fn keep(page: &Page, name: &str) {
    let folder = sw_web_testkit::pictures();
    std::fs::create_dir_all(&folder).expect("a folder for the pictures");
    if let Some(picture) = page.picture() {
        std::fs::write(folder.join(format!("{name}.png")), picture).expect("the picture is kept");
    }
}

/// The picture changes by itself from now on, and no error was told.
fn live(page: &Page, name: &str) {
    let from = page.wait(Secs::new(0), |_| true).unwrap_or_default().last();
    let seen = page.wait(PATIENCE, |seen| seen.pictures_from(from) >= LIVE_PICTURES || !seen.errors.is_empty());
    keep(page, name);
    let seen = seen.unwrap_or_else(|seen| {
        let last: Vec<_> = seen
            .frames
            .iter()
            .rev()
            .take(TOLD_FRAMES)
            .map(|frame| (frame.frame, frame.gap, frame.colours, frame.hash))
            .collect();
        panic!(
            "{} pictures only from frame {from} on; the last frames, newest first: {last:?}",
            seen.pictures_from(from)
        )
    });
    assert_eq!(seen.errors, Vec::<String>::new());
}

/// Waits until the view of the page's device is open.
pub(crate) fn device_opens(page: &Page, name: &str) {
    let seen = page.wait(PATIENCE, |seen| !device(seen).is_empty() || !seen.errors.is_empty());
    keep(page, name);
    let seen = seen.unwrap_or_else(|seen| panic!("the device neither opened nor failed in {} frames", seen.last()));
    assert_eq!((device(&seen), seen.errors.as_slice()), ("open", [].as_slice()));
}

fn device(seen: &Seen) -> &str {
    seen.frames.last().map_or("", |frame| &frame.device)
}

pub(crate) fn renderer(seen: &Seen) -> &str {
    seen.frames.last().map_or("", |frame| &frame.renderer)
}

fn opens_the_demo(kind: Kind, backend: Backend, query: &str, name: &str) {
    let Some((_server, page, mut browser)) = site(kind, backend, query, true) else {
        return;
    };
    let first = painted(&page, &mut browser, name);
    let wanted = match backend {
        Backend::WebGl => "WebGL",
        Backend::WebGpu => "WebGPU",
    };
    assert!(renderer(&first).contains(wanted), "drawn by {:?}", renderer(&first));
    // The demo is open once the pictures are; the start of the app is not in the times.
    let from = first.last() + 60;
    let seen = page.wait(PATIENCE, |seen| seen.last() >= from + 200).expect("the app draws on");
    keep(&page, name);
    assert_eq!(seen.errors, Vec::<String>::new());
    let (median, most, rate) = seen.times_from(from).expect("frames were timed");
    println!("{name}: a frame takes the app {median:.1}, 95 % at most {most:.1}; {:.0} a second", rate.get());
}

#[test]
#[ignore = "needs the bundle and a browser: just test-web"]
fn chromium_opens_the_demo_with_webgl() {
    opens_the_demo(Kind::Chromium, Backend::WebGl, "?demo&renderer=webgl", "chromium-webgl");
}

#[test]
#[ignore = "needs the bundle and a browser: just test-web"]
fn chromium_opens_the_demo_with_webgpu() {
    opens_the_demo(Kind::Chromium, Backend::WebGpu, "?demo&renderer=webgpu", "chromium-webgpu");
}

#[test]
#[ignore = "needs the bundle and a browser: just test-web"]
fn firefox_opens_the_demo_with_webgl() {
    opens_the_demo(Kind::Firefox, Backend::WebGl, "?demo&renderer=webgl", "firefox-webgl");
}

/// Starts a pretend dongle with a phone on its plug, whose clock runs as a real one's until the answer is dropped: by
/// itself the mock takes no reading.
pub(crate) fn running_dongle(device: &str) -> tokio::sync::oneshot::Sender<()> {
    let mock = MockDevice::start_scene(device, Scene::Phone);
    let (end, mut ended) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().expect("a runtime");
        runtime.block_on(async {
            let mut steps = tokio::time::interval(CLOCK_STEP.into());
            loop {
                tokio::select! {
                    _ = &mut ended => return,
                    _ = steps.tick() => drop(mock.play(CLOCK_STEP.into()).await),
                }
            }
        });
    });
    end
}

/// The dongle's page and policy on plain http and an address of the network, the bundle from elsewhere.
fn runs_from_the_dongles_page(kind: Kind, name: &str) {
    let Some(ip) = sw_web_testkit::network_address() else {
        println!("skipped: a network missing");
        return;
    };
    let (server, _) = bundle();
    let device = format!("web-{name}");
    let _dongle = running_dongle(&device);
    let start = Start {
        front: Front::Dongle,
        ip,
        bundle: server.address(),
        device: Some(device),
        busy: false,
        before: "",
    };
    let page = Page::start(start);
    let Some(mut browser) = open(kind, Backend::WebGl, &format!("{}?here", page.url())) else {
        return;
    };
    let seen = painted(&page, &mut browser, name);
    assert!(renderer(&seen).contains("WebGL"), "a page that is not secure has no WebGPU: {:?}", renderer(&seen));
    let tab = seen.frames.last().map(|frame| (frame.title.as_str(), frame.icon.as_str()));
    assert_eq!(
        tab,
        Some(("Scopewright · Portwright", "data:image/png;base64,")),
        "the tab names the app and shows its icon"
    );
    device_opens(&page, name);
    let told = page.from_device();
    live(&page, name);
    assert!(page.from_device() > told, "the device tells its readings");
}

#[test]
#[ignore = "needs the bundle and a browser: just test-web"]
fn chromium_shows_live_values_from_the_dongles_page() {
    runs_from_the_dongles_page(Kind::Chromium, "chromium-dongle");
}

#[test]
#[ignore = "needs the bundle and a browser: just test-web"]
fn firefox_shows_live_values_from_the_dongles_page() {
    runs_from_the_dongles_page(Kind::Firefox, "firefox-dongle");
}

/// Starts a bench device the app has no panel for, one trait of which the app has no definition of; it runs until the
/// answer is dropped.
fn bench_device() -> (tokio::sync::oneshot::Sender<()>, String) {
    let (told, url) = std::sync::mpsc::channel();
    let (end, ended) = tokio::sync::oneshot::channel::<()>();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a runtime");
        tokio::task::LocalSet::new().block_on(&runtime, async {
            let device = NetworkDevice::with_a_hole();
            told.send(device.url()).expect("the test waits for it");
            ended.await.ok();
        });
    });
    (end, url.recv_timeout(Duration::from_secs(20)).expect("the device started"))
}

/// The app draws on for a while and tells no error; the picture is kept as `name`.png.
fn draws_on(page: &Page, name: &str) {
    let first = page.wait(Secs::new(0), |_| true).unwrap_or_default();
    let seen = page.wait(PATIENCE, |seen| seen.last() >= first.last() + 200).expect("the app draws on");
    keep(page, name);
    assert_eq!(seen.errors, Vec::<String>::new());
}

/// A device the app has no panel for opens in the generic view.
#[test]
#[ignore = "needs the bundle and a browser: just test-web"]
fn a_device_without_a_panel_opens() {
    let (_device, url) = bench_device();
    let query = format!("?device={url}");
    let Some((_server, page, mut browser)) = site(Kind::Chromium, Backend::WebGl, &query, true) else {
        return;
    };
    painted(&page, &mut browser, "no-panel");
    device_opens(&page, "no-panel");
    draws_on(&page, "no-panel");
}

/// The bottom bar's record button, in CSS pixels.
const RECORD_BUTTON: (i32, i32) = (20, -12);

/// How long the panel beside gets to read the device's sources and to settle.
const SETTLES: Secs<u32> = Secs::new(3);

/// Opens the Record page with its button in the bottom bar: the picture changes.
fn open_record(page: &Page) {
    let from = page.wait(Secs::new(0), |_| true).unwrap_or_default().last();
    page.click(RECORD_BUTTON).expect("the page is there");
    page.wait(PATIENCE, |seen| seen.pictures_from(from) > 1).expect("the click changes the picture");
}

/// The Record page lists the sources of a device with a part the app cannot open, whether the page was opened before the
/// device or after it (P2482#24dec-1354). What it lists is on the pictures; the native tests read it.
#[test]
#[ignore = "needs the bundle and a browser: just test-web"]
fn the_record_page_lists_a_device_with_an_undefined_part() {
    for (name, before) in [("record-before", true), ("record-after", false)] {
        let (_device, url) = bench_device();
        // No pointer that moves by itself: it would take the click away.
        let Some((_server, page, mut browser)) = site(Kind::Chromium, Backend::WebGl, &format!("?device={url}"), false) else {
            return;
        };
        painted(&page, &mut browser, name);
        if before {
            open_record(&page);
        }
        device_opens(&page, name);
        if !before {
            open_record(&page);
        }
        page.wait(SETTLES, |seen| !seen.errors.is_empty()).expect_err("no error is told");
        keep(&page, name);
    }
}
