//! What is wrong with a panel, and what its parts find on the connected devices.

use crate::open::Open;
use crate::{first, short};
use std::collections::BTreeMap;
use sw_panel_files::allow::wanted;
use sw_panel_files::bind::{Bound, binding, bound};
use sw_panel_files::faults::Fault;
use sw_panel_files::part::Fitted;
use sw_panel_files::value::Place;
use sw_panel_files::{NodeOwned, UseIndex, UseKindOwned, fit};
use sw_panels_api::{PanelBindingOwned, PanelCheckOwned, PanelFaultOwned, PanelFinding};
use ww_si::IndexFrom1;
use ww_si::units::Line;

/// The line of each part, by its id.
type Lines = BTreeMap<String, IndexFrom1<Line, u32>>;
/// What a name finds, and why it does not work.
type Found = (PanelFinding, Option<String>);

/// The answer for a text with `faults`.
pub(crate) fn faulty(faults: &[Fault]) -> PanelCheckOwned {
    PanelCheckOwned {
        title: None,
        faults: first(
            faults
                .iter()
                .map(|fault| PanelFaultOwned { line: fault.line, column: fault.column, why: short(&fault.why) }),
        ),
        devices: first([]),
        parts: first([]),
        sets: first([]),
    }
}

/// The answer for a panel, whose parts stand at `lines`.
pub(crate) fn told(open: &Open, lines: &Lines) -> PanelCheckOwned {
    PanelCheckOwned {
        title: Some(short(&open.panel.title)),
        faults: first([]),
        devices: open.seats.told(),
        parts: first(open.panel.nodes.iter().flat_map(|node| of_part(open, node, lines))),
        sets: first(wanted(&open.panel).iter().map(|one| short(&one.line()))),
    }
}

/// What `node` is bound to, then each of its conditions that does not fit.
fn of_part(open: &Open, node: &NodeOwned, lines: &Lines) -> Vec<PanelBindingOwned> {
    let line = |names: String, (finds, why): Found| PanelBindingOwned {
        part: short(&node.id),
        line: lines.get(&node.id).copied(),
        names: short(&names),
        finds,
        why: why.as_deref().map(short),
    };
    let of = binding(&node.kind);
    let own = finding(open, node).map(|found| line(of.map(|of| named(open, of)).unwrap_or_default(), found));
    let conditions = node.conditions.iter().filter_map(|condition| {
        let found = of_condition(open, condition.of)?;
        Some(line(named(open, condition.of), found))
    });
    own.into_iter().chain(conditions).collect()
}

/// What the binding of `node` finds; `None` for a part that has none.
fn finding(open: &Open, node: &NodeOwned) -> Option<Found> {
    let why = match open.fitted(node) {
        Fitted::None => return None,
        Fitted::Item(_) | Fitted::Setting(..) => return Some((PanelFinding::Fits, None)),
        Fitted::Waiting => {
            let why = open.item(node).and_then(|(device, _)| device.err()).unwrap_or("The device is not connected");
            return Some((PanelFinding::NotConnected, Some(why.to_owned())));
        }
        Fitted::Off(why) => why,
    };
    let finds = match binding(&node.kind) {
        Some(of) => unfit(open, of),
        None => PanelFinding::NotHere,
    };
    Some((finds, Some(why)))
}

/// What the entry `of` finds, which does not fit its part.
fn unfit(open: &Open, of: UseIndex) -> PanelFinding {
    match bound(&open.panel, of) {
        Bound::Item { device, path } => match open.seats.model(device) {
            Some(model) if Place::find(path, model).is_err() => PanelFinding::Missing,
            _ => PanelFinding::Unfit,
        },
        Bound::Setting(_) => PanelFinding::Unfit,
        Bound::Nothing(_) => {
            let is_setting = |entry: &sw_panel_files::UseOwned| matches!(entry.kind, UseKindOwned::Setting);
            if open.panel.uses.get(usize::from(of.get())).is_some_and(is_setting) {
                PanelFinding::Missing
            } else {
                PanelFinding::NotHere
            }
        }
    }
}

/// What the entry `of` of a condition finds; `None` for one with a value to compare.
fn of_condition(open: &Open, of: UseIndex) -> Option<Found> {
    match bound(&open.panel, of) {
        Bound::Setting(_) => None,
        Bound::Nothing(why) => Some((unfit(open, of), Some(why.to_owned()))),
        Bound::Item { device, path } => {
            let Some(model) = open.seats.model(device) else {
                return Some((PanelFinding::NotConnected, Some("The device of this condition is not connected".to_owned())));
            };
            match Place::find(path, model) {
                Err(why) => Some((PanelFinding::Missing, Some(why))),
                Ok(_) if fit::readable(path, model).is_none() => {
                    Some((PanelFinding::Unfit, Some(format!("{path} has no value that can be read and compared"))))
                }
                Ok(_) => None,
            }
        }
    }
}

/// What the entry `of` names: `psu.output.voltage`, `timeline.fold_lanes`, or its id.
fn named(open: &Open, of: UseIndex) -> String {
    let id = |of: UseIndex| open.panel.uses.get(usize::from(of.get())).map(|entry| entry.id.as_str()).unwrap_or_default();
    match bound(&open.panel, of) {
        Bound::Item { device, path } => format!("{}.{path}", id(device)),
        Bound::Setting(key) => key.to_owned(),
        Bound::Nothing(_) => id(of).to_owned(),
    }
}
