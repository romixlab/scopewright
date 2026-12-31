//! Which path of a link may be opened.

use sw_address::{PathRefused as No, System, check_path};

#[test]
fn a_whole_path_of_a_project_may_be_opened_on_its_system() {
    for path in [
        "/home/ann/bench.wwt",
        "/home/ann/Спад 3,3 В.wwt",
        "/tmp/a.b.WWT",
        "/home/dev/bench.wwt",
        "/x/nul.wwt",
        "/a//b.wwt",
    ] {
        assert_eq!(check_path(path, System::Unix), Ok(()), "{path}");
    }
    for path in [
        r"C:\Users\ann\bench.wwt",
        "d:/bench.wwt",
        r"C:\console\com10.wwt",
        r"C:\COM\lpt.wwt",
    ] {
        assert_eq!(check_path(path, System::Windows), Ok(()), "{path}");
    }
}

#[test]
fn another_computer_is_refused_on_both_systems() {
    for path in [
        r"\\server\share\a.wwt",
        "//server/share/a.wwt",
        r"/\server\share\a.wwt",
        r"\/server/a.wwt",
    ] {
        for system in [System::Unix, System::Windows] {
            assert_eq!(check_path(path, system), Err(No::Network), "{path}");
        }
    }
}

#[test]
fn devices_and_pipes_are_refused() {
    for path in [
        r"\\.\pipe\a.wwt",
        r"\\?\C:\a.wwt",
        r"\\?\UNC\server\share\a.wwt",
        "//./pipe/a.wwt",
        r"\??\C:\a.wwt",
        r"C:\nul.wwt",
        r"C:\a\CON\b.wwt",
        r"C:\com1 .wwt",
        r"C:\LPT².wwt",
        r"C:\conin$.wwt",
    ] {
        assert_eq!(check_path(path, System::Windows), Err(No::Device), "{path}");
    }
    for path in ["/dev/shm/a.wwt", "/proc/self/fd/3.wwt", "/sys/a.wwt"] {
        assert_eq!(check_path(path, System::Unix), Err(No::Device), "{path}");
    }
}

#[test]
fn a_path_that_hides_where_it_leads_is_refused() {
    let unix = |path: &str| check_path(path, System::Unix);
    assert_eq!(unix("bench.wwt"), Err(No::NotWhole));
    assert_eq!(unix("~/bench.wwt"), Err(No::NotWhole));
    assert_eq!(unix("https://example.org/a.wwt"), Err(No::NotWhole));
    assert_eq!(unix("file:///home/ann/a.wwt"), Err(No::NotWhole));
    assert_eq!(unix(r"C:\a.wwt"), Err(No::NotWhole));
    assert_eq!(unix("/home/ann/../bob/a.wwt"), Err(No::Steps));
    assert_eq!(unix("/./dev/a.wwt"), Err(No::Steps));
    assert_eq!(unix("/home/\u{202e}tww.a.wwt"), Err(No::Hidden));
    assert_eq!(unix("/home/a\n.wwt"), Err(No::Hidden));
    assert_eq!(unix(&format!("/{}.wwt", "a".repeat(1024))), Err(No::TooLong));
    let windows = |path: &str| check_path(path, System::Windows);
    assert_eq!(windows("/home/ann/a.wwt"), Err(No::NotWhole));
    assert_eq!(windows("C:a.wwt"), Err(No::NotWhole));
    assert_eq!(windows(r"C:\a\..\b.wwt"), Err(No::Steps));
    assert_eq!(windows(r"C:\a.txt:b.wwt"), Err(No::Stream));
}

#[test]
fn only_a_project_file_is_opened() {
    for path in [
        "/",
        "/etc/passwd",
        "/home/ann/.wwt",
        "/home/ann/bench.wwt/",
        "/home/ann/bench.wwt.exe",
        "/home/ann/й",
    ] {
        assert_eq!(check_path(path, System::Unix), Err(No::NoProject), "{path}");
    }
}
