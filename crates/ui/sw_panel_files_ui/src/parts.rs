//! What each part of a panel shows, and why it is off. It is worked out again only when a value, a setting or the API
//! it depends on moved, so a quiet panel costs its drawing alone.

use crate::course::History;
use crate::entries::{Entries, Given, Revision, Source};
use crate::seats::{Seat, Seats};
use crate::settings::ProjectSettings;
use sw_panel_files::bind::{binding, is_control};
use sw_panel_files::condition::{holds, holds_for_setting};
use sw_panel_files::fit::{self, Fit, Limits};
use sw_panel_files::{ComparisonOwned, ConditionOwned, KindOwned, NodeOwned, PanelOwned, WORDS, number};
use ve_device::State;
use ww_self::{ApiBundleOwned, Effects, ValueOwned};

/// The constants of a panel; [ValueOwned] is a value of a device.
type Constant = sw_panel_files::ValueOwned;

/// What a call that the panel's foot asks about does.
const ASKED: [Effects; 4] = [Effects::DESTRUCTIVE, Effects::PERMANENT, Effects::RESET, Effects::UNPROTECT];

/// What a part is bound to, as it was checked last.
#[derive(Debug, Clone, Default)]
pub(crate) enum Bound {
    /// Nothing: a group, a text.
    #[default]
    None,
    /// An item whose device was not reached yet.
    Waiting,
    /// An item that fits.
    Item(Box<Fit>),
    /// A setting of the project, with the texts that a choice offers.
    Setting(&'static str, Vec<String>),
    /// What cannot be shown or set, for this reason.
    Off(String),
}

/// Where the values of a panel come from.
#[derive(Clone, Copy)]
pub(crate) struct Sources<'a> {
    pub(crate) panel: &'a PanelOwned,
    pub(crate) seats: &'a Seats,
    pub(crate) settings: &'a ProjectSettings,
    pub(crate) entries: &'a Entries,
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
            self.bound = bound_of(node, from);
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
        self.warning = self.number.and_then(|number| warning(node, number, self, from.panel));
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
        (self.text, self.number, self.is_on, self.picked, self.fault) = (None, None, None, None, None);
        let Some(entry) = binding(&node.kind).and_then(|of| from.entries.of_index(of)) else {
            return;
        };
        match (&entry.given, &self.bound) {
            (Given::Value(value), Bound::Item(fit)) => {
                let Some(model) = item_of(node, from).and_then(|(seat, _)| seat.model.as_deref()) else {
                    return;
                };
                let digits = match &node.kind {
                    KindOwned::Reading { digits, .. } => digits.map(|digits| digits.get()),
                    _ => None,
                };
                self.text = Some(fit::text_of(value, fit, digits, model));
                self.number = fit.measure.as_ref().and(fit.ty.as_ref()).and_then(|ty| number::number(value, ty, model));
                self.is_on = on(value);
                self.picked = fit.offers.iter().position(|offer| offer.value == *value);
            }
            (Given::Setting(text), Bound::Setting(_, offers)) => {
                self.number = text.parse().ok();
                self.is_on = text.parse().ok();
                self.picked = offers.iter().position(|offer| offer == text);
                self.text = Some(match self.is_on {
                    Some(true) => "on".to_owned(),
                    Some(false) => "off".to_owned(),
                    None => text.clone(),
                });
            }
            (Given::Garbled(why), _) => self.fault = Some(why.clone()),
            _ => {}
        }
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
        let (state, effects) = match &self.bound {
            Bound::None => return State::Ready,
            Bound::Off(why) => return off(why),
            Bound::Setting(key, _) => (from.settings.state(key), None),
            Bound::Waiting | Bound::Item(_) => {
                let Some((seat, path)) = item_of(node, from) else {
                    return State::Ready;
                };
                let effects = match &self.bound {
                    Bound::Item(fit) => Some((seat, fit.effects)),
                    _ => None,
                };
                (seat.state(path), effects)
            }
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
        if let Some(why) = may_set.err().map(str::to_owned).or_else(|| self.hold.clone()) {
            return State::not_now(why);
        }
        effects.and_then(|(seat, effects)| unasked(seat, effects)).map_or(state, State::not_now)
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

/// Whether `value` is on, for a switch.
fn on(value: &ValueOwned) -> Option<bool> {
    match value {
        ValueOwned::Bool(on) => Some(*on),
        _ => None,
    }
}

/// The device and the path of the item that `node` is bound to.
pub(crate) fn item_of<'a>(node: &NodeOwned, from: Sources<'a>) -> Option<(&'a Seat, &'a str)> {
    match &from.entries.of_index(binding(&node.kind)?)?.source {
        Source::Item { device, path } => Some((from.seats.of(*device)?, path)),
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

/// Checks `node` against what it is bound to.
fn bound_of(node: &NodeOwned, from: Sources<'_>) -> Bound {
    let is_known = node.needs <= WORDS
        && !matches!(node.kind, KindOwned::Unknown(_))
        && !node.conditions.iter().any(|condition| matches!(condition.test, ComparisonOwned::Unknown(_)));
    if !is_known {
        return Bound::Off("A newer Scopewright shows this part: this version does not know its words".to_owned());
    }
    if matches!(node.kind, KindOwned::SettingsForm | KindOwned::Canvas { .. }) {
        return Bound::Off("A panel file has no module behind it that fills this part".to_owned());
    }
    let Some(entry) = binding(&node.kind).and_then(|of| from.entries.of_index(of)) else {
        return Bound::None;
    };
    match &entry.source {
        Source::Nothing(why) => Bound::Off((*why).to_owned()),
        Source::Setting(key) => of_setting(node, *key, from.panel),
        Source::Item { device, path } => match from.seats.of(*device).and_then(|seat| seat.model.as_deref()) {
            Some(model) => fit::fit(from.panel, &node.kind, path, model).map_or_else(Bound::Off, |fit| Bound::Item(Box::new(fit))),
            None => Bound::Waiting,
        },
    }
}

/// `node` bound to the project setting `key`.
fn of_setting(node: &NodeOwned, key: &'static str, panel: &PanelOwned) -> Bound {
    match &node.kind {
        KindOwned::Choice { options, .. } if options.is_empty() => {
            Bound::Off(format!("The choice needs options: the setting {key} does not tell its values"))
        }
        KindOwned::Choice { options, .. } => Bound::Setting(key, options.iter().map(|option| setting_text(panel, &option.value)).collect()),
        KindOwned::Chart { .. } | KindOwned::Table { .. } => Bound::Off(format!("The setting {key} has no course over time")),
        KindOwned::Button { .. } => Bound::Off(format!("The setting {key} cannot be called")),
        _ => Bound::Setting(key, Vec::new()),
    }
}

/// A constant of the panel as the text of a setting.
fn setting_text(panel: &PanelOwned, given: &Constant) -> String {
    match given {
        Constant::Bool(on) => on.to_string(),
        given => fit::constant_text(panel, given),
    }
}

/// Why `condition` keeps its part off now; `None` while it does not.
fn held(condition: &ConditionOwned, from: Sources<'_>) -> Option<String> {
    let entry = from.entries.of_index(condition.of)?;
    let model = |device| from.seats.of(device).and_then(|seat: &Seat| seat.model.as_deref());
    let does_hold = match (&entry.given, &entry.source, &entry.ty) {
        (Given::Value(value), Source::Item { device, .. }, Some(ty)) => holds(from.panel, &condition.test, value, (ty, model(*device)?)),
        (Given::Setting(text), ..) => holds_for_setting(from.panel, &condition.test, text),
        (Given::Garbled(why), ..) => Err(why.clone()),
        (_, Source::Nothing(why), _) => Err((*why).to_owned()),
        (_, Source::Item { path, .. }, _) => Err(format!("{path} is not known yet, and this part depends on it")),
        (_, Source::Setting(key), _) => Err(format!("The setting {key} has no value, and this part depends on it")),
    };
    match does_hold {
        Ok(false) => None,
        Ok(true) => Some(condition.why.clone()),
        Err(why) => Some(why),
    }
}

/// Why a call with these `effects` is not sent: the panel cannot ask before it.
fn unasked(seat: &Seat, effects: Effects) -> Option<String> {
    let why = seat.device.as_ref()?.cannot_ask()?;
    let needs = effects.is_empty() || ASKED.into_iter().any(|asked| effects.contains(asked));
    needs.then(|| format!("It needs a question first, and this panel cannot ask now: {why}"))
}

/// That `number` is past a limit of the reading `node`.
fn warning(node: &NodeOwned, number: f64, part: &Part, panel: &PanelOwned) -> Option<String> {
    let (KindOwned::Reading { warn_above, warn_below, .. }, Bound::Item(fit)) = (&node.kind, &part.bound) else {
        return None;
    };
    let past = |limit: &Option<_>, word: &str, is_past: fn(f64, f64) -> bool| {
        let limit = limit.as_ref()?;
        let at = fit.measure.as_ref()?.constant(panel, limit).ok()?;
        is_past(number, at).then(|| format!("It is {word} {}", number::with_unit(panel, limit)))
    };
    past(warn_above, "above", |number, limit| number > limit).or_else(|| past(warn_below, "below", |number, limit| number < limit))
}

/// What the tooltip of `node` says: the panel's help, what the device says of the item, the limits, and the item.
fn about(node: &NodeOwned, bound: &Bound, from: Sources<'_>) -> String {
    let mut lines = vec![node.help.clone()];
    if let (Bound::Item(fit), Some((seat, path))) = (bound, item_of(node, from)) {
        if fit.docs != node.help {
            lines.push(fit.docs.clone());
        }
        lines.push(limits_text(&fit.limits, &fit.symbol(), fit.decimals));
        lines.push(format!("{path} of {}", seat.entry.id));
    } else if let Some((seat, path)) = item_of(node, from) {
        lines.push(format!("{path} of {}", seat.entry.id));
    } else if let Bound::Setting(key, _) = bound {
        lines.push(format!("The setting {key} of the project"));
    }
    lines.retain(|line| !line.is_empty());
    lines.join("\n")
}

/// The limits of a panel in words; empty without any.
fn limits_text(limits: &Limits, symbol: &str, decimals: Option<u8>) -> String {
    let said = |word: &str, number: Option<f64>| {
        number.map(|number| format!("{word} {} {symbol}", number::shown(number, None, decimals)).trim_end().to_owned())
    };
    let parts = [
        said("from", limits.low),
        said("up to", limits.high),
        said("in steps of", limits.step),
    ];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" ")
}

/// The API of the device behind `node`.
pub(crate) fn model_of<'a>(node: &NodeOwned, from: Sources<'a>) -> Option<&'a ApiBundleOwned> {
    item_of(node, from)?.0.model.as_deref()
}
