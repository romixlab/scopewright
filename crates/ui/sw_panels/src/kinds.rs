//! The kinds of widget a layout opens on a source: `layouts.open_widget(kind, source)` names one, and the app
//! builds its widget from the kind's entry here.
//!
//! A `_ui` crate submits a [WidgetKind] for each widget it opens on a source. One that shows a trait of a device's
//! API names that trait in [WidgetKind::traits]: it is a dedicated view, and the generic device view (DEV-5) offers
//! it beside each place the trait is reached.

use sw_api::Caller;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned, RoleOwned, SourceRefOwned, WidgetSourceOwned};
use ve_widget::Widget;
use ww_api::prelude::MaxLen;

/// The kind of the generic device view (DEV-5) on a device's role: any panel may open it without depending on its
/// crate.
pub const DEVICE_API: &str = "device-api";

/// A kind of widget that a layout opens on a source.
pub struct WidgetKind {
    /// Its name in a layout and in `layouts.open_widget`: "device-api". At most `WIDGET_KIND_MAX` bytes.
    pub kind: &'static str,
    /// What it shows, for the control that opens it.
    pub about: &'static str,
    /// The traits of a device's API it shows, each as its crate's and its own name. Empty for a widget that is no
    /// dedicated view.
    pub traits: &'static [TraitName],
    /// A new widget of this kind on `source`.
    pub spawn: fn(Option<&WidgetSourceOwned>) -> Box<dyn Widget>,
}

/// The source of a device or tape `source` names, if it names one rather than a track.
pub fn device_source(source: Option<&WidgetSourceOwned>) -> Option<&SourceRefOwned> {
    match source? {
        WidgetSourceOwned::Device(source) => Some(source),
        WidgetSourceOwned::Track(_) | WidgetSourceOwned::Pair(_) | WidgetSourceOwned::Data(_) | WidgetSourceOwned::Unknown(_) => None,
    }
}

/// The path of the entry of the project that `source` names, if it names one.
pub fn project_path(source: Option<&WidgetSourceOwned>) -> Option<&DataPathOwned> {
    match source? {
        WidgetSourceOwned::Data(DataRefOwned { place: DataPlaceOwned::Project, path }) => Some(path),
        _ => None,
    }
}

/// The bus at `path` of the device of `role`, as the session names it.
///
/// # Errors
///
/// Which of the two is too long, in words.
pub fn bus_source(role: &str, path: &str) -> Result<SourceRefOwned, String> {
    let role = MaxLen::new(role.to_owned()).map_err(|_too_long| "the role's name is too long".to_owned())?;
    let path = MaxLen::new(path.to_owned()).map_err(|_too_long| "the bus's path is too long".to_owned())?;
    Ok(SourceRefOwned { role: RoleOwned(role), path })
}

/// Opens the widget of `kind` in the current layout, on the device connected as `role`, at `path` of its API: empty for
/// the whole device.
///
/// # Errors
///
/// Why it did not open, in words.
pub async fn open_widget(api: &Caller, kind: &str, role: RoleOwned, path: &str) -> Result<(), String> {
    let kind = MaxLen::new(kind.to_owned()).map_err(|_too_long| format!("the kind {kind} is too long"))?;
    let path = MaxLen::new(path.to_owned()).map_err(|_too_long| format!("the path {path} is too long"))?;
    let source = WidgetSourceOwned::Device(SourceRefOwned { role, path });
    let opened = api.layouts().open_widget(&api.cx(), kind, Some(source), None, None, None).await;
    opened.map(drop).map_err(|error| error.to_string())
}

/// A trait of a device's API, by its crate's and its own name, as introspection names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TraitName {
    /// Its crate: "ww_gpio".
    pub krate: &'static str,
    /// The trait: "Bank".
    pub name: &'static str,
}

inventory::collect!(WidgetKind);

/// Every kind of widget linked into the app.
pub fn widget_kinds() -> impl Iterator<Item = &'static WidgetKind> {
    inventory::iter::<WidgetKind>.into_iter()
}

/// The kind named `kind`.
pub fn widget_kind(kind: &str) -> Option<&'static WidgetKind> {
    widget_kinds().find(|known| known.kind == kind)
}

/// The dedicated views of the trait `name` of crate `krate`.
pub fn views_of<'a>(krate: &'a str, name: &'a str) -> impl Iterator<Item = &'static WidgetKind> + 'a {
    widget_kinds().filter(move |known| known.traits.iter().any(|t| t.krate == krate && t.name == name))
}

/// The dedicated views of the traits of crate `krate`: those a device whose API comes from that crate may have,
/// before its API is read. By title: the order they are linked in says nothing.
pub fn views_of_crate(krate: &str) -> impl Iterator<Item = &'static WidgetKind> + use<> {
    let mut views: Vec<_> = widget_kinds().filter(|known| known.traits.iter().any(|t| t.krate == krate)).collect();
    views.sort_by_key(|view| view.title());
    views.into_iter()
}

impl WidgetKind {
    /// Its title, as a new widget of it names its tab: "Audio input".
    pub fn title(&self) -> &'static str {
        (self.spawn)(None).base_title()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Id, Ui};
    use serde::{Deserialize, Serialize};
    use ve_widget::context::Context;

    /// A widget that shows nothing.
    #[derive(Serialize, Deserialize)]
    struct Blank;

    #[typetag::serde]
    impl Widget for Blank {
        fn init(&mut self, _cx: &Context) {}

        fn base_title(&self) -> &'static str {
            "Blank"
        }

        fn ui(&mut self, _ui: &mut Ui, _cx: &Context, _id: Id) {}
    }

    inventory::submit!(WidgetKind {
        kind: "blank-bank",
        about: "Nothing, for a bank",
        traits: &[TraitName { krate: "ww_gpio", name: "Bank" }],
        spawn: |_| Box::new(Blank),
    });

    #[test]
    fn a_submitted_kind_is_found_by_its_name_and_its_trait() {
        let kind = widget_kind("blank-bank").expect("submitted");
        assert_eq!((kind.spawn)(None).base_title(), "Blank");
        assert_eq!(views_of("ww_gpio", "Bank").map(|k| k.kind).collect::<Vec<_>>(), ["blank-bank"]);
        assert_eq!(views_of("ww_gpio", "Pin").count(), 0, "another trait has none");
        assert_eq!(views_of_crate("ww_gpio").map(|k| k.title()).collect::<Vec<_>>(), ["Blank"]);
        assert_eq!(views_of_crate("ww_uart").count(), 0, "another crate has none");
        assert!(widget_kind("radar").is_none());
    }
}
