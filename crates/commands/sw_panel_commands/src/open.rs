//! A panel with the devices it stands for and the values of its entries: what each part shows now.

use crate::seats::Seats;
use crate::{Reply, first, short};
use std::collections::BTreeMap;
use sw_api::Caller;
use sw_panel_files::bind::{Bound, binding, bound, is_control};
use sw_panel_files::fit::{self, Fit};
use sw_panel_files::part::{self, Fitted, Given, Shown};
use sw_panel_files::{ConditionOwned, KindOwned, NodeOwned, PanelOwned, UseIndex, setting};
use sw_panels_api::{PanelPartOwned, PanelRoleOwned, PanelShownOwned};
use sw_tree::Device;

/// An open panel.
pub(crate) struct Open {
    pub(crate) panel: PanelOwned,
    pub(crate) seats: Seats,
    /// The settings in use, by their keys.
    settings: serde_json::Value,
    /// What each entry gave, by its number; those that nobody read are not there.
    values: BTreeMap<u8, Given>,
}

impl Open {
    /// `panel` with the devices that `caller` sees and chose by `roles`.
    ///
    /// # Errors
    ///
    /// As [Seats::of].
    pub(crate) async fn new(caller: &Caller, panel: PanelOwned, settings: serde_json::Value, roles: &[PanelRoleOwned]) -> Reply<Self> {
        let seats = Seats::of(caller, &panel, roles).await?;
        Ok(Self { panel, seats, settings, values: BTreeMap::new() })
    }

    /// Reads what every part shows or depends on.
    pub(crate) async fn read_all(&mut self) {
        let named: Vec<UseIndex> = self.panel.nodes.iter().flat_map(named).collect();
        self.read(named).await;
    }

    /// Reads what the part `node` shows or depends on.
    pub(crate) async fn read_for(&mut self, node: &NodeOwned) {
        self.read(named(node).collect()).await;
    }

    /// Reads the entries `named`, each once.
    async fn read(&mut self, named: Vec<UseIndex>) {
        for of in named {
            if !self.values.contains_key(&of.get()) {
                let given = self.given_now(of).await;
                self.values.insert(of.get(), given);
            }
        }
    }

    async fn given_now(&self, of: UseIndex) -> Given {
        match bound(&self.panel, of) {
            Bound::Nothing(_) => Given::Nothing,
            Bound::Setting(key) => setting::text_at(&self.settings, key).map_or(Given::Nothing, Given::Setting),
            Bound::Item { device, path } => {
                let Some(Ok(device)) = self.seats.of_entry(device).map(|seat| seat.device.as_ref()) else {
                    return Given::Nothing;
                };
                // a method, a stream and what can only be written have no value to read
                let Some(place) = fit::readable(path, device.bundle()) else {
                    return Given::Nothing;
                };
                match device.read_value(&place.item).await {
                    Ok(value) => place.read(value.bytes(), device.bundle()).map_or_else(Given::Garbled, Given::Value),
                    Err(error) => Given::Garbled(format!("It was not read: {error}")),
                }
            }
        }
    }

    /// What `node` is bound to.
    pub(crate) fn fitted(&self, node: &NodeOwned) -> Fitted {
        part::fitted(&self.panel, node, |device| self.seats.model(device))
    }

    /// The device of the item that `node` is bound to, or why there is none, and the path of the item.
    pub(crate) fn item(&self, node: &NodeOwned) -> Option<(Result<&Device, &str>, &str)> {
        let Bound::Item { device, path } = bound(&self.panel, binding(&node.kind)?) else {
            return None;
        };
        let device = self.seats.of_entry(device)?.device.as_ref().map_err(String::as_str);
        Some((device, path))
    }

    fn given(&self, of: UseIndex) -> &Given {
        const NOTHING: &Given = &Given::Nothing;
        self.values.get(&of.get()).unwrap_or(NOTHING)
    }

    /// The value that `node`, bound as `fitted` says, has now.
    pub(crate) fn shown(&self, node: &NodeOwned, fitted: &Fitted) -> Shown {
        let Some(of) = binding(&node.kind) else {
            return Shown::default();
        };
        let model = self.item(node).and_then(|(device, _)| device.ok()).map(|device| &**device.bundle());
        part::shown(node, self.given(of), fitted, model)
    }

    /// Why `node` is off now, in the order in which the tile looks for a reason; `None` for one that works.
    pub(crate) fn off(&self, node: &NodeOwned, fitted: &Fitted, shown: &Shown) -> Option<String> {
        match fitted {
            Fitted::None => return None,
            Fitted::Off(why) => return Some(why.clone()),
            Fitted::Waiting | Fitted::Item(_) | Fitted::Setting(..) => {}
        }
        if let Some((Err(why), _)) = self.item(node) {
            return Some(why.to_owned());
        }
        let held = || node.conditions.iter().find_map(|condition| self.held(condition));
        let empty = || (!is_control(&node.kind) && shown.text.is_none()).then(|| self.empty(node, fitted));
        shown.fault.clone().or_else(held).or_else(empty)
    }

    /// Why `condition` keeps its part off now; `None` while it does not.
    fn held(&self, condition: &ConditionOwned) -> Option<String> {
        let typed = match bound(&self.panel, condition.of) {
            Bound::Item { device, path } => self.seats.model(device).and_then(|model| Some((fit::value_type(path, model)?, model))),
            _ => None,
        };
        let typed = typed.as_ref().map(|(ty, model)| (ty, *model));
        part::held(&self.panel, condition, self.given(condition.of), typed)
    }

    /// Why `node` has no value though nothing keeps it off.
    fn empty(&self, node: &NodeOwned, fitted: &Fitted) -> String {
        match (fitted, self.item(node)) {
            (Fitted::Item(fit), Some((Ok(device), path))) if fit.is_stream => {
                format!("It shows a stream, which is followed and not read: {}", target(device, path))
            }
            (Fitted::Setting(key, _), _) => format!("The setting {key} has no value"),
            _ => "No value came yet".to_owned(),
        }
    }

    /// What every part shows, as an answer tells it.
    pub(crate) fn told(&self) -> PanelShownOwned {
        PanelShownOwned {
            title: short(&self.panel.title),
            devices: self.seats.told(),
            parts: first(self.panel.nodes.iter().filter(|node| !is_group(&node.kind)).map(|node| self.part(node))),
        }
    }

    fn part(&self, node: &NodeOwned) -> PanelPartOwned {
        let fitted = self.fitted(node);
        let shown = self.shown(node, &fitted);
        let off = self.off(node, &fitted, &shown);
        let value = match &node.kind {
            KindOwned::Text { text } => Some(text.as_str()),
            // the tile blanks a reading that is off; a control keeps its value
            kind if off.is_some() && !is_control(kind) => None,
            _ => shown.text.as_deref(),
        };
        let unit = match &fitted {
            Fitted::Item(fit) => fit.symbol(),
            _ => String::new(),
        };
        let warning = shown
            .number
            .filter(|_| value.is_some())
            .and_then(|number| part::warning(&self.panel, node, number, &fitted));
        PanelPartOwned {
            part: short(&node.id),
            kind: short(part::word(&node.kind)),
            label: short(&node.label),
            value: value.map(short),
            unit: short(&unit),
            off: off.as_deref().map(short),
            warning: warning.as_deref().map(short),
            takes: short(&takes(node, &fitted)),
        }
    }
}

/// The entries that `node` shows or depends on.
fn named(node: &NodeOwned) -> impl Iterator<Item = UseIndex> + '_ {
    binding(&node.kind).into_iter().chain(node.conditions.iter().map(|condition| condition.of))
}

/// Whether `kind` only holds other parts.
fn is_group(kind: &KindOwned) -> bool {
    matches!(
        kind,
        KindOwned::Section | KindOwned::Tabs | KindOwned::Row | KindOwned::Grid { .. } | KindOwned::Free { .. }
    )
}

/// The command path of the item `path` of `device`.
pub(crate) fn target(device: &Device, path: &str) -> String {
    format!("devices.{}.{path}", device.role())
}

/// The labels of the setting choice `node`, whose options have the values `texts`.
pub(crate) fn labels<'n>(node: &'n NodeOwned, texts: &'n [String]) -> impl Iterator<Item = &'n str> {
    let options = match &node.kind {
        KindOwned::Choice { options, .. } => options.as_slice(),
        _ => &[],
    };
    let label = move |at: usize| options.get(at).map(|option| option.label.as_str()).filter(|label| !label.is_empty());
    texts.iter().enumerate().map(move |(at, text)| label(at).unwrap_or(text))
}

/// What `node` takes, for who sets it.
fn takes(node: &NodeOwned, fitted: &Fitted) -> String {
    let limits = |fit: &Fit| part::limits_text(&fit.limits, &fit.symbol(), fit.decimals);
    match (&node.kind, fitted) {
        (KindOwned::Switch { .. }, Fitted::Item(_) | Fitted::Setting(..)) => "on\noff".to_owned(),
        (KindOwned::Choice { .. }, Fitted::Item(fit)) => fit.offers.iter().map(|offer| offer.label.as_str()).collect::<Vec<_>>().join("\n"),
        (KindOwned::Choice { .. }, Fitted::Setting(_, texts)) => labels(node, texts).collect::<Vec<_>>().join("\n"),
        (KindOwned::Field { .. } | KindOwned::Slider { .. }, Fitted::Item(fit)) => limits(fit),
        _ => String::new(),
    }
}
