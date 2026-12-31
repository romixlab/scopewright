//! The options on real sockets, in a network namespace of the test's own: its loopback, and packets the test makes.
//!
//! Each test starts itself again in such a namespace. A PC that allows none skips it and says so.

use nix::sys::socket::sockopt::RcvBuf;
use nix::sys::socket::{
    AddressFamily, ControlMessageOwned, LinkAddr, MsgFlags, SockFlag, SockProtocol, SockType, recvmsg, setsockopt, socket,
};
use std::io::IoSliceMut;
use std::net::UdpSocket;
use std::os::fd::{AsFd as _, AsRawFd as _, OwnedFd};
use std::process::Command;
use sw_packet_socket::{TOLD_LEN, VlanTag, is_vlan, lost, take_all, tell_vlan};

/// Set in the test that runs in the namespace.
const INSIDE: &str = "SW_PACKET_SOCKET_INSIDE";

/// Whether `program` with `args` runs and ends well.
fn run(program: &str, args: &[&str]) -> bool {
    Command::new(program).args(args).output().is_ok_and(|output| output.status.success())
}

/// A packet socket that hears every card of the namespace.
pub(crate) fn open() -> OwnedFd {
    let flags = SockFlag::SOCK_CLOEXEC | SockFlag::SOCK_NONBLOCK;
    socket(AddressFamily::Packet, SockType::Raw, flags, SockProtocol::EthAll).expect("a socket")
}

/// Runs `test`, which the test at the path `name` is, in a namespace of its own with a loopback that is on.
pub(crate) fn inside(name: &str, test: impl FnOnce()) {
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
    again.arg("-Urn").arg(this).args(["--exact", name, "--nocapture"]).env(INSIDE, "1");
    assert!(again.status().expect("started").success(), "{name} failed in its namespace");
}

#[test]
fn the_options_are_taken_by_the_kernel() {
    inside("socket::the_options_are_taken_by_the_kernel", options);
}

fn options() {
    let from = UdpSocket::bind("127.0.0.1:0").expect("a port");
    from.connect(from.local_addr().expect("an address")).expect("joined");

    // what is told beside a packet is as long as said, and names no tag where there is none
    let packets = open();
    tell_vlan(packets.as_fd()).expect("taken");
    from.send(b"one").expect("sent");
    let (mut bytes, mut beside) = ([0; 64], nix::cmsg_space!([u8; TOLD_LEN]));
    let mut parts = [IoSliceMut::new(&mut bytes)];
    let read = recvmsg::<LinkAddr>(packets.as_raw_fd(), &mut parts, Some(&mut beside), MsgFlags::empty()).expect("read");
    let told: Vec<_> = read.cmsgs().expect("whole").collect();
    let [ControlMessageOwned::Unknown(told)] = told.as_slice() else {
        panic!("{told:?}")
    };
    assert!(is_vlan(told.cmsg_header.cmsg_level, told.cmsg_header.cmsg_type), "{told:?}");
    assert_eq!((told.data_bytes.len(), VlanTag::read(&told.data_bytes)), (TOLD_LEN, None));

    // each packet comes twice on loopback; those without room are counted, once
    let small = open();
    setsockopt(&small, RcvBuf, &0).expect("set");
    assert_eq!(lost(small.as_fd()).expect("told"), 0);
    for _ in 0..100 {
        from.send(&[0; 1_000]).expect("sent");
    }
    let mut kept = 0;
    while nix::sys::socket::recv(small.as_raw_fd(), &mut [0; 1], MsgFlags::empty()).is_ok() {
        kept += 1;
    }
    assert_eq!(lost(small.as_fd()).expect("told") + kept, 200);
    assert_eq!(lost(small.as_fd()).expect("told"), 0, "it counts from the last call");

    // loopback has the number 1 in each namespace; a card that is not there is refused, and so is another socket
    take_all(packets.as_fd(), 1).expect("taken");
    let gone = take_all(packets.as_fd(), 9_999).expect_err("no such card");
    assert_eq!(gone.raw_os_error(), Some(nix::errno::Errno::ENODEV as i32));
    tell_vlan(from.as_fd()).expect_err("a UDP socket has no such option");
    lost(from.as_fd()).expect_err("a UDP socket has no such option");
}
