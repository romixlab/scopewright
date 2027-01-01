//! A value set or a method called by a part of a panel.
//!
//! The write and the call are commands of the caller on the item itself. The gate judges them with the effects of that item, so
//! the panel takes nothing from a question and adds none.

use crate::open::{Open, labels, target};
use crate::{Reply, short};
use sw_api::Caller;
use sw_api::sw_data_api::{Data as _, SETTING_KEY_MAX, SETTING_VALUE_MAX};
use sw_panel_files::bind::is_control;
use sw_panel_files::fit::{self, Fit};
use sw_panel_files::part::{Fitted, Taken, typed};
use sw_panel_files::{KindOwned, NodeOwned};
use sw_panels_api::{PanelDoneOwned, PanelErrorOwned};
use sw_settings::project_keys;
use wire_weaver::call::{CallError, Error, ErrorKind};
use ww_api::prelude::MaxLen;
use ww_self::{ApiBundleOwned, ValueOwned};

/// Sets the part `id` of `open` to what `text` says.
pub(crate) async fn set(caller: &Caller, open: &mut Open, id: &str, text: &str) -> Reply<PanelDoneOwned> {
    let (node, fitted) = ready(open, id, |kind| match kind {
        KindOwned::Button { .. } => Err("the part is a button: panels.press presses it"),
        kind if is_control(kind) => Ok(()),
        _ => Err("the part sets nothing: a field, a slider, a switch or a choice does"),
    })
    .await?;
    match (&fitted, open.item(&node)) {
        (Fitted::Setting(key, texts), _) => set_setting(caller, key, setting_text(&node, texts, text)?).await,
        (Fitted::Item(fit), Some((Ok(device), path))) => {
            let Taken { value, said } = taken(&node, text, fit, device.bundle()).map_err(bad_value)?;
            device.write_value(path, &value).await.map_err(not_done)?;
            Ok(done(&target(device, path), &said))
        }
        _ => Err(Error::internal("a part that is not off has an item").into()),
    }
}

/// Presses the button `id` of `open`.
pub(crate) async fn press(open: &mut Open, id: &str) -> Reply<PanelDoneOwned> {
    let (node, _) = ready(open, id, |kind| match kind {
        KindOwned::Button { .. } => Ok(()),
        _ => Err("the part is no button: panels.set sets a field, a slider, a switch and a choice"),
    })
    .await?;
    let Some((Ok(device), path)) = open.item(&node) else {
        return Err(Error::internal("a button that is not off has a method").into());
    };
    let answer = device.call_named(path).await.map_err(not_done)?;
    Ok(done(&target(device, path), &answer))
}

/// The part `id` of `open` and what it is bound to, where `is_for` takes its kind and it is not off now.
async fn ready(open: &mut Open, id: &str, is_for: impl Fn(&KindOwned) -> Result<(), &'static str>) -> Reply<(NodeOwned, Fitted)> {
    let node = open.panel.nodes.iter().find(|node| node.id == id).cloned();
    let node = node.ok_or(CallError::Api(PanelErrorOwned::NoPart))?;
    is_for(&node.kind).map_err(|why| CallError::Api(PanelErrorOwned::OtherPart { why: short(why) }))?;
    open.read_for(&node).await;
    let fitted = open.fitted(&node);
    let shown = open.shown(&node, &fitted);
    match open.off(&node, &fitted, &shown) {
        Some(why) => Err(CallError::Api(PanelErrorOwned::Off { why: short(&why) })),
        None => Ok((node, fitted)),
    }
}

/// The value that `text` is for the item of `node`.
fn taken(node: &NodeOwned, text: &str, fit: &Fit, model: &ApiBundleOwned) -> Result<Taken, String> {
    match &node.kind {
        KindOwned::Switch { .. } => {
            let on = on_or_off(text)?;
            Ok(Taken {
                value: ValueOwned::Bool(on),
                said: if on { "on" } else { "off" }.to_owned(),
            })
        }
        KindOwned::Choice { .. } => {
            let by_label = fit.offers.iter().find(|offer| offer.label == text);
            let by_value = || fit.offers.iter().find(|offer| fit::text_of(&offer.value, fit, None, model) == text);
            let offer = by_label
                .or_else(by_value)
                .ok_or_else(|| one_of(fit.offers.iter().map(|offer| offer.label.as_str())))?;
            Ok(Taken { value: offer.value.clone(), said: offer.label.clone() })
        }
        _ => typed(text, fit, model),
    }
}

/// The text that the setting of `node` takes for `text`, `texts` being the values of a choice.
fn setting_text(node: &NodeOwned, texts: &[String], text: &str) -> Reply<String> {
    match &node.kind {
        KindOwned::Switch { .. } => on_or_off(text).map(|on| on.to_string()).map_err(bad_value),
        KindOwned::Choice { .. } => {
            let by_label = labels(node, texts).position(|label| label == text).and_then(|at| texts.get(at));
            let chosen = by_label.or_else(|| texts.iter().find(|one| *one == text));
            chosen.cloned().ok_or_else(|| bad_value(one_of(labels(node, texts))))
        }
        _ => Ok(text.to_owned()),
    }
}

/// Sets `key` of the project, by the command that the field of the tile sends.
async fn set_setting(caller: &Caller, key: &str, text: String) -> Reply<PanelDoneOwned> {
    let value = project_keys::typed(key, &text).map_err(bad_value)?;
    let value = MaxLen::<_, SETTING_VALUE_MAX>::new(value).map_err(|error| bad_value(error.to_string()))?;
    let name = short::<SETTING_KEY_MAX>(key);
    let answer = caller.data().set_setting(&caller.cx(), name, Some(value)).await;
    answer.map_err(|error| error.map_api(|why| PanelErrorOwned::NotDone { why: short(&why.to_string()) }))?;
    Ok(done(&format!("settings/{key}"), &text))
}

fn on_or_off(text: &str) -> Result<bool, String> {
    match text {
        "on" | "true" => Ok(true),
        "off" | "false" => Ok(false),
        _ => Err("a switch takes on or off".to_owned()),
    }
}

fn one_of<'t>(labels: impl Iterator<Item = &'t str>) -> String {
    format!("it takes one of: {}", labels.collect::<Vec<_>>().join(", "))
}

fn bad_value(why: String) -> CallError<PanelErrorOwned> {
    CallError::Api(PanelErrorOwned::BadValue { why: short(&why) })
}

/// Why the item was not written or called. What the gate or the link says stays as it is; what the device says is told in
/// words.
fn not_done(error: Error) -> CallError<PanelErrorOwned> {
    if error.kind() == ErrorKind::Internal {
        CallError::Api(PanelErrorOwned::NotDone { why: short(&error.to_string()) })
    } else {
        error.into()
    }
}

fn done(target: &str, said: &str) -> PanelDoneOwned {
    PanelDoneOwned { target: short(target), said: short(said) }
}

#[cfg(test)]
mod tests {
    use super::{on_or_off, one_of};

    #[test]
    fn a_switch_takes_its_words_and_no_other() {
        assert_eq!(on_or_off("on"), Ok(true));
        assert_eq!(on_or_off("false"), Ok(false));
        assert!(on_or_off("1").is_err_and(|why| why.contains("on or off")));
    }

    #[test]
    fn a_refused_choice_tells_the_labels() {
        assert_eq!(one_of(["Slow", "Fast"].into_iter()), "it takes one of: Slow, Fast");
    }
}
