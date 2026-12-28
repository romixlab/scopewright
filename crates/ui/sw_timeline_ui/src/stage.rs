//! The stage a start page plays on (SCR-13), for the page itself and for the tile that tries one out: which page this PC
//! shows, the menu that chooses it, and the widgets over the script's session.
//!
//! It knows no timeline: who plays a page gives what makes one ([Timelines]).

mod menu;
mod view;

pub(crate) use menu::{menu, take_pick, tell};
pub(crate) use view::{Look, StageView};

use std::sync::Arc;
use sw_across::Across;
use sw_commands::{Commands, StageStop};
use sw_panels::Api;
use sw_settings::StartPlays;
use ve_theme::ActionButton;
use ve_widget::Widget;

/// What the page is headed while the person's own script plays.
pub const OWN_TITLE: &str = "Your start page";

/// What makes a timeline for a stage.
pub(crate) type Timelines = fn() -> Box<dyn Widget>;

/// Which start page this PC shows. The app gives it to all windows ([give_start_page]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StartShows {
    /// The one chosen.
    pub plays: StartPlays,
    /// The person's own text, kept also while another page is chosen.
    pub own: Option<Arc<str>>,
    /// The text of the shipped page when it plays as a script; `None`: the shipped page is the demo loop.
    pub shipped: Option<Arc<str>>,
    /// Why the person's own page does not play although it is chosen, such as starts that failed.
    pub held: Option<String>,
    /// Why no script runs in this app.
    pub no_scripts: Option<&'static str>,
}

/// Tells all windows which start page this PC shows.
pub fn give_start_page(ctx: &egui::Context, shows: StartShows) {
    Across::of(ctx).give(shows);
}

/// The session's commands as a start page calls them.
pub(crate) struct Asking {
    pub(crate) api: Api,
    pub(crate) commands: Commands,
}

/// `stop` of the page `called` so, in words for the person.
pub(crate) fn stopped(called: &str, stop: &StageStop) -> String {
    let message = sw_panels::shown(&stop.message);
    stop.at.map_or_else(
        || format!("{called} stopped: {message}"),
        |at| format!("{called} stopped at line {}: {message}", at.line),
    )
}

/// Play or Pause of `view`, and Play from the start; whether that one was pressed.
pub(crate) fn controls(ui: &mut egui::Ui, view: &mut StageView) -> bool {
    let is_paused = view.is_paused();
    let (label, help) = if is_paused {
        ("Play", "Lets the page go on where it was paused")
    } else {
        ("Pause", "Holds the page where it is. A click or a key anywhere else does so too")
    };
    if ui.add(ActionButton::new(label, help)).clicked() {
        view.pause(!is_paused);
    }
    ui.add(ActionButton::new(
        "Play from the start",
        "Starts the page anew, with nothing of what it made so far",
    ))
    .clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_script_track_ui::TextPlace;

    #[test]
    fn a_page_that_stopped_says_where() {
        let stop = StageStop {
            at: Some(TextPlace { line: 12, column: 1 }),
            message: "no such track".to_owned(),
        };
        assert_eq!(stopped("Your start page", &stop), "Your start page stopped at line 12: no such track");
    }
}
