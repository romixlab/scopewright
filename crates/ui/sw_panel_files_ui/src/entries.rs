//! The value now of each entry that a panel names, decoded only when it is another one.

use crate::seats::Seats;
use crate::settings::ProjectSettings;
use sw_panel_files::bind::{Bound, bound};
use sw_panel_files::{PanelOwned, UseIndex, fit};
use ww_self::{TypeOwned, ValueOwned};

/// A moment in the life of a panel: what depends on something that moved later is worked out again.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Revision(u64);

impl Revision {
    /// The moment after this one.
    pub(crate) fn next(self) -> Self {
        Self(self.0 + 1)
    }
}

/// What an entry stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Source {
    /// The item `path` of the device of the entry `device`.
    Item { device: UseIndex, path: String },
    /// A setting of the project.
    Setting(&'static str),
    /// Nothing, for this reason.
    Nothing(&'static str),
}

/// What an entry gives now.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) enum Given {
    /// Nothing came yet.
    #[default]
    Nothing,
    /// A value of an item.
    Value(ValueOwned),
    /// A setting as a field shows it.
    Setting(String),
    /// What the device sent is no value, for this reason.
    Garbled(String),
}

/// An entry of the panel.
#[derive(Debug)]
pub(crate) struct Entry {
    pub(crate) source: Source,
    pub(crate) given: Given,
    /// The type of the values of an item.
    pub(crate) ty: Option<TypeOwned>,
    /// The bytes that `given` was made of.
    bytes: Vec<u8>,
    /// When it gave something else last.
    pub(crate) changed: Revision,
}

impl Entry {
    fn new(source: Source) -> Self {
        Self {
            source,
            given: Given::Nothing,
            ty: None,
            bytes: Vec::new(),
            changed: Revision::default(),
        }
    }

    /// Takes the newest value; cheap while it is the same.
    fn refresh(&mut self, now: Revision, seats: &Seats, settings: &ProjectSettings) {
        match &self.source {
            Source::Item { device, path } => {
                let Some(seat) = seats.of(*device) else { return };
                let Some(model) = &seat.model else { return };
                if seat.changed == now || self.changed == Revision::default() {
                    self.ty = fit::value_type(path, model);
                    (self.given, self.changed) = (Given::Nothing, now);
                    self.bytes.clear();
                }
                let newest = seat.device.as_ref().and_then(|device| device.model().newest(path));
                let (Some(newest), Some(ty)) = (newest, &self.ty) else { return };
                if newest.bytes() == self.bytes && self.given != Given::Nothing {
                    return;
                }
                self.bytes = newest.bytes().to_vec();
                self.given = fit::decoded(&self.bytes, ty, model).map_or_else(Given::Garbled, Given::Value);
                self.changed = now;
            }
            Source::Setting(key) if settings.changed == now || self.changed == Revision::default() => {
                let given = settings.text(key).map_or(Given::Nothing, Given::Setting);
                if given != self.given {
                    (self.given, self.changed) = (given, now);
                }
            }
            Source::Setting(_) | Source::Nothing(_) => {}
        }
    }
}

/// Every entry of a panel, by its number.
#[derive(Debug)]
pub(crate) struct Entries(Vec<Entry>);

impl Entries {
    /// The entries of `panel`, before any value.
    pub(crate) fn of(panel: &PanelOwned) -> Self {
        let sources = (0..=u8::MAX).map(UseIndex::new).zip(&panel.uses).map(|(of, _)| match bound(panel, of) {
            Bound::Item { device, path } => Source::Item { device, path: path.to_owned() },
            Bound::Setting(key) => Source::Setting(key),
            Bound::Nothing(why) => Source::Nothing(why),
        });
        Self(sources.map(Entry::new).collect())
    }

    pub(crate) fn of_index(&self, of: UseIndex) -> Option<&Entry> {
        self.0.get(usize::from(of.get()))
    }

    /// Whether any entry is a setting of the project.
    pub(crate) fn has_settings(&self) -> bool {
        self.0.iter().any(|entry| matches!(entry.source, Source::Setting(_)))
    }

    /// Takes the newest value of each.
    pub(crate) fn refresh(&mut self, now: Revision, seats: &Seats, settings: &ProjectSettings) {
        for entry in &mut self.0 {
            entry.refresh(now, seats, settings);
        }
    }
}
