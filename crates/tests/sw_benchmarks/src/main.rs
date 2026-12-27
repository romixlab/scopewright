//! Benchmarks of the session's commands, run by hand on a release build: `cargo run --release -p sw_benchmarks`.
//! Each prints a table; the README holds the last numbers with their date and machine.

mod appends;
mod demo;
mod timed;

fn main() {
    let tables = [appends::run(), demo::run()];
    println!("{}", tables.join("\n"));
}
