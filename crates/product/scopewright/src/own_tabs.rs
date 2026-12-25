//! The desks of a window: each project's own tabs and tiles on every page (PLAT-8), told apart by the key of its
//! session, taken out for the project's layout and laid out again.
//!
//! The project in front shows its desk and leaves the others' as they are. A tile bound to a track may show another
//! project than its desk's: `Widget::owner` names the one it shows. The timeline follows the project in front, so it
//! belongs to its desk, as does a tile without an owner, such as a device's panel.

use serde_json::Value;
use sw_agent::TileId;
use sw_api::sw_api_types::SessionId;
use sw_api::sw_layouts_api::WidgetPlace;
use sw_commands::Commands;
use ve_app::prelude::Widget;
use ve_app::{ArrangementError, At, Shell, Side, TileKey};

/// The key of the project `widget` shows whichever desk it is on; `None` for one that shows none or the one in front.
pub(crate) fn project_of(widget: &dyn Widget) -> Option<String> {
    let owner = widget.owner().filter(|_| !sw_timeline_ui::is_timeline(widget));
    owner.map(|owner| owner.key)
}

/// The session whose desk has the key `owner`; `None` for the desk of no project.
pub(crate) fn session_of(owner: &str) -> Option<SessionId> {
    let id = owner.rsplit(' ').next()?.parse().ok().map(SessionId)?;
    (id.to_string() == owner).then_some(id)
}

/// The desk of session `id`'s project in `shell`, for its layout. A tile that shows another project stays out. `None`
/// when the shell has no desk of it.
pub(crate) fn of(shell: &Shell, id: SessionId) -> Option<Value> {
    let key = id.to_string();
    let kept = |widget: &dyn Widget| project_of(widget).is_none_or(|owner| owner == key);
    taken(shell, &key, kept).ok().flatten()
}

/// The tiles of the desk `key` that `kept` keeps, without the demo loop's own; `None` when `shell` has no such desk.
fn taken(shell: &Shell, key: &str, kept: impl Fn(&dyn Widget) -> bool) -> Result<Option<Value>, ArrangementError> {
    let known = shell.owners().any(|owner| owner == key);
    known
        .then(|| shell.arrangement_of(key, |widget, _| !sw_timeline_ui::is_demo_xy(widget) && kept(widget)))
        .transpose()
}

/// The desk of no project that `left` holds, for a session that takes its place.
fn of_no_project(shell: &Shell, left: SessionId) -> Result<Option<Value>, ArrangementError> {
    taken(shell, &left.to_string(), |widget| project_of(widget).is_none())
}

/// The person's own desk while the demo project shows (PLAT-60).
#[derive(Debug, Clone, Copy)]
struct Aside {
    /// The session of the demo.
    demo: SessionId,
    /// The session the demo was opened from, whose desk stays in the shell also once it closed.
    own: SessionId,
}

/// The share of the room a tile takes that opens beside the timeline, or beside or below an agent's tile.
pub(crate) const BESIDE_SHARE: f32 = 0.45;

/// The tile another opens at.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Beside {
    /// That of an agent.
    Agent(TileId),
    /// This very one, on any page.
    Tile(TileKey),
}

/// Where a widget opens on a desk.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Spot {
    /// The side it opens on.
    pub(crate) place: WidgetPlace,
    /// The tile it opens at; `None` for all tiles of the page shown together.
    pub(crate) at: Option<Beside>,
    /// The part of the room it takes, of one.
    pub(crate) share: f32,
}

impl Spot {
    /// At `place` of all tiles, over the usual share.
    pub(crate) const fn of(place: WidgetPlace) -> Self {
        Self { place, at: None, share: BESIDE_SHARE }
    }
}

/// The desks of a window's shell.
#[derive(Default)]
pub(crate) struct Desks {
    /// The sessions with a desk, or that had one shown: at most those open.
    of: Vec<SessionId>,
    /// The session whose desk shows.
    front: Option<SessionId>,
    /// The person's own desk behind the demo's.
    aside: Option<Aside>,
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

    /// Brings the desk of the session `commands` shows to the front and closes those of the sessions that are not open. A
    /// session without a desk that takes the place of a closed one, such as a project opened over the untitled one nobody
    /// touched, keeps the tiles that showed no project.
    ///
    /// The demo project starts on a fresh desk instead, and the one the person came from waits: it is laid out again for
    /// the untitled project that takes the demo's place.
    ///
    /// # Errors
    ///
    /// When those tiles cannot be moved: the session starts on a fresh desk.
    pub(crate) fn show(&mut self, shell: &mut Shell, commands: &Commands) -> Result<(), ArrangementError> {
        let is_open = |id| commands.captures_of(id).is_some();
        let id = commands.focused();
        let left = self.front.replace(id).filter(|left| *left != id);
        let known = self.of.contains(&id);
        let own = self.demo_left(id, commands).filter(|own| !is_open(*own));
        let from = match left {
            // also when the demo's desk is known: its XY view may have opened there first
            Some(left) if commands.is_demo(id) => {
                self.aside.get_or_insert(Aside { demo: id, own: left });
                None
            }
            _ => own.or_else(|| left.filter(|left| !known && !is_open(*left))),
        };
        let moved = from.map_or(Ok(None), |from| of_no_project(shell, from));
        shell.show_owner(&id.to_string());
        let own = self.aside.map(|aside| aside.own);
        self.of.retain(|had| {
            let open = is_open(*had);
            if !open && own != Some(*had) {
                shell.close_owner(&had.to_string());
            }
            open || own == Some(*had)
        });
        self.note(id);
        self.lay_out(shell, id, moved?.into_iter().collect())
    }

    /// Once the demo closed: the session whose desk waited behind it, when session `id`, now shown, took the demo's place.
    /// Another demo still open takes the wait over.
    fn demo_left(&mut self, id: SessionId, commands: &Commands) -> Option<SessionId> {
        let aside = self.aside.take_if(|aside| !commands.is_demo(aside.demo))?;
        if commands.is_demo(id) {
            self.aside = Some(Aside { demo: id, ..aside });
            return None;
        }
        (id == aside.demo || !self.of.contains(&id)).then_some(aside.own)
    }

    /// The key of the desk the next start goes on with: the one in front, or the person's own behind the demo's.
    pub(crate) fn to_resume(&self, shell: &Shell) -> String {
        let behind = self.aside.filter(|aside| self.front == Some(aside.demo));
        behind.map_or_else(|| shell.owner().to_owned(), |aside| aside.own.to_string())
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

    /// Opens `widget` where `spot` says on the desk of session `id`, whichever desk is in front: at the tile named, or at the
    /// side of all tiles of the page shown when there is no such tile (AI-28). An agent's tile counts on that page alone.
    pub(crate) fn open_on(&mut self, shell: &mut Shell, id: SessionId, (widget, spot): (Box<dyn Widget>, Spot)) {
        let front = shell.owner().to_owned();
        shell.show_owner(&id.to_string());
        let at = match spot.place {
            WidgetPlace::Tab | WidgetPlace::Unknown(_) => At::Tab,
            WidgetPlace::Beside => At::Side(Side::Right, spot.share),
            WidgetPlace::Left => At::Side(Side::Left, spot.share),
            WidgetPlace::Below => At::Side(Side::Bottom, spot.share),
            WidgetPlace::Above => At::Side(Side::Top, spot.share),
        };
        let left = match spot.at {
            Some(Beside::Tile(tile)) => shell.open_widget_by(widget, tile, at).err(),
            Some(Beside::Agent(tile)) => shell.open_widget_at(widget, |other| sw_agent_ui::tile_of(other) == Some(tile), at).err(),
            None => Some(widget),
        };
        match (left, at) {
            (None, _) => {}
            (Some(widget), At::Tab) => shell.open_widget(widget),
            (Some(widget), At::Side(side, share)) => shell.open_widget_beside(widget, side, share),
        }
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

#[cfg(test)]
mod tests {
    use super::{SessionId, session_of};

    #[test]
    fn a_desks_key_leads_back_to_its_session() {
        assert_eq!(session_of(&SessionId(12).to_string()), Some(SessionId(12)));
        assert_eq!(session_of(""), None, "the desk of no project");
        assert_eq!(session_of("12"), None);
    }
}
