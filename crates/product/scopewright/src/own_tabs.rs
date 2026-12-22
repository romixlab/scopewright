//! A project's own tabs among the tiles of the main window (PLAT-8): taken out for its layout, and added again beside
//! those of the other projects.
//!
//! A tile belongs to the project its `Widget::owner` names. The timeline shows the project in front, so it belongs to
//! none, and neither does a tile without an owner, such as a device's panel: these are shared.

use serde_json::Value;
use ve_app::prelude::Widget;
use ve_app::{ArrangementError, Shell};

use crate::pages::Page;
use crate::window::anchor;

/// The key of the project `widget` belongs to; `None` for a shared one.
fn project_of(widget: &dyn Widget) -> Option<String> {
    let owner = widget.owner().filter(|_| !sw_timeline_ui::is_timeline(widget));
    owner.map(|owner| owner.key)
}

/// Whether `widget` is one a page always holds.
fn is_anchor(widget: &dyn Widget) -> bool {
    Page::ALL.into_iter().filter_map(anchor).any(|anchor| (anchor.is)(widget))
}

/// Whether no project owns a tile of `tab`.
fn is_shared(tab: &[&dyn Widget]) -> bool {
    tab.iter().all(|widget| project_of(*widget).is_none())
}

/// What a shared tile shows, to tell whether another shows the same.
#[derive(PartialEq)]
struct Shown {
    title: &'static str,
    /// Its saved state; left out for a page's anchor, which shows the same whatever its state.
    seed: Option<Value>,
}

impl Shown {
    fn of(widget: &dyn Widget) -> Self {
        let seed = (!is_anchor(widget)).then(|| serde_json::to_value(widget.seed()).ok()).flatten();
        Self { title: widget.base_title(), seed }
    }

    /// What the shared tiles of `shell` show, of those `among` picks.
    fn shared(shell: &Shell, among: impl Fn(&dyn Widget) -> bool) -> Vec<Self> {
        let shared = shell.widgets().filter(|widget| among(*widget) && project_of(*widget).is_none());
        shared.map(Self::of).collect()
    }
}

/// The place of `widget` in memory, which tells it from the others while it is open.
fn place(widget: &dyn Widget) -> *const () {
    std::ptr::from_ref(widget).cast()
}

/// The tabs of project `key` in `shell`, for its layout: those with a tile of its own, and while it is in `front`
/// those with shared tiles alone. A tile of another project stays out. `None` when the project has no tile and is not
/// in front.
pub(crate) fn of(shell: &Shell, key: &str, front: bool) -> Option<Value> {
    let owns = |widget: &dyn Widget| project_of(widget).is_some_and(|owner| owner == key);
    if !front && !shell.widgets().any(owns) {
        return None;
    }
    let kept = shell.arrangement_of(|widget, tab| {
        let own_tab = tab.iter().any(|widget| owns(*widget)) || (front && is_shared(tab));
        own_tab && project_of(widget).is_none_or(|owner| owner == key)
    });
    kept.ok()
}

/// Adds `kept`, tabs that project `key` kept, to `shell` beside the tabs open. The tiles the project had open before
/// go, and a shared tile is not doubled.
///
/// # Errors
///
/// When a part of `kept` is no arrangement of this version. The tiles open before stay.
pub(crate) fn add(shell: &mut Shell, key: &str, kept: Vec<Value>) -> Result<(), ArrangementError> {
    let before: Vec<*const ()> = shell.widgets().map(place).collect();
    let was_open = |widget: &dyn Widget| before.contains(&place(widget));
    for tabs in kept {
        shell.arrange_beside(tabs)?;
    }
    shell.retain(|widget, _| !was_open(widget) || project_of(widget).is_none_or(|owner| owner != key));
    // The project's own tabs replace those that show no more than they do, such as the timeline a page opens with.
    if shell.widgets().any(|widget| project_of(widget).is_some_and(|owner| owner == key)) {
        let added = Shown::shared(shell, |widget| !was_open(widget));
        let doubled = |tab: &[&dyn Widget]| is_shared(tab) && tab.iter().all(|widget| added.contains(&Shown::of(*widget)));
        shell.retain(|widget, tab| !was_open(widget) || !doubled(tab));
    }
    let open = Shown::shared(shell, was_open);
    shell.retain(|widget, tab| was_open(widget) || !is_shared(tab) || !open.contains(&Shown::of(widget)));
    Ok(())
}
