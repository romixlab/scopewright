//! The menus of markers (TL-377): the entry that places one, in the selection's menu and a lane's, and a marker's own
//! menu on its chip, on the ruler and in the overview.

use super::aim::{self, Aim, Pointed, Session};
use super::calls::Call;
use super::edit::KINDS;
use super::{Mark, Shared, key, lock, look};
use egui::{Response, ScrollArea, Ui};
use eventfull_timeline::widget::{LaneAction, LaneActions};
use eventfull_view::Selection;
use sw_actors::Connection;
use sw_api_types::EntryRef;
use sw_commands::Commands;

/// The id of the entry that places a marker.
pub(super) const PLACE: &str = "marker.place";
/// What the entry that places a marker says, before its key.
pub const MARKER_ENTRY: &str = "Marker";
/// The entry that gives a marker another name.
pub const MARKER_RENAME: &str = "Rename";
/// The entry that takes a marker away.
pub const MARKER_REMOVE: &str = "Remove";
/// Why the session takes no marker.
const NO_PERSON: &str = "The session knows no person at this window, who would sign the marker";
/// The highest the menu of several markers grows, in points; past it the menu scrolls.
const MENU_PX: f32 = 320.0;

/// What the entry of a lane's menu says, renewed each frame: the timeline asks for it on its own.
#[derive(Debug, Clone, Default)]
pub(super) struct Offered {
    label: String,
    hover: String,
    off: Option<String>,
}

/// What the person chose in a marker's menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Asked {
    Rename(EntryRef),
    Change(Change),
}

/// A change that needs no editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Change {
    Kind(EntryRef, sw_api_types::MarkerKind),
    Remove(EntryRef),
}

impl From<Change> for Call {
    fn from(change: Change) -> Self {
        match change {
            Change::Kind(marker, kind) => Self::Kind { marker, kind },
            Change::Remove(marker) => Self::Remove(marker),
        }
    }
}

impl Offered {
    /// The entry for a marker at `aim`, or off with the reason.
    fn of(ctx: &egui::Context, commands: &Commands, aim: Result<Aim, &'static str>) -> Self {
        let label = format!("{MARKER_ENTRY} ({})", key::key(ctx));
        let is_signed = commands.actors().me(Connection::LOCAL).is_ok();
        let aim = if is_signed { aim } else { Err(NO_PERSON) };
        match aim {
            Ok(aim) => Self {
                label,
                hover: format!("Puts a marker {}: pick its kind and type its name under the ruler", aim.what),
                off: None,
            },
            Err(why) => Self { label, hover: String::new(), off: Some(why.to_owned()) },
        }
    }

    fn entry(self) -> LaneAction {
        LaneAction {
            id: PLACE.to_owned(),
            label: self.label,
            hover: self.hover,
            off: self.off,
            ..LaneAction::default()
        }
    }
}

/// The entry of the selection's menu, called while that is open.
pub(crate) fn on_selection(ctx: &egui::Context, commands: &Commands) -> impl Fn(&Selection) -> LaneAction + Send + 'static {
    let (ctx, commands) = (ctx.clone(), commands.clone());
    move |selection| {
        let captures = commands.captures();
        let session = Session { commands: &commands, captures: &captures };
        let aim = aim::on_selection(session, selection).unwrap_or(Err("Nothing is selected"));
        Offered::of(&ctx, &commands, aim).entry()
    }
}

/// The entries `rest` of a lane's menu and the one that places a marker, which says what `left` holds of it.
pub(super) fn on_lanes(left: Shared, rest: Option<LaneActions>) -> LaneActions {
    Box::new(move |lane| {
        let mut entries = rest.as_ref().map(|rest| rest(lane)).unwrap_or_default();
        // of no frame yet
        let offered = Some(lock(&left).offered.clone()).filter(|offered| !offered.label.is_empty());
        entries.extend(offered.map(Offered::entry));
        entries
    })
}

/// What the entry of a lane's menu says while the menu is open that was opened on what was `clicked`.
pub(super) fn offer_on_lane(
    ctx: &egui::Context,
    session: Session<'_>,
    view: &eventfull_view::ViewState,
    clicked: Option<Pointed>,
) -> Offered {
    Offered::of(ctx, session.commands, aim::by_lane(session, view, clicked))
}

/// The menu of the shape or chip `response` that stands for `marks`: a right click opens it.
pub(super) fn of_marks(response: &Response, marks: &[&Mark], left: &Shared) {
    response.context_menu(|ui| {
        let asked = match marks {
            [mark] => of_one(ui, mark),
            _ => {
                let several = ScrollArea::vertical().max_height(MENU_PX).show(ui, |ui| {
                    let mut asked = None;
                    for mark in marks {
                        let one = ui.menu_button(mark.label(), |ui| of_one(ui, mark));
                        one.response.on_hover_text("Rename it, change its kind or remove it");
                        asked = asked.or(one.inner.flatten());
                    }
                    asked
                });
                several.inner
            }
        };
        if let Some(asked) = asked {
            lock(left).asked = Some(asked);
            ui.close();
            ui.ctx().request_repaint();
        }
    });
}

/// The entries of `mark`; the one chosen.
fn of_one(ui: &mut Ui, mark: &Mark) -> Option<Asked> {
    let mut asked = None;
    if ui.button(MARKER_RENAME).on_hover_text("Type another name in place, under the ruler").clicked() {
        asked = Some(Asked::Rename(mark.id));
    }
    ui.separator();
    for kind in KINDS {
        let (is_on, word) = (mark.kind == kind, look::word(kind));
        let does = if is_on {
            format!("It is a {word}")
        } else {
            format!("Makes it a {word}; Undo takes that back")
        };
        if ui.radio(is_on, word).on_hover_text(does).clicked() && !is_on {
            asked = Some(Asked::Change(Change::Kind(mark.id, kind)));
        }
    }
    ui.separator();
    if ui.button(MARKER_REMOVE).on_hover_text("Takes it out of the project; Undo brings it back").clicked() {
        asked = Some(Asked::Change(Change::Remove(mark.id)));
    }
    asked
}
