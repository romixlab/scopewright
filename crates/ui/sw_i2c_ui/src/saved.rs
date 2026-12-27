//! The saved transactions of the bus: those of the project, in the bus's file, and the list kept on this PC for every
//! project, each brought into the other by a click (I2C-4). Every change of them is kept at once.

use crate::bus::TileBus;
use crate::draft;
use crate::line::OneLine;
use crate::named;
use crate::on_pc::OnPc;
use egui::{Align, Button, Layout, RichText, TextEdit, Ui, WidgetType, vec2};
use sw_api::sw_library_api::{I2cTransactionOwned, NAME_MAX};
use sw_i2c::bench::{BusFile, TRANSACTIONS_MAX};
use sw_regmap_ui::control_row;
use ve_theme::props::{Segmented, hint};
use ve_theme::{Tip, Tone, UiExt as _, props};
use ww_api::prelude::MaxLen;

/// Width of the name field, in points.
const NAME_WIDTH: f32 = 90.0;
/// Why a full list takes no more.
pub(crate) const FULL: &str = "The list is full. Remove a transaction first.";

/// A transaction taken out of a list, to put back where it stood.
#[derive(Debug, Clone)]
pub(crate) struct Removed {
    at: usize,
    transaction: I2cTransactionOwned,
}

impl Removed {
    /// Takes the transaction `at` out of `list`; `None` when it has none there.
    pub(crate) fn take(list: &mut Vec<I2cTransactionOwned>, at: usize) -> Option<Self> {
        (at < list.len()).then(|| Self { at, transaction: list.remove(at) })
    }

    /// Puts it back into `list`, at the end when that is shorter now.
    pub(crate) fn put_back(self, list: &mut Vec<I2cTransactionOwned>) {
        list.insert(self.at.min(list.len()), self.transaction);
    }
}

/// The button that puts back what was `removed` last, called `name` for screen readers; whether it was clicked. `why`
/// says why the list takes nothing now.
pub(crate) fn undo_button(ui: &mut Ui, removed: Option<&Removed>, name: &str, why: Option<&str>) -> bool {
    let nothing = removed.is_none().then_some("No transaction was removed");
    let why = nothing.or(why);
    let about = removed.map_or_else(String::new, |removed| format!("Puts {} back where it stood", called(&removed.transaction)));
    let undo = ui.add_enabled(why.is_none(), Button::new("Undo remove"));
    named::name(&undo, WidgetType::Button, name);
    Tip::new("Undo remove").text(about).off_because(why).show(undo).clicked()
}

/// `transaction` by its name, or as its bus tells it when it has none.
pub(crate) fn called(transaction: &I2cTransactionOwned) -> String {
    match transaction.name.trim() {
        "" => draft::short(transaction),
        name => name.to_owned(),
    }
}

/// The transactions of `from` that `list` does not hold yet, in their order.
pub(crate) fn missing(from: &[I2cTransactionOwned], list: &[I2cTransactionOwned]) -> Vec<I2cTransactionOwned> {
    from.iter().filter(|transaction| !list.contains(transaction)).cloned().collect()
}

/// Why `more` transactions do not go into a list of `len`; `None` when they do.
pub(crate) fn no_room(len: usize, more: usize) -> Option<String> {
    let is_over = len.saturating_add(more) > TRANSACTIONS_MAX;
    is_over.then(|| format!("The list holds at most {TRANSACTIONS_MAX} transactions, and has {len}"))
}

/// The button that shows `transaction` and puts it into the line, called `name` for screen readers.
pub(crate) fn load_button(ui: &mut Ui, transaction: &I2cTransactionOwned, name: &str) -> bool {
    let text = draft::short(transaction);
    let load = ui.add(Button::new(RichText::new(&text).monospace()).frame(false));
    named::name(&load, WidgetType::Button, &format!("{name}: {text}"));
    let about = format!("A click puts it into the line above: {}", draft::steps(transaction));
    Tip::new(called(transaction)).text(about).show(load).clicked()
}

/// What a person asked of the transaction at a place of the list.
enum Ask {
    /// To put it into the line.
    Load,
    Name(String),
    /// To hold what the line holds instead.
    Change(I2cTransactionOwned),
    Remove,
}

/// Which of the two lists of transactions shows below the line.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Shown {
    /// Those sent last.
    #[default]
    Last,
    Saved,
}

/// What the tile keeps between frames for it.
#[derive(Default)]
pub(crate) struct SavedList {
    removed: Option<Removed>,
    on_pc: OnPc,
}

impl SavedList {
    /// The switch between the last and the saved transactions, and Save this one, which adds what `line` holds and shows
    /// the saved ones. It also takes the answers of this frame.
    pub(crate) fn bar(&mut self, ui: &mut Ui, bus: &mut TileBus, line: &OneLine, shown: &mut Shown) {
        self.on_pc.follow(ui.ctx(), bus);
        let held = line.transaction(bus);
        let why = no_list(bus).or_else(|| held.as_ref().err().map(|why| format!("The line holds no transaction: {why}")));
        control_row(ui, |ui| {
            Segmented::new(shown)
                .id_salt("sw_i2c_ui.shown")
                .item(Shown::Last, "Last", "What this app sent on this bus, newest first")
                .item(Shown::Saved, "Saved", "Your transactions for this bus, kept in the project or on this PC")
                .show(ui);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let save = ui.add_enabled(why.is_none(), Button::new("Save this one"));
                let about = "Puts the line above into the saved list of the project. Give it a name there.";
                if Tip::new("Save this one").text(about).off_because(why).show(save).clicked()
                    && let Ok(held) = held
                {
                    change(bus, |file| file.transactions.push(held));
                    *shown = Shown::Saved;
                }
            });
        });
    }

    /// The saved transactions. A click puts one into `line`, without sending it.
    pub(crate) fn ui(&mut self, ui: &mut Ui, bus: &mut TileBus, line: &mut OneLine) {
        if let Some(why) = bus.file_failure() {
            props::notice(ui, Tone::Crit, why);
        }
        let list = bus.file().map(|file| file.transactions.clone());
        let held = line.transaction(bus);
        for (transaction, at) in list.iter().flatten().zip(0..) {
            if let Some(ask) = row(ui, transaction, at, &held) {
                self.done(ask, (transaction, at), bus, line);
            }
        }
        if self.removed.is_some()
            && undo_button(ui, self.removed.as_ref(), "Undo remove", no_list(bus).as_deref())
            && let Some(removed) = self.removed.take()
        {
            change(bus, |file| removed.put_back(&mut file.transactions));
        }
        let is_empty = list.as_ref().is_some_and(Vec::is_empty);
        if is_empty && !self.on_pc.has_something() {
            hint(ui, "Nothing is saved for this bus. Save this one keeps the line above.");
            return;
        }
        if is_empty {
            ui.muted_label("Nothing is saved in this project.");
        }
        self.on_pc.ui(ui, bus, line);
    }

    /// Does what was asked of the `transaction` at the place `at`, from 0.
    fn done(&mut self, ask: Ask, (transaction, at): (&I2cTransactionOwned, usize), bus: &mut TileBus, line: &mut OneLine) {
        match ask {
            Ask::Load => line.put(transaction),
            Ask::Remove => {
                let mut removed = None;
                change(bus, |file| removed = Removed::take(&mut file.transactions, at));
                self.removed = removed.or(self.removed.take());
            }
            Ask::Name(typed) => {
                let name = typed.get(..typed.floor_char_boundary(NAME_MAX)).unwrap_or_default().to_owned();
                if let Ok(name) = MaxLen::new(name) {
                    set(bus, at, |saved| saved.name = name);
                }
            }
            Ask::Change(held) => set(bus, at, |saved| (saved.addr, saved.kind) = (held.addr, held.kind)),
        }
    }
}

/// Why the project's list takes no transaction now; `None` when it does.
fn no_list(bus: &TileBus) -> Option<String> {
    match bus.file() {
        None => Some("The bus's file is not read".to_owned()),
        Some(file) => no_room(file.transactions.len(), 1).map(|_full| FULL.to_owned()),
    }
}

/// Changes the bus's file. The controls that ask for it are off while there is none, so nothing is lost here.
fn change(bus: &mut TileBus, change: impl FnOnce(&mut BusFile)) {
    let changed = bus.change_file(change);
    debug_assert!(changed.is_ok(), "a list is shown only of a file that was read");
}

/// Changes the saved transaction at the place `at`, from 0.
fn set(bus: &mut TileBus, at: usize, set: impl FnOnce(&mut I2cTransactionOwned)) {
    change(bus, |file| {
        if let Some(saved) = file.transactions.get_mut(at) {
            set(saved);
        }
    });
}

/// The saved `transaction` at the place `at`, from 0, with what the line holds: what was asked of it.
fn row(ui: &mut Ui, transaction: &I2cTransactionOwned, at: usize, held: &Result<I2cTransactionOwned, String>) -> Option<Ask> {
    let nth = at + 1;
    let mut asked = None;
    ui.horizontal_wrapped(|ui| {
        let mut name = transaction.name.as_str().to_owned();
        let edit = TextEdit::singleline(&mut name)
            .hint_text("name")
            .min_size(vec2(NAME_WIDTH, 0.0))
            .desired_width(NAME_WIDTH);
        let edit = ui.add(edit.id_salt(("i2c-saved-name", at)));
        named::name(&edit, WidgetType::TextEdit, &format!("Name of saved {nth}"));
        let about = "What the transaction is called: WHO_AM_I";
        if Tip::new("Name").text(about).show(edit).changed() {
            asked = Some(Ask::Name(name));
        }
        if load_button(ui, transaction, &format!("Saved {nth}")) {
            asked = Some(Ask::Load);
        }
        let why = match held {
            Ok(held) if (held.addr, &held.kind) == (transaction.addr, &transaction.kind) => {
                Some("The line above holds the same".to_owned())
            }
            Ok(_) => None,
            Err(why) => Some(format!("The line holds no transaction: {why}")),
        };
        let change = ui.add_enabled(why.is_none(), Button::new("Change"));
        named::name(&change, WidgetType::Button, &format!("Change saved {nth}"));
        let about = "Puts the line above in its place; the name stays";
        if Tip::new("Change").text(about).off_because(why).show(change).clicked()
            && let Ok(held) = held
        {
            asked = Some(Ask::Change(held.clone()));
        }
        // spirit-level: allow(ui-destructive-unconfirmed) Undo remove below the list puts it back
        let remove = ui.button("Remove");
        named::name(&remove, WidgetType::Button, &format!("Remove saved {nth}"));
        let about = "Takes it out of the list; Undo remove puts it back";
        if Tip::new("Remove").text(about).show(remove).clicked() {
            asked = Some(Ask::Remove);
        }
    });
    asked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draft::{Draft, Limits};

    fn read(address: &str) -> I2cTransactionOwned {
        let draft = Draft {
            address: address.to_owned(),
            bytes: "75".to_owned(),
            ..Draft::default()
        };
        draft.transaction(&Limits::of(None)).expect("a transaction")
    }

    #[test]
    fn a_removed_transaction_goes_back_where_it_stood() {
        let all = ["0x40", "0x41", "0x42"].map(read).to_vec();
        let mut list = all.clone();
        let removed = Removed::take(&mut list, 1).expect("there are three");
        assert_eq!(list, [read("0x40"), read("0x42")]);
        removed.clone().put_back(&mut list);
        assert_eq!(list, all);
        let mut shorter = Vec::new();
        removed.put_back(&mut shorter);
        assert_eq!(shorter, [read("0x41")], "at the end of a list that got shorter");
        assert!(Removed::take(&mut shorter, 1).is_none());
    }

    #[test]
    fn a_list_takes_what_it_lacks_and_has_room_for() {
        let (from, list) = (["0x40", "0x41"].map(read), ["0x41"].map(read));
        assert_eq!(missing(&from, &list), [read("0x40")]);
        assert_eq!(no_room(TRANSACTIONS_MAX - 1, 1), None);
        assert!(no_room(TRANSACTIONS_MAX, 1).is_some_and(|why| why.contains("at most 64")));
    }
}
