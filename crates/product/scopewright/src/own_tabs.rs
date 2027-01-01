//! The desks of a window: each project's own tabs and tiles on every page (PLAT-8), told apart by the key of its
//! session, taken out for the project's layout and laid out again.
//!
//! The project in front shows its desk and leaves the others' as they are. A tile bound to a track may show another
//! project than its desk's: `Widget::owner` names the one it shows. The timeline follows the project in front, so it
//! belongs to its desk, as does a tile without an owner, such as a device's panel. The agents' tiles belong to the app and go
//! along to the desk in front ([`crate::agent_tiles`]).

use serde_json::Value;
use sw_agent::TileId;
use sw_agent_ui::is_agent;
use sw_api::sw_api_types::SessionId;
use sw_api::sw_layouts_api::WidgetPlace;
use sw_commands::Commands;
use sw_scene_ui::scene::project_of;
use ve_app::prelude::Widget;

use crate::agent_tiles::{self, Lifted, Which};
use crate::kept_desk;
use ve_app::{ArrangementError, At, Shell, Side, TileKey};

/// The desk of session `id`'s project in `shell`, for its layout. A tile that shows another project stays out, as do
/// the agents'. `None`
/// when the shell has no desk of it.
pub(crate) fn of(shell: &Shell, id: SessionId) -> Option<Value> {
    let key = id.to_string();
    let kept = |widget: &dyn Widget| !is_agent(widget) && project_of(widget).is_none_or(|owner| owner == key);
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
    taken(shell, &left.to_string(), |widget| !is_agent(widget) && project_of(widget).is_none())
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
    /// The agents' tiles between two desks: they go on the one in front.
    carried: Vec<Lifted>,
}

impl Desks {
    /// Leaves of the desks `shell` restored from the last run the one that was in front, `was`, to session `id`, the
    /// first of this run: sessions are numbered anew at each start, so the others' numbers say nothing now. The agents' tiles of
    /// all of them stay.
    ///
    /// # Errors
    ///
    /// When that desk cannot be read: the session starts on a fresh one.
    pub(crate) fn resume(&mut self, shell: &mut Shell, was: Option<&str>, id: SessionId) -> Result<(), ArrangementError> {
        let last = was.map_or(Ok(None), |was| taken(shell, was, |_| true));
        let stale: Vec<String> = shell.owners().map(str::to_owned).collect();
        let mut carried = Ok(());
        for key in stale {
            if Some(key.as_str()) != was {
                carried = carried.and(self.carry(shell, &key, Which::All));
            }
            shell.close_owner(&key);
        }
        shell.show_owner(&id.to_string());
        self.front = Some(id);
        let laid_out = last.and_then(|last| self.lay_out_whole(shell, id, last.into_iter().collect()));
        laid_out.and(carried).and(self.set_down(shell))
    }

    /// Takes the agents' tiles `which` of the desk `key` along to the desk in front.
    fn carry(&mut self, shell: &mut Shell, key: &str, which: Which) -> Result<(), ArrangementError> {
        self.carried.extend(agent_tiles::lift(shell, key, which)?);
        Ok(())
    }

    /// Takes in `lifted`, the agents' tiles of another window.
    pub(crate) fn take_in(&mut self, lifted: Lifted) {
        self.carried.push(lifted);
    }

    /// Puts the agents' tiles between two desks on the one in front.
    fn set_down(&mut self, shell: &mut Shell) -> Result<(), ArrangementError> {
        let carried = std::mem::take(&mut self.carried);
        carried.into_iter().fold(Ok(()), |done, lifted| done.and(agent_tiles::set_down(shell, lifted)))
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
        let mut carried = left.map_or(Ok(()), |left| self.carry(shell, &left.to_string(), Which::Main));
        shell.show_owner(&id.to_string());
        let own = self.aside.map(|aside| aside.own);
        let (stays, gone): (Vec<_>, Vec<_>) = self.of.iter().partition(|had| is_open(**had) || own == Some(**had));
        self.of = stays;
        for had in gone {
            // those in OS windows of their own, which stayed behind until now
            carried = carried.and(self.carry(shell, &had.to_string(), Which::All));
            shell.close_owner(&had.to_string());
        }
        self.note(id);
        let laid_out = moved.and_then(|moved| self.lay_out(shell, id, moved.into_iter().collect()));
        laid_out.and(carried).and(self.set_down(shell))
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

    /// Lays out the desk of session `id` as `kept`, parts of a project's layout, as [Self::lay_out_whole] does. The agents' tiles
    /// stay. Those a part of an older version holds become stopped tiles of the app.
    ///
    /// # Errors
    ///
    /// As [Self::lay_out_whole].
    pub(crate) fn lay_out(&mut self, shell: &mut Shell, id: SessionId, mut kept: Vec<Value>) -> Result<(), ArrangementError> {
        if kept.is_empty() {
            return Ok(());
        }
        let key = id.to_string();
        let its = agent_tiles::lift(shell, &key, Which::All)?;
        kept.iter_mut().for_each(agent_tiles::as_presets);
        self.lay_out_whole(shell, id, kept)?; // on an error the desk as it was has its agents' tiles
        let old = agent_tiles::all_on(shell, &key);
        agent_tiles::thin_out(shell, &old);
        if self.front != Some(id) {
            self.carry(shell, &key, Which::Main)?;
        }
        self.carried.extend(its);
        if shell.owner() == key { self.set_down(shell) } else { Ok(()) }
    }

    /// Lays out the desk of session `id` as `kept`, parts of a layout: the first as it was, each next one's tabs beside
    /// it. The tiles open there before go, the agents' too; no part leaves them.
    ///
    /// # Errors
    ///
    /// When a part is no arrangement of this version. The desk stays as it was.
    pub(crate) fn lay_out_whole(&mut self, shell: &mut Shell, id: SessionId, kept: Vec<Value>) -> Result<(), ArrangementError> {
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

    /// Lays out the desk of session `id` as `kept` says, as [Self::lay_out_whole] does, but for the tiles that `kept` has as they
    /// are now: each of them stays the one it is.
    ///
    /// # Errors
    ///
    /// As [Self::lay_out_whole].
    pub(crate) fn lay_out_kept(&mut self, shell: &mut Shell, id: SessionId, kept: Value) -> Result<(), ArrangementError> {
        let key = id.to_string();
        let Some(now) = taken(shell, &key, |_| true)? else {
            return self.lay_out_whole(shell, id, vec![kept]);
        };
        match kept_desk::lay_out(shell, &key, (&now, &kept)) {
            Ok(true) => {
                self.note(id);
                Ok(())
            }
            Ok(false) => self.lay_out_whole(shell, id, vec![kept]),
            Err(why) => self.lay_out_whole(shell, id, vec![now]).and(Err(why)),
        }
    }

    /// Closes the desk of session `id` in `shell`, which another window shows now. The agents' tiles there stay in this one.
    ///
    /// # Errors
    ///
    /// When the agents' tiles cannot be read; they go then.
    pub(crate) fn close(&mut self, shell: &mut Shell, id: SessionId) -> Result<(), ArrangementError> {
        let carried = self.carry(shell, &id.to_string(), Which::All);
        shell.close_owner(&id.to_string());
        self.of.retain(|had| *had != id);
        carried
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
