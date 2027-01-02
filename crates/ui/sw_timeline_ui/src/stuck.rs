//! A recording that did not go on though its device is back (TL-4): the lane's head says that it stopped, when and why,
//! and a click there has it tried again. The Sources panel says the same.

use crate::head::Heads;
use core::time::Duration;
use egui::{Button, Context, RichText, Role, Ui, WidgetInfo};
use eventfull_timeline::widget::LaneActionChosen;
use sw_api::sw_api_types::ww_si::Millis;
use sw_api::sw_session_api::InputStuckOwned;
use sw_capture::eventfull_store::LaneTrack;
use sw_commands::WaitingLane;
use sw_panels::{Api, Failed, Started};
use ve_theme::icons::ph;
use ve_theme::{Tip, Tokens};

/// The entry that a click on the sign stands for.
const RECORD_ON: &str = "recording.record_on";
/// What a notice of tries that did not start is headed.
const NOT_ASKED: &str = "The recording was not tried again";
/// The room between the text and the edge of the button, in points.
const PAD: egui::Vec2 = egui::vec2(2.0, 0.0);
/// How often a window looks again while a recording waits: its tries end without a word of the store.
const LOOK_EVERY: Millis<u64> = Millis::new(500);

/// Whether one of the lanes `waiting` for their device did not go on.
pub(crate) fn is_any(waiting: &[WaitingLane]) -> bool {
    waiting.iter().any(|lane| lane.stuck.is_some())
}

/// Adds the sign of the lane `track` to `ui`, the row of its head, where it is one of those `waiting` and did not go on;
/// whether it was clicked.
fn sign(waiting: &[WaitingLane], track: LaneTrack, ui: &mut Ui) -> bool {
    // a compared project records nothing here
    let here = waiting.iter().filter(|_| track.project.is_none());
    let Some((lane, stuck)) = here.filter(|lane| lane.track == track.track).find_map(|lane| Some((lane, lane.stuck.as_ref()?))) else {
        return false;
    };
    let kept = std::mem::replace(&mut ui.spacing_mut().button_padding, PAD);
    let word = if stuck.is_trying { "trying" } else { "stopped" };
    let ink = Tokens::of_ui(ui).colors.crit;
    let button = Button::new(RichText::new(format!("{} {word}", ph::WARNING)).small().color(ink));
    let sign = ui.add_enabled(!stuck.is_trying, button);
    let label = format!("Recording {word}: record on");
    sign.widget_info(|| WidgetInfo::labeled(Role::Button, !stuck.is_trying, label.as_str()));
    let says = told(lane, stuck);
    let tip = Tip::new("The recording did not go on").text(says.as_str());
    let sign = tip.off_because(stuck.is_trying.then_some(says.as_str())).show(sign);
    ui.spacing_mut().button_padding = kept;
    sign.clicked()
}

/// What the tooltip says: when the lane stopped, why, and what a click does.
fn told(lane: &WaitingLane, stuck: &InputStuckOwned) -> String {
    let since = sw_panels::clock::time_of_day(lane.since);
    let then = if stuck.is_trying {
        "It is being tried again now."
    } else {
        "A click tries again to record on, onto this track."
    };
    format!(
        "Nothing was recorded since {since}. {}. What was recorded before is kept.\n{then}",
        stuck.why.as_str().trim_end_matches('.')
    )
}

/// Shows the sign as [sign] does; the entry that a click stands for.
pub(crate) fn clicked(waiting: &[WaitingLane], track: LaneTrack, ui: &mut Ui) -> Option<LaneActionChosen> {
    sign(waiting, track, ui).then(|| LaneActionChosen { track, id: RECORD_ON.to_owned() })
}

/// The recordings asked to go on, until the session answers.
#[derive(Default)]
pub(crate) struct RecordOn {
    sent: Started<()>,
}

impl RecordOn {
    /// Has the recording of the lane tried again whose sign on `heads` was `chosen`, which it takes, and says what was
    /// refused. Never blocks.
    pub(crate) fn frame(&mut self, ctx: &Context, api: Option<&Api>, (heads, chosen): (&Heads, &mut Option<LaneActionChosen>)) {
        if let Some(asked) = chosen.take_if(|chosen| chosen.id == RECORD_ON)
            && let Some(lane) = heads.waiting.iter().find(|lane| lane.track == asked.track.track)
            && let Err(why) = self.send(api, lane)
        {
            sw_panels::notice::raise(ctx, NOT_ASKED, why);
        }
        for answer in self.sent.poll() {
            if let Err(why) = answer {
                sw_panels::notice::raise(ctx, NOT_ASKED, why.to_string());
            }
            ctx.request_repaint();
        }
        if !heads.waiting.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(LOOK_EVERY.get()));
        }
    }

    /// Sends `session.inputs.record_on` of the source of `lane`, as an agent over MCP can too.
    fn send(&mut self, api: Option<&Api>, lane: &WaitingLane) -> Result<(), String> {
        let api = api.ok_or("No session answers here")?;
        let source = lane.source.clone();
        let call = |caller: sw_api::Caller| async move {
            let (cx, session) = (caller.cx(), caller.session());
            session.inputs().record_on(&cx, source).await.map_err(Failed::from)
        };
        self.sent
            .start(|| sw_panels::spawn(api, "timeline.record_on", call))
            .map_err(|full| full.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable as _;
    use sw_api_types::{RoleOwned, SessionTime, SourceRefOwned, TrackId};
    use ve_basics::calls::im_promise::{self, Runtime, Wake};
    use ww_api::prelude::MaxLen;
    use ww_si::Nanos;

    fn stuck(is_trying: bool) -> InputStuckOwned {
        InputStuckOwned {
            at: SessionTime::new(Nanos::new(5_000_000_000)),
            why: MaxLen::new("pw0 is back, but rx did not open in 5 tries: off".to_owned()).expect("short"),
            is_trying,
        }
    }

    fn lane(stuck: Option<InputStuckOwned>) -> WaitingLane {
        let role = RoleOwned(MaxLen::new("pw0".to_owned()).expect("short"));
        WaitingLane {
            track: TrackId(1),
            device: "pw0".to_owned(),
            since: Nanos::new(3_600_000_000_000),
            source: SourceRefOwned { role, path: MaxLen::new("rx".to_owned()).expect("short") },
            stuck,
        }
    }

    #[test]
    fn the_tooltip_says_when_it_stopped_and_why() {
        let text = told(&lane(None), &stuck(false));
        assert!(text.starts_with("Nothing was recorded since 01:00:00 UTC. pw0 is back, but rx"), "{text}");
        assert!(text.contains("5 tries: off.") && text.ends_with("onto this track."), "{text}");
        assert!(told(&lane(None), &stuck(true)).ends_with("being tried again now."));
    }

    #[test]
    fn a_sign_that_cannot_be_clicked_says_that_it_is_off_and_why() {
        let track = LaneTrack::from(TrackId(1));
        let (_runtime, manual) = Runtime::manual(Wake::None, im_promise::Settings::default());
        let draw = move |_: &mut (), ui: &mut Ui| {
            sign(&[lane(Some(stuck(true)))], track, ui);
        };
        let mut h = sw_ui_testkit::settled(egui::vec2(400.0, 200.0), manual, draw, ());
        h.get_by_label("Recording trying: record on").hover();
        h.run_steps(60);
        assert!(h.query_by_label_contains("Off: Nothing was recorded since").is_some(), "its card gives the reason");
    }

    #[test]
    fn a_lane_that_only_waits_for_its_device_has_no_sign() {
        assert!(!is_any(&[lane(None)]));
        assert!(is_any(&[lane(None), lane(Some(stuck(false)))]));
    }
}
