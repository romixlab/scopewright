//! Display filters: what passes, and what is refused where.

use crate::{DATAGRAM, frame, fuzzed};
use std::path::Path;
use sw_net::{Filter, FilterError, Line};
use sw_net_items::{Frame, LinkType};
use ww_api::prelude::MaxLen;

/// A datagram with the IP options 01 01 01 00, an echo request over IPv6 and a TCP SYN with a segment size, each after
/// the three bytes the target `dissect` takes first.
const OPTIONS: &[u8] = include_bytes!("../../../../../fuzz/corpus/dissect/udp_options");
const IPV6: &[u8] = include_bytes!("../../../../../fuzz/corpus/dissect/ipv6_ping");
const SYN: &[u8] = include_bytes!("../../../../../fuzz/corpus/dissect/tcp_syn");

fn passes(filter: &str) -> bool {
    passes_of(&DATAGRAM, filter)
}

fn passes_of(data: &[u8], filter: &str) -> bool {
    let read = Filter::parse(filter).unwrap_or_else(|error| panic!("{filter}: {error}"));
    read.passes(&frame(data), &[])
}

/// Checks that the datagram passes each of `these` and none of `those`.
fn check(these: &[&str], those: &[&str]) {
    for filter in these {
        assert!(passes(filter), "{filter} passes");
    }
    for filter in those {
        assert!(!passes(filter), "{filter} does not pass");
    }
}

/// Where the filter `text` is wrong, and why.
fn wrong(text: &str) -> (u32, String) {
    match Filter::parse(text) {
        Err(FilterError::Wrong { at, why }) => (at.get(), why),
        other => panic!("{text}: {other:?}"),
    }
}

#[test]
fn a_text_is_compared_in_quotes() {
    let noted = Frame {
        interface_name: Some(MaxLen::new("eth0").expect("short")),
        comment: Some(MaxLen::new("a \"b\" \\\nnext").expect("short")),
        ..frame(&DATAGRAM)
    };
    let passes = |text: &str| Filter::parse(text).unwrap_or_else(|error| panic!("{text}: {error}")).passes(&noted, &[]);
    for text in [
        r#"frame.interface_name == "eth0""#,
        r#"frame.interface_name != "eth1" and udp"#,
        r#"frame.interface_name in {"en0", "eth0"}"#,
        r#"frame.interface_name contains "th""#,
        r#"(frame.comment=="a \"b\" \\\nnext")"#,
        r#"frame.comment contains """#,
    ] {
        assert!(passes(text), "{text} passes");
    }
    for text in [r#"frame.interface_name == "ETH0""#, r#"frame.comment contains "c""#] {
        assert!(!passes(text), "{text} does not pass");
    }
    check(&["not frame.comment"], &["frame.interface_name", r#"frame.interface_name != "eth0""#]);
    assert_eq!(wrong("frame.interface_name == eth0"), (24, "a text in quotes is expected, as \"eth0\"".to_owned()));
    assert_eq!(wrong(r#"frame.comment == "a\""#), (17, "this quote is never closed".to_owned()));
}

#[test]
fn a_comparison_passes_by_the_field_and_by_the_name_it_shares() {
    check(
        &[
            "",
            "udp",
            "frame",
            "udp.port == 53",
            "udp.port==5000",
            "udp.srcport > 0x35",
            "frame.number eq 3",
            "udp.port != 80",
            "ip.flags",
            "ip.flags.df",
            "ip.flags.df == 1",
            "ip.flags.mf == false",
        ],
        &[
            "tcp",
            "tcp.port == 53",
            "udp.port != 53",
            "udp.length < 12",
            "ip.flags.mf",
            "ip.flags.df == 0",
            "frame.len >= 47",
        ],
    );
}

#[test]
fn each_comparison_has_a_sign_and_a_word() {
    check(
        &[
            "udp.length == 12",
            "udp.length eq 12",
            "udp.length != 13",
            "udp.length ne 13",
            "udp.length < 13",
            "udp.length lt 13",
            "udp.length > 11",
            "udp.length gt 11",
            "udp.length <= 12",
            "udp.length le 12",
            "udp.length >= 12",
            "udp.length ge 12",
        ],
        &[
            "udp.length < 12",
            "udp.length gt 12",
            "udp.length <= 11",
            "udp.length ge 13",
            "udp.length ne 12",
        ],
    );
}

#[test]
fn a_field_that_is_missing_passes_no_comparison_but_its_opposite_does() {
    check(
        &[
            "not tcp.port == 80",
            "not tcp.port != 80",
            "!tcp",
            "not tcp.port in {80}",
            "not ip.flags.mf",
        ],
        &[
            "tcp.port == 80",
            "tcp.port != 80",
            "tcp.port < 80",
            "tcp.port in {0..65535}",
            "tcp.options contains 02",
        ],
    );
}

#[test]
fn not_binds_before_and_and_and_before_or() {
    check(
        &[
            "udp or tcp and tcp",
            "tcp and tcp or udp",
            "not tcp or udp",
            "not udp.port == 80 and ip",
            "udp && ip && eth",
            "tcp || arp || udp",
            "!(tcp||arp)&&udp",
            "not not udp",
            "!!udp",
            "not(tcp)",
            "((udp))",
        ],
        &[
            "(udp or tcp) and tcp",
            "not (tcp or udp)",
            "udp and ip and tcp",
            "!udp || tcp",
            "not tcp and tcp",
        ],
    );
}

#[test]
fn addresses_and_networks_compare() {
    check(
        &[
            "ip.src == 192.0.2.1",
            "ip.addr == 192.0.2.2",
            "ip.addr != 192.0.2.3",
            "ip.addr == 192.0.2.0/24",
            "ip.addr == 192.0.2.77/24",
            "ip.src == 192.0.2.0/31",
            "ip.addr == 0.0.0.0/0",
            "ip.dst == 192.0.2.2/32",
            "ip.addr != 198.51.100.0/24",
            "ip.src < 192.0.2.2",
            "eth.src == 02:00:00:00:00:01",
            "eth.addr == 02-00-00-00-00-02",
            "eth.dst contains 00:02",
        ],
        &[
            "ip.src == 192.0.2.2",
            "ip.addr != 192.0.2.1",
            "ip.dst == 192.0.2.0/31",
            "ip.addr == 192.0.3.0/24",
            "ip.addr != 192.0.2.0/24",
            "ipv6.addr == ::/0",
            "eth.addr == 02:00:00:00:00:03",
            "eth.dst contains 02:02",
        ],
    );
}

#[test]
fn addresses_of_ipv6_compare() {
    for (filter, does_pass) in [
        ("ipv6.src == 2001:db8::1", true),
        ("ipv6.src == 2001:0DB8:0:0:0:0:0:1", true),
        ("ipv6.addr == 2001:db8::/32", true),
        ("ipv6.src == 2001:db8::/127", true),
        ("ipv6.dst == 2001:db8::/127", false),
        ("ipv6.dst == 2001:db8::2/127", true),
        ("ipv6.addr in {2001:db8::2..2001:db8::9}", true),
        ("ipv6.addr != 2001:db8::1", false),
        ("ip.addr == 0.0.0.0/0", false),
    ] {
        assert_eq!(passes_of(&IPV6[3..], filter), does_pass, "{filter}");
    }
}

#[test]
fn bytes_are_looked_for_in_a_row() {
    for (data, filter, does_pass) in [
        (OPTIONS, "ip.options contains 01:00", true),
        (OPTIONS, "ip.options contains 00", true),
        (OPTIONS, "ip.options contains 00:01", false),
        (OPTIONS, "ip.options contains 01:01:01:00:00", false),
        (OPTIONS, "ip.options == 01:01:01:00", true),
        (OPTIONS, "ip.options == 01:01", false),
        (SYN, "tcp.options contains 02:04", true),
        (SYN, "tcp.options contains 04:02", false),
    ] {
        assert_eq!(passes_of(&data[3..], filter), does_pass, "{filter}");
    }
}

#[test]
fn a_set_holds_values_and_ranges_with_their_ends() {
    check(
        &[
            "udp.port in {53}",
            "udp.port in {80, 443, 5000}",
            "udp.port in{80,53..60}",
            "udp.port in { 50 .. 53 }",
            "udp.srcport in {0x1388..5001}",
            "ip.src in {198.51.100.0/24, 192.0.2.0/24}",
            "ip.src in {192.0.2.1..192.0.2.9}",
            "eth.src in {02:00:00:00:00:00..02:00:00:00:00:01}",
            "udp.port in {53} and ip.src in {192.0.2.1}",
        ],
        &[
            "udp.port in {80, 443}",
            "udp.port in {54..4999, 5001..65535}",
            "ip.src in {192.0.2.2..192.0.2.9}",
        ],
    );
}

#[test]
fn a_filter_that_does_not_run_says_where() {
    for (text, place) in [
        ("  udp.prot == 1", 2),
        ("\u{a0}udp.prot == 1", 2),
        ("udp.port == x", 12),
        ("udp.port == ü", 12),
        ("udp.port ==", 11),
        ("udp == 1", 4),
        ("ip.flags == 1", 9),
        ("udp.port 53", 9),
        ("udp.port == 53 54", 15),
        ("udp.port == 1..5", 13),
        ("udp and", 7),
        ("udp and and tcp", 8),
        ("or udp", 0),
        ("not", 3),
        ("  (udp", 2),
        ("(udp == 1)", 5),
        ("(udp.port == 1 2)", 15),
        ("()", 1),
        ("udp)", 3),
        ("udp andtcp", 4),
        ("udp.port in 53", 12),
        ("udp.port in {}", 13),
        ("udp.port in {53", 15),
        ("udp.port in {53 54}", 16),
        ("udp.port in {53,}", 16),
        ("udp.port in {60..50}", 13),
        ("ip.src in {192.0.2.0/24..192.0.3.0}", 11),
    ] {
        assert_eq!(wrong(text).0, place, "{text}: {:?}", wrong(text));
    }
}

#[test]
fn a_value_of_another_kind_is_refused_with_what_is_expected() {
    for (text, place, expected) in [
        ("udp.port == 192.0.2.1", 12, "a whole number"),
        ("udp.port == 18446744073709551616", 12, "a whole number"),
        ("ip.flags.df == 2", 15, "a yes or no"),
        ("ip.src == 53", 10, "an IPv4 address"),
        ("ip.src == 2001:db8::1", 10, "an IPv4 address"),
        ("ip.src == 192.0.2.0/33", 10, "an IPv4 address"),
        ("ipv6.src == 192.0.2.1", 12, "an IPv6 address"),
        ("ipv6.src == ::/129", 12, "an IPv6 address"),
        ("eth.src == 02:00", 11, "a MAC address"),
        ("tcp.options contains 2", 21, "bytes"),
        ("tcp.options contains 02:4", 21, "bytes"),
        ("udp.port contains 35", 9, "contains looks in texts, bytes"),
        ("ip.src in {192.0.2.1, 53}", 22, "an IPv4 address"),
    ] {
        let (at, why) = wrong(text);
        assert_eq!(at, place, "{text}: {why}");
        assert!(why.starts_with(expected), "{text}: {why}");
    }
}

#[test]
fn a_pattern_is_not_run_yet() {
    for (text, place) in [("udp.port matches 5", 9), ("udp and eth.src ~ x", 16)] {
        let refused = Filter::parse(text).expect_err(text);
        assert!(matches!(refused, FilterError::NotYet { at, .. } if at.get() == place), "{text}: {refused:?}");
    }
}

#[test]
fn a_filter_past_a_limit_is_refused_where_it_passes_it() {
    assert!(passes(&format!("{}udp", " ".repeat(1021))), "1,024 bytes");
    assert_eq!(wrong(&format!("{}udp", " ".repeat(1022))).0, 1024);

    assert!(passes(&format!("{}udp{}", "(".repeat(32), ")".repeat(32))), "32 deep");
    assert_eq!(wrong(&format!("{}udp{}", "(".repeat(33), ")".repeat(33))).0, 32);
    assert!(passes(&format!("{}udp", "!".repeat(32))), "32 deep");
    assert_eq!(wrong(&format!("{}udp", "!".repeat(1000))).0, 32);

    assert!(passes(&format!("udp{}", "||udp".repeat(127))), "128 comparisons");
    assert_eq!(wrong(&format!("udp{}", "||udp".repeat(128))).0, 640);
    assert!(passes(&format!("udp.port in {{53{}}}", ",1".repeat(127))), "128 values");
    assert_eq!(wrong(&format!("udp.port in {{53{}}}", ",1".repeat(128))).0, 270);
}

#[test]
fn the_corpus_of_net_filter_is_read() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/net_filter");
    let (mut passing, mut refused) = (0, 0);
    for entry in std::fs::read_dir(&folder).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        match fuzzed::check(&std::fs::read(&path).expect("a file of the corpus")) {
            Some(true) => passing += 1,
            Some(false) => {}
            None => refused += 1,
        }
    }
    assert!(passing > 0, "no frame passes in {}", folder.display());
    assert!(refused > 0, "no filter is refused in {}", folder.display());
}

#[test]
fn the_flags_of_tcp_compare_as_one_number_and_each_by_itself() {
    let (_, syn) = SYN.split_at(3);
    for filter in ["tcp.flags == 0x02", "tcp.flags", "tcp.flags.syn", "tcp.flags.ack == 0"] {
        assert!(passes_of(syn, filter), "{filter} passes");
    }
    for filter in ["tcp.flags == 0x12", "tcp.flags != 2", "tcp.flags.ack"] {
        assert!(!passes_of(syn, filter), "{filter} does not pass");
    }
}

/// A stalled answer of device 5 on bus 1, after the three bytes the target `dissect` takes first.
const STALLED: &[u8] = include_bytes!("../../../../../fuzz/corpus/dissect/usb_stalled");

#[test]
fn a_number_below_zero_is_compared() {
    let stalled = Frame {
        link: LinkType::USB_LINUX_MMAPPED,
        ..frame(STALLED.get(3..).expect("a frame"))
    };
    let passes = |text: &str| Filter::parse(text).unwrap_or_else(|error| panic!("{text}: {error}")).passes(&stalled, &[]);
    for text in [
        "usb.urb_status == -32",
        "usb.urb_status < 0",
        "usb.urb_status in {-110, -71..-32}",
        r#"usb.addr == "host""#,
    ] {
        assert!(passes(text), "{text} passes");
    }
    for text in ["usb.urb_status == 0x20", "usb.urb_status > -32"] {
        assert!(!passes(text), "{text} does not pass");
    }
    assert_eq!(wrong("usb.urb_status == -x"), (18, "a whole number is expected, as 53, -4 or 0x35".to_owned()));
    let line = Line::of(&stalled);
    assert_eq!((line.source.as_str(), line.destination.as_str()), ("1.5.0", "host"));
    assert_eq!((line.protocol.as_str(), line.info.as_str()), ("USB", "control in, complete, stalled (EPIPE), 0 B"));
}
