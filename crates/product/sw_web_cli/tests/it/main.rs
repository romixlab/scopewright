//! The folder and its server, with a stand-in for the app: the build itself takes minutes and has its own CI job.

mod browsers;
mod renderer;
mod saving;

use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpStream};
use sw_web_cli::{API_PATHS, Error, MANIFEST, Manifest, Server, write};

const LOCAL: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), 0);

fn folder() -> (tempfile::TempDir, Manifest) {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let manifest = write(folder.path(), "1.2.3", b"export default 1;", b"\0asm").expect("a written folder");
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
    let (head, body) = ask(&server, "GET /?device=ws%3A%2F%2F10.0.0.1%2Fww");
    assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
    assert!(body.contains("import(\"./app/1.2.3/scopewright.js\")"), "{body}");
    assert!(body.contains("href=\"./app/1.2.3/icon.png\""), "{body}");
    let (head, _) = ask(&server, "HEAD /app/1.2.3/icon.png");
    assert!(head.starts_with("HTTP/1.1 200 OK") && head.contains("Content-Type: image/png"), "{head}");
}

#[test]
fn nothing_outside_the_folder_is_served() {
    let (folder, _) = folder();
    let inside = folder.path().join("app");
    let server = Server::start(LOCAL, &inside).expect("a free port");
    for path in [
        "/../index.html",
        "/%2e%2e/index.html",
        "//etc/passwd",
        "/1.2.3/../../index.html",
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
