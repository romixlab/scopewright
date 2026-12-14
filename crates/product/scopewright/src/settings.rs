//! The settings from their layers (PLAT-18), and their page in the Settings window: each value with the place it
//! came from. A change on the page goes into the user's file, which keeps its comments, and the layers load again.

use serde::Serialize;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt;
use sw_settings::Settings;
use vc_settings::{Edit, Entry, Files, Key, Layer, Layers, Loaded, Problem, SaveError, Shown, Tool};
use ve_theme::props::Switch;
use ve_theme::settings::{Setting, SettingsUi};

/// The Settings window's pages: the section of the settings each shows, its title and what it is about.
const PAGES: [(&str, &str, &str); 1] = [("mcp", "Agents", "How agents reach this app over MCP, and how much one tool call may ask for")];

/// Where the settings come from: the files, the `SCOPEWRIGHT_*` variables and the `--set KEY=VALUE` flags.
#[derive(Debug, Clone, Default)]
pub struct Sources {
    files: Files,
    /// The variable of each setting that was set, read once at the start.
    vars: Vec<(String, OsString)>,
    sets: Vec<(String, String)>,
}

impl Sources {
    /// The `files` of `tool`, the variables of its settings as `env` gives them, and `sets`, one per `--set`.
    pub fn new(tool: &Tool<Settings>, files: Files, env: impl Fn(&str) -> Option<OsString>, sets: Vec<(String, String)>) -> Self {
        let vars = tool.keys().into_iter().filter_map(|key| env(&key.env).map(|value| (key.env, value))).collect();
        Self { files, vars, sets }
    }

    /// The layers of `tool` from these sources, the later over the earlier.
    pub fn layers<'t>(&self, tool: &'t Tool<Settings>) -> Layers<'t, Settings> {
        let var = |name: &str| self.vars.iter().find(|(n, _)| n == name).map(|(_, value)| value.clone());
        let layers = tool.layers().files(&self.files).env(var);
        self.sets.iter().fold(layers, |layers, (key, text)| layers.flag_text(key, "--set", text))
    }

    /// The user's file, which the Settings window writes; none without a home folder, and on the web.
    pub fn user_file(&self) -> Option<&std::path::Path> {
        self.files.path(Layer::User)
    }
}

/// Why a change on the settings page was not saved.
#[derive(Debug)]
pub enum WriteError {
    /// There is no user file to write to.
    NoUserFile,
    /// The change is not one the setting takes, or the file could not be read or written.
    Save(SaveError),
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoUserFile => f.write_str(NO_USER_FILE),
            Self::Save(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for WriteError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NoUserFile => None,
            Self::Save(error) => Some(error),
        }
    }
}

/// Why no setting can be changed in the window, where there is no user file.
const NO_USER_FILE: &str = if cfg!(target_arch = "wasm32") {
    "The web build keeps no settings file"
} else {
    "There is no settings file to write: HOME and XDG_CONFIG_HOME are not set"
};

/// The settings from their layers, and the page of the Settings window that shows and changes them.
#[derive(Debug)]
pub struct Layered {
    tool: Tool<Settings>,
    keys: Vec<Key>,
    sources: Sources,
    loaded: Loaded<Settings>,
    /// Transient: the text typed into a row and not yet saved, per key.
    drafts: BTreeMap<String, String>,
    /// Transient: the changes on the page that were not saved, for the bottom bar.
    failed: Vec<WriteError>,
}

impl Layered {
    /// The settings of `tool` from `sources`; a bad value is left out and named in [`Self::problems`].
    pub fn load(tool: Tool<Settings>, sources: Sources) -> Self {
        let loaded = sources.layers(&tool).resolve();
        let keys = tool.keys();
        Self {
            tool,
            keys,
            sources,
            loaded,
            drafts: BTreeMap::new(),
            failed: Vec::new(),
        }
    }

    /// The defaults alone, without files or variables: a test, the web.
    pub fn defaults() -> Self {
        Self::load(sw_settings::tool(env!("CARGO_PKG_VERSION")), Sources::default())
    }

    /// The settings in use.
    pub fn settings(&self) -> &Settings {
        &self.loaded.settings
    }

    /// What was skipped or left out on the way.
    pub fn problems(&self) -> &[Problem] {
        &self.loaded.problems
    }

    /// Sets `key` to `value` in the user's file, then loads the layers again.
    ///
    /// # Errors
    ///
    /// [`WriteError::NoUserFile`] without one, [`WriteError::Save`] when the value is wrong or the file cannot be
    /// read or written; the file stays as it was.
    pub fn set(&mut self, key: &str, value: impl Serialize) -> Result<(), WriteError> {
        self.write(|edit| edit.set(key, value).map(drop))
    }

    /// Sets `key` to `text` as a person types it, read as its variable is: `true`, `8080`.
    ///
    /// # Errors
    ///
    /// As [`Self::set`].
    pub fn set_text(&mut self, key: &str, text: &str) -> Result<(), WriteError> {
        self.write(|edit| edit.set_text(key, text).map(drop))
    }

    /// Takes `key` out of the user's file, so the layers below decide it again.
    ///
    /// # Errors
    ///
    /// As [`Self::set`].
    pub fn unset(&mut self, key: &str) -> Result<(), WriteError> {
        self.write(|edit| edit.unset(key).map(drop))
    }

    /// The changes on the page that were not saved since the last call.
    pub fn take_failed(&mut self) -> Vec<WriteError> {
        std::mem::take(&mut self.failed)
    }

    fn write(&mut self, change: impl FnOnce(&mut Edit<'_, Settings>) -> Result<(), SaveError>) -> Result<(), WriteError> {
        let path = self.sources.user_file().ok_or(WriteError::NoUserFile)?;
        let mut edit = self.tool.edit_file(Layer::User, path).map_err(WriteError::Save)?;
        change(&mut edit).map_err(WriteError::Save)?;
        edit.save().map_err(WriteError::Save)?;
        self.loaded = self.sources.layers(&self.tool).resolve();
        Ok(())
    }

    /// Declares the pages on the Settings window.
    pub fn declare(&mut self, s: &mut SettingsUi<'_>) {
        for (section, title, about) in PAGES {
            s.category(section, title, about, |s| {
                let inside = |e: &&Entry| e.key.strip_prefix(section).is_some_and(|k| k.starts_with('.'));
                let entries: Vec<Entry> = self.loaded.entries.iter().filter(inside).cloned().collect();
                for entry in &entries {
                    self.row(s, entry);
                }
            });
        }
    }

    fn row(&mut self, s: &mut SettingsUi<'_>, entry: &Entry) {
        let declared = self.keys.iter().find(|k| k.key == entry.key);
        let origin = entry.origin.to_string();
        let problem = self.loaded.problems.iter().find(|p| p.key == entry.key).map(ToString::to_string);
        let mut setting = Setting::new(&entry.key, &entry.key)
            .description(declared.map(|k| k.doc.as_str()).unwrap_or_default())
            .tooltip(format!("{}: from the {origin}", entry.key))
            .problem(problem)
            .disabled_because(self.why_fixed(entry))
            .modified(entry.origin.layer == Layer::User);
        if let Some(default) = declared.and_then(|k| k.default.as_deref()) {
            setting = setting.default_text(default);
        }
        let draft = self.drafts.get(&entry.key).cloned();
        let Some(row) = s.row(setting, |ui| control(ui, entry, draft, &origin)) else {
            return;
        };
        let done = match row.inner {
            _ if row.reset_clicked => Some(self.unset(&entry.key)),
            Typed::Switched(on) => Some(self.set(&entry.key, on)),
            Typed::Entered(text) => Some(self.set_text(&entry.key, &text)),
            Typed::Draft(text) => {
                self.drafts.insert(entry.key.clone(), text);
                None
            }
            Typed::Nothing => None,
        };
        match done {
            Some(Ok(())) => drop(self.drafts.remove(&entry.key)),
            Some(Err(error)) => self.failed.push(error),
            None => {}
        }
    }

    /// Why the row of `entry` cannot change it: no user file, or a later layer that wins over it.
    fn why_fixed(&self, entry: &Entry) -> Option<String> {
        if self.sources.user_file().is_none() {
            return Some(NO_USER_FILE.to_owned());
        }
        (entry.origin.layer > Layer::User)
            .then(|| format!("Comes from the {}, which wins over your settings file: change it there", entry.origin))
    }
}

/// What the person did to a row this frame.
enum Typed {
    Nothing,
    Switched(bool),
    /// Text typed and not yet entered.
    Draft(String),
    Entered(String),
}

/// The control of `entry`: a switch for a yes or no, a text field for the rest, a label where nothing can be typed.
fn control(ui: &mut egui::Ui, entry: &Entry, draft: Option<String>, origin: &str) -> Typed {
    let value = match &entry.value {
        Shown::Value(value) => value,
        Shown::Unset => return label(ui, "not set"),
        Shown::Secret => return label(ui, "set, not shown"),
        Shown::Held(why) => return label(ui, &format!("held, none of it is used: {why}")),
    };
    if let Some(mut on) = value.as_bool() {
        // The row names the setting; the switch carries no label of its own.
        let switched = ui.add(Switch::new(&mut on, "").tooltip(origin)).changed();
        return if switched { Typed::Switched(on) } else { Typed::Nothing };
    }
    let shown = value.as_str().map_or_else(|| value.to_string(), ToOwned::to_owned);
    let mut text = draft.unwrap_or_else(|| shown.clone());
    let field = ui.add(egui::TextEdit::singleline(&mut text).desired_width(120.0)).on_hover_text(origin);
    if field.lost_focus() && text != shown {
        Typed::Entered(text)
    } else if field.changed() {
        Typed::Draft(text)
    } else {
        Typed::Nothing
    }
}

fn label(ui: &mut egui::Ui, text: &str) -> Typed {
    ui.label(text);
    Typed::Nothing
}
