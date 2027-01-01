//! Whose lead the timeline follows (AI-5): the agent or program that the person lets move the playhead and the view, said
//! in words over the lanes with what ends it. A hand of the person that moves either pauses it, as it lets go of live data;
//! one click goes on.
//!
//! The switch itself is in the actor's row of the Agents panel.

use crate::drawn::Drawn;
use egui::{Frame, Margin, Rect, Ui};
use eventfull_view::ViewState;
use sw_api_types::ActorId;
use sw_capture::{Tick, TickSpan};
use sw_commands::Commands;
use sw_panels::{Api, Failed, Started};
use ve_theme::{ActionButton, Tokens, Tone, UiExt as _};

/// The button that ends following.
const STOP: &str = "Stop following";
/// The button that goes on after a hand of the person paused it.
const GO_ON: &str = "Go on";
/// What a click or a hand came to that the session did not take.
const REFUSED: &str = "Whom the timeline follows did not change";

/// What the person does with following.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ask {
    /// Follow the actor, or no more.
    Follow(ActorId, bool),
    /// Their hand moved the playhead or the view.
    Pause,
}

/// A timeline's part in following.
#[derive(Default)]
pub(crate) struct Lead {
    /// The timeline is on the stage of a start page, whose script always leads it: it follows nobody the person chose, and a
    /// hand of the person pauses the page itself.
    pub(crate) is_off: bool,
    /// The person moved the playhead or the view since this was told last.
    is_by_hand: bool,
    /// A click on a button here, until it is sent.
    asked: Option<Ask>,
    calls: Started<()>,
}

/// Where a timeline stands before it draws and takes the person's input, to tell after it whether they moved it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stand {
    cursor: Option<Tick>,
    visible: Option<TickSpan>,
    /// Another size of the lanes shows another time without a hand on it.
    lanes: Rect,
    /// The playhead plays or the window glides: both move by themselves.
    moves: bool,
    /// Live data or the playhead holds the window.
    holds: bool,
}

impl Stand {
    /// Where `view`, drawn in `lanes`, stands; `None` for one that does not lead, which goes where another timeline does.
    pub(crate) fn of(view: &ViewState, lanes: Rect) -> Option<Self> {
        view.leads().then(|| Self {
            cursor: view.cursor(),
            visible: view.visible().ok(),
            lanes,
            moves: view.transport().playing().is_some() || view.gliding(),
            holds: view.transport().holds(),
        })
    }

    /// Whether the person moved it from here to `now`, within a frame.
    fn is_left(&self, now: &Self) -> bool {
        let is_free = !self.moves && !(self.holds && now.holds) && self.lanes == now.lanes;
        // a play that began goes on from where the playhead is
        let is_moved = self.cursor != now.cursor || self.visible != now.visible || (now.moves && !now.holds);
        is_free && is_moved
    }
}

impl Lead {
    /// Notes that the person moved the playhead or the view.
    pub(crate) const fn hand(&mut self) {
        self.is_by_hand = true;
    }

    /// Notes whether the person moved the timeline from `before` to `now`, as it took their input.
    pub(crate) fn moved(&mut self, before: Option<Stand>, now: Option<Stand>) {
        self.is_by_hand |= before.zip(now).is_some_and(|(before, now)| before.is_left(&now));
    }

    /// Says over the lanes whose lead the timeline follows, with what ends it or goes on; draws nothing while it follows
    /// nobody.
    pub(crate) fn strip(&mut self, ui: &mut Ui, commands: &Commands) {
        let Some((now, name)) = commands.following().filter(|_| !self.is_off) else {
            return;
        };
        let name = sw_panels::shown_name(&name);
        let t = Tokens::of_ui(ui);
        let margin = Margin::symmetric(t.space.m as i8, t.space.xs as i8);
        Frame::new().fill(t.colors.surface_raised).inner_margin(margin).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                if now.is_paused {
                    let about = "Its moves are refused until you go on";
                    ui.badge("paused", Tone::Warn, about);
                    ui.label(format!("You moved the timeline by hand: it does not follow {name} now"))
                        .on_hover_text(about);
                    let help = format!("{name} moves the playhead and the view again");
                    if ui.add(ActionButton::new(GO_ON, help)).clicked() {
                        self.asked = Some(Ask::Follow(now.actor, true));
                    }
                } else {
                    let about = "You switched it on in its row under Edit, Agents. Moving the playhead or the view by hand pauses it";
                    ui.label(format!("The timeline follows {name}, which moves the playhead and the view"))
                        .on_hover_text(about);
                }
                let help = format!("{name} moves the playhead and the view no more, until you follow it again in the Agents panel");
                if ui.add(ActionButton::new(STOP, help)).clicked() {
                    self.asked = Some(Ask::Follow(now.actor, false));
                }
            });
        });
    }

    /// Sends what the person did since the last frame through `api`.
    pub(crate) fn send(&mut self, ctx: &egui::Context, api: Option<&Api>, commands: &Commands) {
        for refused in self.calls.poll().into_iter().filter_map(Result::err) {
            sw_panels::notice::raise(ctx, REFUSED, refused.to_string());
        }
        self.is_by_hand &= !self.is_off && commands.following().is_some_and(|(now, _)| !now.is_paused);
        // one at a time, in the order of the person's clicks
        if self.calls.is_empty()
            && let Some(api) = api
            && let Some(asked) = self.asked.take().or_else(|| self.is_by_hand.then_some(Ask::Pause))
        {
            self.is_by_hand = false;
            let call = |caller: sw_api::Caller| async move {
                match asked {
                    Ask::Follow(actor, on) => caller.view().follow(&caller.cx(), actor, on).await,
                    Ask::Pause => caller.view().pause_follow(&caller.cx()).await,
                }
                .map_err(Failed::from)
            };
            if let Err(full) = self.calls.start(|| sw_panels::spawn(api, "timeline.follow", call)) {
                sw_panels::notice::raise(ctx, REFUSED, full.to_string());
            }
        }
        if !self.calls.is_empty() {
            ctx.request_repaint();
        }
    }
}

/// After `drawn` drew its frame in `ui`: tells a hand on its lanes, and what the person clicked.
pub(crate) fn after(ui: &Ui, (api, commands): (Option<&Api>, &Commands), drawn: &mut Drawn) {
    if sw_script_track_ui::hand(ui, drawn.lanes_area) {
        drawn.lead.hand();
    }
    drawn.lead.send(ui.ctx(), api, commands);
}

#[cfg(test)]
mod tests {
    use super::Stand;
    use egui::{Rect, pos2, vec2};
    use sw_capture::{Tick, TickSpan};

    fn stand() -> Stand {
        Stand {
            cursor: Some(Tick(5)),
            visible: TickSpan::new(Tick(0), Tick(10)),
            lanes: Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 50.0)),
            moves: false,
            holds: false,
        }
    }

    #[test]
    fn a_playhead_or_a_window_put_elsewhere_is_a_hand() {
        let before = stand();
        assert!(!before.is_left(&before), "at rest");
        assert!(before.is_left(&Stand { cursor: Some(Tick(6)), ..before }));
        assert!(before.is_left(&Stand { visible: TickSpan::new(Tick(1), Tick(11)), ..before }));
        assert!(before.is_left(&Stand { moves: true, ..before }), "a key began a glide");
    }

    #[test]
    fn what_moves_by_itself_is_no_hand() {
        let before = stand();
        let later = Stand { cursor: Some(Tick(6)), ..before };
        assert!(!Stand { moves: true, ..before }.is_left(&later), "it played");
        let live = Stand { holds: true, ..before };
        assert!(!live.is_left(&Stand { holds: true, ..later }), "live data moved it");
        assert!(live.is_left(&later), "a hand let go of the live data");
        let lanes = Rect::from_min_size(pos2(0.0, 30.0), vec2(100.0, 20.0));
        assert!(!before.is_left(&Stand { lanes, ..later }), "the window got another size");
    }
}
