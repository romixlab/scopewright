//! The settings from their layers (PLAT-18): `config show`, `config schema` and `check`, each writing to the
//! streams `main` gives it.

use crate::cli::{Cli, Config};
use scopewright::Sources;
use std::io::Write;
use sw_settings::{Settings, TOOL};
use vc_settings::{Entry, Layers, Loaded, Part, Tool, show, show_json};
use vc_ui::{Exit, ExitError, Paint, Warning, error_line};

/// The sources of this process: the system, user and project files with `--config` in place of the project's, the
/// `SCOPEWRIGHT_*` variables and each `--set`.
pub fn sources(tool: &Tool<Settings>, cli: &Cli) -> Sources {
    let files = tool.files();
    let files = match &cli.config {
        Some(config) => files.with_project(config),
        None => files,
    };
    Sources::new(tool, files, |name| std::env::var_os(name), cli.set.clone())
}

/// Runs `scopewright config`: the answer to `out`, each warning to `err`.
pub fn config(
    tool: &Tool<Settings>,
    sources: &Sources,
    command: &Config,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), ExitError> {
    match command {
        Config::Show { key, origin, json } => {
            let loaded = load(sources.layers(tool), err)?;
            let entries = match key {
                None => loaded.entries,
                Some(key) => loaded.entries_at(key),
            };
            if entries.is_empty() {
                let key = key.as_deref().unwrap_or_default();
                let why = format!("there is no setting `{key}`: `scopewright config show` lists them");
                return Err(ExitError::new(Exit::BAD_ARGS, why));
            }
            show_entries(&entries, *origin, *json, out)
        }
        Config::Schema => writeln!(out, "{:#}", tool.schema()).map_err(broken),
    }
}

/// Writes `entries` as TOML, each with its origin when `origin` asks for it, or as JSON when `json` does.
fn show_entries(entries: &[Entry], origin: bool, json: bool, out: &mut dyn Write) -> Result<(), ExitError> {
    if json {
        return writeln!(out, "{:#}", show_json(entries)).map_err(broken);
    }
    let paint = Paint::stdout();
    let part = |part, text: &str| match part {
        Part::Key => paint.id(text),
        Part::Value => text.to_owned(),
        Part::Comment => paint.dim(text),
    };
    write!(out, "{}", show(entries, origin, part)).map_err(broken)
}

/// Runs `scopewright check`: every problem of every layer to `err`, and a failure when there is one.
pub fn check(layers: Layers<'_, Settings>, out: &mut dyn Write, err: &mut dyn Write) -> Result<(), ExitError> {
    let problems = layers.check();
    for problem in &problems {
        writeln!(err, "{}", error_line(TOOL, problem, Paint::stderr())).map_err(broken)?;
    }
    if !problems.is_empty() {
        return Err(ExitError::new(Exit::CONFIG, format!("{} to fix in the settings", problems.len())));
    }
    writeln!(out, "the settings are fine").map_err(broken)
}

/// The settings for a command that uses them, with each warning to `err`.
fn load(layers: Layers<'_, Settings>, err: &mut dyn Write) -> Result<Loaded<Settings>, ExitError> {
    let refused = |refused| ExitError::new(Exit::CONFIG, "the settings cannot be used").with_source(refused);
    let loaded = layers.load().map_err(refused)?;
    for problem in &loaded.problems {
        writeln!(err, "{}", error_line(TOOL, &Warning(problem.to_string()), Paint::stderr())).map_err(broken)?;
    }
    Ok(loaded)
}

/// A stream that took no more text, such as a pipe whose reader left.
fn broken(error: std::io::Error) -> ExitError {
    ExitError::new(Exit::FAILURE, "the answer could not be written").with_source(error)
}
