//! The settings from their layers (PLAT-18): `config show`, `config schema` and `check`, each writing to the
//! streams `main` gives it.

use crate::cli::{Cli, Config};
use crate::export_cli::{ProjectSettings, project_settings};
use scopewright::Sources;
use std::io::Write;
use std::path::Path;
use sw_settings::project_keys::{Base, Became};
use sw_settings::{PresetsAlone, Settings, TOOL};
use vc_settings::{Entry, Layer, Loaded, Part, Problem, Refused, Tool, show, show_json};
use vc_ui::{Exit, ExitError, Paint, Warning, error_line};

/// The sources of this process: the system, user and project files with `--config` in place of the project's, the
/// `SCOPEWRIGHT_*` variables and each `--set`.
///
/// No project file is looked for in the app's own folder: projects lie there, where agents write, and none of them
/// brings settings.
pub fn sources(tool: &Tool<Settings>, cli: &Cli) -> Sources {
    let mut files = tool.files();
    if files.project.as_deref().is_some_and(is_in_app_folder) {
        files.project = None;
    }
    let files = match &cli.config {
        Some(config) => files.with_project(config),
        None => files,
    };
    Sources::new(tool, files, |name| std::env::var_os(name), cli.set.clone())
}

/// Whether `file` lies in the app's folder of this person.
fn is_in_app_folder(file: &Path) -> bool {
    let Some(folder) = sw_paths::this_user_folder() else {
        return false;
    };
    let (Ok(folder), Ok(file)) = (folder.canonicalize(), file.canonicalize()) else {
        // no such folder yet, or no such file
        return file.starts_with(&folder);
    };
    file.starts_with(folder)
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
        Config::Show { key, origin, json, of } => {
            let own = load(tool, sources, err)?;
            let project = project_settings(of, err)?;
            // who asks for a project asks which values are the project's
            let origin = *origin || project.is_some();
            let loaded = match &project {
                Some(project) => with_project((tool, sources), &own, project, err)?,
                None => own,
            };
            let entries = match key {
                None => loaded.entries,
                Some(key) => loaded.entries_at(key),
            };
            if entries.is_empty() {
                let key = key.as_deref().unwrap_or_default();
                let why = format!("there is no setting `{key}`: `scopewright config show` lists them");
                return Err(ExitError::new(Exit::BAD_ARGS, why));
            }
            show_entries(&entries, origin, *json, out)
        }
        Config::Schema => writeln!(out, "{:#}", tool.schema()).map_err(broken),
    }
}

/// The settings as they hold in `project`: its values over the files of `own`, and under the environment and the command
/// line, as in the app (DATA-11). A value that is not used is a warning to `err`.
fn with_project(
    (tool, sources): (&Tool<Settings>, &Sources),
    own: &Loaded<Settings>,
    project: &ProjectSettings,
    err: &mut dyn Write,
) -> Result<Loaded<Settings>, ExitError> {
    let (_, became) = Base::new(own.settings.clone(), &own.entries).with(&project.values);
    let mut layers = sources.layers(tool);
    for (value, became) in project.values.iter().zip(became) {
        let why = match became {
            Became::Used => {
                layers = layers.text(Layer::Project, &project.from, &format!("{} = {}", value.key, value.value));
                continue;
            }
            // the origin of the value that holds says what sets it
            Became::Overruled(_) => continue,
            Became::NotForProjects(why) => why.to_string(),
            Became::Wrong(_) if value.value.is_empty() => "this version cannot read what the project keeps there".to_owned(),
            Became::Wrong(why) => why,
        };
        let unused = Warning(format!("the project's `{}` is not used: {why}", value.key));
        writeln!(err, "{}", error_line(TOOL, &unused, Paint::stderr())).map_err(broken)?;
    }
    let mut loaded = layers.resolve();
    for entry in &mut loaded.entries {
        if entry.origin.layer == Layer::Project && entry.origin.source == project.from {
            // a project has no lines
            entry.origin.line = None;
        }
    }
    Ok(loaded)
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
pub fn check(tool: &Tool<Settings>, sources: &Sources, out: &mut dyn Write, err: &mut dyn Write) -> Result<(), ExitError> {
    let mut problems = sources.layers(tool).check();
    add_bad_presets(&mut problems, sources.layers(&sw_settings::presets_tool(tool.version())).check());
    for problem in &problems {
        writeln!(err, "{}", error_line(TOOL, problem, Paint::stderr())).map_err(broken)?;
    }
    if !problems.is_empty() {
        return Err(ExitError::new(Exit::CONFIG, format!("{} to fix in the settings", problems.len())));
    }
    writeln!(out, "the settings are fine").map_err(broken)
}

/// The settings for a command that uses them, with each warning to `err`.
pub fn load(tool: &Tool<Settings>, sources: &Sources, err: &mut dyn Write) -> Result<Loaded<Settings>, ExitError> {
    let (loaded, mut problems) = match sources.layers(tool).load() {
        Ok(loaded) => (Some(loaded), Vec::new()),
        Err(refused) => (None, refused.problems),
    };
    add_bad_presets(&mut problems, sources.layers(&sw_settings::presets_tool(tool.version())).resolve().problems);
    let Some(loaded) = loaded.filter(|_| problems.is_empty()) else {
        return Err(ExitError::new(Exit::CONFIG, "the settings cannot be used").with_source(Refused { problems }));
    };
    for problem in &loaded.problems {
        writeln!(err, "{}", error_line(TOOL, &Warning(problem.to_string()), Paint::stderr())).map_err(broken)?;
    }
    Ok(loaded)
}

/// Adds to `problems` the bad values of the bursts presets among those `found` by [sw_settings::presets_tool]. The
/// settings read around them, for the window; a command refuses them.
fn add_bad_presets(problems: &mut Vec<Problem>, found: Vec<Problem>) {
    for problem in found.into_iter().filter(PresetsAlone::is_bad_value) {
        if !problems.contains(&problem) {
            problems.push(problem);
        }
    }
}

/// A stream that took no more text, such as a pipe whose reader left.
fn broken(error: std::io::Error) -> ExitError {
    ExitError::new(Exit::FAILURE, "the answer could not be written").with_source(error)
}
