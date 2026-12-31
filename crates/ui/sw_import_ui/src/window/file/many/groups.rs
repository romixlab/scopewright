//! The files of one reader among many, and its settings, which hold for all of them (DATA-15).

use super::super::kept;
use super::super::readers::{Readers, Refusal};
use super::super::words::{clause, counted, sentence};
use super::ManySource;
use egui::{Button, Ui};
use eventfull_reader_api::Sure;
use sw_data::import::{Offered, ReadAs, ReaderId};
use sw_modules::Kept;
use ve_theme::Tip;
use ve_theme::props::hint;

/// Who may read a file: the best reader, or all that may where none is the best.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Key {
    Best(ReaderId),
    Any(Vec<ReaderId>),
}

/// The files that the same reader is the best for.
pub(super) struct Group {
    key: Key,
    pub readers: Readers,
    /// The name of its first file, which the readers speak of.
    first: String,
    /// How many files it has.
    pub files: usize,
    /// The setting the reader refused.
    refusal: Option<Refusal>,
    /// Why the settings do not read, without a full stop.
    broken: Option<String>,
}

fn key(offered: &Offered) -> Option<Key> {
    let best = offered.best.and_then(|at| offered.readers.get(usize::try_from(at.get()).ok()?));
    if let Some(best) = best.filter(|best| !best.has_network) {
        return Some(Key::Best(best.id.clone()));
    }
    let any: Vec<ReaderId> = offered
        .readers
        .iter()
        .filter(|reader| reader.sure != Sure::No)
        .map(|reader| reader.id.clone())
        .collect();
    (!any.is_empty()).then_some(Key::Any(any))
}

impl Group {
    /// The place in `groups` of the one `file` belongs to, a new one where it is the first; the error says why no reader
    /// takes it, without a full stop.
    pub fn of(groups: &mut Vec<Self>, file: &ManySource) -> Result<usize, String> {
        let offered = file.offered.as_ref().map_err(|why| clause(why))?;
        let Some(key) = key(offered) else {
            let why = offered.readers.first().map(|reader| sentence(&reader.reason)).unwrap_or_default();
            return Err(match offered.kept {
                Kept::Unknown => clause(format!("No reader takes this file. {why}").trim()),
                kept => format!("{}. Import it on its own to keep it", kept::no_tables(kept)),
            });
        };
        if let Some(at) = groups.iter().position(|group| group.key == key) {
            return Ok(at);
        }
        groups.push(Self {
            key,
            readers: Readers::new(offered.clone()),
            first: file.name.clone(),
            files: 0,
            refusal: None,
            broken: None,
        });
        Ok(groups.len().saturating_sub(1))
    }

    /// How the files are read, with the settings as they are; `None` while that is not known.
    pub fn read_as(&mut self) -> Option<ReadAs> {
        match self.readers.read_as()? {
            Ok(read_as) => Some(read_as),
            Err(why) => {
                self.broken = Some(clause(&why));
                None
            }
        }
    }

    /// Takes that the reader refused a setting; `why` is ready to show.
    pub fn refuses(&mut self, group: &str, field: &str, why: String) {
        self.refusal = Some(Refusal { group: group.to_owned(), field: field.to_owned(), why });
    }

    /// Forgets what was wrong with the settings before.
    pub fn forget(&mut self) {
        (self.refusal, self.broken) = (None, None);
    }

    /// Why none of its files can be read as it stands, without a full stop.
    pub fn problem(&self) -> Option<String> {
        if let Some(why) = self.readers.problem() {
            return Some(why);
        }
        if self.refusal.is_some() {
            return Some("The reader refuses a setting. Change it".to_owned());
        }
        self.broken.clone()
    }

    fn name(&self) -> String {
        let reader = self.readers.label().unwrap_or_else(|| "No reader chosen".to_owned());
        format!("{reader}: {}", counted(self.files as u64, "file"))
    }

    /// Draws its readers and the settings of the one chosen. Whether its files are to be looked at again.
    pub fn ui(&mut self, ui: &mut Ui) -> bool {
        if self.files > 1 {
            let first = sw_panels::shown_name(&self.first);
            hint(ui, format!("For all {} files of this group. What the readers say is of {first}.", self.files));
        }
        let is_other = self.readers.choice_ui(ui);
        if is_other {
            self.forget();
        }
        let is_set = self.readers.problem().is_none() && self.readers.settings_ui(ui, self.refusal.as_ref());
        is_other || is_set
    }
}

/// Draws the groups where there are several, with the one `shown` marked. The one the person clicked.
pub(super) fn choice_ui(ui: &mut Ui, groups: &[Group], shown: Option<usize>) -> Option<usize> {
    if groups.len() < 2 {
        return None;
    }
    let mut clicked = None;
    let heading = ui.strong("The files are read by different readers");
    Tip::new("Groups")
        .text("Each group has its reader and its settings. A click shows them, with its first file")
        .show(heading);
    ui.horizontal_wrapped(|ui| {
        for (at, group) in groups.iter().enumerate() {
            let name = group.name();
            let button = ui.add(Button::selectable(shown == Some(at), name.as_str()));
            if button.clicked() {
                clicked = Some(at);
            }
            Tip::new(name).text("Shows the reader and the settings of these files").show(button);
        }
    });
    clicked
}
