//! An analysis script as its session gives it, and what the session's list keeps of a part of its lane (SCR-4).

use crate::analysis::several::Several;
use std::sync::Arc;
use sw_analyses_api::ScriptedSettingsOwned;
use sw_api_types::TrackRef;
use sw_script::Language;
use sw_script_api::ScriptRevision;

/// The text of a script and what runs it.
#[derive(Clone)]
pub struct Source {
    /// Its name.
    pub name: String,
    /// Its text.
    pub text: String,
    /// Its text's revision.
    pub revision: ScriptRevision,
    /// Whether it waits for a first Run: nothing of it is run until then.
    pub waits: bool,
    /// The language it is written in.
    pub language: Arc<dyn Language>,
}

/// Why a session gives no [Source] of a script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoScript {
    /// The project has no such script, or it is no analysis.
    Unknown,
    /// It is one of an older version, not brought in yet.
    Old,
    /// This app runs no scripts, for the reason given.
    NoLanguage(&'static str),
}

/// What a computed result was made with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MadeWith {
    pub(crate) revision: ScriptRevision,
    pub(crate) settings: ScriptedSettingsOwned,
}

/// The settings of a part, and what its script came to.
///
/// Two are equal when their settings are: that is what makes two parts of one lane.
#[derive(Debug, Clone)]
pub(crate) struct Scripted {
    /// The settings its lane has now.
    pub(crate) settings: ScriptedSettingsOwned,
    /// What the tracks it shows were made with; `None` before the first are.
    pub(crate) made: Option<MadeWith>,
    /// The tracks after the first.
    pub(crate) more: Vec<TrackRef>,
    /// The revision its script was last started with, by a person or by itself; 0 for none.
    pub(crate) tried: ScriptRevision,
    /// The revision its lane last said that it waits; 0 for none.
    pub(crate) told: ScriptRevision,
}

impl PartialEq for Scripted {
    fn eq(&self, other: &Self) -> bool {
        self.settings == other.settings
    }
}

impl Several for Scripted {
    fn more(&self) -> &[TrackRef] {
        &self.more
    }

    fn set_more(&mut self, more: Vec<TrackRef>) {
        self.more = more;
    }
}

impl Scripted {
    /// A part of a lane with `settings`, nothing made yet.
    pub(crate) fn new(settings: ScriptedSettingsOwned) -> Self {
        let none = ScriptRevision(0);
        Self { settings, made: None, more: Vec::new(), tried: none, told: none }
    }

    /// The revision of what it shows; 0, which no text has, where it shows nothing or the result of other settings.
    pub(crate) fn revision(&self) -> ScriptRevision {
        let made = self.made.as_ref().filter(|made| made.settings == self.settings);
        made.map_or(ScriptRevision(0), |made| made.revision)
    }

    /// Whether the text of `revision` gives another result than the one it shows, and was not tried; for a text that
    /// `waits`, whether its lane has not said so yet.
    pub(crate) fn is_behind(&self, (revision, waits): (ScriptRevision, bool)) -> bool {
        let last = if waits { self.told } else { self.tried };
        self.revision() != revision && last != revision
    }

    /// Notes that the text of `revision` was begun, or that its lane said that it `waits`: not again before it changes.
    pub(crate) fn begun(&mut self, (revision, waits): (ScriptRevision, bool)) {
        *(if waits { &mut self.told } else { &mut self.tried }) = revision;
    }
}
