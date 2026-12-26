//! A program that does what its argument says: the tests start it.

use std::hint::black_box;
use std::io::{Read as _, Write as _};
use ww_si::Bytes;

/// What the program may take on top of what it has.
const ROOM: Bytes<u64> = Bytes::new(64 << 20);
const STACK: usize = 256 << 20;

fn main() {
    let confined = sw_process::confine().expect("it confines itself");
    let mut args = std::env::args().skip(1);
    let (what, at) = (args.next().unwrap_or_default(), args.next().unwrap_or_default());
    let script = std::thread::Builder::new().stack_size(STACK).spawn(move || {
        let held = confined.limit_memory(ROOM).expect("it is limited");
        act(&what, &at, held);
    });
    if script.expect("a thread starts").join().is_err() {
        std::process::exit(101);
    }
}

fn act(what: &str, at: &str, held: sw_process::MemoryHeld) {
    match what {
        "fill" => {
            let mut all = Vec::new();
            loop {
                all.push(black_box(vec![1_u8; 1 << 20]));
                println!("{}", all.len());
            }
        }
        "deep" => println!("{}", deep(1)),
        "panic" => panic!("on purpose"),
        "fail" => {
            eprintln!("no such thing");
            std::process::exit(3);
        }
        "wait" => {
            std::io::stdin().read_to_end(&mut Vec::new()).ok();
        }
        "flood" => {
            for _ in 0..100_000 {
                eprintln!("a line nobody reads");
            }
        }
        "look" => {
            let file = std::fs::read(at).is_ok();
            let net = std::net::TcpStream::connect(("127.0.0.1", 9)).err().map(|error| error.kind());
            // Windows tells every program where the system is, and a container its own folders
            let known = ["SystemRoot", "LOCALAPPDATA", "TEMP", "TMP"];
            let is_known = |name: &std::ffi::OsStr| cfg!(windows) && known.iter().any(|known| name.eq_ignore_ascii_case(known));
            let vars = std::env::vars_os().filter(|(name, _)| !is_known(name)).count();
            write!(std::io::stdout(), "{held:?} {file} {net:?} {vars}").ok();
        }
        #[cfg(target_os = "linux")]
        "reach" => reach(at),
        _ => {}
    }
}

/// Writes how the system answers each way to another program; `at` is the path of a local socket.
#[cfg(target_os = "linux")]
fn reach(at: &str) {
    use std::io::ErrorKind;
    use std::os::unix::net::{UnixDatagram, UnixStream};
    let said = |name: &str, error: Option<ErrorKind>| println!("{name} {error:?}");
    said("program", std::process::Command::new("/bin/true").spawn().err().map(|error| error.kind()));
    said("stream", UnixStream::connect(at).err().map(|error| error.kind()));
    said("datagram", UnixDatagram::unbound().err().map(|error| error.kind()));
    said("udp", std::net::UdpSocket::bind(("127.0.0.1", 0)).err().map(|error| error.kind()));
    let host = rustix::process::getppid().expect("the test started it");
    said("signal", rustix::process::test_kill_process(host).err().map(|error| error.kind()));
}

fn deep(level: u64) -> u64 {
    if level == u64::MAX {
        return 0;
    }
    let here = black_box([level; 64]);
    deep(level + 1) + here[7]
}
