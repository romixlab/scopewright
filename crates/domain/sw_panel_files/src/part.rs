//! What one part of a panel is bound to, what it shows, why it is off, and what a typed text asks of it.
//!
//! The tile and the commands for panels both judge a part here, so an agent reads the same value and the same reason as the
//! person sees.

use crate::bind::{Bound, binding, bound};
use crate::condition::{holds, holds_for_setting};
use crate::fit::{self, Fit, Limits};
use crate::number;
use ww_panel::{ComparisonOwned, ConditionOwned, KindOwned, NodeOwned, PanelOwned, UseIndex, ValueOwned as Constant, WORDS};
use ww_self::{ApiBundleOwned, TypeOwned, ValueOwned};

/// What a part is bound to, as it was checked last.
#[derive(Debug, Clone, Default)]
pub enum Fitted {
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

/// What an entry gives now.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Given {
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

/// The value of a part as it is shown.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shown {
    /// Its text, without the unit of a number; `None` before the first.
    pub text: Option<String>,
    /// Its number, in the unit of the item.
    pub number: Option<f64>,
    /// Whether it is on, for a switch.
    pub is_on: Option<bool>,
    /// Its place among what a choice offers.
    pub picked: Option<usize>,
    /// Why it cannot be read.
    pub fault: Option<String>,
}

/// A value that was asked for.
#[derive(Debug, Clone, PartialEq)]
pub struct Taken {
    /// The value, of the type of the item.
    pub value: ValueOwned,
    /// What it is, in words: `3.300 V`.
    pub said: String,
}

/// The word of `kind` in the text of a panel.
// spirit-level: allow(function-complexity) one word per kind, a split would scatter them
pub fn word(kind: &KindOwned) -> &'static str {
    match kind {
        KindOwned::Section => "section",
        KindOwned::Tabs => "tabs",
        KindOwned::Row => "row",
        KindOwned::Grid { .. } => "grid",
        KindOwned::Free { .. } => "free",
        KindOwned::Text { .. } => "text",
        KindOwned::Reading { .. } => "reading",
        KindOwned::Field { .. } => "field",
        KindOwned::Slider { .. } => "slider",
        KindOwned::Switch { .. } => "switch",
        KindOwned::Choice { .. } => "choice",
        KindOwned::Button { .. } => "button",
        KindOwned::Progress { .. } => "progress",
        KindOwned::Status { .. } => "status",
        KindOwned::Chart { .. } => "chart",
        KindOwned::Table { .. } => "table",
        KindOwned::SettingsForm => "settings",
        KindOwned::Canvas { .. } => "canvas",
        KindOwned::Unknown(_) => "unknown",
    }
}

/// Checks `node` of `panel` against what it is bound to. `model` gives the API of the device of an entry, `None` while that is
/// not known.
pub fn fitted<'m>(panel: &PanelOwned, node: &NodeOwned, model: impl Fn(UseIndex) -> Option<&'m ApiBundleOwned>) -> Fitted {
    let is_known = node.needs <= WORDS
        && !matches!(node.kind, KindOwned::Unknown(_))
        && !node.conditions.iter().any(|condition| matches!(condition.test, ComparisonOwned::Unknown(_)));
    if !is_known {
        return Fitted::Off("A newer Scopewright shows this part: this version does not know its words".to_owned());
    }
    if matches!(node.kind, KindOwned::SettingsForm | KindOwned::Canvas { .. }) {
        return Fitted::Off("A panel file has no module behind it that fills this part".to_owned());
    }
    let Some(of) = binding(&node.kind) else {
        return Fitted::None;
    };
    match bound(panel, of) {
        Bound::Nothing(why) => Fitted::Off(why.to_owned()),
        Bound::Setting(key) => of_setting(node, key, panel),
        Bound::Item { device, path } => match model(device) {
            Some(model) => fit::fit(panel, &node.kind, path, model).map_or_else(Fitted::Off, |fit| Fitted::Item(Box::new(fit))),
            None => Fitted::Waiting,
        },
    }
}

/// `node` bound to the project setting `key`.
fn of_setting(node: &NodeOwned, key: &'static str, panel: &PanelOwned) -> Fitted {
    match &node.kind {
        KindOwned::Choice { options, .. } if options.is_empty() => {
            Fitted::Off(format!("The choice needs options: the setting {key} does not tell its values"))
        }
        KindOwned::Choice { options, .. } => {
            Fitted::Setting(key, options.iter().map(|option| setting_text(panel, &option.value)).collect())
        }
        KindOwned::Chart { .. } | KindOwned::Table { .. } => Fitted::Off(format!("The setting {key} has no course over time")),
        KindOwned::Button { .. } => Fitted::Off(format!("The setting {key} cannot be called")),
        _ => Fitted::Setting(key, Vec::new()),
    }
}

/// A constant of the panel as the text of a setting.
fn setting_text(panel: &PanelOwned, given: &Constant) -> String {
    match given {
        Constant::Bool(on) => on.to_string(),
        given => fit::constant_text(panel, given),
    }
}

/// What `node`, bound as `fitted` says, shows of what its entry has `given`. `model` is the API of its device.
pub fn shown(node: &NodeOwned, given: &Given, fitted: &Fitted, model: Option<&ApiBundleOwned>) -> Shown {
    match (given, fitted) {
        (Given::Value(value), Fitted::Item(fit)) => model.map(|model| of_item(node, value, fit, model)).unwrap_or_default(),
        (Given::Setting(text), Fitted::Setting(_, offers)) => {
            let is_on = text.parse().ok();
            let said = match is_on {
                Some(true) => "on".to_owned(),
                Some(false) => "off".to_owned(),
                None => text.clone(),
            };
            Shown {
                text: Some(said),
                number: text.parse().ok(),
                is_on,
                picked: offers.iter().position(|offer| offer == text),
                fault: None,
            }
        }
        (Given::Garbled(why), _) => Shown { fault: Some(why.clone()), ..Shown::default() },
        _ => Shown::default(),
    }
}

fn of_item(node: &NodeOwned, value: &ValueOwned, fit: &Fit, model: &ApiBundleOwned) -> Shown {
    let digits = match &node.kind {
        KindOwned::Reading { digits, .. } => digits.map(|digits| digits.get()),
        _ => None,
    };
    Shown {
        text: Some(fit::text_of(value, fit, digits, model)),
        number: fit.measure.as_ref().and(fit.ty.as_ref()).and_then(|ty| number::number(value, ty, model)),
        is_on: match value {
            ValueOwned::Bool(on) => Some(*on),
            _ => None,
        },
        picked: fit.offers.iter().position(|offer| offer.value == *value),
        fault: None,
    }
}

/// Why `condition` of `panel` keeps its part off now; `None` while it does not. Its entry has `given` this, of the type and the
/// API in `typed` for an item of a device.
pub fn held(panel: &PanelOwned, condition: &ConditionOwned, given: &Given, typed: Option<(&TypeOwned, &ApiBundleOwned)>) -> Option<String> {
    let does_hold = match (given, bound(panel, condition.of), typed) {
        (Given::Value(value), Bound::Item { .. }, Some(typed)) => holds(panel, &condition.test, value, typed),
        (Given::Setting(text), ..) => holds_for_setting(panel, &condition.test, text),
        (Given::Garbled(why), ..) => Err(why.clone()),
        (_, Bound::Nothing(why), _) => Err(why.to_owned()),
        (_, Bound::Item { path, .. }, _) => Err(format!("{path} is not known yet, and this part depends on it")),
        (_, Bound::Setting(key), _) => Err(format!("The setting {key} has no value, and this part depends on it")),
    };
    match does_hold {
        Ok(false) => None,
        Ok(true) => Some(condition.why.clone()),
        Err(why) => Some(why),
    }
}

/// That `number` is past a limit of the reading `node`.
pub fn warning(panel: &PanelOwned, node: &NodeOwned, number: f64, fitted: &Fitted) -> Option<String> {
    let (KindOwned::Reading { warn_above, warn_below, .. }, Fitted::Item(fit)) = (&node.kind, fitted) else {
        return None;
    };
    let past = |limit: &Option<_>, word: &str, is_past: fn(f64, f64) -> bool| {
        let limit = limit.as_ref()?;
        let at = fit.measure.as_ref()?.constant(panel, limit).ok()?;
        is_past(number, at).then(|| format!("It is {word} {}", number::with_unit(panel, limit)))
    };
    past(warn_above, "above", |number, limit| number > limit).or_else(|| past(warn_below, "below", |number, limit| number < limit))
}

/// The limits of a panel in words; empty without any.
pub fn limits_text(limits: &Limits, symbol: &str, decimals: Option<u8>) -> String {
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

/// The value that the typed `text` is for the item of `fit`, where the panel and the item take it.
///
/// # Errors
///
/// Why they do not, in words.
pub fn typed(text: &str, fit: &Fit, model: &ApiBundleOwned) -> Result<Taken, String> {
    let ty = fit.ty.as_ref().ok_or("It has no value to set")?;
    let value = number::typed(text, ty, model)?;
    let number = number::number(&value, ty, model);
    if let Some(why) = number.and_then(|number| fit.limits.refusal(number, &fit.symbol())) {
        return Err(why);
    }
    let said = number.map_or_else(
        || text.to_owned(),
        |number| format!("{} {}", number::shown(number, None, fit.decimals), fit.symbol()).trim_end().to_owned(),
    );
    Ok(Taken { value, said })
}
