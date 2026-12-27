//! The start page as a script (SCR-13): the person's own page above the ways to start.
//!
//! The script plays on a session of its own ([crate::stage]). It joins when its process is up: the ways to start are drawn first and
//! wait for nothing. A click, a key or a scroll pauses it, as the demo loop.

use crate::demo::{Session, interrupted};
use crate::demo_leave::has_ended;
use crate::hints;
use crate::stage::{Look, OWN_TITLE, StageView, StartShows, controls, stopped, take_pick, tell};
use crate::start_page::on_stage;
use crate::transport::{self, Ask, State};
use std::sync::Arc;
use sw_across::Across;
use sw_commands::StageStop;
use sw_panels::{Api, Failed};
use sw_script_track_ui::{Pick, design, open_design, pick};
use sw_settings::StartPlays;
use ve_basics::calls::im_promise::Promise;
use ve_theme::{ActionButton, Tokens, Tone, UiExt as _};

/// The share of the page's height the script has; the ways to start have the rest.
const STAGE_SHARE: f32 = 0.62;

/// Why the person's own page stopped, and the text that did. It stays stopped in all windows until the text changes or Play is
/// pressed.
#[derive(Default)]
struct Stopped(Option<(Arc<str>, StageStop)>);

impl Stopped {
    fn of(ctx: &egui::Context, text: &Arc<str>) -> Option<StageStop> {
        Across::of(ctx).show(ctx, |Self(stopped)| {
            let (of, stop) = stopped.as_ref()?;
            (of == text).then(|| stop.clone())
        })
    }

    fn set(ctx: &egui::Context, to: Option<(Arc<str>, StageStop)>) {
        Across::of(ctx).change(|Self(stopped)| *stopped = to);
    }
}

/// What a click on the page or its menu came to.
type Done = Result<Option<sw_script_track_ui::ScriptId>, String>;

/// The person's own start page in the timeline that shows it.
#[derive(Default)]
pub(crate) struct OwnPage {
    /// The text that plays, and the stage it plays on.
    stage: Option<(Arc<str>, StageView)>,
    /// The choice or the design under way.
    does: Option<Promise<Done, Failed>>,
    failed: Option<String>,
}

impl OwnPage {
    /// Ends the page: its script and its session go.
    pub(crate) fn end(&mut self) {
        self.stage = None;
    }

    /// Draws the page over `session` in `ui`; whether it did, so that the panel draws the session only when it did not. A page
    /// that stopped leaves a line, over which the plain page shows. The page takes `ask`, a click on the bottom bar's
    /// transport, while it plays.
    pub(crate) fn frame(&mut self, ui: &mut egui::Ui, session: &Session, ask: &mut Option<Ask>) -> bool {
        let shows: StartShows = Across::of(ui.ctx()).show(ui.ctx(), |shows: &mut StartShows| shows.clone());
        self.act(ui, session, &shows);
        if let Some(why) = &self.failed {
            ve_theme::props::notice(ui, Tone::Crit, why.as_str());
        }
        let is_idle = session.empty && !session.records && !has_ended(ui.ctx());
        let own = shows.own.filter(|_| is_idle && shows.plays == StartPlays::Own);
        let Some((text, asking)) = own.zip(session.asking.as_ref()) else {
            self.stage = None;
            return false;
        };
        if let Some(why) = shows.no_scripts.map(str::to_owned).or(shows.held) {
            self.stage = None;
            line(ui, &format!("Your start page does not play: {why}"), None);
            return false;
        }
        if let Some(stop) = Stopped::of(ui.ctx(), &text) {
            self.stage = None;
            line(ui, &stopped(&stop), Some(Again));
            return false;
        }
        if self.stage.as_ref().is_none_or(|(of, _)| *of != text) {
            self.stage = Some((text.clone(), StageView::play(ui.ctx(), &asking.commands, (&text, on_stage))));
        }
        let Some((_, view)) = &mut self.stage else { return false };
        match play(ui, view, (session, &asking.api), ask) {
            Look::Stopped(stop) => {
                Stopped::set(ui.ctx(), Some((text, stop)));
                self.stage = None;
                ui.ctx().request_repaint();
            }
            Look::Anew => self.stage = Some((text.clone(), StageView::play(ui.ctx(), &asking.commands, (&text, on_stage)))),
            Look::Shown => {}
        }
        true
    }

    /// Whether the person's page plays here, paused included.
    pub(crate) fn plays(&self) -> bool {
        self.stage.is_some()
    }

    /// Where the page's transport stands, for the bottom bar; `None` while none plays.
    pub(crate) fn transport(&self) -> Option<State> {
        self.stage.as_ref().map(|(_, view)| State::of_page(view.is_paused()))
    }

    /// Does what the person picked in the menu or on the line of a page that stopped.
    fn act(&mut self, ui: &egui::Ui, session: &Session, shows: &StartShows) {
        if let Some(done) = self.does.as_mut().and_then(Promise::take) {
            self.does = None;
            self.failed = match done {
                Ok(Ok(script)) => {
                    if let Some(script) = script {
                        open_design(ui.ctx(), session.id, script);
                    }
                    None
                }
                Ok(Err(why)) => Some(format!("The start page stays as it is: {why}")),
                Err(failed) => Some(format!("The start page stays as it is: {failed}")),
            };
        }
        if self.does.is_some() {
            return;
        }
        let Some((picked, asking)) = take_pick(ui.ctx()).zip(session.asking.as_ref()) else {
            return;
        };
        if picked == Pick::Again {
            Stopped::set(ui.ctx(), None);
            return;
        }
        let own = shows.own.clone();
        self.does = Some(sw_panels::spawn(&asking.api, "start.pick", move |api| {
            sw_panels::answered(async move {
                match picked {
                    Pick::Design => design(&api, own.as_deref()).await.map(Some),
                    picked => pick(&api, picked).await.map(|()| None),
                }
            })
        }));
    }
}

/// That a page that stopped may be played again.
struct Again;

/// Says on one line why the person's page does not play, with what can be done about it.
fn line(ui: &mut egui::Ui, says: &str, again: Option<Again>) {
    ui.horizontal_wrapped(|ui| {
        ui.badge(says, Tone::Warn, "The plain start page shows instead. The text of your page is kept.");
        let edit = ActionButton::new("Edit", "Opens your start page as a script, with the tile that plays it beside it");
        if ui.add(edit).clicked() {
            tell(ui.ctx(), Pick::Design);
        }
        let shipped = ActionButton::new("Use the shipped one", "Plays the demo that comes with the app from now on. Your text is kept");
        if ui.add(shipped).clicked() {
            tell(ui.ctx(), Pick::Shipped);
        }
        if again.is_some() {
            let play = ActionButton::new("Play again", "Plays your start page anew. It does not start again by itself after it stopped");
            if ui.add(play).clicked() {
                tell(ui.ctx(), Pick::Again);
            }
        }
    });
}

/// Draws the page that plays on `view`, and under it the ways to start.
fn play(ui: &mut egui::Ui, view: &mut StageView, (session, api): (&Session, &Api), ask: &mut Option<Ask>) -> Look {
    let was_paused = view.is_paused();
    let mut is_anew = match ask.take() {
        Some(Ask::Pause) => {
            view.pause(true);
            false
        }
        Some(Ask::Stretch) => {
            view.pause(!was_paused);
            false
        }
        Some(Ask::Through) => {
            view.pause(false);
            false
        }
        Some(Ask::Stop | Ask::Rewind) => true,
        _ => false,
    };
    let head = ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(OWN_TITLE).strong());
        is_anew |= controls(ui, view);
    });
    let all = ui.available_rect_before_wrap();
    let (stage, card) = all.split_top_bottom_at_fraction(STAGE_SHARE);
    let look = view.show(ui, stage, (api.runtime(), &session.home));
    ui.advance_cursor_after_rect(all);
    let gap = Tokens::of_ui(ui).space.l;
    hints::empty(ui, card.with_min_y(card.top() + gap), hints::EMPTY_TITLE);
    let exempt: Vec<_> = core::iter::once(head.response.rect).chain(transport::slot(ui.ctx())).collect();
    if !view.is_paused() && interrupted(ui.ctx(), &exempt, was_paused) {
        view.pause(true);
    }
    if is_anew { Look::Anew } else { look }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_script_track_ui::TextPlace;

    #[test]
    fn a_page_that_stopped_stays_stopped_until_its_text_changes() {
        let ctx = egui::Context::default();
        let (text, other): (Arc<str>, Arc<str>) = ("a".into(), "b".into());
        let stop = StageStop {
            at: Some(TextPlace { line: 12, column: 1 }),
            message: "no such track".to_owned(),
        };
        Stopped::set(&ctx, Some((text.clone(), stop.clone())));
        assert_eq!(Stopped::of(&ctx, &text), Some(stop));
        assert_eq!(Stopped::of(&ctx, &other), None, "another text is started");
        Stopped::set(&ctx, None);
        assert_eq!(Stopped::of(&ctx, &text), None, "Play starts it");
    }
}
