//! Released Portwright firmware opens `/?device=ADDRESS`. The front page leads on to the app, before it shows itself.

use crate::{problems, site, sources, text};
use std::io::{BufRead as _, BufReader, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::Duration;
use sw_site_cli::Site;
use sw_web_testkit::{Backend, Browser, Kind};

/// How long a browser may take from its start to the app's address, on a busy CPU.
const PATIENCE: Duration = Duration::from_secs(60);

/// The requests kept at most; a visit makes far fewer.
const ASKED_MAX: usize = 64;

#[test]
fn the_forward_is_the_first_thing_that_the_front_page_loads_and_no_other_page_has_it() {
    let site = site();
    let page = text(&site, "index.html");
    let (before, _) = page.split_once("<script src=\"/assets/device-").expect("the forward");
    assert!(!before.contains("src=") && !before.contains("href="), "{before}");
    assert!(before.ends_with("<meta charset=\"utf-8\">\n"), "{before}");
    let tag = page.split("<script ").nth(1).and_then(|rest| rest.split('>').next()).expect("its tag");
    assert!(
        !tag.contains("defer") && !tag.contains("async") && !tag.contains("module"),
        "the page waits for it: {tag}"
    );
    for other in [
        "404.html",
        "changes/index.html",
        "download/index.html",
        "i2c/index.html",
        "zoom/index.html",
    ] {
        assert!(!text(&site, other).contains("/assets/device-"), "{other}");
    }
}

#[test]
fn a_front_page_without_the_forward_fails() {
    let mut sources = sources();
    sources.assets.remove("device.js");
    assert_eq!(
        problems(&sources),
        ["front/page.html: has no script device.js, which leads a dongle's visitors to the app"]
    );
}

#[test]
#[ignore = "needs a browser: just test-web"]
fn chromium_gets_from_the_front_page_to_the_app_with_the_whole_query() {
    leads_on(Kind::Chromium);
}

#[test]
#[ignore = "needs a browser: just test-web"]
fn firefox_gets_from_the_front_page_to_the_app_with_the_whole_query() {
    leads_on(Kind::Firefox);
}

/// The query of a real dongle, and a key after it that has to arrive too.
const QUERY: &str = "?device=ws%3A%2F%2F10.0.0.1%2Fww&token=a%2Bb";

fn leads_on(kind: Kind) {
    let (address, asked) = serve(site());
    let Some(mut browser) = Browser::open(kind, Backend::WebGl, &format!("http://{address}/{QUERY}")) else {
        assert!(std::env::var_os("CI").is_none(), "{kind:?} or its display is missing, and CI skips no browser");
        println!("skipped: {kind:?} or its display (Xvfb) missing");
        return;
    };
    loop {
        let path = asked.recv_timeout(PATIENCE);
        let path = path.unwrap_or_else(|error| panic!("the app was not opened ({error}): {}", browser.state()));
        if path.starts_with("/run/") {
            assert_eq!(path, format!("/run/{QUERY}"));
            return;
        }
    }
}

/// Serves `site` as a server that forwards nothing by itself, and tells each address that is asked for.
fn serve(site: Site) -> (std::net::SocketAddr, Receiver<String>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a free port");
    let address = listener.local_addr().expect("its address");
    let (tell, asked) = sync_channel(ASKED_MAX);
    std::thread::spawn(move || {
        // A browser opens connections that it never uses, so each has its own thread.
        let site = std::sync::Arc::new(site);
        for stream in listener.incoming().flatten() {
            let (site, tell) = (site.clone(), tell.clone());
            std::thread::spawn(move || answer(stream, &site, &tell));
        }
    });
    (address, asked)
}

fn answer(mut stream: TcpStream, site: &Site, tell: &SyncSender<String>) -> Option<()> {
    let mut lines = BufReader::new(stream.try_clone().ok()?).lines();
    let request = lines.next()?.ok()?;
    lines.by_ref().map_while(Result::ok).take_while(|line| !line.is_empty()).for_each(drop);
    let target = request.split(' ').nth(1)?.to_owned();
    let path = target.split('?').next().unwrap_or_default().trim_start_matches('/');
    let body = site.files.get(if path.is_empty() { "index.html" } else { path });
    let (status, body) = body.map_or(("404 Not Found", &b""[..]), |body| ("200 OK", body.as_slice()));
    let kind = match path.rsplit('.').next() {
        Some("js") => "text/javascript",
        Some("css") => "text/css",
        Some("woff2") => "font/woff2",
        Some("avif") => "image/avif",
        Some("webp") => "image/webp",
        Some("svg") => "image/svg+xml",
        _ => "text/html; charset=utf-8",
    };
    tell.try_send(target).ok();
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body)).ok()
}
