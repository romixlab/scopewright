//! The private send of a bug report (PLAT-80), to an inbox on this machine: nothing leaves but by the person's click or
//! command, what leaves is what the window shows, and each end is told.

use egui_kittest::kittest::Queryable as _;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api::sw_report_api::{DraftOutcome, ReportError, Reports as _, SendError};
use vhrd_report::Address;
use wire_weaver::CallContext;

use crate::keep::{texts, until, while_drawn};
use crate::open::Answers;
use crate::report::{
    LOOKED_AT, SAVE, SEND, agent, app, close, fill, is_off, is_open, open, outcome, part, press, refusal, session, text, title, write,
};

/// The receipt in [CREATED].
pub(crate) const RECEIPT: &str = "A7CDEFGHJK";
/// The answer of an inbox that kept the report.
pub(crate) const CREATED: &[u8] = b"HTTP/1.1 201 Created\r\nContent-Length: 11\r\n\r\nA7CDEFGHJK\n";
/// No answer: the connection closes.
const SILENCE: &[u8] = b"";
/// The send button while a report is on its way.
const SENDING: &str = "Sending…";

/// Most reports and answers of a test that wait.
const WAITING_MAX: usize = 8;
/// How long a test waits for a report before it fails.
const PATIENCE: Duration = Duration::from_secs(20);
/// Longest report a test sends, in bytes.
const REPORT_BYTES_MAX: usize = 4 << 20;

/// An inbox on this machine. It takes one report after another and gives each the next answer, once a test says it.
pub(crate) struct FakeInbox {
    address: Address,
    answers: SyncSender<&'static [u8]>,
    taken: Receiver<Vec<u8>>,
}

impl FakeInbox {
    pub(crate) fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port of this machine");
        let port = listener.local_addr().expect("its address").port();
        let (answers, next) = sync_channel(WAITING_MAX);
        let (take, taken) = sync_channel(WAITING_MAX);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.expect("a sender");
                // a test that is over takes no report and gives no answer
                if take.send(received(&mut stream)).is_err() {
                    return;
                }
                let Ok(answer) = next.recv() else { return };
                stream.write_all(answer).expect("the sender waits");
            }
        });
        Self { address: address(port), answers, taken }
    }

    pub(crate) fn address(&self) -> Address {
        self.address.clone()
    }

    /// Gives `answer` to the report that waits for one, or to the next.
    pub(crate) fn answer(&self, answer: &'static [u8]) {
        self.answers.send(answer).expect("the inbox runs");
    }

    /// The file of the next report that came.
    pub(crate) fn taken(&self) -> Vec<u8> {
        self.taken.recv_timeout(PATIENCE).expect("a report comes")
    }

    /// Whether no report came that the test did not take.
    pub(crate) fn is_empty(&self) -> bool {
        self.taken.try_recv().is_err()
    }
}

fn address(port: u16) -> Address {
    Address::new(&format!("http://127.0.0.1:{port}/1/report")).expect("an address of this machine")
}

/// Reads the request on `stream` to its end: the report.
fn received(stream: &mut TcpStream) -> Vec<u8> {
    let mut reader = BufReader::new(stream.try_clone().expect("a second handle"));
    let mut length = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).expect("a header");
        let line = line.trim_end().to_lowercase();
        if line.is_empty() {
            break;
        }
        if let Some(bytes) = line.strip_prefix("content-length: ") {
            length = bytes.parse().expect("a length");
        }
    }
    assert!(length <= REPORT_BYTES_MAX, "{length} bytes");
    stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").expect("the sender waits");
    let mut report = vec![0; length];
    reader.read_exact(&mut report).expect("the report");
    report
}

#[test]
fn a_click_sends_what_the_window_shows_and_the_receipt_comes() {
    let (session, inbox) = (session(), FakeInbox::new());
    let mut h = app(&session);
    h.state().app_mut().use_report_inbox(inbox.address());
    open(&mut h);
    write(&mut h, "Title", "The view is empty");
    let person = CallContext::local();
    while_drawn(&mut h, session.served().reports().set(&person, sw_api::sw_api_types::cut_text("log"), false)).expect("a part");
    h.run_steps(LOOKED_AT);
    assert!(inbox.is_empty(), "nothing leaves by itself");

    press(&mut h, SEND);
    until(&mut h, "it is on its way", |h| h.query_by_label(SENDING).is_some());
    let sent = vhrd_report::read(&inbox.taken()).expect("it reads back");
    assert!(text(part(&sent, "words")).contains("The view is empty"));
    assert!(part(&sent, "log").is_none(), "a part switched off stays here");
    assert!(is_off(&h, SENDING), "not twice at a time");
    let second = while_drawn(&mut h, session.served().reports().send(&person));
    assert_eq!(refusal(second), ReportError::NotNow);
    inbox.answer(CREATED);
    until(&mut h, "the receipt", |h| h.query_by_label_contains(RECEIPT).is_some());
    assert!(is_off(&h, SEND), "it is sent once");
    assert!(inbox.is_empty(), "nothing is repeated");

    close(&mut h);
    assert!(!texts(&h).contains("Your report is kept"), "what was sent is not lost");
    open(&mut h);
    assert_eq!(title(&h).unwrap_or_default(), "", "a new report");
}

#[test]
fn a_failure_says_what_to_do_and_loses_nothing() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let file = folder.path().join("report.zip");
    let (session, inbox) = (session(), FakeInbox::new());
    let mut h = app(&session);
    h.state().app_mut().use_picker(Arc::new(Answers::new(file.clone())));
    h.state().app_mut().use_report_inbox(inbox.address());
    open(&mut h);
    write(&mut h, "Title", "The view is empty");
    h.run_steps(LOOKED_AT);
    let ends: [(&[u8], SendError, &str); 6] = [
        (
            b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n",
            SendError::Unavailable,
            "It may have arrived",
        ),
        (b"HTTP/1.1 413 Content Too Large\r\nContent-Length: 0\r\n\r\n", SendError::TooLarge, "too large"),
        (
            b"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\n\r\n",
            SendError::Full,
            "takes no more reports now",
        ),
        (b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n", SendError::Refused, "does not take it"),
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\n<html>",
            SendError::NoReceipt,
            "without a receipt number",
        ),
        (SILENCE, SendError::Unanswered, "It may have arrived"),
    ];
    for (answer, why, said) in ends {
        inbox.answer(answer);
        let refused = while_drawn(&mut h, session.served().reports().send(&CallContext::local()));
        assert_eq!(refusal(refused), ReportError::NotSent { why });
        assert!(!inbox.taken().is_empty(), "it was sent once");
        h.run_steps(2);
        assert!(texts(&h).contains(said), "{why:?}: {}", texts(&h));
        assert!(!is_off(&h, SEND) && !is_off(&h, SAVE), "{why:?}: both ways stay");
        assert_eq!(title(&h).as_deref(), Some("The view is empty"));
    }
    assert!(inbox.is_empty(), "nothing is repeated");
    press(&mut h, SAVE);
    until(&mut h, "the file", |h| h.query_by_label_contains("Saved as").is_some());
    assert!(text(part(&vhrd_report::read_file(&file).expect("it reads back"), "words")).contains("The view is empty"));
}

#[test]
fn without_a_connection_nothing_is_sent() {
    let session = session();
    let mut h = app(&session);
    // the near end of a connection holds its port and takes no other, so nobody answers there
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port of this machine");
    let held = TcpStream::connect(listener.local_addr().expect("its address")).expect("a connection");
    let nobody = address(held.local_addr().expect("its address").port());
    h.state().app_mut().use_report_inbox(nobody);
    open(&mut h);
    write(&mut h, "Title", "The view is empty");
    h.run_steps(LOOKED_AT);
    press(&mut h, SEND);
    until(&mut h, "why not", |h| h.query_by_label_contains("Not sent: no connection").is_some());
    let refused = while_drawn(&mut h, session.served().reports().send(&CallContext::local()));
    assert_eq!(refusal(refused), ReportError::NotSent { why: SendError::Offline });
}

/// The person sends the draft of an agent and closes it before the inbox answers.
#[test]
fn a_report_closed_on_its_way_still_gets_its_receipt() {
    let (session, inbox) = (session(), FakeInbox::new());
    let mut h = app(&session);
    h.state().app_mut().use_report_inbox(inbox.address());
    let agent = agent(&session);
    let id = fill(&mut h, &session, &agent, "Empty view").expect("the window opens");
    until(&mut h, "the report window", is_open);
    h.run_steps(LOOKED_AT);
    press(&mut h, SEND);
    inbox.taken();
    close(&mut h);
    until(&mut h, "it says so", |h| h.query_by_label_contains("Your report is on its way").is_some());
    inbox.answer(CREATED);
    until(&mut h, "the receipt", |h| h.query_by_label_contains(RECEIPT).is_some());
    assert_eq!(outcome(&session, &agent, id), DraftOutcome::Sent);
    open(&mut h);
    assert!(is_off(&h, SEND), "it is sent once");
    assert!(texts(&h).contains(&format!("Sent. Receipt number {RECEIPT}")), "to copy: {}", texts(&h));
}
