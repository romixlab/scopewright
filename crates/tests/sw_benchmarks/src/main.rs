//! Benchmarks of the session's commands, run by hand on a release build: `cargo run --release -p sw_benchmarks`.
//! Each prints a table; the README holds the last numbers with their date and machine.

mod appends;

fn main() {
    let table = appends::run();
    println!("{table}");
}
