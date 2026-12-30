//! The captures of the tests as tshark reads them, where it is installed.

use crate::captures::{Capture, all};
use crate::fuzzed::Read;
use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;

/// What tshark is asked for of each packet.
const FIELDS: [&str; 5] = ["frame.time_epoch", "frame.len", "frame.cap_len", "frame.interface_id", "data.data"];
/// Bytes of an Ethernet header.
const ETHERNET: usize = 14;

/// The packets of `file` as tshark tells them, a line each; `None` where it is not installed.
fn told(file: &Path) -> Option<Vec<String>> {
    let mut tshark = Command::new("tshark");
    // the settings of whoever runs the tests change nothing
    let settings = Path::new(env!("CARGO_TARGET_TMPDIR")).join("tshark_settings");
    tshark.env("WIRESHARK_CONFIG_DIR", settings).env("LC_ALL", "C");
    tshark.args(["-n", "-T", "fields"]);
    for field in FIELDS {
        tshark.args(["-e", field]);
    }
    let output = match tshark.arg("-r").arg(file).output() {
        Ok(output) => output,
        Err(error) if error.kind() == ErrorKind::NotFound => return None,
        Err(error) => panic!("tshark does not start: {error}"),
    };
    // of a file that is cut it tells the packets before the cut, then fails
    let text = String::from_utf8(output.stdout).expect("text");
    Some(text.lines().map(str::to_owned).collect())
}

/// The nanoseconds of `seconds`, a decimal number; `None` for an empty one.
fn nanos(seconds: &str) -> Option<i64> {
    if seconds.is_empty() {
        return None;
    }
    let (whole, part) = seconds.split_once('.').unwrap_or((seconds, ""));
    let number = |digits: &str| digits.parse::<i64>().unwrap_or_else(|error| panic!("{seconds} is no time: {error}"));
    Some(number(whole) * 1_000_000_000 + number(&format!("{part:0<9}")))
}

/// Compares the line `told` with `packet`, the `nth` of `capture`.
fn compare(told: &str, packet: &Read, (capture, nth): (&Capture, usize)) {
    let name = format!("{}, packet {}: {told:?}", capture.name, nth + 1);
    let fields: Vec<&str> = told.split('\t').collect();
    let [time, length, kept, interface, data] = fields.as_slice() else {
        panic!("{name}: {} fields", fields.len())
    };
    assert_eq!(nanos(time), packet.time, "{name}");
    assert_eq!(*length, packet.length.to_string(), "{name}");
    assert_eq!(*kept, packet.data.len().to_string(), "{name}");
    // the older format has no interfaces
    if capture.is_one_section && !interface.is_empty() {
        assert_eq!(*interface, packet.interface.to_string(), "{name}");
    }
    let carried = packet.data.get(ETHERNET..).expect("an Ethernet frame");
    let hex: String = carried.iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(data.replace(':', ""), hex, "{name}");
}

#[test]
fn tshark_reads_the_same_packets() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("captures");
    std::fs::create_dir_all(&folder).expect("a folder");
    for capture in all() {
        let file = folder.join(&capture.name);
        std::fs::write(&file, &capture.file).expect("written");
        let Some(lines) = told(&file) else {
            println!("skipped: tshark missing");
            return;
        };
        assert_eq!(lines.len(), capture.packets.len(), "{}: {lines:?}", capture.name);
        for (nth, (line, packet)) in lines.iter().zip(&capture.packets).enumerate() {
            compare(line, packet, (&capture, nth));
        }
    }
}
