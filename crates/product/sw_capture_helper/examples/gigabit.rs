//! Measures a capture under a steady gigabit of the smallest packets: 1,488,095 a second, each 64 bytes with its checksum.
//!
//! `cargo run --release -p sw_capture_helper --example gigabit [SECONDS] [PACKETS_PER_SECOND]`, after a build of the helper.
//! It runs in a network namespace of its own, with packets it makes itself on a virtual cable, and never touches a real card.
#![cfg(target_os = "linux")]
#![expect(clippy::print_stdout, reason = "it is run for what it prints")]

use std::error::Error;
use std::io::Read as _;
use std::net::UdpSocket;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use sw_pcap::{Reader, Step};

/// Set where it runs in the namespace.
const INSIDE: &str = "SW_CAPTURE_INSIDE";
/// Packets a second of 1 Gbit/s, each with the 20 bytes the wire needs between two.
const GIGABIT: u32 = 1_488_095;
/// What a packet carries: with the headers and the checksum it has 64 bytes.
const CARRIED: [u8; 18] = [0; 18];
const SENDERS: u32 = 4;
/// Packets a sender sends before it looks at the time.
const ROUND: u32 = 64;

fn main() -> Result<(), Box<dyn Error>> {
    if std::env::var_os(INSIDE).is_none() {
        let mut again = Command::new("unshare");
        again.arg("-Urn").arg(std::env::current_exe()?).args(std::env::args_os().skip(1)).env(INSIDE, "1");
        return if again.status()?.success() {
            Ok(())
        } else {
            Err("it failed in its namespace".into())
        };
    }
    let mut numbers = std::env::args().skip(1).map(|number| number.parse::<u32>());
    let seconds = numbers.next().transpose()?.unwrap_or(10);
    let rate = numbers.next().transpose()?.unwrap_or(GIGABIT);
    for args in [
        "link add made0 type veth peer name made1",
        "addr add 10.7.0.1/24 dev made0",
        "link set made0 up",
        "link set made1 up",
        "neigh add 10.7.0.2 lladdr 02:00:00:00:00:02 dev made0",
    ] {
        if !Command::new("ip").args(args.split(' ')).status()?.success() {
            return Err(format!("ip {args}").into());
        }
    }
    measure(Duration::from_secs(seconds.into()), rate)
}

/// The helper of the same build.
fn helper() -> Result<PathBuf, Box<dyn Error>> {
    let this = std::env::current_exe()?;
    let folder = this.parent().and_then(Path::parent).ok_or("no folder")?;
    Ok(folder.join("scopewright-capture"))
}

/// Captures for `time` while `rate` packets a second are sent.
fn measure(time: Duration, rate: u32) -> Result<(), Box<dyn Error>> {
    let mut command = Command::new(helper()?);
    command
        .args(["--card", "made1"])
        .env("PKEXEC_UID", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    let mut child = command.spawn()?;
    let mut output = child.stdout.take().ok_or("no output")?;
    let mut reader = Reader::default();
    let mut part = vec![0; 1 << 20];
    while reader.interfaces().is_empty() {
        let len = output.read(&mut part)?;
        reader.feed(part.get(..len).unwrap_or_default());
        reader.step()?;
    }
    let reads = std::thread::spawn(move || {
        let mut packets = 0_u64;
        loop {
            while let Ok(Step::Packet(_)) = reader.step() {
                packets += 1;
            }
            match output.read(&mut part) {
                Ok(len @ 1..) => reader.feed(part.get(..len).unwrap_or_default()),
                _ => return (packets, reader.interfaces().first().map_or(0, |of| of.lost.get())),
            }
        }
    });
    let started = Instant::now();
    let sent: u64 = std::thread::scope(|scope| {
        let senders: Vec<_> = (0..SENDERS).map(|_| scope.spawn(|| send(time, rate / SENDERS))).collect();
        senders.into_iter().map(|sender| sender.join().expect("it sends").unwrap_or(0)).sum()
    });
    let took = started.elapsed().as_secs_f64();
    let used = used(child.id()).unwrap_or_default();
    drop(child.stdin.take());
    let (read, lost) = reads.join().expect("it reads");
    child.wait()?;
    println!("sent {sent} in {took:.1} s, {:.3} million a second", sent as f64 / took / 1e6);
    println!(
        "read {read}, lost {lost}, {:.4} % of all; the helper: {used}",
        100.0 * lost as f64 / (read + lost) as f64
    );
    Ok(())
}

/// Sends `rate` packets a second for `time`, and says how many it sent.
fn send(time: Duration, rate: u32) -> std::io::Result<u64> {
    let socket = UdpSocket::bind("10.7.0.1:0")?;
    socket.connect("10.7.0.2:9")?;
    let start = Instant::now();
    let mut sent = 0;
    while start.elapsed() < time {
        for _ in 0..ROUND {
            socket.send(&CARRIED)?;
        }
        sent += u64::from(ROUND);
        let due = Duration::from_secs_f64(sent as f64 / f64::from(rate));
        while start.elapsed() < due {
            std::hint::spin_loop();
        }
    }
    Ok(sent)
}

/// The most memory the process `id` had, and its time on a core.
fn used(id: u32) -> std::io::Result<String> {
    let status = std::fs::read_to_string(format!("/proc/{id}/status"))?;
    let peak = status.lines().find_map(|line| line.strip_prefix("VmHWM:")).unwrap_or_default().trim().to_owned();
    let stat = std::fs::read_to_string(format!("/proc/{id}/stat"))?;
    // its own time and the kernel's for it, in hundredths of a second
    let mut ticks = stat
        .split_whitespace()
        .skip(13)
        .filter_map(|ticks| ticks.parse::<f64>().ok())
        .map(|ticks| ticks / 100.0);
    let (own, kernel) = (ticks.next().unwrap_or_default(), ticks.next().unwrap_or_default());
    Ok(format!(
        "{peak} of memory at most, {own:.1} s of a core in its own code and {kernel:.1} s in the kernel"
    ))
}
