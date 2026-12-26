//! `scopewright chart` (AI-43): draws a chart from its description, without a window and without the running app.
//!
//! What was read from the numbers goes to the standard output, with `--json` as one object. The files a description names
//! lie beside it. Its texts and those of its files are escaped for the terminal.

use crate::cli::ChartArgs;
use serde_json::{Map, Value};
use std::fmt::Display;
use std::io::{Read as _, Write};
use std::path::Path;
use sw_charts::{DOCUMENT_BYTES_MAX, Figure, FileError, Files, Format, description, kinds, read_text};
use vc_ui::{Exit, ExitError, Untrusted};

/// Runs `scopewright chart`.
pub fn run(args: &ChartArgs, out: &mut dyn Write, err: &mut dyn Write) -> Result<(), ExitError> {
    if let Some(kind) = &args.about {
        return about(kind.as_deref(), out);
    }
    let Some(file) = &args.file else {
        return Err(Exit::BAD_ARGS.error("give the FILE of a chart's description, or --about for what one may say"));
    };
    // before the work: a wrong name costs nothing
    let output = args.output.as_deref().map(|path| format_of(path).map(|format| (path, format))).transpose()?;
    let folder = file.parent().unwrap_or(Path::new(""));
    let beside = Files(|name: &str| Ok::<_, FileError>(folder.join(name)));
    let figure = Figure::read(&text_of(file)?, &beside)
        .map_err(|error| Exit::BAD_ARGS.error(format!("{} makes no chart: {}", file.display(), Untrusted(&error.to_string()))))?;
    let names_left_out = output.map(|(path, format)| write(&figure, path, format)).transpose()?;
    let drawn = output.map(|(path, _)| path).zip(names_left_out);
    if args.json {
        return say(out, json(&figure, drawn));
    }
    tell(&figure, drawn, out, err)
}

/// Writes `figure` to `path` in `format`; how many names had no room in it.
fn write(figure: &Figure, path: &Path, format: Format) -> Result<usize, ExitError> {
    let picture = figure
        .draw(format)
        .map_err(|error| Exit::BAD_ARGS.error("the chart cannot be drawn").with_source(error))?;
    std::fs::write(path, &picture.bytes)
        .map_err(|error| Exit::FAILURE.error(format!("{} cannot be written", path.display())).with_source(error))?;
    Ok(picture.names_left_out)
}

/// What was read from `figure` as one object, with the file it was `drawn` to and the names that had no room there.
fn json(figure: &Figure, drawn: Option<(&Path, usize)>) -> String {
    let mut first = Map::new();
    if let Some((path, names_left_out)) = drawn {
        first.insert("path".to_owned(), Value::from(path.display().to_string()));
        first.insert("names_left_out".to_owned(), Value::from(names_left_out));
    }
    figure.json(&first, usize::MAX).expect("no answer is longer than any length")
}

/// Tells what was read from `figure` and what was assumed, and to `err` the file it was `drawn` to.
fn tell(figure: &Figure, drawn: Option<(&Path, usize)>, out: &mut dyn Write, err: &mut dyn Write) -> Result<(), ExitError> {
    lines(out, &figure.text())?;
    for assumed in figure.assumed() {
        say(out, format_args!("assumed: {}", Untrusted(assumed)))?;
    }
    let Some((path, names_left_out)) = drawn else {
        return Ok(());
    };
    if names_left_out > 0 {
        say(err, format_args!("{names_left_out} names had no room: a larger size in `look` shows them"))?;
    }
    say(err, format_args!("drawn to {}", path.display()))
}

/// Tells the kinds of charts, or what the description of one of `kind` may say.
fn about(kind: Option<&str>, out: &mut dyn Write) -> Result<(), ExitError> {
    let Some(name) = kind else {
        let width = kinds().iter().map(|kind| kind.name.len()).max().unwrap_or(0);
        return kinds().iter().try_for_each(|kind| say(out, format_args!("{:width$}  {}", kind.name, kind.text)));
    };
    let unknown = || Exit::BAD_ARGS.error(format!("no kind of chart is called {name}: `scopewright chart --about` lists them"));
    say(out, format_args!("{:#}", description(name).ok_or_else(unknown)?))
}

fn format_of(path: &Path) -> Result<Format, ExitError> {
    Format::of(path).ok_or_else(|| Exit::BAD_ARGS.error(format!("{} is no .svg, .pdf or .png file", path.display())))
}

/// The description in `file`, or in the standard input for `-`.
fn text_of(file: &Path) -> Result<String, ExitError> {
    if file.as_os_str() != "-" {
        return read_text(file, DOCUMENT_BYTES_MAX)
            .map_err(|error| Exit::BAD_ARGS.error(format!("{} cannot be read", file.display())).with_source(error));
    }
    let mut text = String::new();
    let most = u64::try_from(DOCUMENT_BYTES_MAX).unwrap_or(u64::MAX).saturating_add(1);
    // one longer than a description may be is refused when it is read
    std::io::stdin()
        .lock()
        .take(most)
        .read_to_string(&mut text)
        .map_err(|error| Exit::BAD_ARGS.error("the standard input cannot be read").with_source(error))?;
    Ok(text)
}

/// Each line of `text`, escaped.
fn lines(out: &mut dyn Write, text: &str) -> Result<(), ExitError> {
    text.lines().try_for_each(|line| say(out, Untrusted(line)))
}

fn say(out: &mut dyn Write, line: impl Display) -> Result<(), ExitError> {
    writeln!(out, "{line}").map_err(|error| Exit::FAILURE.error("the output cannot be written").with_source(error))
}
