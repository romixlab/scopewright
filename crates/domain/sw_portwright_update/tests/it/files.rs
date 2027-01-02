//! The released firmware file, fetched from a server of the test on the loopback address. Nothing reaches the network.

use minisign::{KeyAlgorithm, KeyPair};
use portwright_core::mock::release::mock_firmware_elf_of;
use portwright_core::release::{Asset, FirmwareRelease, ReleaseError, ReleaseSource, asset_names, checksum_file, signature_name};
use portwright_core::signature::{ReleaseKey, statement};
use portwright_core::variant::FirmwareVariant;
use semver::Version;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use sw_log::released::{Progress, Released as _};
use sw_portwright_update::{NotReleased, PortwrightFile, PortwrightFiles};
use wire_weaver::prelude::MaxLen;
use ww_firmware_info::{BuildProfileOwned, FirmwareSummaryOwned, GitInfoOwned, VersionOwned};

const API: &str = "portwright_api 4.7.0";
const VERSION: [u32; 3] = [0, 28, 0];
/// What every address of a release starts with.
const DOWNLOADS: &str = "https://github.com/vhrdtech/portwright/releases/download/";

/// Files by their path behind [DOWNLOADS].
type Files = BTreeMap<String, Vec<u8>>;

/// A server of release files that writes down what it is asked for.
struct Server {
    address: SocketAddr,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Server {
    /// It answers until the test's process ends.
    fn start(files: Files) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port of the loopback address");
        let address = listener.local_addr().expect("its address");
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&asked);
        thread::spawn(move || {
            for stream in listener.incoming() {
                // a client that hung up gets no answer
                stream.and_then(|stream| answer(stream, &files, &log)).ok();
            }
        });
        Self { address, asked }
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().expect("the log").clone()
    }
}

fn answer(mut stream: TcpStream, files: &Files, log: &Mutex<Vec<String>>) -> io::Result<()> {
    let mut lines = BufReader::new(stream.try_clone()?).lines();
    let first = lines.next().unwrap_or_else(|| Ok(String::new()))?;
    for line in lines {
        if line?.is_empty() {
            break;
        }
    }
    let path = first.split(' ').nth(1).unwrap_or_default().trim_start_matches('/');
    log.lock().expect("the log").push(path.to_owned());
    match files.get(path) {
        Some(bytes) => {
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", bytes.len())?;
            stream.write_all(bytes)
        }
        None => write!(stream, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n"),
    }
}

/// The releases on the server, whose files `keys` may sign.
#[derive(Debug)]
struct Loopback {
    address: SocketAddr,
    keys: Vec<ReleaseKey>,
}

impl Loopback {
    fn get(&self, path: &str, max: u64, on_progress: &mut dyn FnMut(u64, u64)) -> io::Result<Vec<u8>> {
        let mut stream = TcpStream::connect(self.address)?;
        write!(stream, "GET /{path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
        let mut answer = BufReader::new(stream);
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            if answer.read_line(&mut head)? == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
        }
        if !head.starts_with("HTTP/1.1 200") {
            return Err(io::Error::other(head.lines().next().unwrap_or_default().to_owned()));
        }
        let length = head.lines().find_map(|line| line.strip_prefix("Content-Length: "));
        let total: u64 = length.and_then(|length| length.parse().ok()).expect("a length");
        if total > max {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        let mut bytes = Vec::new();
        answer.take(max).read_to_end(&mut bytes)?;
        on_progress(bytes.len() as u64, total);
        Ok(bytes)
    }
}

impl ReleaseSource for Loopback {
    fn latest(&self) -> Result<FirmwareRelease, ReleaseError> {
        panic!("the file of the version that runs is wanted, not the latest")
    }

    fn fetch(&self, asset: &Asset, max_bytes: u64, on_progress: &mut dyn FnMut(u64, u64)) -> Result<Vec<u8>, ReleaseError> {
        let url = &asset.url;
        let path = url.strip_prefix(DOWNLOADS).unwrap_or_else(|| panic!("an address of another place: {url}"));
        self.get(path, max_bytes, on_progress).map_err(|source| {
            if source.kind() == io::ErrorKind::FileTooLarge {
                ReleaseError::TooBig { url: url.clone(), max_bytes }
            } else {
                ReleaseError::Http { url: url.clone(), source: Box::new(source) }
            }
        })
    }

    fn accepted_keys(&self) -> &[ReleaseKey] {
        &self.keys
    }
}

fn version() -> Version {
    let [major, minor, patch] = VERSION.map(u64::from);
    Version::new(major, minor, patch)
}

fn pair() -> KeyPair {
    KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).expect("a key pair")
}

/// The three files that serve `elf` as the standard firmware of [VERSION], signed with `key`.
fn release(elf: &[u8], key: &KeyPair) -> Files {
    let version = version();
    let (name, checksum) = asset_names(FirmwareVariant::Standard, &version);
    let says = statement(&name, FirmwareVariant::Standard, &version);
    let signature = minisign::sign(Some(&key.pk), &key.sk, elf, Some(&says), None).expect("a signature").into_string();
    let files = [
        (signature_name(&name), signature.into_bytes()),
        (checksum, checksum_file(&name, elf).into_bytes()),
        (name, elf.to_vec()),
    ];
    files.into_iter().map(|(name, bytes)| (format!("v0.28.0/{name}"), bytes)).collect()
}

fn elf() -> Vec<u8> {
    mock_firmware_elf_of(FirmwareVariant::Standard, VERSION)
}

/// The firmware of the release.
fn summary() -> FirmwareSummaryOwned {
    let [major, minor, patch] = VERSION;
    FirmwareSummaryOwned {
        name: MaxLen::new_unchecked("portwright".to_owned()),
        version: VersionOwned::new(major, minor, patch),
        git: None,
        built: None,
        profile: BuildProfileOwned::Release,
    }
}

/// The server with `files` and the file of the release on it, when `key` may sign.
fn served(files: Files, key: &KeyPair) -> (Server, PortwrightFile) {
    let server = Server::start(files);
    let key = ReleaseKey {
        name: Cow::Borrowed("test"),
        public_key: Cow::Owned(key.pk.to_base64()),
    };
    let source = Loopback { address: server.address, keys: vec![key] };
    let files = PortwrightFiles::on(Arc::new(source));
    let file = files.of(API, &summary(), Some(FirmwareVariant::Standard)).expect("a release has it");
    (server, file)
}

/// Why the release of `files`, which `key` may sign, is refused.
fn refusal(files: Files, key: &KeyPair) -> String {
    let (_server, file) = served(files, key);
    file.fetch(&Progress::default()).expect_err("it is refused").to_string()
}

#[test]
fn the_file_of_the_version_that_runs_is_fetched_and_checked() {
    let key = pair();
    let (server, file) = served(release(&elf(), &key), &key);
    assert_eq!(file.name(), "portwright-fw-standard-0.28.0.elf");
    assert_eq!(file.site(), "github.com/vhrdtech/portwright");
    assert_eq!(server.asked(), Vec::<String>::new(), "nothing is asked before the fetch");

    let progress = Progress::default();
    let fetched = file.fetch(&progress).expect("it passes the checks");
    assert_eq!(fetched, elf());
    let (done, total) = progress.now();
    assert_eq!((done.get(), total.map(|total| total.get())), (fetched.len() as u64, Some(fetched.len() as u64)));
    let name = "v0.28.0/portwright-fw-standard-0.28.0.elf";
    assert_eq!(server.asked(), [format!("{name}.sha256"), format!("{name}.minisig"), name.to_owned()]);
}

#[test]
fn a_file_signed_by_another_key_is_refused() {
    let why = refusal(release(&elf(), &pair()), &pair());
    assert!(why.contains("portwright-fw-standard-0.28.0.elf"), "{why}");
}

#[test]
fn a_changed_file_is_refused() {
    let key = pair();
    let mut files = release(&elf(), &key);
    let file = files.get_mut("v0.28.0/portwright-fw-standard-0.28.0.elf").expect("the file");
    *file.last_mut().expect("a byte") ^= 1;
    refusal(files, &key);
}

#[test]
fn a_signed_file_of_another_version_is_refused() {
    let key = pair();
    refusal(release(&mock_firmware_elf_of(FirmwareVariant::Standard, [0, 27, 0]), &key), &key);
    refusal(release(&mock_firmware_elf_of(FirmwareVariant::Lab, VERSION), &key), &key);
}

#[test]
fn a_release_without_a_signature_is_refused_before_the_file_is_fetched() {
    let key = pair();
    let mut files = release(&elf(), &key);
    files.remove("v0.28.0/portwright-fw-standard-0.28.0.elf.minisig").expect("the signature");
    let (server, file) = served(files, &key);
    let why = file.fetch(&Progress::default()).expect_err("it is refused").to_string();
    assert!(why.contains("404"), "{why}");
    assert_eq!(server.asked().len(), 2, "{:?}", server.asked());
}

#[test]
fn a_file_that_is_too_large_is_refused() {
    let key = pair();
    let mut files = release(&elf(), &key);
    files.insert("v0.28.0/portwright-fw-standard-0.28.0.elf.sha256".to_owned(), vec![b'a'; 5_000]);
    refusal(files, &key);
}

#[test]
fn only_a_release_of_portwright_is_offered() {
    let files = PortwrightFiles::new("0.0.0");
    let standard = Some(FirmwareVariant::Standard);
    let refused = |api: &str, summary: &FirmwareSummaryOwned, variant| files.of(api, summary, variant).expect_err("no release");
    assert_eq!(refused("other_api 1.0.0", &summary(), standard), NotReleased::OtherDevice);
    assert_eq!(refused(API, &summary(), None), NotReleased::NoVariant);

    let mut named = summary();
    named.name = MaxLen::new_unchecked("../../other".to_owned());
    assert_eq!(refused(API, &named, standard), NotReleased::OtherFirmware);

    let mut debug = summary();
    debug.profile = BuildProfileOwned::Debug;
    let mut between = summary();
    between.version.pre = Some("../../x".to_owned());
    let mut changed = summary();
    changed.git = Some(GitInfoOwned { commit: MaxLen::new_unchecked(vec![1; 5]), dirty: true });
    for own in [debug, between, changed] {
        assert_eq!(refused(API, &own, standard), NotReleased::OwnBuild);
    }
}

#[test]
fn nothing_is_offered_without_a_key_to_check_with() {
    let address = SocketAddr::from(([127, 0, 0, 1], 1));
    let files = PortwrightFiles::on(Arc::new(Loopback { address, keys: Vec::new() }));
    let why = files.of(API, &summary(), Some(FirmwareVariant::Standard)).expect_err("no key");
    assert_eq!(why, NotReleased::NoKeys);
}
