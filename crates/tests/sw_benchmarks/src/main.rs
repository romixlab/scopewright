//! Benchmarks of the session's commands, run by hand on a release build: `cargo run --release -p sw_benchmarks`.
//! Each prints a table; the README holds the last numbers with their date and machine.
//! `-- engine FILES` runs only the demo's data script, by itself, from the files of its text, which are being changed.

mod appends;
mod demo;
mod engine;
mod start_page;
mod timed;

fn main() {
    let asked: Vec<String> = std::env::args().skip(1).collect();
    let tables = match asked.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["engine", rest @ ..] => vec![engine::run(rest)],
        ["demo"] => vec![demo::run(), engine::run(&[])],
        ["start"] => vec![start_page::run()],
        _ => vec![appends::run(), demo::run(), engine::run(&[]), start_page::run()],
    };
    println!("{}", tables.join("\n"));
}
