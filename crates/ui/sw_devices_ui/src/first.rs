//! The views an app opens on the one device it is about, such as a browser page's (PLAT-6).

use crate::model::{api_model, connected, listed};
use sw_api::Caller;
use sw_api::sw_api_types::{RoleOwned, WidgetRefOwned};
use sw_panels::{DEVICE_API, open_widget, views_of};
use sw_tree::{TraitRef, has_live_values, walk};
use wire_weaver::CallContext;
use ww_self::ApiBundleOwned;

/// A dedicated view, and the place in the device's API it opens on.
struct View {
    kind: &'static str,
    path: String,
}

/// Connects the device of `key` and opens its views: the generic one, unless a dedicated one shows the whole device,
/// then one dedicated view of each kind its API has.
///
/// A device that does not describe its API is an error; its generic view opens all the same, which says so and shows
/// the API once the device is back with one.
pub(crate) async fn open_device(api: &Caller, cx: &CallContext, key: &str) -> Result<(), String> {
    let role = connected(api, cx, role_of(api, cx, key).await?).await?;
    let Some(model) = api_model(api, &role).await? else {
        open_widget(api, DEVICE_API, role, "").await?;
        return Err("it does not describe its API, so nothing of it can be shown".to_owned());
    };
    let views = views(&model)?;
    let whole = View { kind: DEVICE_API, path: String::new() };
    let is_whole_shown = views.iter().any(|view| view.path.is_empty());
    for view in (!is_whole_shown).then_some(whole).into_iter().chain(views) {
        open_widget(api, view.kind, role.clone(), &view.path).await?;
    }
    Ok(())
}

/// Brings the generic view of the device connected as `role` to the front; opens one where the layout has none.
pub(crate) async fn show_view(api: &Caller, cx: &CallContext, role: RoleOwned) -> Result<(), String> {
    let widgets = api.layouts().widgets(cx).await.map_err(|e| e.to_string())?.into_inner();
    let shows_it = |widget: &WidgetRefOwned| {
        let on = sw_panels::device_source(widget.source.as_ref());
        widget.kind.as_str() == DEVICE_API && on.is_some_and(|on| on.role == role)
    };
    match widgets.into_iter().find(shows_it) {
        Some(widget) => api.layouts().reveal(cx, widget).await.map_err(|e| e.to_string()),
        None => open_widget(api, DEVICE_API, role, "").await,
    }
}

/// The role of the device listed under `key`.
async fn role_of(api: &Caller, cx: &CallContext, key: &str) -> Result<RoleOwned, String> {
    let device = listed(api, cx).await?.into_iter().find(|device| device.key.0.as_str() == key);
    let device = device.ok_or_else(|| format!("{key} is not listed"))?;
    device.role.ok_or_else(|| format!("{key} has no role"))
}

/// The first place in the API of `model` that has what the dedicated view `kind` shows, also inside a place with a view
/// of its own, as the update inside the device; `None` when the API leaves it out. A place inside an array is not found.
pub(crate) fn place_of(model: &ApiBundleOwned, kind: &str) -> Result<Option<String>, String> {
    let is_of_kind = |name: &TraitRef| views_of(&name.krate, &name.name).any(|view| view.kind == kind);
    let found = walk(model, &is_of_kind, &|_array| None).map_err(|e| e.to_string())?;
    let first = found.open.into_iter().next();
    first.map(|(path, _)| path.named(model).map_err(|e| e.to_string())).transpose()
}

/// The dedicated views of the API of `model`, one of each kind on the first place it shows, in the API's order. The
/// first with live values comes last: the view opened last is the one in front. A place inside an array is left to the generic view: its valid indices are not known yet.
fn views(model: &ApiBundleOwned) -> Result<Vec<View>, String> {
    let is_known = |name: &TraitRef| views_of(&name.krate, &name.name).next().is_some();
    let found = walk(model, &is_known, &|_array| None).map_err(|e| e.to_string())?;
    let mut views: Vec<View> = Vec::new();
    let mut live = None;
    for (path, name) in found.open {
        let path = path.named(model).map_err(|e| e.to_string())?;
        for kind in views_of(&name.krate, &name.name) {
            if views.iter().any(|view| view.kind == kind.kind) {
                continue;
            }
            if live.is_none() && has_live_values(model, &name) {
                live = Some(views.len());
            }
            views.push(View { kind: kind.kind, path: path.clone() });
        }
    }
    if let Some(live) = live {
        let front = views.remove(live);
        views.push(front);
    }
    Ok(views)
}
