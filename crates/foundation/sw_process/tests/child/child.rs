//! A program that does what its argument says: the tests start it.

use std::hint::black_box;
use std::io::{Read as _, Write as _};
use ww_si::Bytes;

/// What the program may take on top of what it has.
const ROOM: Bytes<u64> = Bytes::new(64 << 20);
const STACK: usize = 256 << 20;

fn main() {
    let confined = sw_process::confine().expect("it confines itself");
    let what = std::env::args().nth(1).unwrap_or_default();
    let script = std::thread::Builder::new().stack_size(STACK).spawn(move || {
        let held = confined.limit_memory(ROOM).expect("it is limited");
        act(&what, held);
    });
    if script.expect("a thread starts").join().is_err() {
        std::process::exit(101);
    }
}

fn act(what: &str, held: sw_process::MemoryHeld) {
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
            let file = std::fs::read("/etc/hostname").or_else(|_| std::fs::read("/etc/passwd")).is_ok();
            let net = std::net::TcpStream::connect(("127.0.0.1", 9)).err().map(|error| error.kind());
            let vars = std::env::vars_os().count();
            write!(std::io::stdout(), "{held:?} {file} {net:?} {vars}").ok();
        }
        _ => {}
    }
}

fn deep(level: u64) -> u64 {
    if level == u64::MAX {
        return 0;
    }
    let here = black_box([level; 64]);
    deep(level + 1) + here[7]
}
