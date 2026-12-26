//! The group Settings: what the project sets for all who open it, what of it is not used, and the keys it leaves to each person.

use crate::list::Kind;
use crate::row::{self, Mark};
use egui::Ui;
use sw_api::Caller;
use sw_api::sw_api_types::DataRoot;
use sw_api::sw_data_api::{Data as _, EntryInfoOwned, ProjectSettingOwned, SettingLayer, SettingUseOwned};
use sw_panels::Failed;
use sw_settings::project_keys;
use ve_theme::{Tip, Tone};

/// Most settings read of a project; more are listed by their size alone.
const READ_MAX: usize = 1024;
/// Most characters of a value beside its key.
const VALUE_CHARS_MAX: usize = 40;

/// What the project's settings say, as last read.
#[derive(Debug, Default)]
pub(crate) struct Said(Vec<ProjectSettingOwned>);

/// Reads the settings of the caller's project, page after page.
pub(crate) async fn read(api: &Caller) -> Result<Said, Failed> {
    let (mut said, mut after) = (Vec::new(), None);
    loop {
        let page = api.data().settings(&api.cx(), after).await?;
        said.extend(page.settings.into_inner());
        after = page.next;
        if after.is_none() || said.len() >= READ_MAX {
            return Ok(Said(said));
        }
    }
}

/// The key of `entry`, a setting.
pub(crate) fn key(entry: &EntryInfoOwned) -> Option<&str> {
    match DataRoot::split(entry.path.0.as_str()) {
        Some((DataRoot::Settings, key)) => Some(key),
        _ => None,
    }
}

impl Said {
    fn of(&self, entry: &EntryInfoOwned) -> Option<&ProjectSettingOwned> {
        let key = key(entry)?;
        self.0.iter().find(|one| one.key.as_str() == key)
    }

    /// The value of `entry` for its line; none for what is no setting.
    pub(crate) fn fact(&self, entry: &EntryInfoOwned) -> Option<String> {
        let value = sw_panels::shown(&self.of(entry)?.value);
        let cut: String = value.chars().take(VALUE_CHARS_MAX).collect();
        Some(if cut.len() < value.len() { format!("{cut}…") } else { cut })
    }

    /// Why the setting `entry` is not in use, where it is not.
    pub(crate) fn mark(&self, entry: &EntryInfoOwned) -> Option<Mark> {
        let overruled = |by| Mark::new("overruled", Tone::Warn, format!("{by} sets it too, and wins here"));
        match &self.of(entry)?.used {
            SettingUseOwned::Used => None,
            SettingUseOwned::Ignored { why } => {
                Some(Mark::new("ignored", Tone::Warn, format!("It changes nothing here: {}", sw_panels::shown(why))))
            }
            SettingUseOwned::Overruled { by: SettingLayer::Environment } => Some(overruled("An environment variable")),
            SettingUseOwned::Overruled { by: SettingLayer::CommandLine } => Some(overruled("The command line")),
            SettingUseOwned::Overruled { .. } => Some(overruled("Another place")),
            SettingUseOwned::Unknown(_) => Some(Mark::new("state unknown", Tone::Warn, "A later version of the app says more of it")),
        }
    }
}

/// Lists, faint, each key a project may set and `lines` does not hold, with what it is for.
pub(crate) fn keys(ui: &mut Ui, lines: &[row::Line]) {
    let is_set = |key: &str| lines.iter().any(|line| line.kind == Kind::Settings && line.name == key);
    for key in project_keys::all().filter(|key| !is_set(key)) {
        let line = row::faint(ui, key);
        Tip::new(key)
            .text("A project may set this for all who open it. This one does not, so each person's own value holds.")
            .show(line);
    }
}
