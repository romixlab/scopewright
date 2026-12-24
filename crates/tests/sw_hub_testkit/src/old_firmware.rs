//! Devices whose firmware speaks the WireWeaver link of one generation before the app's: they answer the app's hello
//! with their own, byte for byte as a real board did, and nothing after it (DEV-36).

use crate::{NetworkDevice, TestHub};
use exact_units::Bytes;
use futures_util::{SinkExt as _, StreamExt as _};
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use tokio::net::TcpStream;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;
use wire_weaver_client::in_process::{self, DeviceRx, DeviceTx};
use ww_device::{MessageRx as _, MessageTx as _, Priority};

/// The message kind of a hello.
const HELLO: u8 = 4;
/// Where a hello tells its sender's role: 'H' a host, 'D' a device.
const ROLE_AT: usize = 2;
/// Where a hello tells the generation of the link.
const LINK_AT: usize = 5;
/// The longest message the device in this process takes.
const MESSAGE_MAX: Bytes<u16> = Bytes::new(256);

/// What the old firmware answers to `hello`, a host's: its own, with the host's token; `None` for another message.
fn answer(hello: &[u8]) -> Option<Vec<u8>> {
    let mut answer = hello.to_vec();
    *answer.get_mut(ROLE_AT).filter(|role| **role == b'H')? = b'D';
    let link = answer.get_mut(LINK_AT)?;
    *link = link.checked_sub(1)?;
    Some(answer)
}

/// Old firmware on an address of this PC.
pub struct OldNetworkDevice {
    listener: TcpListener,
    at: SocketAddr,
    serving: JoinHandle<()>,
}

impl OldNetworkDevice {
    /// Starts the device on a free port, on the running tokio runtime.
    ///
    /// # Panics
    ///
    /// When no port could be had, or outside a runtime.
    #[must_use]
    pub fn start() -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a free port");
        let at = listener.local_addr().expect("a bound listener");
        let served = listener.try_clone().expect("a listener to serve");
        served.set_nonblocking(true).expect("a listener that does not block");
        let served = tokio::net::TcpListener::from_std(served).expect("a listener of the runtime");
        let serving = tokio::spawn(async move {
            while let Ok((stream, _)) = served.accept().await {
                // A client that went away is no fault of the device.
                greet(stream).await.ok();
            }
        });
        Self { listener, at, serving }
    }

    /// The address a client connects to.
    #[must_use]
    pub fn url(&self) -> String {
        format!("ws://{}/ww", self.at)
    }

    /// Updates its firmware: a device this app can talk to, at the same address. Needs a running `LocalSet`.
    ///
    /// # Panics
    ///
    /// Outside a `LocalSet`.
    pub async fn update(self) -> NetworkDevice {
        self.serving.abort();
        // It ends as cancelled; its connection is closed then.
        self.serving.await.ok();
        NetworkDevice::on(self.listener)
    }
}

/// Answers the hellos of one client until it leaves.
async fn greet(stream: TcpStream) -> Result<(), tokio_tungstenite::tungstenite::Error> {
    let mut socket = tokio_tungstenite::accept_async(stream).await?;
    while let Some(message) = socket.next().await {
        let Message::Binary(bytes) = message? else { continue };
        let Some((&HELLO, hello)) = bytes.split_first() else { continue };
        if let Some(answer) = answer(hello) {
            let message: Vec<u8> = core::iter::once(HELLO).chain(answer).collect();
            socket.send(Message::Binary(message.into())).await?;
        }
    }
    Ok(())
}

/// Old firmware served in this process.
pub struct OldDevice {
    name: String,
    serving: JoinHandle<()>,
}

impl OldDevice {
    /// Starts the device named `name`, unique in the test's process, on the running tokio runtime.
    #[must_use]
    pub fn start(name: &str) -> Self {
        let (tx, rx) = in_process::device(name, usize::from(MESSAGE_MAX.get()));
        Self {
            name: name.to_owned(),
            serving: tokio::spawn(greet_in_process(tx, rx)),
        }
    }

    /// The key it is listed under.
    #[must_use]
    pub fn key(&self) -> String {
        format!("inproc:{}", self.name)
    }

    /// Updates its firmware: a device this app can talk to, of the same key, behind a hub of its own.
    pub async fn update(self) -> TestHub {
        self.serving.abort();
        // It ends as cancelled; the name is free then.
        self.serving.await.ok();
        TestHub::start(&self.name)
    }
}

async fn greet_in_process(mut tx: DeviceTx, mut rx: DeviceRx) {
    loop {
        rx.wait_connected().await;
        while rx.wait_message().await.is_ok() {
            let hello = rx.message().filter(|(_, kind, _)| *kind == HELLO);
            let answer = hello.and_then(|(_, _, hello)| answer(hello));
            rx.consume();
            if let Some(answer) = answer {
                // A client that left takes no answer.
                tx.write_message(HELLO, Priority::NORMAL, &answer).await.ok();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::answer;

    /// The bytes seen on a real board, the token after them.
    #[test]
    fn it_answers_as_the_real_board_did() {
        let app = [0x57, 0x57, 0x48, 0x04, 0x01, 0x02, 0x01, 0x03, 1, 2, 3, 4, 5, 6, 7, 8];
        let board = [0x57, 0x57, 0x44, 0x04, 0x01, 0x01, 0x01, 0x03, 1, 2, 3, 4, 5, 6, 7, 8];
        assert_eq!(answer(&app).as_deref(), Some(board.as_slice()));
        assert_eq!(answer(&board), None, "a device's hello gets no answer");
        assert_eq!(answer(&[]), None);
    }
}
