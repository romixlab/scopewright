//! The menu of the start page: which page this PC shows, and the way to one's own.

use super::StartShows;
use egui::{Align, Layout, Ui, UiBuilder};
use sw_across::Across;
use sw_script_track_ui::Pick;
use sw_settings::StartPlays;
use ve_theme::{ActionButton, Tip, Tokens};

/// The menu's button.
const MENU: &str = "Start page";
/// The narrowest card with room for the menu beside its title. The Settings window has the choice too.
const WIDTH_MIN: f32 = 480.0;

/// Where a click waits for the timeline that shows the page, in egui's memory of its window.
fn pick_id() -> egui::Id {
    egui::Id::unique("sw_timeline_ui::start_pick")
}

/// Leaves `pick` for the timeline that shows the page.
pub(crate) fn tell(ctx: &egui::Context, pick: Pick) {
    ctx.data_mut(|data| data.insert_temp(pick_id(), Some(pick)));
    ctx.request_repaint();
}

/// What the person picked since the last call.
pub(crate) fn take_pick(ctx: &egui::Context) -> Option<Pick> {
    ctx.data_mut(|data| data.remove_temp::<Option<Pick>>(pick_id())).flatten()
}

/// Draws the menu's button in the bottom right corner of the start card's `area`, clear of the lanes above it.
pub(crate) fn menu(ui: &mut Ui, area: egui::Rect) {
    let gap = Tokens::of_ui(ui).space.s;
    let corner = area.shrink(gap);
    if area.width() < WIDTH_MIN || corner.height() < ui.spacing().interact_size.y {
        return;
    }
    let shows: StartShows = Across::of(ui.ctx()).show(ui.ctx(), |shows: &mut StartShows| shows.clone());
    // an id of its own: one that counts the widgets before it changes as the page's lanes come, and a click or the open
    // menu would be lost
    let place = UiBuilder::new().scope_id(ui.scope_id().with(MENU)).max_rect(corner);
    let mut ui = ui.new_child(place.layout(Layout::right_to_left(Align::BOTTOM)));
    let button = ui.menu_button(MENU, |ui| {
        for (pick, label, help) in ENTRIES {
            let why = why_not(pick, &shows);
            if ui.add(ActionButton::new(label, help).disabled_because(why)).clicked() {
                tell(ui.ctx(), pick);
                ui.close();
            }
        }
    });
    Tip::new(MENU)
        .text("Which start page this PC shows, and the way to one of your own")
        .show(button.response);
}

/// The entries: what each picks, its label and what it does.
const ENTRIES: [(Pick, &str, &str); 4] = [
    (
        Pick::Design,
        "Design my start page",
        "Opens your start page as a script of this project, a copy of the shipped one when you have none, with the tile that plays it",
    ),
    (Pick::Own, "My start page", "Plays your own script on the start page from now on"),
    (
        Pick::Shipped,
        "Shipped start page",
        "Plays the demo that comes with the app from now on. Your own text is kept",
    ),
    (
        Pick::Plain,
        "Plain start page",
        "Plays nothing from now on: the ways to start alone. Your own text is kept",
    ),
];

/// Why `pick` cannot be picked now; `None` when it can.
fn why_not(pick: Pick, shows: &StartShows) -> Option<&'static str> {
    const NOW: &str = "this one is chosen now";
    let chosen = |plays| (shows.plays == plays).then_some(NOW);
    match pick {
        Pick::Design => shows.no_scripts,
        Pick::Own => shows
            .no_scripts
            .or_else(|| shows.own.is_none().then_some("you have none yet: design one first"))
            .or_else(|| chosen(StartPlays::Own)),
        Pick::Shipped => chosen(StartPlays::Shipped),
        Pick::Plain => chosen(StartPlays::Plain),
        Pick::Again => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;

    #[test]
    fn the_page_chosen_and_an_own_page_nobody_wrote_are_off() {
        let mut shows = StartShows::default();
        assert!(why_not(Pick::Shipped, &shows).is_some());
        assert_eq!(why_not(Pick::Own, &shows), Some("you have none yet: design one first"));
        assert_eq!(why_not(Pick::Design, &shows), None);
        shows.own = Some("a".into());
        assert_eq!(why_not(Pick::Own, &shows), None);
        shows.no_scripts = Some("no language");
        assert_eq!(why_not(Pick::Own, &shows), Some("no language"));
        assert_eq!(why_not(Pick::Plain, &shows), None, "the plain page needs no script");
    }

    /// The lanes of a page come while its menu is open.
    #[test]
    fn the_menu_stays_open_while_widgets_come_before_it() {
        let draw = |ui: &mut Ui, lanes: &mut usize| {
            for lane in 0..*lanes {
                ui.label(format!("lane {lane}"));
            }
            menu(ui, egui::Rect::from_min_size(egui::pos2(0.0, 100.0), egui::vec2(600.0, 300.0)));
        };
        let mut h = Harness::builder().with_size(egui::vec2(600.0, 400.0)).build_ui_state(draw, 0);
        h.get_by_label(MENU).click();
        h.run_steps(3);
        h.get_by_label("Plain start page");
        *h.state_mut() = 3;
        h.run_steps(3);
        h.get_by_label("lane 2");
        h.get_by_label("Plain start page");
    }

    #[test]
    fn a_pick_is_taken_once() {
        let ctx = egui::Context::default();
        tell(&ctx, Pick::Plain);
        assert_eq!(take_pick(&ctx), Some(Pick::Plain));
        assert_eq!(take_pick(&ctx), None);
    }
}
