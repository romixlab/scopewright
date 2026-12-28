//! The start page as a script (SCR-13): the person's own page above the ways to start, or the shipped one, which then plays in
//! place of the demo loop.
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
use sw_commands::{Commands, StageStop};
use sw_panels::{Api, Failed};
use sw_script_track_ui::{Pick, design, open_design, pick};
use sw_settings::StartPlays;
use ve_basics::calls::im_promise::Promise;
use ve_theme::{ActionButton, Tokens, Tone, UiExt as _};

/// The share of the page's height the script has; the ways to start have the rest.
const STAGE_SHARE: f32 = 0.62;

/// Why a page stopped, and the text that did. It stays stopped in all windows until the text changes or Play is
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

/// Whose script the start page is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Whose {
    /// The person's own.
    Own,
    /// The one that comes with the app: it plays as the demo loop does (PLAT-56).
    Shipped,
}

impl Whose {
    /// What the page is headed.
    const fn title(self) -> &'static str {
        match self {
            Self::Own => OWN_TITLE,
            Self::Shipped => sw_demo::NAME,
        }
    }

    /// What the start card under it is headed.
    const fn card(self) -> &'static str {
        match self {
            Self::Own => hints::EMPTY_TITLE,
            Self::Shipped => hints::DEMO_TITLE,
        }
    }

    /// What it is called where a sentence begins.
    const fn called(self) -> &'static str {
        match self {
            Self::Own => "Your start page",
            Self::Shipped => "The demo",
        }
    }

    /// Why the bottom bar moves no playhead over it.
    const fn moves(self) -> &'static str {
        match self {
            Self::Own => "your start page moves its view itself",
            Self::Shipped => "the demo moves its view itself",
        }
    }
}

/// A script that plays on the start page.
struct Playing {
    whose: Whose,
    text: Arc<str>,
    view: StageView,
}

impl Playing {
    fn start(ctx: &egui::Context, commands: &Commands, (whose, text): (Whose, &Arc<str>)) -> Self {
        Self {
            whose,
            text: text.clone(),
            view: StageView::play(ctx, commands, (text, on_stage)),
        }
    }
}

/// What a script made of the start page in a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    /// It drew the page.
    Drew,
    /// It does not play: the plain page shows, under a line that says why.
    Plain,
    /// No script is the start page.
    None,
}

/// The start page as a script, in the timeline that shows it.
#[derive(Default)]
pub(crate) struct ScriptPage {
    playing: Option<Playing>,
    /// The choice or the design under way.
    does: Option<Promise<Done, Failed>>,
    failed: Option<String>,
}

impl ScriptPage {
    /// Ends the page: its script and its session go.
    pub(crate) fn end(&mut self) {
        self.playing = None;
    }

    /// Draws the page over `session` in `ui`. The page takes `ask`, a click on the bottom bar's transport, while it plays.
    pub(crate) fn frame(&mut self, ui: &mut egui::Ui, session: &Session, ask: &mut Option<Ask>) -> Part {
        let shows: StartShows = Across::of(ui.ctx()).show(ui.ctx(), |shows: &mut StartShows| shows.clone());
        self.act(ui, session, &shows);
        if let Some(why) = &self.failed {
            ve_theme::props::notice(ui, Tone::Crit, why.as_str());
        }
        let is_idle = session.empty && !session.records && !has_ended(ui.ctx());
        let page = page_of(&shows).filter(|_| is_idle);
        let Some(((whose, text), asking)) = page.zip(session.asking.as_ref()) else {
            self.playing = None;
            return Part::None;
        };
        if let Some((says, again)) = why_not(ui.ctx(), &shows, (whose, &text)) {
            self.playing = None;
            line(ui, whose, (&says, again));
            return Part::Plain;
        }
        let is_there = self.playing.as_ref().is_some_and(|playing| playing.whose == whose && playing.text == text);
        if !is_there {
            self.playing = Some(Playing::start(ui.ctx(), &asking.commands, (whose, &text)));
        }
        let Some(playing) = &mut self.playing else {
            return Part::Plain;
        };
        match play(ui, playing, (session, &asking.api), ask) {
            Look::Stopped(stop) => {
                Stopped::set(ui.ctx(), Some((text, stop)));
                self.playing = None;
                ui.ctx().request_repaint();
            }
            Look::Anew { is_held } => {
                let mut playing = Playing::start(ui.ctx(), &asking.commands, (whose, &text));
                playing.view.pause(is_held);
                self.playing = Some(playing);
                ui.ctx().request_repaint();
            }
            Look::Shown => {}
        }
        Part::Drew
    }

    /// Where the page's transport stands, for the bottom bar; `None` while none plays.
    pub(crate) fn transport(&self) -> Option<State> {
        let playing = self.playing.as_ref()?;
        Some(State::of_page(playing.view.is_paused(), playing.whose.moves()))
    }

    /// Whether the script that comes with the app plays, paused included.
    pub(crate) fn plays_shipped(&self) -> bool {
        self.playing.as_ref().is_some_and(|playing| playing.whose == Whose::Shipped)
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

/// The script that is the start page as `shows` says, and whose it is; `None` when none is.
fn page_of(shows: &StartShows) -> Option<(Whose, Arc<str>)> {
    let (whose, text) = match shows.plays {
        StartPlays::Own => (Whose::Own, &shows.own),
        StartPlays::Shipped => (Whose::Shipped, &shows.shipped),
        StartPlays::Plain => return None,
    };
    text.clone().map(|text| (whose, text))
}

/// Why the page `text` does not play, in a line, and whether it may be played again; `None` when it plays.
fn why_not(ctx: &egui::Context, shows: &StartShows, (whose, text): (Whose, &Arc<str>)) -> Option<(String, Option<Again>)> {
    // starts that failed are counted for the person's own page alone
    let held = shows.held.clone().filter(|_| whose == Whose::Own);
    if let Some(why) = shows.no_scripts.map(str::to_owned).or(held) {
        return Some((format!("{} does not play: {why}", whose.called()), None));
    }
    let stop = Stopped::of(ctx, text)?;
    Some((stopped(whose.called(), &stop), Some(Again)))
}

/// That a page that stopped may be played again.
struct Again;

/// Says on one line why the page of `whose` script does not play, with what can be done about it.
fn line(ui: &mut egui::Ui, whose: Whose, (says, again): (&str, Option<Again>)) {
    ui.horizontal_wrapped(|ui| {
        let help = match whose {
            Whose::Own => "The plain start page shows instead. The text of your page is kept.",
            Whose::Shipped => "The plain start page shows instead.",
        };
        ui.badge(says, Tone::Warn, help);
        if whose == Whose::Own {
            let edit = ActionButton::new("Edit page", "Opens your start page as a script, with the tile that plays it beside it");
            if ui.add(edit).clicked() {
                tell(ui.ctx(), Pick::Design);
            }
            let shipped = ActionButton::new("Use the shipped one", "Plays the demo that comes with the app from now on. Your text is kept");
            if ui.add(shipped).clicked() {
                tell(ui.ctx(), Pick::Shipped);
            }
        }
        if again.is_some() {
            let play = ActionButton::new("Play again", "Plays the page anew. It does not start again by itself after it stopped");
            if ui.add(play).clicked() {
                tell(ui.ctx(), Pick::Again);
            }
        }
    });
}

/// Does what `ask`, a click on the bottom bar's transport, says of the page of `whose` script on `view`. When the page is to
/// start from its beginning: whether it is held there.
fn answer(ask: Ask, whose: Whose, view: &mut StageView) -> Option<bool> {
    let was_paused = view.is_paused();
    match ask {
        Ask::Pause => view.pause(true),
        Ask::Stretch => view.pause(!was_paused),
        Ask::Through => view.pause(false),
        // as the loop: Stop holds the demo at its start until Play
        Ask::Stop => return Some(whose == Whose::Shipped),
        Ask::Rewind => return Some(whose == Whose::Shipped && was_paused),
        _ => {}
    }
    None
}

/// Whether Space was pressed and nothing else has the keyboard; the key is taken then.
fn takes_space(ctx: &egui::Context) -> bool {
    !ctx.egui_wants_keyboard_input() && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Space))
}

/// Draws the page that is `playing`, and under it the ways to start.
fn play(ui: &mut egui::Ui, playing: &mut Playing, (session, api): (&Session, &Api), ask: &mut Option<Ask>) -> Look {
    let Playing { whose, view, .. } = playing;
    // a minimized window holds the page without a pause of the person's
    view.rest(ui.ctx().input(|input| input.viewport().minimized == Some(true)));
    let was_paused = view.is_paused();
    // as over the loop, whose timeline takes the key; here the timeline of the stage would
    if *whose == Whose::Shipped && takes_space(ui.ctx()) {
        view.pause(!was_paused);
    }
    let mut anew = ask.take().and_then(|ask| answer(ask, *whose, view));
    let head = ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(whose.title()).strong());
        if controls(ui, view) {
            anew = Some(false);
        }
    });
    let all = ui.available_rect_before_wrap();
    let (stage, card) = all.split_top_bottom_at_fraction(STAGE_SHARE);
    let look = view.show(ui, stage, (api.runtime(), &session.home));
    ui.advance_cursor_after_rect(all);
    let gap = Tokens::of_ui(ui).space.l;
    hints::empty(ui, card.with_min_y(card.top() + gap), whose.card());
    let exempt: Vec<_> = core::iter::once(head.response.rect).chain(transport::slot(ui.ctx())).collect();
    if !view.is_paused() && interrupted(ui.ctx(), &exempt, was_paused) {
        view.pause(true);
    }
    anew.map_or(look, |is_held| Look::Anew { is_held })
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
    #[test]
    fn the_shipped_script_plays_only_where_the_app_gave_it() {
        let mut shows = StartShows { own: Some("mine".into()), ..StartShows::default() };
        assert_eq!(page_of(&shows), None, "the loop plays");
        shows.shipped = Some("shipped".into());
        assert_eq!(page_of(&shows), Some((Whose::Shipped, "shipped".into())));
        shows.plays = StartPlays::Own;
        assert_eq!(page_of(&shows), Some((Whose::Own, "mine".into())));
        shows.plays = StartPlays::Plain;
        assert_eq!(page_of(&shows), None);
    }

    #[test]
    fn starts_that_failed_hold_the_own_page_alone() {
        let ctx = egui::Context::default();
        let shows = StartShows {
            held: Some("two starts failed".to_owned()),
            ..StartShows::default()
        };
        let text: Arc<str> = "a".into();
        assert!(why_not(&ctx, &shows, (Whose::Own, &text)).is_some_and(|(says, _)| says.contains("two starts failed")));
        assert!(why_not(&ctx, &shows, (Whose::Shipped, &text)).is_none());
    }
}
