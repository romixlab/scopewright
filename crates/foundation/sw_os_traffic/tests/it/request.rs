//! A request goes through its arguments and back, and nothing else is taken for one.

use std::ffi::OsString;
use sw_os_traffic::{
    BUFFER_MAX, CardName, FilterStep, Reach, Refused, Request, RequestError, SNAP_MAX, SOURCES_MAX, STEPS_MAX, Source, Times,
};
use ww_si::Bytes;

/// What the words of `line` ask for.
fn asked(line: &str) -> Result<Request, RequestError> {
    Request::from_args(line.split_whitespace().map(OsString::from))
}

#[test]
fn a_request_comes_back_from_its_arguments() {
    let step = FilterStep { code: 40, jump_true: 1, jump_false: 255, value: u32::MAX };
    let whole = Request {
        sources: vec![Source::Card(CardName::new("eth0.7").expect("a name")), Source::Usb(3)],
        snap: Bytes::new(96),
        buffer: BUFFER_MAX,
        filter: Some(vec![step; STEPS_MAX]),
        times: Times::Card,
        reach: Reach::All,
    };
    for request in [whole, Request::new(vec![Source::Usb(0)])] {
        assert_eq!(Request::from_args(request.to_args().into_iter().map(OsString::from)), Ok(request));
    }
}

#[test]
fn a_request_of_a_source_alone_keeps_whole_packets() {
    let request = asked("--card lo").expect("a request");
    assert_eq!(
        (request.snap, request.filter, request.times, request.reach),
        (SNAP_MAX, None, Times::Kernel, Reach::Own)
    );
}

#[test]
fn anything_else_is_refused_with_its_reason() {
    let refused = [
        ("", RequestError::NoSource),
        ("--snap 96", RequestError::NoSource),
        ("--card", RequestError::NoValue("--card")),
        ("--write /etc/passwd", RequestError::Unknown),
        ("lo", RequestError::Unknown),
        ("--card=lo", RequestError::Unknown),
        ("--card ../lo", RequestError::BadValue("--card")),
        ("--card ..", RequestError::BadValue("--card")),
        ("--card sixteen_letters_", RequestError::BadValue("--card")),
        ("--usb -1", RequestError::BadValue("--usb")),
        ("--usb 65536", RequestError::BadValue("--usb")),
        ("--card lo --snap 0", RequestError::BadValue("--snap")),
        ("--card lo --snap 262145", RequestError::BadValue("--snap")),
        ("--card lo --buffer 268435457", RequestError::BadValue("--buffer")),
        ("--card lo --snap 1 --snap 2", RequestError::Twice("--snap")),
        ("--card lo --times now", RequestError::BadValue("--times")),
        ("--card lo --filter 6:0:0", RequestError::BadValue("--filter")),
        ("--card lo --filter 6:0:0:1:2", RequestError::BadValue("--filter")),
        ("--card lo --filter 6:0:0:1,", RequestError::BadValue("--filter")),
        ("--card lo --reach far", RequestError::BadValue("--reach")),
        ("--card lo --promiscuous yes", RequestError::Unknown),
    ];
    for (line, reason) in refused {
        assert_eq!(asked(line), Err(reason), "{line}");
    }
    assert_eq!(asked(&"--card lo ".repeat(SOURCES_MAX + 1)), Err(RequestError::TooManySources));
    let long = vec!["6:0:0:1"; STEPS_MAX + 1].join(",");
    assert_eq!(asked(&format!("--card lo --filter {long}")), Err(RequestError::BadValue("--filter")));
}

#[cfg(unix)]
#[test]
fn a_name_that_is_no_text_is_refused() {
    use std::os::unix::ffi::OsStringExt as _;
    let args = [OsString::from("--card"), OsString::from_vec(vec![0xff])];
    assert_eq!(Request::from_args(args), Err(RequestError::BadValue("--card")));
}

#[test]
fn an_exit_code_tells_why_there_is_no_capture() {
    for refused in Refused::ALL {
        assert_eq!(Refused::of_code(refused.code().into()), Some(refused));
    }
    assert_eq!(Refused::of_code(0), None, "it was stopped");
    assert_eq!([126, 127].map(Refused::of_code), [Some(Refused::Rights); 2], "nobody gave the right");
    assert_eq!(Refused::of_code(101), Some(Refused::Failed));
}
