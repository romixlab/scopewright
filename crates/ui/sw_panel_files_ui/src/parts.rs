//! What each part of a panel shows, and why it is off. It is worked out again only when a value, a setting or the API
//! it depends on moved, so a quiet panel costs its drawing alone.

use crate::course::History;
use crate::entries::{Entries, Revision, Source};
use crate::seats::{Seat, Seats};
use crate::settings::ProjectSettings;
use sw_panel_files::bind::{binding, is_control};
use sw_panel_files::fit::Limits;
pub(crate) use sw_panel_files::part::Fitted as Bound;
use sw_panel_files::part::{self, Shown};
use sw_panel_files::{ConditionOwned, KindOwned, NodeOwned, PanelOwned, UseIndex};
use ve_device::State;
use ww_self::{ApiBundleOwned, Effects};

/// What a call that the panel's foot asks about does.
const ASKED: [Effects; 4] = [Effects::DESTRUCTIVE, Effects::PERMANENT, Effects::RESET, Effects::UNPROTECT];

/// Where the values of a panel come from.
#[derive(Clone, Copy)]
pub(crate) struct Sources<'a> {
    pub(crate) panel: &'a PanelOwned,
    pub(crate) seats: &'a Seats,
    pub(crate) settings: &'a ProjectSettings,
    pub(crate) entries: &'a Entries,
}

impl<'a> Sources<'a> {
    /// The API of the device of the entry `device`; `None` while it is not known.
    fn model(self, device: UseIndex) -> Option<&'a ApiBundleOwned> {
        self.seats.of(device)?.model.as_deref()
    }
}

/// What one node shows now.
#[derive(Debug, Default)]
pub(crate) struct Part {
    pub(crate) bound: Bound,
    /// What its tooltip says.
    pub(crate) about: String,
    /// Its value as text, without the unit of a number; `None` before the first.
    pub(crate) text: Option<String>,
    pub(crate) number: Option<f64>,
    pub(crate) is_on: Option<bool>,
    /// The place of its value among what a choice offers.
    pub(crate) picked: Option<usize>,
    /// What it is in, empty for no unit.
    pub(crate) symbol: String,
    /// Why it may not be used now: a condition of the panel.
    hold: Option<String>,
    /// Why its value cannot be read.
    fault: Option<String>,
    /// That its value is past a limit of the panel.
    warning: Option<String>,
    pub(crate) history: History,
    looked: Option<Revision>,
}

impl Part {
    /// Takes what `node` shows now; cheap while nothing it depends on moved.
    pub(crate) fn refresh(&mut self, node: &NodeOwned, now: Revision, from: Sources<'_>) {
        let (of_api, newest) = moved(node, from);
        if self.looked.is_none_or(|looked| of_api > looked) {
            self.bound = part::fitted(from.panel, node, |device| from.model(device));
            self.about = about(node, &self.bound, from);
            self.symbol = match &self.bound {
                Bound::Item(fit) => fit.symbol(),
                _ => String::new(),
            };
            self.history = History::default();
        } else if self.looked.is_some_and(|looked| newest <= looked) {
            return self.follow(node, from);
        }
        self.looked = Some(now);
        self.take_value(node, from);
        self.hold = node.conditions.iter().find_map(|condition| held(condition, from));
        self.warning = self.number.and_then(|number| part::warning(from.panel, node, number, &self.bound));
        self.follow(node, from);
    }

    /// Takes the samples of a chart of a stream.
    fn follow(&mut self, node: &NodeOwned, from: Sources<'_>) {
        if let (KindOwned::Chart { .. }, Bound::Item(fit), Some((seat, path))) = (&node.kind, &self.bound, item_of(node, from))
            && fit.is_stream
        {
            self.history.follow(seat, path, fit);
        }
    }

    fn take_value(&mut self, node: &NodeOwned, from: Sources<'_>) {
        let given = binding(&node.kind).and_then(|of| from.entries.of_index(of)).map(|entry| &entry.given);
        let value = given.map(|given| part::shown(node, given, &self.bound, model_of(node, from))).unwrap_or_default();
        let Shown { text, number, is_on, picked, fault } = value;
        (self.text, self.number, self.is_on, self.picked, self.fault) = (text, number, is_on, picked, fault);
    }

    /// The limits of the panel on what it sets.
    pub(crate) fn limits(&self) -> Limits {
        match &self.bound {
            Bound::Item(fit) => fit.limits,
            _ => Limits::default(),
        }
    }

    /// Why it can never be used with this device and this version, for a line in the panel.
    pub(crate) fn never(&self) -> Option<&str> {
        match &self.bound {
            Bound::Off(why) => Some(why),
            _ => None,
        }
    }

    /// The state of the widget of `node`. `may_set` is `Err` with the reason while the panel may set nothing.
    pub(crate) fn state(&self, node: &NodeOwned, from: Sources<'_>, may_set: Result<(), &str>) -> State {
        let is_control = is_control(&node.kind);
        let off = |why: &str| if is_control { State::not_now(why) } else { State::unread(why) };
        let item = item_of(node, from);
        let state = match (&self.bound, item) {
            (Bound::Off(why), _) => return off(why),
            (Bound::Setting(key, _), _) => from.settings.state(key),
            (Bound::Waiting | Bound::Item(_), Some((seat, path))) => seat.state(path),
            (Bound::None | Bound::Waiting | Bound::Item(_), _) => return State::Ready,
        };
        if matches!(state, State::Gone(_) | State::Unread(_) | State::NotNow(_) | State::Busy { .. }) {
            return state;
        }
        if let Some(why) = &self.fault {
            return off(why);
        }
        if matches!(self.bound, Bound::Waiting) {
            return off("Not read from the device yet.");
        }
        if !is_control {
            return self.shown(state);
        }
        let held = may_set.err().map(str::to_owned).or_else(|| self.hold.clone());
        held.or_else(|| self.unasked(item?.0)).map_or(state, State::not_now)
    }

    /// Why a call or a write of it that asks first cannot ask at `seat`, as [unasked] says.
    fn unasked(&self, seat: &Seat) -> Option<String> {
        match &self.bound {
            Bound::Item(fit) => unasked(seat, fit.effects),
            _ => None,
        }
    }

    /// `state` of a part that shows its value.
    fn shown(&self, state: State) -> State {
        if let Some(why) = &self.hold {
            return State::gone(why.clone());
        }
        if self.text.is_none() {
            return State::unread("No value came yet.");
        }
        self.warning.as_ref().map_or(state, |why| State::warning("limit", why.clone()))
    }
}

/// The device and the path of the item that `node` is bound to.
pub(crate) fn item_of<'a>(node: &NodeOwned, from: Sources<'a>) -> Option<(&'a Seat, &'a str)> {
    let entry = from.entries.of_index(binding(&node.kind)?)?;
    match &entry.source {
        Source::Item { device, .. } => Some((from.seats.of(*device)?, entry.item()?)),
        _ => None,
    }
}

/// Where `node` is bound to, for its tooltip: a path as the panel writes it, and the panel's name for the device.
fn named(node: &NodeOwned, from: Sources<'_>) -> Option<String> {
    match &from.entries.of_index(binding(&node.kind)?)?.source {
        Source::Item { device, path } => Some(format!("{path} of {}", from.seats.of(*device)?.entry.id)),
        _ => None,
    }
}

/// When the API behind `node` moved last, and when anything it depends on did.
fn moved(node: &NodeOwned, from: Sources<'_>) -> (Revision, Revision) {
    let of_api = item_of(node, from).map_or(Revision::default(), |(seat, _)| seat.changed);
    let named = binding(&node.kind).into_iter().chain(node.conditions.iter().map(|condition| condition.of));
    let newest = named.filter_map(|of| from.entries.of_index(of)).map(|entry| entry.changed).max();
    (of_api, newest.unwrap_or_default().max(of_api))
}

/// Why `condition` keeps its part off now; `None` while it does not.
fn held(condition: &ConditionOwned, from: Sources<'_>) -> Option<String> {
    let entry = from.entries.of_index(condition.of)?;
    let model = match &entry.source {
        Source::Item { device, .. } => from.model(*device),
        _ => None,
    };
    part::held(from.panel, condition, &entry.given, entry.ty().zip(model))
}

/// Why a call with these `effects` is not sent: the panel cannot ask before it.
fn unasked(seat: &Seat, effects: Effects) -> Option<String> {
    let why = seat.device.as_ref()?.cannot_ask()?;
    let needs = effects.is_empty() || ASKED.into_iter().any(|asked| effects.contains(asked));
    needs.then(|| format!("It needs a question first, and this panel cannot ask now: {why}"))
}

/// What the tooltip of `node` says: the panel's help, what the device says of the item, the limits, and the item.
fn about(node: &NodeOwned, bound: &Bound, from: Sources<'_>) -> String {
    let mut lines = vec![node.help.clone()];
    if let Bound::Item(fit) = bound {
        if fit.docs != node.help {
            lines.push(fit.docs.clone());
        }
        lines.push(part::limits_text(&fit.limits, &fit.symbol(), fit.decimals));
    }
    if let Some(named) = named(node, from) {
        lines.push(named);
    } else if let Bound::Setting(key, _) = bound {
        lines.push(format!("The setting {key} of the project"));
    }
    lines.retain(|line| !line.is_empty());
    lines.join("\n")
}

/// The API of the device behind `node`.
pub(crate) fn model_of<'a>(node: &NodeOwned, from: Sources<'a>) -> Option<&'a ApiBundleOwned> {
    item_of(node, from)?.0.model.as_deref()
}
