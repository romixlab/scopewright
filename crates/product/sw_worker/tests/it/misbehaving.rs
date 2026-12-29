//! The readers of the program `sw_bad_reader`, for it and for the test that asks it: both must say the same of themselves.

use eventfull_reader_api::{FileHeadOwned, ReaderInfoOwned, RequestOwned, RestOwned, Sure};
use eventfull_reader_module::{Desk, Module, Reader, Result, Work, failed};
use std::fs::File;
use std::net::{TcpListener, UdpSocket};

/// The faulty readers, one that looks what it can reach, and one that is stuck once it got a byte.
pub(crate) fn readers() -> Module {
    eventfull_table_trial::faulty_readers().reader(Peeks).reader(Stuck)
}

fn info(id: &str) -> ReaderInfoOwned {
    ReaderInfoOwned {
        id: id.to_owned(),
        label: id.to_owned(),
        about: "Misbehaves in tests.".to_owned(),
        extensions: Vec::new(),
        signatures: Vec::new(),
        settings: Vec::new(),
    }
}

/// Tries to open a file and sockets while it reads, and says what came of it.
struct Peeks;

/// How the system answers each way out of the process.
fn peeked() -> String {
    // the program's own file is there on every system
    let file = File::open(std::env::args_os().next().unwrap_or_default()).err();
    let tcp = TcpListener::bind(("127.0.0.1", 0)).err();
    let udp = UdpSocket::bind(("127.0.0.1", 0)).err();
    let told = [("file", file), ("tcp", tcp), ("udp", udp)].map(|(what, error)| match error {
        Some(error) => format!("{what} {:?}", error.kind()),
        None => format!("{what} opened"),
    });
    told.join(", ")
}

impl Reader for Peeks {
    fn info(&self) -> ReaderInfoOwned {
        info("peeks")
    }

    fn recognise(&self, _file: &FileHeadOwned) -> Option<(Sure, String)> {
        None
    }

    fn read(&self, _request: RequestOwned, mut desk: Desk) -> Work<Result<RestOwned>> {
        Box::pin(async move {
            desk.bytes(0, 1).await?;
            Err(failed(peeked()))
        })
    }
}

/// Asks for a byte and never comes back from the call that gives it.
struct Stuck;

impl Reader for Stuck {
    fn info(&self) -> ReaderInfoOwned {
        info("stuck")
    }

    fn recognise(&self, _file: &FileHeadOwned) -> Option<(Sure, String)> {
        None
    }

    fn read(&self, _request: RequestOwned, mut desk: Desk) -> Work<Result<RestOwned>> {
        Box::pin(async move {
            desk.bytes(0, 1).await?;
            loop {
                std::thread::park();
            }
        })
    }
}
