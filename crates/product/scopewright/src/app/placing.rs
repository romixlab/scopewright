//! Where a widget opens that an agent asked for, and the widgets it asks to bring to the front (AI-28).

use eframe::egui::{ViewportCommand, ViewportId};
use std::collections::VecDeque;
use sw_agent::TileId;
use sw_agent_ui::{StartAsk, tile_of};
use sw_api::sw_api_types::SessionId;
use sw_api::sw_items::area_note::AreaNoteOwned;
use sw_commands::{Anchor, Placement, Reveal};
use sw_panels::Finder;
use sw_terminal_ask::TerminalAsk;
use ve_app::prelude::Widget;

use super::App;
use crate::own_tabs::{BESIDE_SHARE, Beside, Spot};
use crate::pages::Page;
use crate::window::Window;
use sw_scene_ui::{context, scene};

impl App {
    /// Where `placement` is on the desks, with the project whose desk has the tile it names.
    pub(super) fn spot_of(&self, placement: Placement) -> (Option<SessionId>, Spot) {
        let Placement { session, place, at, share } = placement;
        let (of, at) = match at {
            Some(Anchor::Agent(tile)) => (Some(session), Some(Beside::Agent(tile))),
            Some(Anchor::Tile(number)) => {
                scene::tile(&self.host.main, number).map_or((None, None), |(key, of)| (Some(of), Some(Beside::Tile(key))))
            }
            None => (None, None),
        };
        let share = share.map_or(BESIDE_SHARE, |share| f32::from(share.get()) / 100.0);
        (of, Spot { place, at, share })
    }

    /// Opens `widget` on the desk of session `of` in the window that shows it; `None` is the one in front in the main window.
    pub(super) fn open_in(&mut self, of: Option<SessionId>, widget: (Box<dyn Widget>, Option<Spot>)) {
        self.run_in(of, move |window| window.open_widget(of, widget));
    }

    /// Brings each widget asked for since the last frame to the front of its tile, page and project. No window is raised
    /// over another.
    pub(super) fn reveal_asked(&mut self) {
        let asked = self.session.commands().take_reveals();
        for Reveal { widget, session } in self.opener.to_reveal(asked) {
            let finder = self.opener.finder(&widget);
            let kind = widget.kind.as_str().to_owned();
            self.hunt(Hunt::new(session, Of::Widget { finder, kind }, self.places_from(session)));
        }
        for session in self.session.commands().take_timeline_reveals() {
            self.hunt(Hunt::new(session, Of::Timeline, self.places_from(session)));
        }
    }

    /// The windows to look for a tile of session `session` in: that of the project first, then the main one, then the others.
    pub(super) fn places_from(&self, session: SessionId) -> Vec<Place> {
        let own = self.own_window(session).map(|_| Some(session));
        let others = self.windowed().into_iter().filter(|id| *id != session).map(Some);
        own.into_iter().chain([None]).chain(others).collect()
    }

    /// Looks for the tile of `hunt` window by window, up to the first that has it. One of its own looks in its next frame, and
    /// hands the hunt back when it has none.
    pub(super) fn hunt(&mut self, mut hunt: Hunt) {
        while let Some((by, place)) = hunt.places.pop_front() {
            let Some(id) = place else {
                if hunt.brings(&mut self.main, by) {
                    if hunt.raises() {
                        self.host.main.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
                        self.host.main.request_repaint();
                    }
                    return;
                }
                continue;
            };
            // one closed meanwhile has no tile
            let Some(own) = self.own_window(id) else { continue };
            let (link, handle) = (own.linked(), own.handle());
            let is_sent = own.order(move |window| {
                if hunt.brings(window, by) {
                    if hunt.raises() {
                        handle.raise();
                    }
                } else {
                    link.lock().hunts.push(hunt);
                }
            });
            if !is_sent {
                self.warn("A project's window does not answer: a tile asked for is not brought to the front".to_owned());
            }
            return;
        }
        self.found_none(&hunt);
    }

    /// What happens when no window has the tile of `hunt`.
    fn found_none(&mut self, hunt: &Hunt) {
        match &hunt.of {
            // the layout has it, but its tile did not open or is on its way out
            Of::Widget { kind, .. } => self.warn(format!("No tile shows the {kind} asked for")),
            // closed since its card was drawn
            Of::Noted(note) => self.warn(format!("The {} the comment is on is closed", note.kind.as_str())),
            // its page opens with one
            Of::Timeline => self.run_in(Some(hunt.session), |window| window.show_page(Page::Timeline)),
            // it closed, or ran before this start of the app: a new one in the window clicked, which starts it
            Of::GoOn(asked) => {
                let asked = *asked;
                self.run_in(Some(hunt.session), move |window| window.open_widget(None, (asked.widget(), None)));
                self.host.main.request_repaint();
            }
            Of::Terminal(ask) => {
                let ask = ask.clone();
                self.run_in(Some(hunt.session), move |window| window.open_terminal(&ask));
                self.host.main.request_repaint();
            }
            Of::Agent(_) => {}
        }
    }
}

/// A window to look in: that of the session, or the main one.
pub(super) type Place = Option<SessionId>;

/// What a hunt looks for.
pub(super) enum Of {
    /// The tile of an agent.
    Agent(TileId),
    /// The tile the person clicked in an Agent panel to go on in (AI-38). Its window comes to the front with it.
    GoOn(StartAsk),
    /// The terminal of a port the person asked for (UART-5). Its window comes to the front with it.
    Terminal(TerminalAsk),
    /// The timeline on the project's own desk.
    Timeline,
    /// The tile of a widget of the layout.
    Widget {
        /// Tells it.
        finder: Finder,
        /// Its kind, for the person.
        kind: String,
    },
    /// The tile a comment on an area was drawn on (TL-364).
    Noted(AreaNoteOwned),
}

/// How exactly a tile has to be the one looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    /// It is the one itself.
    Itself,
    /// It shows the same: a saved arrangement puts a tile of its own in the place of the one built.
    Look,
}

/// A look for a tile to bring to the front, on its way from window to window.
pub(crate) struct Hunt {
    /// The project whose desk is looked at first.
    session: SessionId,
    of: Of,
    /// Where to look next.
    places: VecDeque<(By, Place)>,
}

impl Hunt {
    /// A hunt for the tile of `of` through `places`, on the desk of `session` first.
    pub(super) fn new(session: SessionId, of: Of, places: Vec<Place>) -> Self {
        let ways: &[By] = match of {
            Of::Agent(_) | Of::GoOn(_) | Of::Terminal(_) | Of::Noted(_) | Of::Timeline => &[By::Itself],
            Of::Widget { .. } => &[By::Itself, By::Look],
        };
        let places = ways.iter().flat_map(|by| places.iter().map(|place| (*by, *place))).collect();
        Self { session, of, places }
    }

    /// Whether the window that has the tile comes to the front too: the person clicked, no agent asked.
    fn raises(&self) -> bool {
        matches!(self.of, Of::GoOn(_) | Of::Terminal(_))
    }

    /// Brings the tile to the front in `window`; whether that has it.
    fn brings(&self, window: &mut Window, by: By) -> bool {
        if matches!(self.of, Of::Timeline) {
            // the timeline of another project is none to show
            let desk = self.session.to_string();
            let mut open = window.shell.open_widgets();
            if !open.any(|open| open.owner == desk && sw_timeline_ui::is_timeline(open.widget)) {
                return false;
            }
        }
        bring(window, self.session, &|tile| match (&self.of, by) {
            (Of::Agent(agent), _) => tile_of(tile) == Some(*agent),
            (Of::GoOn(asked), _) => asked.is(tile),
            (Of::Terminal(ask), _) => ask.is(tile),
            (Of::Noted(note), _) => context::is_noted_by(note, tile),
            (Of::Timeline, _) => sw_timeline_ui::is_timeline(tile),
            (Of::Widget { finder, .. }, By::Itself) => finder.is_built(tile),
            (Of::Widget { finder, .. }, By::Look) => finder.is_only(tile),
        })
    }
}

/// Brings the tile of `window` that `is_asked` for to the front, one on the desk of `session` before one on another;
/// whether there is one.
fn bring(window: &mut Window, session: SessionId, is_asked: &dyn Fn(&dyn Widget) -> bool) -> bool {
    let front = window.shell.owner().to_owned();
    // the pages asked for, and the search of `reveal_widget`, start at the desk in front
    window.shell.show_owner(&session.to_string());
    let revealed = window.shell.reveal_widget(is_asked);
    // the tabs bring the project's desk to the front once the window is bound to its session
    window.shell.show_owner(&front);
    let Some(revealed) = revealed else {
        return false;
    };
    if let Some(page) = Page::of(&revealed.page) {
        window.show_page(page);
    }
    if revealed.owner != front
        && let Some(id) = scene::session_of(&revealed.owner)
    {
        window.tabs.focus(id);
    }
    true
}
