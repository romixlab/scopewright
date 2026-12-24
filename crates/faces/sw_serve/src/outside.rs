//! The way in from other PCs, open while an agent runs on one (AI-32).
//!
//! The app listens on its address in the tailnet alone, whose WireGuard encrypts the way. Every connection says the token of a
//! tile before anything else of it is read, and the tile's agent must run on another PC: there is no client without a tile
//! here. A PC that fails too often is not listened to for a while.

use crate::greeting;
use crate::host::refusal;
use crate::marks;
use core::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use core::time::Duration;
use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Instant;
use sw_agent::{Door, DoorError, HoldError, Opened};
use sw_mcp::McpFace;
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Handle;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::task::AbortHandle;
use ww_si::{Millis, Secs};

/// Most MCP sessions of agents on other PCs open at once. The local socket has places of its own.
pub const OUTSIDE_SESSIONS_MAX: usize = 32;

/// Most connections that have not said their token yet; one more is closed.
const PENDING_MAX: usize = 8;

/// Most failed tries of one PC within [TRIES_SPAN].
const TRIES_MAX: usize = 10;

/// How long failed tries count.
const TRIES_SPAN: Secs<u32> = Secs::new(60);

/// Most PCs whose failed tries are counted at once; while that many are, no other gets in.
const PCS_MAX: usize = 64;

/// The pause after a failed accept, so a lasting failure does not spin.
const ACCEPT_PAUSE: Millis<u32> = Millis::new(200);

/// The networks the app may listen in for agents of other PCs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Net {
    /// The tailnet of this PC.
    Tailnet,
    /// This PC alone: for tests.
    Loopback,
}

/// Where the app listens for agents of other PCs while one runs.
#[derive(Debug, Clone, Copy)]
pub struct Outside {
    /// The network.
    pub net: Net,
    /// The first TCP port tried; each further window of the app takes the next one. 0 takes any free one.
    pub port: u16,
}

impl Net {
    /// This PC's address in the network.
    fn address(self) -> Option<IpAddr> {
        match self {
            Self::Loopback => Some(Ipv4Addr::LOCALHOST.into()),
            Self::Tailnet => {
                let interfaces = if_addrs::get_if_addrs().ok()?;
                tailnet_of(interfaces.iter().map(|one| (one.name.as_str(), one.ip())))
            }
        }
    }

    /// Whether `peer` is in the network. This PC may take a packet for its tailnet address from another network it is in.
    fn has(self, peer: IpAddr) -> bool {
        match (self, peer) {
            (Self::Loopback, peer) => peer.is_loopback(),
            (Self::Tailnet, IpAddr::V4(peer)) => is_shared_v4(peer),
            (Self::Tailnet, IpAddr::V6(_)) => false,
        }
    }
}

/// Whether `ip` is in 100.64.0.0/10, where a tailnet's addresses are.
const fn is_shared_v4(ip: Ipv4Addr) -> bool {
    let [first, second, ..] = ip.octets();
    first == 100 && second & 0xc0 == 0x40
}

/// Whether `ip` is in fd7a:115c:a1e0::/48, which only tailnets use.
const fn is_tailnet_v6(ip: Ipv6Addr) -> bool {
    matches!(ip.segments(), [0xfd7a, 0x115c, 0xa1e0, ..])
}

/// The tailnet's IPv4 address among the `interfaces`. A mobile provider gives addresses of the same range, so the interface
/// must also be Tailscale's by its name or by its IPv6 address.
fn tailnet_of<'a>(interfaces: impl Iterator<Item = (&'a str, IpAddr)> + Clone) -> Option<IpAddr> {
    let is_tailscale = |name: &str| {
        let has_v6 = |(of, ip): (&str, IpAddr)| of == name && matches!(ip, IpAddr::V6(ip) if is_tailnet_v6(ip));
        name.to_ascii_lowercase().starts_with("tailscale") || interfaces.clone().any(has_v6)
    };
    let mut shared = interfaces.clone().filter(|(_, ip)| matches!(ip, IpAddr::V4(ip) if is_shared_v4(*ip)));
    shared.find(|(name, _)| is_tailscale(name)).map(|(_, ip)| ip)
}

/// The door the host gives to the tiles.
pub(crate) struct OutsideDoor {
    pub(crate) face: McpFace,
    pub(crate) outside: Outside,
    pub(crate) runtime: Handle,
    /// The sessions of agents on other PCs, whichever port they came by.
    pub(crate) sessions: Arc<Semaphore>,
    /// The listener while a tile holds it.
    pub(crate) open: Mutex<Weak<Listening>>,
}

/// The open door; dropped, no connection is taken any more.
pub(crate) struct Listening {
    address: SocketAddr,
    task: AbortHandle,
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.task.abort();
        marks::outside_closed();
    }
}

impl OutsideDoor {
    /// Opens a port of the address: the first free one from the port set.
    fn listen(&self) -> Result<(SocketAddr, TcpListener), DoorError> {
        let ip = self.outside.net.address().ok_or(DoorError::NoTailnet)?;
        let mut failed = None;
        for window in 0..u16::from(crate::WINDOWS_MAX) {
            let Some(port) = self.outside.port.checked_add(window) else { break };
            let address = SocketAddr::new(ip, port);
            match bound(address) {
                Ok(listener) => return Ok(listener),
                Err(error) => failed = failed.or(Some(DoorError::Listen(address, error))),
            }
        }
        Err(failed.unwrap_or(DoorError::NoTailnet))
    }
}

/// A listener on `address`, and the address it got.
fn bound(address: SocketAddr) -> io::Result<(SocketAddr, TcpListener)> {
    let listener = std::net::TcpListener::bind(address)?;
    listener.set_nonblocking(true)?;
    Ok((listener.local_addr()?, TcpListener::from_std(listener)?))
}

impl Door for OutsideDoor {
    fn check(&self) -> Result<(), DoorError> {
        self.outside.net.address().map(drop).ok_or(DoorError::NoTailnet)
    }

    fn open(&self) -> Result<Opened, DoorError> {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(listening) = open.upgrade() {
            // Tailscale may have given this PC another address since: agents cannot reach the old one.
            if self.outside.net.address() == Some(listening.address.ip()) {
                return Ok(Opened::new(listening.address, Box::new(listening)));
            }
        }
        let _in = self.runtime.enter();
        let (address, listener) = self.listen()?;
        let gate = Arc::new(Gate {
            face: self.face.clone(),
            net: self.outside.net,
            sessions: self.sessions.clone(),
            tries: Mutex::default(),
        });
        // spirit-level: allow(lock-held-across) it starts a task and waits for nothing; without the lock two tiles open two ports
        let task = self.runtime.spawn(accept(gate, listener)).abort_handle();
        marks::outside_open(address);
        let listening = Arc::new(Listening { address, task });
        *open = Arc::downgrade(&listening);
        Ok(Opened::new(address, Box::new(listening)))
    }
}

/// What every connection from outside passes.
struct Gate {
    face: McpFace,
    net: Net,
    sessions: Arc<Semaphore>,
    tries: Mutex<Tries>,
}

/// The failed tries of each PC, and when the first of them was.
#[derive(Default)]
struct Tries(HashMap<IpAddr, (usize, Instant)>);

impl Tries {
    /// Whether `peer` may try at `now`.
    fn may(&mut self, peer: IpAddr, now: Instant) -> bool {
        self.0.retain(|_, (_, first)| now.saturating_duration_since(*first) < Duration::from(TRIES_SPAN));
        self.0.get(&peer).map_or(self.0.len() < PCS_MAX, |(failed, _)| *failed < TRIES_MAX)
    }

    /// `peer` failed at `now`.
    fn failed(&mut self, peer: IpAddr, now: Instant) {
        if self.0.len() < PCS_MAX || self.0.contains_key(&peer) {
            self.0.entry(peer).or_insert((0, now)).0 += 1;
        }
    }
}

impl Gate {
    fn tries(&self) -> std::sync::MutexGuard<'_, Tries> {
        self.tries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// One connection of `peer`, from its token to its end; `pending` is given up once the token was said.
    async fn serve(&self, mut stream: TcpStream, peer: IpAddr, pending: OwnedSemaphorePermit) {
        let held = match greeting::read_tile(&mut stream).await {
            Ok(token) => self.face.agents().hold_outside(&token).map_err(HoldError::text),
            Err(error) => Err(refusal(error.kind())),
        };
        let held = match held {
            Ok(held) => held,
            Err(why) => {
                self.tries().failed(peer, Instant::now());
                return marks::outside_refused(peer, why);
            }
        };
        drop(pending);
        let Ok(_session) = self.sessions.clone().try_acquire_owned() else {
            return marks::outside_refused(peer, "too many sessions");
        };
        marks::outside_joined(peer);
        // Only a delay is lost without it.
        let _no_delay = stream.set_nodelay(true);
        let seat = held.seat.clone();
        // The end comes first: an agent that ended meanwhile neither joins nor makes one more call.
        tokio::select! {
            biased;
            () = held.ended() => {}
            _how = self.face.serve_as(stream, Some(seat)) => {}
        }
        marks::outside_ended(peer);
    }
}

/// Takes connections until the last tile lets go of the door. The sessions go on until their agents end.
async fn accept(gate: Arc<Gate>, listener: TcpListener) {
    let pending = Arc::new(Semaphore::new(PENDING_MAX));
    loop {
        match listener.accept().await {
            Ok((stream, peer)) => {
                let peer = peer.ip();
                // One turned away here leaves no mark: it could fill the log.
                if !gate.net.has(peer) || !gate.tries().may(peer, Instant::now()) {
                    continue;
                }
                let Ok(permit) = pending.clone().try_acquire_owned() else {
                    continue;
                };
                let gate = gate.clone();
                tokio::spawn(async move { gate.serve(stream, peer, permit).await });
            }
            Err(error) => {
                marks::not_accepted(&error);
                tokio::time::sleep(Duration::from(ACCEPT_PAUSE)).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Net, PCS_MAX, TRIES_MAX, TRIES_SPAN, Tries, tailnet_of};
    use core::net::{IpAddr, Ipv4Addr};
    use core::time::Duration;
    use std::time::Instant;

    fn ip(text: &str) -> IpAddr {
        text.parse().expect("an address")
    }

    #[test]
    fn only_tailscales_own_interface_is_the_tailnet() {
        let of = |interfaces: &[(&str, &str)]| tailnet_of(interfaces.iter().map(|(name, address)| (*name, ip(address))));
        let (lan, mobile) = (("eth0", "10.0.0.2"), ("wwan0", "100.72.1.2"));
        assert_eq!(of(&[lan, mobile]), None, "a mobile provider's address is none");
        assert_eq!(of(&[lan, mobile, ("tailscale0", "100.81.115.92")]), Some(ip("100.81.115.92")));
        let mac = [("utun4", "100.64.0.7"), ("utun4", "fd7a:115c:a1e0::1")];
        assert_eq!(of(&mac), Some(ip("100.64.0.7")), "by its IPv6 address");
        assert_eq!(of(&[("tailscale0", "192.168.1.1")]), None);
    }

    #[test]
    fn a_peer_of_another_network_is_not_let_in() {
        assert!(Net::Tailnet.has(ip("100.127.255.1")) && !Net::Tailnet.has(ip("100.128.0.1")));
        assert!(!Net::Tailnet.has(ip("10.0.0.2")) && !Net::Tailnet.has(ip("127.0.0.1")));
    }

    #[test]
    fn a_pc_that_fails_too_often_waits_and_others_do_not() {
        let (mut tries, now) = (Tries::default(), Instant::now());
        let (bad, good) = (ip("100.64.0.1"), ip("100.64.0.2"));
        for _ in 0..TRIES_MAX {
            assert!(tries.may(bad, now));
            tries.failed(bad, now);
        }
        assert!(!tries.may(bad, now) && tries.may(good, now));
        assert!(tries.may(bad, now + Duration::from(TRIES_SPAN)), "it may try again later");
    }

    #[test]
    fn past_the_most_pcs_counted_no_other_gets_in() {
        let (mut tries, now) = (Tries::default(), Instant::now());
        for number in 0..u32::try_from(PCS_MAX).expect("few") {
            tries.failed(Ipv4Addr::from_bits(0x6440_0000 + number).into(), now);
        }
        assert!(!tries.may(ip("100.100.0.1"), now));
        assert!(tries.may(ip("100.64.0.0"), now), "one that is counted may try on");
    }
}
