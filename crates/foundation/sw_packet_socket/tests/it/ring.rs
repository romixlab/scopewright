//! The ring on real sockets, in a network namespace of the test's own, as in [`socket`](crate::socket).

use crate::socket::{inside, open};
use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
use nix::sys::socket::sockopt::RcvBuf;
use nix::sys::socket::{MsgFlags, recv, setsockopt};
use std::net::UdpSocket;
use std::os::fd::{AsFd as _, AsRawFd as _, OwnedFd};
use sw_packet_socket::{Ring, Taken};
use ww_si::Bytes;

/// Four blocks of the smallest length: the smallest ring.
const ROOM: Bytes<u32> = Bytes::new(1 << 20);
/// The bytes kept of a packet.
const SNAP: Bytes<u32> = Bytes::new(2_000);

/// Waits until `socket` can be read.
fn wait(socket: &OwnedFd) {
    poll(&mut [PollFd::new(socket.as_fd(), PollFlags::POLLIN)], PollTimeout::NONE).expect("it waits");
}

/// The bytes of every packet `ring` still gives, and those lost before them.
fn drain(ring: &mut Ring, socket: &OwnedFd) -> (Vec<Vec<u8>>, u64) {
    let (mut read, mut lost_before) = (Vec::new(), 0);
    while ring.has_more() {
        wait(socket);
        while let Some(Taken { frames, lost }) = ring.take(socket.as_fd()).expect("a block") {
            read.extend(frames.map(|frame| frame.expect("whole").data.to_vec()));
            lost_before += lost.get();
        }
    }
    (read, lost_before)
}

/// A port of loopback that is joined to itself.
fn port() -> UdpSocket {
    let port = UdpSocket::bind("127.0.0.1:0").expect("a port");
    port.connect(port.local_addr().expect("an address")).expect("joined");
    port
}

#[test]
fn packets_come_through_the_ring_and_the_lost_are_counted() {
    inside("ring::packets_come_through_the_ring_and_the_lost_are_counted", || {
        const SENT: u64 = 2_000;
        let (from, socket) = (port(), open());
        let mut ring = Ring::open(socket.as_fd(), ROOM, SNAP).expect("a ring");
        assert_eq!(ring.room(), Bytes::new(1 << 20));
        assert!(ring.take(socket.as_fd()).expect("nothing").is_none());
        assert!(!ring.has_more());

        // a few packets do not fill a block, and come all the same; each comes twice on loopback
        from.send(b"one").expect("sent");
        from.send(b"two").expect("sent");
        assert!(ring.has_more());
        let (read, lost) = drain(&mut ring, &socket);
        let ends: Vec<_> = read.iter().filter_map(|packet| packet.last_chunk::<3>()).collect();
        assert_eq!((ends, lost), (vec![b"one", b"one", b"two", b"two"], 0));

        // more than there is room for: nobody reads until all are sent, so all the losses come after what found room
        for _ in 0..SENT {
            from.send(&[0; 1_000]).expect("sent");
        }
        let (read, lost) = drain(&mut ring, &socket);
        assert_eq!(lost, 0, "none was lost before a packet that was read");
        let after = ring.lost_after().get();
        assert!(after > 0, "all found room");
        assert_eq!(read.len() as u64 + after, 2 * SENT);
        // the next packet tells of them, once
        from.send(b"end").expect("sent");
        assert_eq!(drain(&mut ring, &socket).1, after);
        assert_eq!(ring.lost_after().get(), 0);
    });
}

#[test]
fn a_ring_that_is_stopped_gives_what_came_before_alone() {
    inside("ring::a_ring_that_is_stopped_gives_what_came_before_alone", || {
        let (from, socket) = (port(), open());
        let mut ring = Ring::open(socket.as_fd(), ROOM, SNAP).expect("a ring");
        from.send(b"before").expect("sent");
        ring.stop();
        let (read, _) = drain(&mut ring, &socket);
        assert_eq!(read.len(), 2);
        from.send(b"after").expect("sent");
        wait(&socket);
        assert!(!ring.has_more());
        assert!(ring.take(socket.as_fd()).expect("nothing").is_none());
    });
}

#[test]
fn a_ring_that_can_not_be_leaves_the_socket_as_it_was() {
    inside("ring::a_ring_that_can_not_be_leaves_the_socket_as_it_was", || {
        let (from, socket) = (port(), open());
        let small = Ring::open(socket.as_fd(), Bytes::new(65_536), SNAP).expect_err("no room");
        assert_eq!(small.to_string(), "the buffer is too small for a ring");
        Ring::open(socket.as_fd(), Bytes::new(u32::MAX), Bytes::new(u32::MAX)).expect_err("no block is so large");
        Ring::open(from.as_fd(), ROOM, SNAP).expect_err("a UDP socket has none");
        setsockopt(&socket, RcvBuf, &(1 << 20)).expect("set");
        from.send(b"read").expect("sent");
        let mut packet = [0; 64];
        let len = recv(socket.as_raw_fd(), &mut packet, MsgFlags::empty()).expect("a packet");
        assert!(packet.get(..len).expect("no more than there is room").ends_with(b"read"));

        // one socket has one ring
        let _ring = Ring::open(socket.as_fd(), ROOM, SNAP).expect("a ring");
        Ring::open(socket.as_fd(), ROOM, SNAP).expect_err("it has one");
    });
}
