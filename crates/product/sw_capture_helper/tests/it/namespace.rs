//! Captures in a network namespace of the test's own, where a packet socket needs no right: its loopback, with packets the
//! test makes, and never a real card.
//!
//! Each test starts itself again in such a namespace. A PC that allows none skips it and says so.

use crate::helper::{Helper, Read, Stopped};
use std::net::UdpSocket;
use std::os::unix::process::ExitStatusExt as _;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use sw_net_items::LinkType;
use sw_os_traffic::Refused;

/// Set in the test that runs in the namespace.
const INSIDE: &str = "SW_CAPTURE_INSIDE";
/// Buffers with room for a ring and without: the packets come through it, or one by one from a plain socket.
const WAYS: [(&str, &str); 2] = [
    ("--buffer 2097152", "Packets come through a ring that the kernel shares. It has 2048 KiB."),
    (
        "--buffer 65536",
        "Packets are copied one by one from a plain socket. There is no ring: the buffer is too small for a ring.",
    ),
];
/// Bytes of a UDP packet in front of what it carries: the headers of Ethernet, IPv4 and UDP.
const HEADERS: usize = 14 + 20 + 8;

/// Runs `test`, which the test called `name` is, in a namespace of its own with a loopback that is on.
#[expect(clippy::print_stderr, reason = "a skipped test says so")]
fn inside(name: &str, test: impl FnOnce()) {
    if std::env::var_os(INSIDE).is_some() {
        assert!(run("ip", &["link", "set", "lo", "up"]), "loopback can't be turned on");
        return test();
    }
    if !run("unshare", &["-Urn", "ip", "link"]) {
        eprintln!("skipped: {name}: this PC allows no network namespace, or has no unshare or ip");
        return;
    }
    let this = std::env::current_exe().expect("this program");
    let mut again = Command::new("unshare");
    again
        .arg("-Urn")
        .arg(this)
        .args(["--exact", &format!("namespace::{name}"), "--nocapture"])
        .env(INSIDE, "1");
    assert!(again.status().expect("started").success(), "{name} failed in its namespace");
}

/// Runs `test` as [inside] does, once for each of the [`WAYS`] with the argument for it.
fn both_ways(name: &str, test: impl Fn(&str)) {
    inside(name, || WAYS.iter().for_each(|(buffer, _)| test(buffer)));
}

/// Whether `program` with `args` runs and ends well.
fn run(program: &str, args: &[&str]) -> bool {
    Command::new(program).args(args).output().is_ok_and(|output| output.status.success())
}

/// Two ends on loopback: the one that sends, joined to the one that takes.
fn ends() -> (UdpSocket, UdpSocket) {
    let to = UdpSocket::bind("127.0.0.1:0").expect("a port");
    let from = UdpSocket::bind("127.0.0.1:0").expect("a port");
    from.connect(to.local_addr().expect("an address")).expect("joined");
    (from, to)
}

/// Packets of a [flood]: far more than the pipe and a small buffer hold.
const FLOOD: usize = 5_000;

/// Sends [`FLOOD`] packets while nobody reads the capture, so that the helper waits and the kernel's buffer fills.
fn flood(from: &UdpSocket) {
    for _ in 0..FLOOD {
        from.send(&[0; 1_400]).expect("sent");
    }
}

/// What the packet carries behind its headers.
fn carried(packet: &Read) -> &[u8] {
    packet.data.get(HEADERS..).unwrap_or_default()
}

/// Now, in nanoseconds since 1970.
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("after 1970")
        .as_nanos()
        .try_into()
        .expect("before 2262")
}

#[test]
fn packets_come_once_each_with_the_kernels_time() {
    both_ways("packets_come_once_each_with_the_kernels_time", |buffer| {
        let (from, _to) = ends();
        let mut helper = Helper::start(&format!("--card lo {buffer}"));
        let lo = helper.reader.interfaces().first().expect("a source").clone();
        assert_eq!((lo.link, lo.name.expect("a name").kept.as_str()), (LinkType::ETHERNET, "lo"));
        assert!(lo.comment.expect("notes").kept.starts_with("Times are the kernel's.\n"));
        let before = now();
        for text in [&b"one"[..], b"two", b"three"] {
            from.send(text).expect("sent");
        }
        let read = helper.read_to(|packet| carried(packet) == b"three");
        assert_eq!(read.iter().map(carried).collect::<Vec<_>>(), [&b"one"[..], b"two", b"three"]);
        assert!(read.iter().all(|packet| (before..=now()).contains(&packet.at)), "{read:?} since {before}");
        assert!(read.is_sorted_by_key(|packet| packet.at));

        // what came before the stop is still written
        from.send(b"last").expect("sent");
        let Stopped { left, status, errors, .. } = helper.stop();
        assert_eq!(left.iter().map(carried).collect::<Vec<_>>(), [b"last"]);
        assert_eq!((status.code(), errors.as_str()), (Some(0), ""));
    });
}

#[test]
fn a_packet_is_cut_and_keeps_its_length() {
    both_ways("a_packet_is_cut_and_keeps_its_length", |buffer| {
        let (from, _to) = ends();
        let mut helper = Helper::start(&format!("--card lo --snap 50 {buffer}"));
        from.send(&[7; 1_000]).expect("sent");
        let read = helper.read_to(|_| true);
        let [packet] = read.as_slice() else { panic!("{read:?}") };
        assert_eq!((packet.data.len(), packet.length), (50, HEADERS as u32 + 1_000));
    });
}

#[test]
fn a_filter_lets_its_packets_through_alone() {
    both_ways("a_filter_lets_its_packets_through_alone", |buffer| {
        let (from, _to) = ends();
        // the byte behind the headers is an x: ldb [42]; jeq #'x', 0, 1; ret #-1; ret #0
        let filter = "48:0:0:42,21:0:1:120,6:0:0:4294967295,6:0:0:0";
        let mut helper = Helper::start(&format!("--card lo --filter {filter} {buffer}"));
        for text in [b"a1", b"x1", b"b2", b"x2"] {
            from.send(text).expect("sent");
        }
        let read = helper.read_to(|packet| carried(packet) == b"x2");
        assert_eq!(read.iter().map(carried).collect::<Vec<_>>(), [b"x1", b"x2"]);
    });
}

#[test]
fn a_filter_the_kernel_does_not_take_ends_it() {
    inside("a_filter_the_kernel_does_not_take_ends_it", || {
        // it jumps behind its end
        let output = crate::helper::command("--card lo --filter 21:9:9:0,6:0:0:0").output().expect("started");
        assert_eq!(output.status.code(), Some(Refused::Failed.code().into()));
        assert!(String::from_utf8_lossy(&output.stderr).contains("lo: the filter is not taken"));
    });
}

#[test]
fn every_packet_that_was_lost_is_counted() {
    both_ways("every_packet_that_was_lost_is_counted", |buffer| {
        let (from, _to) = ends();
        let mut helper = Helper::start(&format!("--card lo {buffer}"));
        flood(&from);
        // a read makes room, and the next packet that finds some says how many did not: they are sent until one comes through
        let is_through = AtomicBool::new(false);
        let (mut read, after) = std::thread::scope(|scope| {
            let sender = scope.spawn(|| {
                let mut sent = 0;
                while !is_through.load(Ordering::Relaxed) {
                    from.send(b"next").expect("sent");
                    sent += 1;
                    std::thread::sleep(Duration::from_millis(1));
                }
                sent
            });
            let read = helper.read_to(|packet| carried(packet) == b"next");
            is_through.store(true, Ordering::Relaxed);
            (read, sender.join().expect("sent"))
        });
        let stopped = helper.stop();
        read.extend(stopped.left);
        let lost: u64 = read.iter().map(|packet| packet.lost).sum();
        assert!(lost > 0, "all {FLOOD} found room");
        assert_eq!(read.len() as u64 + lost, FLOOD as u64 + after, "{lost} lost and {after} sent after");
        assert_eq!(stopped.lost, lost, "the sum at the end is the same");
    });
}

#[test]
fn packets_lost_after_the_last_one_read_are_counted() {
    both_ways("packets_lost_after_the_last_one_read_are_counted", |buffer| {
        let (from, _to) = ends();
        let helper = Helper::start(&format!("--card lo {buffer}"));
        // it reads nothing before the last packet is sent, so all losses come after the packets that found room
        helper.halt();
        flood(&from);
        helper.go_on();
        let Stopped { left, lost, .. } = helper.stop();
        let told: u64 = left.iter().map(|packet| packet.lost).sum();
        assert_eq!(left.len() as u64 + lost, FLOOD as u64);
        assert_eq!(told, 0, "no packet came after the losses");
        assert!(lost > 0, "all {FLOOD} found room");
    });
}

/// Makes the pair of cards `made0` and `made1`, joined by a cable, and turns them on.
fn pair() {
    for args in ["link add made0 type veth peer name made1", "link set made0 up", "link set made1 up"] {
        assert!(run("ip", &args.split(' ').collect::<Vec<_>>()), "{args}");
    }
}

#[test]
fn a_vlan_tag_the_card_took_off_is_back_in_its_place() {
    both_ways("a_vlan_tag_the_card_took_off_is_back_in_its_place", |buffer| {
        assert!(run("ip", &["link", "del", "made0"]) || !run("ip", &["link", "show", "made0"]), "no fresh start");
        pair();
        for args in [
            "link add link made0 name made0.7 type vlan id 7",
            "addr add 10.7.0.1/24 dev made0.7",
            "link set made0.7 up",
            "neigh add 10.7.0.2 lladdr 02:00:00:00:00:02 dev made0.7",
        ] {
            assert!(run("ip", &args.split(' ').collect::<Vec<_>>()), "{args}");
        }
        let mut helper = Helper::start(&format!("--card made1 {buffer}"));
        let from = UdpSocket::bind("10.7.0.1:0").expect("a port");
        from.send_to(b"tagged", "10.7.0.2:9").expect("sent");
        // the system sends packets of its own as well
        let read = helper.read_to(|packet| packet.data.ends_with(b"tagged"));
        let packet = read.last().expect("a packet");
        assert_eq!(packet.data.get(..6), Some(&[2, 0, 0, 0, 0, 2][..]), "the address it goes to");
        assert_eq!(packet.data.get(12..18), Some(&[0x81, 0, 0, 7, 8, 0][..]), "VLAN 7, then IPv4");
        assert_eq!(packet.length as usize, HEADERS + 4 + 6);
    });
}

#[test]
fn packets_for_others_are_asked_for_only_while_a_capture_wants_them() {
    inside("packets_for_others_are_asked_for_only_while_a_capture_wants_them", || {
        pair();
        let is_asked = || {
            let told = Command::new("ip").args(["-d", "link", "show", "made1"]).output().expect("told");
            String::from_utf8_lossy(&told.stdout).contains("promiscuity 1")
        };
        let own = Helper::start("--card made1");
        assert!(!is_asked(), "nobody asked");
        own.stop();
        let mut all = Helper::start("--card made1 --reach all");
        assert!(is_asked(), "the capture asks");
        let notes = all.reader.interfaces().first().expect("a source").comment.clone().expect("notes").kept;
        assert!(notes.contains("Packets for other computers are taken too"), "{notes}");
        // also of a program that had no time to take it back
        all.child.kill().expect("killed");
        all.child.wait().expect("ended");
        assert!(!is_asked(), "it is over with the capture");
    });
}

#[test]
fn nothing_is_left_of_its_rights() {
    inside("nothing_is_left_of_its_rights", || {
        let helper = Helper::start("--card lo");
        let status = std::fs::read_to_string(format!("/proc/{}/status", helper.child.id())).expect("told");
        let of = |name: &str| status.lines().find_map(|line| line.strip_prefix(name)).map(str::trim).expect("a line").to_owned();
        for set in ["CapInh:", "CapPrm:", "CapEff:", "CapBnd:", "CapAmb:"] {
            assert_eq!(of(set), "0000000000000000", "{set}");
        }
        assert_eq!((of("NoNewPrivs:"), of("Seccomp:")), ("1".to_owned(), "2".to_owned()));
    });
}

#[test]
fn it_ends_when_nobody_reads_it() {
    inside("it_ends_when_nobody_reads_it", || {
        let Helper { mut child, stdin, stdout, .. } = Helper::start("--card lo");
        drop(stdout);
        let status = child.wait().expect("ended");
        assert_eq!((status.code(), status.signal()), (Some(0), None));
        drop(stdin);
    });
}

#[test]
fn a_card_that_goes_away_is_told() {
    both_ways("a_card_that_goes_away_is_told", |buffer| {
        assert!(run("ip", &["link", "add", "made0", "type", "dummy"]), "no card made");
        let mut helper = Helper::start(&format!("--card made0 {buffer}"));
        assert!(run("ip", &["link", "del", "made0"]), "it stays");
        assert_eq!(helper.read_to(|_| false), []);
        let (status, errors) = helper.ended();
        assert_eq!(status.code(), Some(Refused::NoSource.code().into()), "{errors}");
        assert_eq!(errors, "scopewright-capture: the capture ended: the card is gone\n");
    });
}

#[test]
fn a_card_that_is_on_and_goes_away_is_told() {
    both_ways("a_card_that_is_on_and_goes_away_is_told", |buffer| {
        assert!(run("ip", &["link", "add", "made0", "type", "dummy"]), "no card made");
        assert!(run("ip", &["link", "set", "made0", "up"]), "it stays off");
        let mut helper = Helper::start(&format!("--card made0 {buffer}"));
        // the kernel wakes the helper as the card is turned off, and not again as it goes
        assert!(run("ip", &["link", "set", "made0", "down"]), "it stays on");
        assert!(run("ip", &["link", "del", "made0"]), "it stays");
        helper.read_to(|_| false);
        let (status, errors) = helper.ended();
        assert_eq!(status.code(), Some(Refused::NoSource.code().into()), "{errors}");
        assert_eq!(errors, "scopewright-capture: the capture ended: the card is gone\n");
    });
}

#[test]
fn a_capture_says_how_its_packets_come() {
    inside("a_capture_says_how_its_packets_come", || {
        for (buffer, how) in WAYS {
            let helper = Helper::start(&format!("--card lo {buffer}"));
            let notes = helper.reader.interfaces().first().expect("a source").comment.clone().expect("notes").kept;
            assert!(notes.lines().any(|line| line == how), "{notes}");
            helper.stop();
        }
        // a ring is as large as it says, whatever the system allows the buffer of a socket
        let helper = Helper::start("--card lo --buffer 67108864");
        let notes = helper.reader.interfaces().first().expect("a source").comment.clone().expect("notes").kept;
        assert_eq!(
            notes,
            "Times are the kernel's.\nPackets come through a ring that the kernel shares. It has 65536 KiB."
        );
        helper.stop();
    });
}

#[test]
fn what_a_card_gave_before_it_went_is_kept() {
    both_ways("what_a_card_gave_before_it_went_is_kept", |buffer| {
        assert!(run("ip", &["link", "del", "made0"]) || !run("ip", &["link", "show", "made0"]), "no fresh start");
        pair();
        for args in [
            "addr add 10.7.0.1/24 dev made0",
            "neigh add 10.7.0.2 lladdr 02:00:00:00:00:02 dev made0",
        ] {
            assert!(run("ip", &args.split(' ').collect::<Vec<_>>()), "{args}");
        }
        let mut helper = Helper::start(&format!("--card made1 {buffer}"));
        let from = UdpSocket::bind("10.7.0.1:0").expect("a port");
        from.send_to(b"the last", "10.7.0.2:9").expect("sent");
        assert!(run("ip", &["link", "del", "made0"]), "it stays");
        let read = helper.read_to(|_| false);
        assert!(read.iter().any(|packet| packet.data.ends_with(b"the last")), "{read:?}");
        assert_eq!(helper.ended().0.code(), Some(Refused::NoSource.code().into()));
    });
}

#[test]
fn a_card_that_is_turned_off_and_on_again_goes_on() {
    both_ways("a_card_that_is_turned_off_and_on_again_goes_on", |buffer| {
        let (from, _to) = ends();
        let mut helper = Helper::start(&format!("--card lo {buffer}"));
        from.send(b"before").expect("sent");
        helper.read_to(|packet| carried(packet) == b"before");
        for state in ["down", "up"] {
            assert!(run("ip", &["link", "set", "lo", state]), "loopback does not go {state}");
        }
        from.send(b"after").expect("sent");
        let read = helper.read_to(|packet| carried(packet) == b"after");
        assert_eq!(read.iter().map(carried).collect::<Vec<_>>(), [b"after"]);
    });
}
