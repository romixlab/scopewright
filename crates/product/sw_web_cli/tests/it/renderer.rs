//! What a page draws with when the browser lacks the backend it is told to take (PLAT-6): the other one, said once.

use crate::browsers::{LOCALHOST, PATIENCE, bundle, open, painted, renderer};
use sw_web_testkit::{Backend, Browser, Front, Kind, Page, Start};

/// The browser kept the choice of WebGPU from an earlier start.
const KEPT_WEBGPU: &str = r#"localStorage.setItem("scopewright.renderer", "webgpu");"#;

/// A browser without WebGL2, such as one with hardware acceleration off.
const NO_WEBGL2: &str = r#"{
  const context = HTMLCanvasElement.prototype.getContext;
  HTMLCanvasElement.prototype.getContext = function (kind, ...rest) {
    return kind === "webgl2" ? null : context.call(this, kind, ...rest);
  };
}"#;

/// A browser that offers WebGPU and an adapter, whose device then fails.
const NO_WEBGPU_DEVICE: &str = r#"GPUAdapter.prototype.requestDevice = () => Promise.reject(new Error("the test has no device"));"#;

/// A browser that gives WebGL2 to a canvas beside the page but not to the app's: the surface fails after the look at what
/// the browser offers.
const NO_WEBGL2_SURFACE: &str = r#"{
  const context = HTMLCanvasElement.prototype.getContext;
  HTMLCanvasElement.prototype.getContext = function (kind, ...rest) {
    return kind === "webgl2" && this.id === "scopewright" ? null : context.call(this, kind, ...rest);
  };
}"#;

/// [NO_WEBGPU_DEVICE] and [NO_WEBGL2_SURFACE] in one: both backends are offered, and neither starts.
const NEITHER_STARTS: &str = r#"{
  GPUAdapter.prototype.requestDevice = () => Promise.reject(new Error("the test has no device"));
  const context = HTMLCanvasElement.prototype.getContext;
  HTMLCanvasElement.prototype.getContext = function (kind, ...rest) {
    return kind === "webgl2" && this.id === "scopewright" ? null : context.call(this, kind, ...rest);
  };
}"#;

/// Opens the app's site with `query` after `before` ran, on plain http of the network where `plain`, else on
/// localhost. `None` when the browser or the network is missing.
fn opened(plain: bool, backend: Backend, (query, before): (&str, &'static str)) -> Option<(sw_web_cli::Server, Page, Browser)> {
    let ip = if plain {
        sw_web_testkit::network_address()
    } else {
        Some(LOCALHOST)
    };
    let Some(ip) = ip else {
        println!("skipped: a network missing");
        return None;
    };
    let (server, index) = bundle();
    let start = Start {
        front: Front::Site(index),
        ip,
        bundle: server.address(),
        device: None,
        busy: false,
        before,
    };
    let page = Page::start(start);
    let browser = open(Kind::Chromium, backend, &format!("{}{query}", page.url()))?;
    Some((server, page, browser))
}

fn draws_with(wanted: &str, opened: Option<(sw_web_cli::Server, Page, Browser)>, name: &str) {
    let Some((_server, page, mut browser)) = opened else { return };
    let seen = painted(&page, &mut browser, name);
    assert_eq!(renderer(&seen), wanted);
}

#[test]
#[ignore = "needs the bundle and a browser: just test-web"]
fn a_kept_webgpu_starts_with_webgl_on_plain_http() {
    draws_with("WebGL2", opened(true, Backend::WebGl, ("", KEPT_WEBGPU)), "renderer-kept");
}

#[test]
#[ignore = "needs the bundle and a browser: just test-web"]
fn an_asked_webgpu_starts_with_webgl_on_plain_http() {
    draws_with("WebGL2", opened(true, Backend::WebGl, ("?renderer=webgpu", "")), "renderer-asked");
}

#[test]
#[ignore = "needs the bundle and a browser: just test-web"]
fn a_webgpu_that_fails_at_the_start_leaves_webgl() {
    draws_with("WebGL2", opened(false, Backend::WebGpu, ("", NO_WEBGPU_DEVICE)), "renderer-failed");
}

#[test]
#[ignore = "needs the bundle and a browser: just test-web"]
fn an_asked_webgl_the_browser_lacks_starts_with_webgpu() {
    draws_with("WebGPU", opened(false, Backend::WebGpu, ("?renderer=webgl", NO_WEBGL2)), "renderer-no-webgl");
}

#[test]
#[ignore = "needs the bundle and a browser: just test-web"]
fn a_webgl_whose_surface_fails_leaves_webgpu() {
    draws_with(
        "WebGPU",
        opened(false, Backend::WebGpu, ("?renderer=webgl", NO_WEBGL2_SURFACE)),
        "renderer-no-surface",
    );
}

/// The page that `opened` shows tells each of `words`.
fn tells(opened: Option<(sw_web_cli::Server, Page, Browser)>, words: &[&str]) {
    let Some((_server, page, _browser)) = opened else { return };
    let seen = page.wait(PATIENCE, |seen| !seen.errors.is_empty()).expect("the page tells why");
    let told = seen.errors.join("\n");
    for words in words {
        assert!(told.contains(words), "no {words:?} in {told}");
    }
}

#[test]
#[ignore = "needs the bundle and a browser: just test-web"]
fn a_browser_with_neither_is_told_what_to_try() {
    let words = [
        "neither WebGPU nor WebGL2",
        "https",
        "hardware acceleration",
        "reload",
        "Firefox",
        "Safari",
    ];
    tells(opened(true, Backend::WebGl, ("", NO_WEBGL2)), &words);
}

#[test]
#[ignore = "needs the bundle and a browser: just test-web"]
fn two_backends_that_fail_at_the_start_are_each_told_with_the_reason() {
    let words = [
        "neither WebGPU nor WebGL2",
        "WebGPU: The browser offers it",
        "WebGL2: The browser offers it",
        "Firefox",
    ];
    tells(opened(false, Backend::WebGpu, ("", NEITHER_STARTS)), &words);
}
