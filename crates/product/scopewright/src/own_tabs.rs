//! The desks of a window: each project's own tabs and tiles on every page (PLAT-8), told apart by the key of its
//! session, taken out for the project's layout and laid out again.
//!
//! The project in front shows its desk and leaves the others' as they are. A tile bound to a track may show another
//! project than its desk's: `Widget::owner` names the one it shows. The timeline follows the project in front, so it
//! belongs to its desk, as does a tile without an owner, such as a device's panel.

use serde_json::Value;
use sw_api::sw_api_types::SessionId;
use ve_app::prelude::Widget;
use ve_app::{ArrangementError, Shell};

/// The key of the project `widget` shows whichever desk it is on; `None` for one that shows none or the one in front.
fn project_of(widget: &dyn Widget) -> Option<String> {
    let owner = widget.owner().filter(|_| !sw_timeline_ui::is_timeline(widget));
    owner.map(|owner| owner.key)
}

/// The desk of session `id`'s project in `shell`, for its layout. A tile that shows another project stays out. `None`
/// when the shell has no desk of it.
pub(crate) fn of(shell: &Shell, id: SessionId) -> Option<Value> {
    let key = id.to_string();
    let kept = |widget: &dyn Widget| project_of(widget).is_none_or(|owner| owner == key);
    taken(shell, &key, kept).ok().flatten()
}

/// The tiles of the desk `key` that `kept` keeps; `None` when `shell` has no such desk.
fn taken(shell: &Shell, key: &str, kept: impl Fn(&dyn Widget) -> bool) -> Result<Option<Value>, ArrangementError> {
    let known = shell.owners().any(|owner| owner == key);
    known.then(|| shell.arrangement_of(key, |widget, _| kept(widget))).transpose()
}

/// The desks of a window's shell.
#[derive(Default)]
pub(crate) struct Desks {
    /// The sessions with a desk, or that had one shown: at most those open.
    of: Vec<SessionId>,
    /// The session whose desk shows.
    front: Option<SessionId>,
}

impl Desks {
    /// Leaves of the desks `shell` restored from the last run the one that was in front, `was`, to session `id`, the
    /// first of this run: sessions are numbered anew at each start, so the others' numbers say nothing now.
    ///
    /// # Errors
    ///
    /// When that desk cannot be read: the session starts on a fresh one.
    pub(crate) fn resume(&mut self, shell: &mut Shell, was: Option<&str>, id: SessionId) -> Result<(), ArrangementError> {
        let last = was.map_or(Ok(None), |was| taken(shell, was, |_| true));
        let stale: Vec<String> = shell.owners().map(str::to_owned).collect();
        for key in stale {
            shell.close_owner(&key);
        }
        shell.show_owner(&id.to_string());
        self.front = Some(id);
        self.lay_out(shell, id, last?.into_iter().collect())
    }

    /// Brings the desk of session `id` to the front and closes those of the sessions that are not open, as `is_open`
    /// says. A session without a desk that takes the place of a closed one, such as a project opened over the untitled
    /// one nobody touched, keeps the tiles that showed no project.
    ///
    /// # Errors
    ///
    /// When those tiles cannot be moved: the session starts on a fresh desk.
    pub(crate) fn show(&mut self, shell: &mut Shell, id: SessionId, is_open: impl Fn(SessionId) -> bool) -> Result<(), ArrangementError> {
        let left = self.front.replace(id).filter(|left| *left != id && !is_open(*left) && !self.of.contains(&id));
        let moved = left.map_or(Ok(None), |left| taken(shell, &left.to_string(), |widget| project_of(widget).is_none()));
        shell.show_owner(&id.to_string());
        self.of.retain(|had| {
            let open = is_open(*had);
            if !open {
                shell.close_owner(&had.to_string());
            }
            open
        });
        self.note(id);
        self.lay_out(shell, id, moved?.into_iter().collect())
    }

    /// Lays out the desk of session `id` as `kept`, parts of a layout: the first as it was, each next one's tabs beside
    /// it. The tiles open there before go; no part leaves them.
    ///
    /// # Errors
    ///
    /// When a part is no arrangement of this version. The desk stays as it was.
    pub(crate) fn lay_out(&mut self, shell: &mut Shell, id: SessionId, kept: Vec<Value>) -> Result<(), ArrangementError> {
        if kept.is_empty() {
            return Ok(());
        }
        let key = id.to_string();
        let before = taken(shell, &key, |_| true)?;
        shell.close_owner(&key);
        self.note(id);
        let laid_out = kept.into_iter().try_for_each(|part| shell.arrange_beside(&key, part));
        if laid_out.is_err() {
            shell.close_owner(&key);
            if let Some(before) = before {
                shell.arrange_beside(&key, before)?;
            }
        }
        laid_out
    }

    /// Takes the desk of session `id` out of `shell`, for another window; `None` when it has none.
    pub(crate) fn take(&mut self, shell: &mut Shell, id: SessionId) -> Option<Value> {
        let desk = of(shell, id)?;
        shell.close_owner(&id.to_string());
        self.of.retain(|had| *had != id);
        Some(desk)
    }

    /// Opens `widget` on the desk of session `id`, on the page shown, whichever desk is in front.
    pub(crate) fn open_on(&mut self, shell: &mut Shell, id: SessionId, widget: Box<dyn Widget>) {
        let front = shell.owner().to_owned();
        shell.show_owner(&id.to_string());
        shell.open_widget(widget);
        shell.show_owner(&front);
        self.note(id);
    }

    /// Notes that session `id` has a desk.
    fn note(&mut self, id: SessionId) {
        if !self.of.contains(&id) {
            self.of.push(id);
        }
    }
}
