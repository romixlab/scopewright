//! The folder and its server, with a stand-in for the app: the build itself takes minutes and has its own CI job.

mod browsers;
mod command_line;
mod framed;
mod renderer;
mod saving;

use std::collections::BTreeMap;
use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpStream};
use sw_web_cli::{API_PATHS, Error, MANIFEST, Manifest, START_PAGE, Server, libraries, write};

const LOCAL: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), 0);

/// Long enough that compressing it helps, as with the real one; the four bytes of the WebAssembly are not.
const MODULE: &[u8] = &[b'1'; 500];

fn folder() -> (tempfile::TempDir, Manifest) {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let libraries = BTreeMap::from([("portwright_api".to_owned(), "0.13.2".to_owned())]);
    let manifest = write(folder.path(), "1.2.3", libraries, MODULE, b"\0asm").expect("a written folder");
    (folder, manifest)
}

/// The head and the body of the answer to `request`.
fn ask(server: &Server, request: &str) -> (String, String) {
    let mut stream = TcpStream::connect(server.address()).expect("the server takes the connection");
    write!(stream, "{request} HTTP/1.1\r\nHost: test\r\n\r\n").expect("the request is sent");
    let mut answer = String::new();
    stream.read_to_string(&mut answer).expect("the answer");
    let (head, body) = answer.split_once("\r\n\r\n").expect("an answer has a head");
    (head.to_owned(), body.to_owned())
}

#[test]
fn the_manifest_names_every_file_with_its_hash() {
    let (folder, manifest) = folder();
    let saved = std::fs::read(folder.path().join(MANIFEST)).expect("the manifest is in the folder");
    assert_eq!(serde_json::from_slice::<Manifest>(&saved).expect("it is JSON"), manifest);
    let wasm = manifest.files.iter().find(|f| f.path == "app/1.2.3/scopewright_bg.wasm").expect("the app is in it");
    assert_eq!(wasm.bytes, 4);
    assert_eq!(wasm.sha256, "cd5d4935a48c0672cb06407bb443bc0087aff947c6b864bac886982c73b3027f");
    let (_, again) = self::folder();
    assert_eq!(again, manifest, "the same app makes the same folder");
}

#[test]
fn files_of_a_version_have_compressed_ones_beside_them_and_start_pages_have_none() {
    let (folder, manifest) = folder();
    let read = |path: &str| std::fs::read(folder.path().join(path)).expect("a file of the folder");
    let file = |path: &str| manifest.files.iter().find(|file| file.path == path).expect("the manifest names it");
    let module = file("app/1.2.3/scopewright.js");
    let (gzip, brotli) = (read("app/1.2.3/scopewright.js.gz"), read("app/1.2.3/scopewright.js.br"));
    let mut unpacked = Vec::new();
    flate2::read::GzDecoder::new(&gzip[..]).read_to_end(&mut unpacked).expect("it is gzip");
    assert_eq!(unpacked, MODULE);
    unpacked.clear();
    brotli::BrotliDecompress(&mut &brotli[..], &mut unpacked).expect("it is brotli");
    assert_eq!(unpacked, MODULE);
    assert_eq!(module.gzip.as_ref().map(|packed| packed.bytes), Some(gzip.len() as u64));
    assert_eq!(module.brotli.as_ref().map(|packed| packed.bytes), Some(brotli.len() as u64));
    for path in [START_PAGE, "ui/portwright-0.13/scopewright.js", "app/1.2.3/scopewright_bg.wasm"] {
        assert_eq!((&file(path).gzip, &file(path).brotli), (&None, &None), "{path}");
        assert!(!folder.path().join(format!("{path}.br")).exists(), "{path}");
    }
}

#[test]
fn the_manifest_names_the_library_version_that_the_lock_file_has() {
    let package = |name: &str, version: &str| format!("[[package]]\nname = \"{name}\"\nversion = \"{version}\"\n");
    let one = package("other", "1.0.0") + &package("portwright_api", "0.13.2");
    assert_eq!(libraries(&one).expect("a lock file"), folder().1.libraries);
    let two = one + &package("portwright_api", "0.14.0");
    assert_eq!(libraries(&two).expect("a lock file"), BTreeMap::new(), "two versions say nothing");
    assert!(matches!(libraries("no lock file"), Err(Error::Lock(_))));
}

#[test]
fn each_device_api_leads_to_the_one_app() {
    let (folder, _) = folder();
    let server = Server::start(LOCAL, folder.path()).expect("a free port");
    for api in API_PATHS {
        let (head, body) = ask(&server, &format!("GET /ui/{api}/scopewright.js"));
        assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
        assert!(head.contains("Content-Type: text/javascript"), "{head}");
        assert_eq!(body, "export { default } from \"../../app/1.2.3/scopewright.js\";\n");
    }
}

#[test]
fn a_page_of_another_host_may_ask_for_the_app_first() {
    let (folder, _) = folder();
    let server = Server::start(LOCAL, folder.path()).expect("a free port");
    let (head, body) = ask(&server, "HEAD /app/1.2.3/scopewright_bg.wasm");
    assert!(head.contains("Access-Control-Allow-Origin: *"), "{head}");
    assert!(head.contains("Content-Type: application/wasm"), "{head}");
    assert!(head.contains("Content-Length: 4"), "{head}");
    assert_eq!(body, "");
}

#[test]
fn the_start_page_takes_a_device_in_its_address() {
    let (folder, _) = folder();
    let server = Server::start(LOCAL, folder.path()).expect("a free port");
    let (head, body) = ask(&server, "GET /run/?device=ws%3A%2F%2F10.0.0.1%2Fww");
    assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
    assert!(body.contains("import(\"../app/1.2.3/scopewright.js\")"), "{body}");
    assert!(body.contains("href=\"../app/1.2.3/icon.png\""), "{body}");
    let (head, _) = ask(&server, "HEAD /app/1.2.3/icon.png");
    assert!(head.starts_with("HTTP/1.1 200 OK") && head.contains("Content-Type: image/png"), "{head}");
}

/// The start page lies at `/run/`: the address `/` is the website's.
#[test]
fn the_start_page_is_under_run_alone() {
    let (folder, manifest) = folder();
    let pages: Vec<_> = manifest
        .files
        .iter()
        .filter(|file| file.path.ends_with(".html"))
        .map(|file| file.path.as_str())
        .collect();
    assert_eq!(pages, ["run/index.html"]);
    assert!(!folder.path().join("index.html").exists(), "the root is left to the website");
}

/// Released Portwright firmware sends Chromium to `/?device=...`, so the root leads on with what it was asked.
#[test]
fn the_root_leads_to_the_start_page_with_what_it_was_asked() {
    let (folder, _) = folder();
    let server = Server::start(LOCAL, folder.path()).expect("a free port");
    for (asked, leads_to) in [
        ("/", "/run/"),
        ("/?demo=arm", "/run/?demo=arm"),
        ("/?device=ws%3A%2F%2F10.0.0.1%2Fww", "/run/?device=ws%3A%2F%2F10.0.0.1%2Fww"),
        ("/run", "/run/"),
        ("/run?project=/shared/bench.wwt", "/run/?project=/shared/bench.wwt"),
    ] {
        let (head, _) = ask(&server, &format!("GET {asked}"));
        assert!(head.starts_with("HTTP/1.1 302 "), "{asked}: {head}");
        assert!(head.lines().any(|line| line == format!("Location: {leads_to}")), "{asked}: {head}");
    }
}

#[test]
fn a_website_over_the_app_has_the_root_but_not_a_devices_visit() {
    let (app, _) = folder();
    let site = tempfile::tempdir().expect("a scratch folder");
    std::fs::write(site.path().join("index.html"), "the front page").expect("a written page");
    std::fs::write(site.path().join("404.html"), "the missing page").expect("a written page");
    let server = Server::over(LOCAL, &[site.path(), app.path()]).expect("a free port");
    assert_eq!(ask(&server, "GET /").1, "the front page");
    assert!(ask(&server, "GET /?device=ws://10.0.0.1/ww").0.contains("Location: /run/?device=ws://10.0.0.1/ww"));
    assert!(ask(&server, "GET /run/").1.contains("Scopewright"), "the app lies under the site");
    let (head, body) = ask(&server, "GET /nowhere/");
    assert!(head.starts_with("HTTP/1.1 404"), "{head}");
    assert_eq!(body, "the missing page");
}

#[test]
fn nothing_outside_the_folder_is_served() {
    let (folder, _) = folder();
    let inside = folder.path().join("app");
    let server = Server::start(LOCAL, &inside).expect("a free port");
    for path in [
        "/../run/index.html",
        "/../run/",
        "//run",
        "/%2e%2e/run/index.html",
        "//etc/passwd",
        "/1.2.3/../../run/index.html",
        "index.html",
    ] {
        let (head, _) = ask(&server, &format!("GET {path}"));
        assert!(head.starts_with("HTTP/1.1 404"), "{path}: {head}");
    }
    assert!(ask(&server, "POST /").0.starts_with("HTTP/1.1 405"));
}

#[test]
fn every_network_at_once_is_refused() {
    let every = SocketAddr::from(([0, 0, 0, 0], 0));
    assert!(matches!(Server::start(every, std::path::Path::new(".")), Err(Error::EveryNetwork)));
}
