//! Filters, run on made packets by an interpreter of the kernel's steps.

use crate::steps::{Packet, keeps};
use sw_os_traffic::{FILTER_TEXT_MAX, filter};

/// An IPv4 packet from 10.0.0.1 to 192.168.1.2 of `protocol`, its header 4 bytes longer than the least, with these ports.
fn v4(protocol: u8, (source, destination): (u16, u16)) -> Packet {
    let mut net = vec![
        0x46, 0, 0, 32, 0, 0, 0, 0, 64, protocol, 0, 0, 10, 0, 0, 1, 192, 168, 1, 2, 1, 1, 1, 0,
    ];
    net.extend(source.to_be_bytes());
    net.extend(destination.to_be_bytes());
    Packet { kind: 0x0800, net }
}

/// The same of IPv6, from fd00::1 to fd00:0:0:1::2.
fn v6(protocol: u8, (source, destination): (u16, u16)) -> Packet {
    let mut net = vec![0x60, 0, 0, 0, 0, 4, protocol, 64];
    for last in [[0, 0, 0, 1], [0, 1, 0, 2]] {
        let [_, subnet, _, host] = last;
        net.extend([0xfd, 0, 0, 0, 0, 0, 0, subnet, 0, 0, 0, 0, 0, 0, 0, host]);
    }
    net.extend(source.to_be_bytes());
    net.extend(destination.to_be_bytes());
    Packet { kind: 0x86dd, net }
}

/// The question who has 10.0.0.9, from 10.0.0.1.
fn arp() -> Packet {
    let mut net = vec![0, 1, 8, 0, 6, 4, 0, 1];
    net.extend([2, 0, 0, 0, 0, 1, 10, 0, 0, 1, 0, 0, 0, 0, 0, 0, 10, 0, 0, 9]);
    Packet { kind: 0x0806, net }
}

/// Which of these `text` keeps: TCP from 1000 to 443, UDP from 53 to 6005, the same TCP of IPv6, ARP, ICMP.
fn kept(text: &str) -> [bool; 5] {
    let steps = filter(text).expect("a filter").expect("it has words");
    [v4(6, (1000, 443)), v4(17, (53, 6005)), v6(6, (1000, 443)), arp(), v4(1, (443, 443))].map(|packet| keeps(&steps, &packet))
}

#[test]
fn protocols() {
    let (yes, no) = (true, false);
    assert_eq!(kept("ip"), [yes, yes, no, no, yes]);
    assert_eq!(kept("ip6"), [no, no, yes, no, no]);
    assert_eq!(kept("arp"), [no, no, no, yes, no]);
    assert_eq!(kept("tcp"), [yes, no, yes, no, no]);
    assert_eq!(kept("udp"), [no, yes, no, no, no]);
    assert_eq!(kept("icmp"), [no, no, no, no, yes]);
    assert_eq!(kept("proto 1"), kept("icmp"));
    assert_eq!(kept("icmp6"), [no; 5]);
}

#[test]
fn ports() {
    let (yes, no) = (true, false);
    assert_eq!(kept("port 443"), [yes, no, yes, no, no], "ICMP has no ports");
    assert_eq!(kept("src port 443"), [no; 5]);
    assert_eq!(kept("dst port 443"), [yes, no, yes, no, no]);
    assert_eq!(kept("udp port 443"), [no; 5]);
    assert_eq!(kept("portrange 6000-6005"), [no, yes, no, no, no]);
    assert_eq!(kept("portrange 6006-65535"), [no; 5]);
    // a later piece of a packet has other bytes where the ports were
    let mut piece = v4(6, (1000, 443));
    piece.net[7] = 1;
    let steps = filter("port 443").expect("a filter").expect("it has words");
    assert!(!keeps(&steps, &piece));
}

#[test]
fn addresses() {
    let (yes, no) = (true, false);
    assert_eq!(kept("host 10.0.0.1"), [yes, yes, no, yes, yes]);
    assert_eq!(kept("dst host 10.0.0.1"), [no; 5]);
    assert_eq!(kept("dst host 10.0.0.9"), [no, no, no, yes, no]);
    assert_eq!(kept("src net 10.0.0.0/8"), [yes, yes, no, yes, yes]);
    assert_eq!(kept("net 192.168.1.0/30"), [yes, yes, no, no, yes]);
    assert_eq!(kept("net 0.0.0.0/0"), [yes, yes, no, yes, yes]);
    assert_eq!(kept("host fd00:0:0:1::2"), [no, no, yes, no, no]);
    assert_eq!(kept("src net fd00::/64"), [no, no, yes, no, no]);
    assert_eq!(kept("dst net fd00::/64"), [no; 5]);
    assert_eq!(kept("dst net fd00::/63"), [no, no, yes, no, no]);
}

#[test]
fn conditions_are_joined_and_and_binds_closer_than_or() {
    let (yes, no) = (true, false);
    assert_eq!(kept("not port 443"), [no, yes, no, yes, yes]);
    assert_eq!(kept("arp or tcp and ip6"), [no, no, yes, yes, no]);
    assert_eq!(kept("(arp || tcp) && !ip6"), [yes, no, no, yes, no]);
    assert_eq!(kept("not not udp"), kept("udp"));
}

#[test]
fn a_long_filter_jumps_over_all_of_it() {
    let text = format!("tcp or {}", vec!["port 1"; 50].join(" or "));
    assert_eq!(kept(&text), kept("tcp"));
    let text = format!("tcp and not ({})", vec!["port 1"; 50].join(" or "));
    assert_eq!(kept(&text), kept("tcp"));
}

#[test]
fn an_empty_filter_lets_all_through() {
    assert_eq!(filter(" \t"), Ok(None));
}

#[test]
fn what_is_wrong_is_told_with_its_place() {
    let told = |text: &str| {
        let error = filter(text).expect_err(text);
        (error.at.get(), error.why)
    };
    assert_eq!(told("port").0, 4);
    assert_eq!(told("tcp prot 80").0, 4);
    assert_eq!(told("tcp and").1, "the filter ends where it needs a condition");
    assert_eq!(told("host example.org").1, "\"example.org\" is not an IP address: names are not looked up");
    assert_eq!(told("port 70000").0, 5);
    assert_eq!(told("net 10.0.0.0/33").0, 4);
    assert_eq!(told("portrange 9-8").0, 10);
    assert_eq!(told("(tcp udp)").0, 5);
    assert_eq!(told("src proto 6").0, 4);
    assert!(filter(&"(".repeat(FILTER_TEXT_MAX)).is_err());
    assert!(filter(&"a".repeat(FILTER_TEXT_MAX + 1)).is_err());
    assert!(filter(&vec!["port 1"; 100].join(" or ")).expect_err("too many steps").why.contains("steps"));
}
