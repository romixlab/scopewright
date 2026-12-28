//! Benchmarks of the session's commands, run by hand on a release build: `cargo run --release -p sw_benchmarks`.
//! Each prints a table; the README holds the last numbers with their date and machine.
//! `-- engine FILE` runs only the demo's data script, by itself, from a file that is being changed.

mod appends;
mod demo;
mod engine;
mod timed;

fn main() {
    let asked: Vec<String> = std::env::args().skip(1).collect();
    let tables = match asked.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["engine", rest @ ..] => vec![engine::run(rest.first().copied())],
        ["demo"] => vec![demo::run(), engine::run(None)],
        _ => vec![appends::run(), demo::run(), engine::run(None)],
    };
    println!("{}", tables.join("\n"));
}
