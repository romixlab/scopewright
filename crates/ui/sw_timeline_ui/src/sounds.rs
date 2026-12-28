//! Which tracks are heard (FILE-19): M and S on the head of each track of sound with a sign of what it does now, and the
//! same choices in the lane's menu. Each is a command of the view, `view.silence` or `view.solo`, which the project keeps.

use crate::analysis_calls::{Call, Done};
use crate::names::lane_name;
use crate::play::{How, Playback};
use egui::{Response, Sense, Shape, Stroke, Ui, WidgetInfo, WidgetType, vec2};
use eventfull_timeline::widget::{LaneAction, LaneActionChosen, LaneActions};
use std::collections::{BTreeMap, BTreeSet};
use sw_api::Caller;
use sw_api_types::{RunId, TRACKS_SHOWN_MAX, TrackId, TrackRef};
use sw_capture::eventfull_store::LaneTrack;
use sw_commands::{Commands, SoundsChosen};
use sw_sound::{Choice, Silent, Trouble};
use ve_theme::{Tip, Tokens};
use ww_api::prelude::MaxLen;

/// The submenu of a lane's menu that holds the choices.
const SOUND: &str = "Mute and solo";
/// The id of the entry that mutes a track or lets it sound again.
const MUTE: &str = "sound.mute";
/// The id of the entry that solos a track beside the others soloed, or ends that.
const SOLO: &str = "sound.solo";
/// The id of the entry that solos a track and no other.
const SOLO_ALONE: &str = "sound.solo_alone";

/// The sign's side, in points.
const SIGN_PX: f32 = 8.0;
/// The room between a button's letter and its edge, in points.
const BUTTON_PAD: egui::Vec2 = vec2(2.0, 0.0);

/// The sound tracks of the project shown, looked up again when it changed.
#[derive(Debug, Default)]
pub(crate) struct Sounds {
    /// The count of the session's stores and the project's version they were looked up at.
    known_at: Option<(u64, u64)>,
    /// Each with a run it is on, and what its lane is called.
    tracks: BTreeMap<TrackId, (RunId, String)>,
    among: BTreeSet<TrackId>,
}

impl Sounds {
    /// Looks up the sound tracks of the project `commands` shows, where it changed since.
    pub(crate) fn follow(&mut self, commands: &Commands) {
        let captures = commands.captures();
        let now = Some((commands.stores(), captures.store().project().version()));
        if self.known_at == now {
            return;
        }
        // a run that does not read says so on its lane; the tracks known before keep their buttons until the next change
        if let Ok(tracks) = sw_sound::sounding_tracks(&captures) {
            self.among = tracks.keys().copied().collect();
            let named = tracks.into_iter().map(|(track, run)| (track, (run, lane_name(&captures, track))));
            self.tracks = named.collect();
        }
        self.known_at = now;
    }

    /// The tracks that are silent by what the person chose in the project `commands` shows.
    pub(crate) fn left_out(&self, commands: &Commands) -> BTreeSet<TrackId> {
        choice(&commands.sounds_chosen()).left_out(&self.among)
    }

    /// What the heads of the sound tracks show, while `playback` plays or rests.
    pub(crate) fn heads(&self, commands: &Commands, playback: &Playback) -> Vec<SoundHead> {
        let choice = choice(&commands.sounds_chosen());
        let (sounding, troubles) = (playback.sounding(), playback.troubles());
        let how = playback.how();
        let head = |(track, (run, name)): (&TrackId, &(RunId, String))| {
            let heard = sounding.contains(track).then_some(how);
            let sign = Sign::of(choice.silent(*track, &self.among), heard, troubles.get(track));
            SoundHead {
                track: TrackRef { run: *run, track: *track },
                name: name.clone(),
                is_muted: choice.muted.contains(track),
                is_soloed: choice.soloed.contains(track),
                sign,
            }
        };
        self.tracks.iter().map(head).collect()
    }
}

/// `chosen` as the mix takes it: a track counts in every run on its lane.
fn choice(chosen: &SoundsChosen) -> Choice {
    let tracks = |tracks: &[TrackRef]| tracks.iter().map(|track| track.track).collect();
    Choice { muted: tracks(&chosen.muted), soloed: tracks(&chosen.soloed) }
}

/// What a sound track does now.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Sign {
    /// It is not under the playhead, or nothing plays.
    Rests,
    Heard,
    /// It is heard, and all tracks together are turned down.
    Limited,
    Muted,
    /// It is silent because another one is soloed.
    OtherSolo,
    /// It is heard again in a moment: what is heard changed, and the new sound is not ready.
    Late,
    /// It should be heard and is not, and why.
    Trouble(String),
}

impl Sign {
    /// The sign of a track that is `silent` by choice, or else is `heard` at the playhead or in `trouble`.
    fn of(silent: Option<Silent>, heard: Option<How>, trouble: Option<&Trouble>) -> Self {
        match (silent, heard) {
            (Some(Silent::Muted), _) => Self::Muted,
            (Some(Silent::OtherSolo), _) => Self::OtherSolo,
            (None, Some(How::Plain)) => Self::Heard,
            (None, Some(How::Limited)) => Self::Limited,
            (None, Some(How::Late)) => Self::Late,
            (None, None) => trouble.map_or(Self::Rests, |trouble| Self::Trouble(trouble.to_string())),
        }
    }

    /// Its name and what it means; none for a track at rest.
    fn words(&self) -> Option<(&'static str, String)> {
        let words = match self {
            Self::Rests => return None,
            Self::Heard => ("Heard", "This track sounds now.".to_owned()),
            Self::Limited => (
                "Heard, turned down",
                "This track sounds now. All tracks together go past full scale, so their sum is turned down softly. Mute some to hear them as they are.".to_owned(),
            ),
            Self::Muted => ("Muted", "This track is silent: M on its head is on.".to_owned()),
            Self::OtherSolo => (
                "Silent: another track is soloed",
                "Only the tracks with S on are heard. S here lets this one be heard with them.".to_owned(),
            ),
            Self::Late => (
                "Not heard yet",
                "What is heard changed, and the new sound is still being read. The playhead goes on, and the track comes in at its place.".to_owned(),
            ),
            Self::Trouble(why) => ("Not heard", format!("This track should sound now: {why}. The others play on.")),
        };
        Some(words)
    }

    /// Draws it, so that each looks different without its colour too.
    fn paint(&self, ui: &Ui, at: egui::Rect) {
        let (colors, line) = (Tokens::of_ui(ui).colors, 1.0);
        let (centre, radius) = (at.center(), SIGN_PX / 2.0 - line);
        let ring = |colour| Shape::circle_stroke(centre, radius, Stroke::new(line, colour));
        let across = |colour| {
            let half = vec2(radius, -radius) * core::f32::consts::FRAC_1_SQRT_2;
            Shape::line_segment([centre - half, centre + half], Stroke::new(line, colour))
        };
        let triangle = |colour| {
            let points = vec![at.center_top(), at.right_bottom(), at.left_bottom()];
            Shape::convex_polygon(points, colour, Stroke::NONE)
        };
        let shapes = match self {
            Self::Rests => Vec::new(),
            Self::Heard => vec![Shape::circle_filled(centre, radius, colors.good)],
            Self::Limited => vec![triangle(colors.warn)],
            Self::Muted => vec![ring(colors.text_muted), across(colors.text_muted)],
            Self::OtherSolo => vec![ring(colors.text_muted)],
            Self::Late => vec![ring(colors.warn), Shape::circle_filled(centre, line, colors.warn)],
            Self::Trouble(_) => vec![ring(colors.crit), across(colors.crit)],
        };
        ui.painter().extend(shapes);
    }
}

/// What the head of a sound track shows.
#[derive(Debug, Clone)]
pub(crate) struct SoundHead {
    pub(crate) track: TrackRef,
    name: String,
    is_muted: bool,
    is_soloed: bool,
    sign: Sign,
}

impl SoundHead {
    /// Adds the sign, M and S to `ui`, a right-to-left row; the id of the lane menu's entry that a click stands for.
    pub(crate) fn show(&self, ui: &mut Ui) -> Option<String> {
        let kept = std::mem::replace(&mut ui.spacing_mut().button_padding, BUTTON_PAD);
        let gap = std::mem::replace(&mut ui.spacing_mut().item_spacing.x, BUTTON_PAD.x);
        let solo = self.button(ui, ("S", "Solo", self.is_soloed));
        let solo = Tip::new(format!("Solo {}", self.name))
            .text(if self.is_soloed {
                "Soloed: only the tracks with S on are heard. Click to end it, Alt+click to solo this one alone. Mute wins over it."
            } else {
                "Only the tracks with S on are heard. Click to solo this one too, Alt+click to solo it alone. Mute wins over it."
            })
            .show(solo);
        let mute = self.button(ui, ("M", "Mute", self.is_muted));
        let mute = Tip::new(format!("Mute {}", self.name))
            .text(if self.is_muted {
                "Muted: this track is silent when the timeline plays. Click to hear it again."
            } else {
                "Click to silence this track when the timeline plays. The recording is not changed."
            })
            .show(mute);
        self.sign(ui);
        ui.spacing_mut().button_padding = kept;
        ui.spacing_mut().item_spacing.x = gap;
        if solo.clicked() {
            let is_alone = ui.input(|input| input.modifiers.alt);
            return Some(if is_alone { SOLO_ALONE } else { SOLO }.to_owned());
        }
        mute.clicked().then(|| MUTE.to_owned())
    }

    /// A button of one letter, lit while it `is_on`; small, so that the lane's name keeps most of the head.
    fn button(&self, ui: &mut Ui, (letter, does, is_on): (&str, &str, bool)) -> Response {
        let text = egui::RichText::new(letter).small();
        let response = ui.add(egui::Button::new(text).small().selected(is_on));
        response.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, is_on, format!("{does} {}", self.name)));
        response
    }

    /// The sign of what the track does now. Its place stays also without one, so nothing on the head moves as it plays.
    fn sign(&self, ui: &mut Ui) {
        let (at, response) = ui.allocate_exact_size(vec2(SIGN_PX, SIGN_PX), Sense::hover());
        let Some((name, means)) = self.sign.words() else { return };
        self.sign.paint(ui, at);
        let response = Tip::new(name).text(means).show(response);
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, format!("{}: {name}", self.name)));
    }
}

/// The entries of `rest` in a lane's menu and after them what may be chosen of its sound, in the project that `commands`
/// shows.
pub(crate) fn offered_on_lane(commands: Commands, rest: LaneActions) -> LaneActions {
    Box::new(move |lane| {
        let mut entries = rest(lane);
        let is_sound = || sw_sound::sounding_tracks(&commands.captures()).is_ok_and(|tracks| tracks.contains_key(&lane.track));
        let off = if lane.project.is_some() {
            Some("The lane is of a compared project: choose what is heard in its own window")
        } else if is_sound() {
            None
        } else {
            Some("The lane holds no sound, so the timeline plays nothing of it")
        };
        entries.extend(offered(&choice(&commands.sounds_chosen()), lane.track, off));
        entries
    })
}

/// The entries for `track` under `choice`; none can be chosen where `off` says why.
fn offered(choice: &Choice, track: TrackId, off: Option<&str>) -> Vec<LaneAction> {
    let is_soloed = choice.soloed.contains(&track);
    let entry = |id: &str, label: &str, hover: &str, is_on: bool| LaneAction {
        id: id.to_owned(),
        label: label.to_owned(),
        hover: hover.to_owned(),
        off: off.map(str::to_owned),
        menu: vec![SOUND.to_owned()],
        checked: Some(is_on),
        ..LaneAction::default()
    };
    vec![
        entry(
            MUTE,
            "Mute",
            "Silences this track when the timeline plays, also while it is soloed; the recording is not changed",
            choice.muted.contains(&track),
        ),
        entry(SOLO, "Solo", "Only the soloed tracks are heard: this one beside those soloed already", is_soloed),
        entry(
            SOLO_ALONE,
            "Solo alone",
            "Only this track is heard: the others are soloed no more",
            is_soloed && choice.soloed.len() == 1,
        ),
    ]
}

/// The command of the entry `chosen`, or of the button on the head that stands for it, said in words, as a call to send;
/// `None` for an entry of another submenu. `heads` name the runs of the tracks.
pub(crate) fn command((api, commands): (Caller, &Commands), heads: &[SoundHead], chosen: &LaneActionChosen) -> Option<(String, Call)> {
    if ![MUTE, SOLO, SOLO_ALONE].contains(&chosen.id.as_str()) {
        return None;
    }
    let head = heads.iter().find(|head| is_on(head, chosen.track))?;
    let what = format!("{} {}", if chosen.id == MUTE { "Mute" } else { "Solo" }, head.name);
    let (now, track) = (commands.sounds_chosen(), head.track);
    let asked = match chosen.id.as_str() {
        MUTE => Asked::Silence(turned(&now.muted, track)),
        SOLO => Asked::Solo(turned(&now.soloed, track)),
        _ => Asked::Solo(vec![track]),
    };
    Some((what.clone(), Box::pin(sent(api, asked, what))))
}

/// Whether `head` is of `track`, a lane of the project shown.
pub(crate) fn is_on(head: &SoundHead, track: LaneTrack) -> bool {
    track.project.is_none() && head.track.track == track.track
}

/// `tracks` with `track` where it was not among them, else without it.
fn turned(tracks: &[TrackRef], track: TrackRef) -> Vec<TrackRef> {
    let mut turned: Vec<TrackRef> = tracks.iter().copied().filter(|had| had.track != track.track).collect();
    if turned.len() == tracks.len() {
        turned.push(track);
    }
    turned
}

/// A choice to send: the tracks muted, or those soloed, whole.
enum Asked {
    Silence(Vec<TrackRef>),
    Solo(Vec<TrackRef>),
}

async fn sent(api: Caller, asked: Asked, what: String) -> Done {
    let (cx, view) = (api.cx(), api.view());
    let fits = |tracks| MaxLen::new(tracks).map_err(|_too_many| format!("at most {TRACKS_SHOWN_MAX} tracks can be chosen"));
    let result = match asked {
        Asked::Silence(tracks) => match fits(tracks) {
            Ok(tracks) => view.silence(&cx, tracks).await.map_err(|error| error.to_string()),
            Err(why) => Err(why),
        },
        Asked::Solo(tracks) => match fits(tracks) {
            Ok(tracks) => view.solo(&cx, tracks).await.map_err(|error| error.to_string()),
            Err(why) => Err(why),
        },
    };
    Done::Sent { what, result }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: u64) -> TrackRef {
        TrackRef { run: RunId { record: [1; 16], nonce: 1 }, track: TrackId(id) }
    }

    #[test]
    fn a_choice_turns_on_and_off_and_leaves_the_others() {
        assert_eq!(turned(&[track(1)], track(2)), [track(1), track(2)]);
        assert_eq!(turned(&[track(1), track(2)], track(1)), [track(2)]);
        let on_another_run = TrackRef { run: RunId { record: [2; 16], nonce: 1 }, ..track(1) };
        assert_eq!(turned(&[on_another_run], track(1)), [], "a track is one, whichever run it was named with");
    }

    #[test]
    fn the_menu_ticks_what_holds_and_says_why_it_is_off() {
        let choice = Choice {
            muted: BTreeSet::from([TrackId(1)]),
            soloed: BTreeSet::from([TrackId(1), TrackId(2)]),
        };
        let ticks = |track, off| offered(&choice, TrackId(track), off).into_iter().map(|entry| entry.checked).collect::<Vec<_>>();
        assert_eq!(ticks(1, None), [Some(true), Some(true), Some(false)], "soloed, but not alone");
        assert_eq!(ticks(3, None), [Some(false); 3]);
        let off = offered(&choice, TrackId(3), Some("no sound"));
        assert!(off.iter().all(|entry| entry.off.as_deref() == Some("no sound") && entry.menu == [SOUND]), "{off:?}");
    }

    #[test]
    fn every_silence_says_its_own_reason() {
        let said = [Sign::Muted, Sign::OtherSolo, Sign::Trouble("it is slow".to_owned()), Sign::Late].map(|sign| sign.words());
        let names: BTreeSet<_> = said.iter().flatten().map(|(name, _)| *name).collect();
        assert_eq!(names.len(), 4, "each has a name of its own");
        assert!(said[1].as_ref().is_some_and(|(_, means)| means.contains("S on")), "why it is silent");
        assert!(said[2].as_ref().is_some_and(|(_, means)| means.contains("it is slow")));
        assert!(said[3].as_ref().is_some_and(|(_, means)| means.contains("still being read")));
        assert_eq!(Sign::Rests.words(), None);
    }

    #[test]
    fn a_changed_sound_that_is_late_shows_on_the_tracks_heard_and_no_others() {
        assert_eq!(Sign::of(None, Some(How::Late), None), Sign::Late);
        assert_eq!(Sign::of(None, Some(How::Plain), None), Sign::Heard, "once it is there");
        assert_eq!(Sign::of(None, Some(How::Limited), None), Sign::Limited);
        assert_eq!(Sign::of(Some(Silent::Muted), Some(How::Late), None), Sign::Muted, "a muted track waits for nothing");
        assert_eq!(Sign::of(None, None, None), Sign::Rests, "nor does one that is not under the playhead");
        assert_eq!(Sign::of(None, None, Some(&Trouble::Slow)), Sign::Trouble(Trouble::Slow.to_string()));
    }
}
