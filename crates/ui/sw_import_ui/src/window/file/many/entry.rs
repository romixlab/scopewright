//! One of many files: how its look and its import went, and what keeps it out (DATA-15).

use super::super::holds::Holds;
use super::super::words::sentence;
use super::ManySource;
use super::differs::Shape;
use eventfull_table_api::{ConditionOwned, NoteLevel};
use std::collections::BTreeMap;
use sw_data::import::Looked;
use ve_theme::Tone;
use ww_si::Bytes;

/// How the look at a file stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Look {
    /// It is to be looked at with the settings as they are.
    Due,
    /// The app was asked.
    Asked,
    /// Nobody looked at it with these settings.
    Old,
    Good,
    /// Why it can't be read, without a full stop.
    Failed(String),
}

/// How its import went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Import {
    No,
    /// It is one of those the app takes in now.
    Asked,
    Done,
    /// Why it was not taken in, without a full stop.
    Failed(String),
    /// The import ended before it.
    NotReached,
}

/// Why a file is not taken in as it stands; a sentence without its full stop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Fault {
    /// Nothing in the window helps: the import goes without it.
    Out(String),
    /// The person can put it right, or leave the file out.
    Fix(String),
}

/// What holds for all files in one frame.
pub(super) struct Common {
    /// The conditions the person added; none while they are not typed to the end.
    pub added: Vec<ConditionOwned>,
    /// How many tables of files that are taken get each name.
    pub names: BTreeMap<String, usize>,
}

/// What the list says of a file.
pub(super) struct Mark {
    pub word: &'static str,
    pub tone: Tone,
    /// Why, in sentences; empty where nothing is to be said.
    pub why: String,
}

/// One of the files.
pub(super) struct Entry {
    pub name: String,
    pub size: Bytes<u64>,
    /// The group of files it is read with. `None` where it can't be read at all, for the reason `off`.
    pub group: Option<usize>,
    pub off: Option<String>,
    /// The person wants it.
    pub is_ticked: bool,
    /// What its tables are named after.
    pub stem: String,
    pub look: Look,
    pub import: Import,
    /// What the last look that worked found.
    pub holds: Option<Holds>,
    pub shape: Option<Shape>,
    /// How it differs from the others of its group.
    pub differs: Option<String>,
}

impl Entry {
    /// The file `source`, in the group `group`, or out for a reason.
    pub fn new(source: ManySource, stem: String, group: Result<usize, String>) -> Self {
        let (group, off) = match group {
            Ok(group) => (Some(group), None),
            Err(why) => (None, Some(why)),
        };
        Self {
            name: source.name,
            size: source.size,
            is_ticked: off.is_none(),
            look: if off.is_none() { Look::Due } else { Look::Old },
            group,
            off,
            stem,
            import: Import::No,
            holds: None,
            shape: None,
            differs: None,
        }
    }

    pub fn shown_name(&self) -> String {
        sw_panels::shown_name(&self.name)
    }

    /// Why it can't be ticked.
    pub fn no_tick(&self) -> Option<&str> {
        if self.import == Import::Done {
            return Some("It is in the project already");
        }
        self.off.as_deref()
    }

    /// Whether it counts among those to take in.
    pub fn is_wanted(&self) -> bool {
        self.is_ticked && self.no_tick().is_none()
    }

    /// Takes what a look found. What was picked of an older one stays where the parts are the same.
    pub fn found(&mut self, looked: Looked) {
        self.shape = Some(Shape::of(&looked.found.parts));
        self.holds = Some(Holds::new(looked, &self.stem, self.holds.take()));
        self.look = Look::Good;
    }

    /// The names its tables get, where it is taken in.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        let holds = self.holds.as_ref().filter(|_| self.is_wanted() && self.look == Look::Good);
        holds.into_iter().flat_map(|holds| {
            let taken = (0..holds.parts().len()).filter(move |at| holds.is_taken(*at));
            taken.map(move |at| holds.name(at))
        })
    }

    /// What keeps it out, where its reader is ready.
    pub fn fault(&self, common: &Common) -> Option<Fault> {
        if let Some(why) = self.no_tick() {
            return Some(Fault::Out(why.to_owned()));
        }
        let holds = match &self.look {
            Look::Due | Look::Asked => return Some(Fault::Fix("It is being looked at".to_owned())),
            Look::Old => return Some(Fault::Fix("It was not looked at with these settings".to_owned())),
            Look::Failed(why) => return Some(Fault::Out(format!("It can't be read: {why}"))),
            Look::Good => self.holds.as_ref()?,
        };
        if holds.tables().0 == 0 {
            return holds.problem().map(Fault::Out);
        }
        let shared = || self.names().find(|name| common.names.get(*name).is_some_and(|times| *times > 1));
        let shares = || {
            let name = sw_panels::shown(shared()?);
            Some(format!("A table of another file gets the name \"{name}\" too. Change one of them"))
        };
        holds.problem().or_else(|| holds.clash(&common.added)).or_else(shares).map(Fault::Fix)
    }

    /// What the list says of it, where `fault` keeps it out.
    pub fn mark(&self, fault: Option<&Fault>) -> Mark {
        let mark = |word, tone, why: String| Mark { word, tone, why };
        match (&self.import, &self.look) {
            (Import::Done, _) => return mark("Taken in", Tone::Good, String::new()),
            (Import::Failed(why), _) => return mark("Not taken in", Tone::Crit, format!("{why}.")),
            (Import::NotReached, _) => return mark("Not reached", Tone::Warn, "The import ended before it.".to_owned()),
            (Import::No | Import::Asked, Look::Due | Look::Asked) => {
                return mark("Waits", Tone::Neutral, "It is still to be looked at.".to_owned());
            }
            (Import::No | Import::Asked, _) => {}
        }
        match fault {
            Some(Fault::Out(why)) => mark("Left out", Tone::Crit, format!("{why}.")),
            Some(Fault::Fix(why)) => mark("Not ready", Tone::Warn, format!("{why}.")),
            None => self.doubts(),
        }
    }

    /// What is to be said of a file that can be taken in.
    fn doubts(&self) -> Mark {
        let notes = self.holds.iter().flat_map(|holds| &holds.looked.found.notes);
        let of = |level: NoteLevel| notes.clone().filter(move |note| note.level == level).map(|note| sentence(&note.text));
        let (failed, doubtful): (Vec<String>, Vec<String>) = (of(NoteLevel::Failed).collect(), of(NoteLevel::Doubtful).collect());
        let differs = self.differs.iter().map(|why| format!("{why}."));
        let (word, tone) = match (failed.is_empty(), self.differs.is_none(), doubtful.is_empty()) {
            (false, ..) => ("In part", Tone::Crit),
            (true, false, _) => ("Differs", Tone::Warn),
            (true, true, false) => ("Doubtful", Tone::Warn),
            (true, true, true) => ("Ready", Tone::Good),
        };
        let why: Vec<String> = failed.iter().cloned().chain(differs).chain(doubtful.iter().cloned()).collect();
        Mark { word, tone, why: why.join(" ") }
    }
}
