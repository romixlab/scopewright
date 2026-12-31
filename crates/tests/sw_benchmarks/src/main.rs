//! Benchmarks of the session's commands, run by hand on a release build: `cargo run --release -p sw_benchmarks`.
//! Each prints a table; the README holds the last numbers with their date and machine.
//! `-- engine FILES` runs only the demo's data script, by itself, from the files of its text, which are being changed.
//! `-- filters` judges a million CAN frames and a million packets by the filters of lanes.
//! `-- frames` opens the demo in a window and times its frames.
//! `-- sound FILES` takes each of the sound files in.

mod appends;
mod demo;
mod engine;
mod filters;
mod frames;
mod sound;
mod start_page;
mod timed;
mod window;

use std::io;
use std::process::ExitCode;

fn main() -> ExitCode {
    let asked: Vec<String> = std::env::args().skip(1).collect();
    match tables(&asked) {
        Ok(tables) => {
            println!("{}", tables.join("\n"));
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// The tables that the words `asked` name; all of them without any.
fn tables(asked: &[String]) -> io::Result<Vec<String>> {
    Ok(match asked.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["engine", rest @ ..] => vec![engine::run(rest)?],
        ["demo"] => vec![demo::run(), engine::run(&[])?],
        ["sound", files @ ..] => vec![sound::run(files)?],
        ["filters"] => vec![filters::run()?],
        ["frames"] => vec![frames::run()],
        ["start"] => vec![start_page::run()],
        _ => vec![
            appends::run(),
            demo::run(),
            engine::run(&[])?,
            start_page::run(),
            frames::run(),
            filters::run()?,
        ],
    })
}
