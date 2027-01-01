//! Who looks at the project from another PC (SHR-3): their names over the lanes, where their pointers and selections are,
//! and following one of them.
//!
//! Each timeline tells where its own person looks, for the other ends of the links of its session. What comes from there is
//! drawn and nothing more: it moves this view only while the person follows its sender, by a click of their own. All of it
//! lives in this window; neither the shared view of the session nor a picture for an agent has it.

mod cursors;

use crate::drawn::Drawn;
use egui::{Frame, Key, Margin, Modifiers, Rect, Sense, Ui, Vec2};
use eventfull_time::FloatSecs;
use eventfull_timeline::active;
use eventfull_view::{ViewState, Window};
use sw_across::Across;
use sw_api_types::SessionId;
use sw_capture::{Tick, TickSpan, Ticks};
use sw_commands::{Commands, LOOK_LANES_MAX, Look, Onlooker, OnlookerId, Picked, Pointed};
use sw_settings::ShareSettings;
use ve_theme::props::Switch;
use ve_theme::{ActionButton, Tokens};

/// The words before the names.
const LOOKING: &str = "Looking too:";
/// The switch that hides every cursor.
pub const SHOW_CURSORS: &str = "Show their cursors";
/// The switch that stops sending the own one.
pub const SEND_CURSOR: &str = "Send mine";
/// The side of the dot in a person's colour.
const DOT_PX: f32 = 8.0;

/// Whether the cursors of others show, and whether the own one is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorChoice {
    /// The cursors and selections of the others show.
    pub show: bool,
    /// The own pointer, selection and time go to them.
    pub send: bool,
}

impl Default for CursorChoice {
    fn default() -> Self {
        Self::from(&ShareSettings::default())
    }
}

impl From<&ShareSettings> for CursorChoice {
    fn from(settings: &ShareSettings) -> Self {
        Self { show: settings.show_cursors, send: settings.send_cursor }
    }
}

/// What the person switched on a timeline, until the app keeps it.
#[derive(Default)]
struct Switched(Option<CursorChoice>);

/// Shows and sends cursors as `choice` says, in every timeline. The window calls it each frame.
pub fn give_cursor_choice(ctx: &egui::Context, choice: CursorChoice) {
    Across::of(ctx).give(choice);
}

/// What the person switched on a timeline since the last call, for the app to keep.
pub fn take_cursor_choice(ctx: &egui::Context) -> Option<CursorChoice> {
    Across::of(ctx).with(|Switched(switched)| switched.take())
}

/// Whom a timeline follows.
#[derive(Debug, Clone, Copy)]
struct Followed {
    who: OnlookerId,
    /// The time of theirs it shows, as it came.
    shown: Option<TickSpan>,
    /// What the view showed after that, and in which lanes: another time in the same lanes is the person's own move.
    stood: Option<(TickSpan, Rect)>,
}

/// What a timeline told last.
#[derive(Debug, Clone, PartialEq)]
struct Told {
    session: SessionId,
    /// The count of the changes of the links as of then: a new link learns the look again.
    links: u64,
    look: Look,
}

/// What a timeline knows of the people at the other ends.
#[derive(Default)]
pub(crate) struct People {
    there: Vec<Onlooker>,
    told: Option<Told>,
    followed: Option<Followed>,
    /// How high the names were, to keep the lanes in place where a picture leaves them out.
    strip_px: f32,
}

/// `look` by another clock, whose zero is `by` later; a time past the clock's range is left out.
fn moved(look: &Look, by: Ticks) -> Look {
    let span = |span: TickSpan| TickSpan::new(span.start().checked_sub(by)?, span.end().checked_sub(by)?);
    Look {
        pointer: look.pointer.and_then(|pointed| Some(Pointed { at: pointed.at.checked_sub(by)?, ..pointed })),
        picked: look
            .picked
            .as_ref()
            .and_then(|picked| Some(Picked { span: span(picked.span)?, lanes: picked.lanes.clone() })),
        shown: look.shown.and_then(span),
    }
}

impl Drawn {
    /// Before the lanes draw in `ui`: says whose lead the timeline follows, takes what the people at the other ends tell, shows
    /// who they are, and moves the view with the one the person follows.
    pub(crate) fn meet(&mut self, ui: &mut Ui, commands: &Commands) {
        self.lead.strip(ui, commands);
        let Tick(zero) = self.captures.session().wall_zero();
        let mut there = commands.onlookers(commands.focused());
        for onlooker in &mut there {
            onlooker.look = moved(&onlooker.look, Ticks(zero));
        }
        self.people.there = there;
        self.follow_person(ui);
        self.people.strip(ui);
    }

    /// Goes where the one followed looks. It ends once the person moved the view or pressed Esc, and once the other is gone.
    fn follow_person(&mut self, ui: &Ui) {
        let Some(mut followed) = self.people.followed.take() else { return };
        let stands = self.view.visible().ok().map(|shown| (shown, self.lanes_area));
        // lanes of another size show another time without a hand on them
        let is_moved = followed.stood.zip(stands).is_some_and(|(stood, now)| stood.1 == now.1 && stood.0 != now.0);
        if is_moved || ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            return;
        }
        let Some(other) = self.people.there.iter().find(|other| other.id == followed.who) else {
            return;
        };
        if let Some(shown) = other.look.shown.filter(|shown| followed.shown != Some(*shown)) {
            if go_to(&mut self.view, shown).is_none() {
                return;
            }
            followed.shown = Some(shown);
        }
        followed.stood = self.view.visible().ok().map(|shown| (shown, self.lanes_area));
        self.people.followed = Some(followed);
    }

    /// After the lanes drew in `ui`: draws the cursors of the others, and tells where the person at this window looks.
    pub(crate) fn mingle(&mut self, ui: &Ui, commands: &Commands) {
        if choice(ui).show
            && !sw_panels::pictured::is_pictured(ui.ctx())
            && let Some(wait) = cursors::draw(ui, self, &self.people.there)
        {
            ui.ctx().request_repaint_after(wait);
        }
        let Tick(zero) = self.captures.session().wall_zero();
        let Some(look) = self.own_look(ui) else {
            // the pointer went to another timeline, which tells the rest from now on
            if let Some(told) = self.people.told.take().filter(|told| told.look.pointer.is_some()) {
                commands.tell_look(told.session, &Look { pointer: None, ..told.look });
            }
            return;
        };
        let now = Told {
            session: commands.focused(),
            links: commands.shares_revision(),
            look: moved(&look, Ticks(zero.saturating_neg())),
        };
        if self.people.told.as_ref() == Some(&now) {
            return;
        }
        // who looks at the project left behind sees this person nowhere in it
        if let Some(left) = self.people.told.take().filter(|told| told.session != now.session) {
            commands.tell_look(left.session, &Look::default());
        }
        commands.tell_look(now.session, &now.look);
        self.people.told = Some(now);
    }

    /// Where the person at this window looks; `None` where another timeline says that.
    fn own_look(&self, ui: &Ui) -> Option<Look> {
        if !choice(ui).send {
            return Some(Look::default());
        }
        let is_over =
            |at: &egui::Pos2| self.lanes_area.contains(*at) && ui.ctx().layer_id_at(*at).is_none_or(|layer| layer == ui.layer_id());
        let pointer = ui.ctx().pointer_hover_pos().filter(is_over);
        if pointer.is_none() && active::active(ui.ctx()).is_some_and(|id| id != self.timeline.id()) {
            return None;
        }
        let pointer = pointer.and_then(|at| {
            let lane = cursors::tracks(&self.timeline).find(|(_, rect)| rect.contains(at)).map(|(track, _)| track);
            let time = crate::hints::time_at(ui.ctx(), at)?;
            Some(Pointed { at: Tick(time.raw()), lane })
        });
        let selection = self.view.selection();
        let picked = selection.range().map(|span| Picked {
            span,
            lanes: selection.tracks().unwrap_or_default().iter().take(LOOK_LANES_MAX).copied().collect(),
        });
        // two who follow each other would send each other on and on
        let shown = self.view.visible().ok().filter(|_| self.people.followed.is_none());
        Some(Look { pointer, picked, shown })
    }
}

/// Shows exactly `span` in `view`, which lets go of live data; `None` where it cannot.
fn go_to(view: &mut ViewState, span: TickSpan) -> Option<()> {
    view.pan(FloatSecs::of(0.0)).ok()?;
    let window = Window::of_ticks(view.clock(), span).ok()?;
    view.set_window(window).ok()
}

/// What the person chose, as last given.
fn choice(ui: &Ui) -> CursorChoice {
    Across::of(ui.ctx()).show(ui.ctx(), |choice: &mut CursorChoice| *choice)
}

impl People {
    /// The names of those who look, each a button that follows or stops, and the two switches. Nothing while nobody looks.
    fn strip(&mut self, ui: &mut Ui) {
        if self.there.is_empty() {
            self.strip_px = 0.0;
            return;
        }
        if sw_panels::pictured::is_pictured(ui.ctx()) {
            ui.allocate_space(Vec2::new(ui.available_width(), self.strip_px));
            return;
        }
        let t = Tokens::of_ui(ui);
        let margin = Margin::symmetric(t.space.m as i8, t.space.xs as i8);
        let strip = Frame::new().fill(t.colors.surface_raised).inner_margin(margin).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(LOOKING)
                    .on_hover_text("They look at this project over a link. What they call themselves is not proven");
                for other in &self.there {
                    if name_ui(ui, other, self.followed.is_some_and(|followed| followed.who == other.id)) {
                        let is_followed = self.followed.take().is_some_and(|followed| followed.who == other.id);
                        self.followed = (!is_followed).then_some(Followed { who: other.id, shown: None, stood: None });
                        ui.ctx().request_repaint();
                    }
                }
                switches_ui(ui);
            });
        });
        self.strip_px = strip.response.rect.height();
    }
}

/// The name of `other` with its colour; whether it was clicked.
fn name_ui(ui: &mut Ui, other: &Onlooker, is_followed: bool) -> bool {
    let name = sw_panels::shown_name(&other.name);
    let (dot, _) = ui.allocate_exact_size(Vec2::splat(DOT_PX), Sense::hover());
    ui.painter()
        .circle_filled(dot.center(), DOT_PX / 2.0, cursors::colour(&Tokens::of_ui(ui), other.id));
    if is_followed {
        let help = format!("Your view moves with the view of {name}. Your own scroll or zoom, Esc or a click here ends it");
        return ui.add(ActionButton::new(format!("Stop following {name}"), help).primary()).clicked();
    }
    let help = format!("Moves your view with the view of {name}, until you scroll, zoom or press Esc");
    let silent = other
        .look
        .shown
        .is_none()
        .then(|| format!("{name} tells no view to follow: their cursor is not sent, they follow somebody, or no timeline shows there"));
    ui.add(ActionButton::new(name, help).disabled_because(silent)).clicked()
}

/// The switches: what the person changes counts at once, and the app keeps it.
fn switches_ui(ui: &mut Ui) {
    let before = choice(ui);
    let mut now = before;
    let about = "Draws the pointers and the selections of the others on the timeline";
    ui.add(Switch::new(&mut now.show, SHOW_CURSORS).tooltip(about));
    let about = "Lets the others see where you point, what you select and what time you look at";
    ui.add(Switch::new(&mut now.send, SEND_CURSOR).tooltip(about));
    if now != before {
        let across = Across::of(ui.ctx());
        across.give(now);
        across.change(|Switched(switched)| *switched = Some(now));
    }
}

#[cfg(test)]
mod tests {
    use super::moved;
    use sw_capture::{Tick, TickSpan, Ticks, TrackId};
    use sw_commands::{Look, Picked, Pointed};

    #[test]
    fn a_look_moves_between_two_clocks_and_back() {
        let span = |start, end| TickSpan::new(Tick(start), Tick(end)).expect("forward");
        let look = Look {
            pointer: Some(Pointed { at: Tick(5), lane: Some(TrackId(1)) }),
            picked: Some(Picked { span: span(1, 2), lanes: vec![TrackId(1)] }),
            shown: Some(span(0, 9)),
        };
        let there = moved(&look, Ticks(-1_000));
        assert_eq!(there.pointer.map(|pointed| pointed.at), Some(Tick(1_005)));
        assert_eq!(moved(&there, Ticks(1_000)), look);
    }

    #[test]
    fn a_time_past_the_clock_is_left_out_and_the_rest_stays() {
        let look = Look {
            pointer: Some(Pointed { at: Tick(i64::MIN), lane: None }),
            picked: None,
            shown: TickSpan::new(Tick(0), Tick(1)),
        };
        let here = moved(&look, Ticks(1));
        assert!(here.pointer.is_none() && here.shown.is_some());
    }
}
