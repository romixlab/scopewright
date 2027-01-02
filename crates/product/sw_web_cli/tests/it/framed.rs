//! The site inside another page, in a real browser with a stand-in for the app.

use crate::browsers::{PATIENCE, open};
use std::io::{BufRead as _, BufReader, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, Sender, channel};
use sw_web_testkit::{Backend, Kind};

/// The app: the address it starts at tells of it.
const APP: &str = "export default async () => { await fetch(\"/started\"); };";

/// A page with the site in it. It tells of what the site's page says once that is no longer the first text.
const AROUND: &str = r#"<!doctype html><iframe src="/run/"></iframe><script>
const look = setInterval(() => {
  const text = frames[0].document.getElementById("loading")?.textContent ?? "";
  if (text.includes("inside another page")) {
    clearInterval(look);
    fetch("/refused");
  }
}, 20);
</script>"#;

/// Serves the start page, [`APP`] and [`AROUND`]; the paths asked for, as they come.
fn serve() -> (String, Receiver<String>) {
    let (folder, _) = crate::folder();
    let index = std::fs::read_to_string(folder.path().join(sw_web_cli::START_PAGE)).expect("the start page");
    let listener = TcpListener::bind(crate::LOCAL).expect("a free port");
    let url = format!("http://{}", listener.local_addr().expect("a bound listener"));
    let (asked, paths) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (index, asked) = (index.clone(), asked.clone());
            // A browser opens connections it never uses: none may hold up the next.
            std::thread::spawn(move || answer(stream, &index, &asked).ok());
        }
    });
    (url, paths)
}

fn answer(mut stream: TcpStream, index: &str, asked: &Sender<String>) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request = String::new();
    reader.read_line(&mut request)?;
    let mut line = String::new();
    while reader.read_line(&mut line)? > "\r\n".len() {
        line.clear();
    }
    let path = request.split_ascii_whitespace().nth(1).unwrap_or_default();
    let (kind, body) = match path {
        "/run/" => ("text/html", index),
        "/around" => ("text/html", AROUND),
        _ if path.starts_with("/app/") => ("text/javascript", APP),
        _ => ("text/plain", ""),
    };
    // The test may be over.
    asked.send(path.to_owned()).ok();
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// What the page at `path` came to: `/started` or `/refused`. `None` when the browser is missing.
fn ends(path: &str) -> Option<String> {
    let (url, paths) = serve();
    let mut browser = open(Kind::Chromium, Backend::WebGl, &format!("{url}{path}"))?;
    loop {
        let Ok(asked) = paths.recv_timeout(PATIENCE.into()) else {
            panic!("the page came to nothing; {}", browser.state());
        };
        if matches!(asked.as_str(), "/started" | "/refused") {
            return Some(asked);
        }
    }
}

#[test]
#[ignore = "needs a browser: just test-web"]
fn the_site_starts_in_a_tab_and_not_inside_another_page() {
    let Some(alone) = ends("/run/") else { return };
    assert_eq!(alone, "/started");
    assert_eq!(ends("/around").as_deref(), Some("/refused"));
}
