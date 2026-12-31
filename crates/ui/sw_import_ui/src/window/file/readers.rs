//! Which reader takes the file: what each says of it, the one chosen, and its settings.

use super::kept;
use super::words::{counted, length, sentence};
use egui::{RadioButton, Ui};
use eventfull_reader_api::Sure;
use serde_json::Value;
use std::collections::BTreeSet;
use sw_data::import::{Offered, ReadAs, ReaderOffer};
use sw_module_form::{Groups, ModuleForm, Refused};
use sw_modules::Kept;
use sw_waves::{SCOPES_FIELD, SCOPES_GROUP};
use ve_basics::fold_rest;
use ve_theme::props::{hint, notice};
use ve_theme::{Tip, Tone, UiExt as _};

/// How many readers that may take the file are in view; the rest is under a fold.
const READERS_IN_VIEW: usize = 5;

/// A setting the reader refused, and why. Its texts come from outside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Refusal {
    pub group: String,
    pub field: String,
    /// Ready to show.
    pub why: String,
}

/// A reader, and its settings once it was chosen.
struct Reader {
    offer: ReaderOffer,
    form: Option<ModuleForm>,
}

impl Reader {
    /// Whether it does not say that the file is not its own.
    fn takes(&self) -> bool {
        self.offer.sure != Sure::No
    }

    /// Its settings as a form, made from the model it gives, with what of `own` is of them.
    fn open(&mut self, own: &Groups) {
        if self.form.is_none() {
            self.fill();
            self.set_own(own);
        }
    }

    /// Puts what of `own` is of its settings in their place. What it does not take, as one of another version may be, is
    /// left out whole.
    fn set_own(&mut self, own: &Groups) {
        let Some(form) = &mut self.form else { return };
        let settings = &self.offer.info.settings;
        let own = own.iter().filter(|(group, _)| settings.contains(group));
        form.set_own(own.map(|(group, values)| (group.clone(), values.clone())).collect());
        if form.values().is_err() {
            form.set_own(Groups::new());
        }
        // the scopes picked are those of one file, and the next has others
        form.set(SCOPES_GROUP, SCOPES_FIELD, None);
    }

    fn fill(&mut self) {
        let offer = &self.offer;
        self.form.get_or_insert_with(|| {
            let mut groups = offer.groups.clone();
            for group in &mut groups {
                group.label = sw_panels::shown_name(&group.label);
            }
            ModuleForm::new(&groups, &offer.info.settings).drawn(SCOPES_GROUP, SCOPES_FIELD)
        });
    }
}

/// The readers offered, and the one chosen.
pub(super) struct Readers {
    all: Vec<Reader>,
    chosen: Option<usize>,
    /// What the file is where it is only kept.
    pub kept: Kept,
    /// What the person set for such files before, by group and field.
    own: Groups,
}

impl Readers {
    /// Those `offered`. The best is chosen; where none is, the person has to. One with the network is never chosen for the
    /// person, whatever the offer says: a look gives it the file, and it can send that away.
    pub fn new(offered: Offered) -> Self {
        let all = offered.readers.into_iter().map(|offer| Reader { offer, form: None });
        let mut readers = Self {
            all: all.collect(),
            chosen: None,
            kept: offered.kept,
            own: Groups::new(),
        };
        if let Some(best) = offered.best.and_then(|at| usize::try_from(at.get()).ok()) {
            let has_network = readers.all.get(best).is_some_and(|reader| reader.offer.has_network);
            if !has_network {
                readers.choose(best);
            }
        }
        readers
    }

    /// Chooses the reader at `at`. Whether that is another than before; one that says no is never chosen.
    fn choose(&mut self, at: usize) -> bool {
        let Some(reader) = self.all.get_mut(at).filter(|reader| reader.takes()) else {
            return false;
        };
        reader.open(&self.own);
        self.chosen.replace(at) != Some(at)
    }

    fn chosen(&self) -> Option<&Reader> {
        self.all.get(self.chosen?)
    }

    /// Starts each reader with what of `own` is of its settings, by group and field.
    pub fn set_own(&mut self, own: &Groups) {
        self.own = own.clone();
        self.all.iter_mut().for_each(|reader| reader.set_own(own));
    }

    /// What the person set of the reader chosen: only what is not the reader's own.
    pub fn own(&self) -> Option<&Groups> {
        Some(self.chosen()?.form.as_ref()?.own())
    }

    /// The scopes of a simulation that the reader chosen takes in, by their paths; empty for all.
    pub fn scopes(&self) -> BTreeSet<String> {
        let form = self.chosen().and_then(|reader| reader.form.as_ref());
        let picks = form.and_then(|form| form.value(SCOPES_GROUP, SCOPES_FIELD)?.as_array());
        picks.into_iter().flatten().filter_map(|path| path.as_str().map(str::to_owned)).collect()
    }

    /// Has the reader chosen take in the scopes `picks`, or all where there is none.
    pub fn pick_scopes(&mut self, picks: &BTreeSet<String>) {
        let reader = self.chosen.and_then(|at| self.all.get_mut(at));
        if let Some(form) = reader.and_then(|reader| reader.form.as_mut()) {
            let picks = (!picks.is_empty()).then(|| Value::from_iter(picks.iter().cloned()));
            form.set(SCOPES_GROUP, SCOPES_FIELD, picks);
        }
    }

    /// The name of the reader chosen.
    pub fn label(&self) -> Option<String> {
        Some(sw_panels::shown_name(&self.chosen()?.offer.info.label))
    }

    /// Whether any may take the file.
    pub fn any_takes(&self) -> bool {
        self.all.iter().any(Reader::takes)
    }

    /// Whether the reader chosen is a program from outside.
    pub fn is_program(&self) -> bool {
        self.chosen().is_some_and(|reader| reader.offer.is_program)
    }

    /// Why nothing can be read yet.
    pub fn problem(&self) -> Option<String> {
        if !self.any_takes() {
            Some(kept::no_tables(self.kept))
        } else if self.chosen().is_none() {
            Some("No reader is chosen. Choose one above".to_owned())
        } else {
            None
        }
    }

    /// The reader chosen with its settings as they are; the error is a sentence. `None` while none is chosen.
    pub fn read_as(&self) -> Option<Result<ReadAs, String>> {
        let reader = self.chosen()?;
        let values = reader.form.as_ref().map_or_else(|| Ok(Vec::new()), ModuleForm::values);
        Some(values.map(|settings| ReadAs { reader: reader.offer.id.clone(), settings }))
    }

    /// Draws the readers. Whether another was chosen.
    pub fn choice_ui(&mut self, ui: &mut Ui) -> bool {
        let (takers, others): (Vec<usize>, Vec<usize>) = (0..self.all.len()).partition(|at| self.all.get(*at).is_some_and(Reader::takes));
        Tip::new("Reader")
            .text("What reads the file. A change has the file looked at again")
            .show(ui.strong("Reader"));
        if takers.is_empty() {
            if self.kept == Kept::Unknown {
                notice(ui, Tone::Warn, "No reader takes this file. It is kept as it is, and its bytes can be looked at.");
            } else {
                hint(ui, format!("{}.", kept::no_tables(self.kept)));
            }
        } else if self.chosen.is_none() {
            let may = counted(length(&takers), "reader");
            let mut offers = self.all.iter().filter(|reader| reader.takes()).map(|reader| &reader.offer);
            let is_any_sure = offers.clone().any(|offer| offer.sure == Sure::Sure);
            let why = if offers.any(|offer| offer.has_network) {
                "one with the network gets it only if you choose it"
            } else if is_any_sure {
                "more than one fits it well"
            } else {
                "none is sure to be the right one"
            };
            notice(ui, Tone::Warn, format!("{may} may take this file, and {why}. Choose one."));
        }
        let mut picked = None;
        let (seen, rest) = takers.split_at(takers.len().min(READERS_IN_VIEW));
        self.rows(ui, seen, &mut picked);
        if !rest.is_empty() {
            let has_chosen = self.chosen.is_some_and(|at| rest.contains(&at));
            let with = if has_chosen { ", the chosen one among them" } else { "" };
            let header = format!("{} that may take it too{with}", counted(length(rest), "reader"));
            let (header, _) = fold_rest(ui, "sw_import_ui.takers", header, |ui| self.rows(ui, rest, &mut picked));
            Tip::new("Further readers").text("Shows those that are less sure").show(header);
        }
        if !others.is_empty() {
            let header = format!("{} for other files", counted(length(&others), "reader"));
            let (header, _) = fold_rest(ui, "sw_import_ui.others", header, |ui| self.rows(ui, &others, &mut picked));
            Tip::new("Readers that say no").text("Shows why each does not take this file").show(header);
        }
        picked.is_some_and(|at| self.choose(at))
    }

    fn rows(&self, ui: &mut Ui, places: &[usize], picked: &mut Option<usize>) {
        for at in places {
            if let Some(reader) = self.all.get(*at)
                && row(ui, reader, self.chosen == Some(*at))
            {
                *picked = Some(*at);
            }
        }
    }

    /// Draws the settings of the reader chosen, `refused` at its row. Whether a value changed.
    pub fn settings_ui(&mut self, ui: &mut Ui, refused: Option<&Refusal>) -> bool {
        let Some(reader) = self.chosen.and_then(|at| self.all.get_mut(at)) else {
            return false;
        };
        let Some(form) = &mut reader.form else {
            return false;
        };
        let offer = &reader.offer;
        // the scopes are picked in the list of what the file has
        let is_all_drawn = !offer.info.settings.is_empty() && offer.info.settings.iter().all(|group| group == SCOPES_GROUP);
        if is_all_drawn && refused.is_none() {
            return false;
        }
        // the form shows it at its row, or below its group; a group the reader does not have is not in the form
        let is_in_form =
            |refusal: &&Refusal| offer.info.settings.contains(&refusal.group) && offer.groups.iter().any(|group| group.id == refusal.group);
        if let Some(refusal) = refused.filter(|refusal| !is_in_form(refusal)) {
            let field = sw_panels::shown_name(&refusal.field);
            notice(ui, Tone::Crit, format!("The reader refuses its setting \"{field}\": {}", refusal.why));
        }
        if form.is_empty() {
            hint(ui, "This reader has no settings.");
            return false;
        }
        let refused = refused
            .filter(is_in_form)
            .map(|refusal| Refused { group: &refusal.group, field: &refusal.field, why: &refusal.why });
        form.ui(ui, refused)
    }
}

/// How sure a reader is: in a word, its tone, and what that means.
const fn how_sure(sure: Sure) -> (&'static str, Tone, &'static str) {
    match sure {
        Sure::Sure => ("sure", Tone::Good, "It knows the file as its own"),
        Sure::Perhaps => ("perhaps", Tone::Neutral, "The file may be its own. Look at what it finds"),
        Sure::No => ("no", Tone::Off, "It says that the file is not its own"),
        Sure::Unknown(_) => ("unknown", Tone::Warn, "This version does not know how sure it is. Look at what it finds"),
    }
}

/// A reader with what it says of the file. Whether it was clicked.
fn row(ui: &mut Ui, reader: &Reader, is_chosen: bool) -> bool {
    let offer = &reader.offer;
    let name = sw_panels::shown_name(&offer.info.label);
    let reason = sentence(&offer.reason);
    let reason = if reason.is_empty() {
        "It gives no reason.".to_owned()
    } else {
        reason
    };
    let is_clicked = ui.horizontal_wrapped(|ui| {
        let off = (!reader.takes()).then_some(reason.as_str());
        let radio = Tip::new(name.as_str())
            .text(sentence(&offer.info.about))
            .off_because(off)
            .show(ui.add_enabled(off.is_none(), RadioButton::new(is_chosen, name.as_str())));
        let (sure, tone, means) = how_sure(offer.sure);
        ui.badge(sure, tone, means);
        if offer.is_program {
            ui.badge(
                "from outside",
                Tone::Warn,
                "A program you allowed, not a part of this app. What it says is its own words",
            );
            ui.muted_label(format!("of the program {}", sw_panels::shown_name(&offer.module_label)));
        }
        radio.clicked()
    });
    hint(ui, reason);
    if offer.has_network && reader.takes() {
        notice(
            ui,
            Tone::Warn,
            "This program has the network. Once you choose it, it gets the file and can send it away.",
        );
    }
    is_clicked.inner
}
