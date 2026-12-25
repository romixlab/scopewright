//! What is wrong with a sound card that only the card tells, as lines of the Record panel.
//!
//! A line stands only for what touches the recording: a fact that changes nothing, such as effects an exclusive stream
//! goes past or a program that lets go of the card when asked, stays in the technical details. Mute and gain have their
//! lines beside the gain.

use crate::view::View;
use eventfull_audio_in::{CountersOwned, NoticeOwned, SameDeviceOwned};
use sw_audio_in::place::Listed;
use sw_audio_in::{Act, Card, Reach, words};
use sw_record_ui::{Help, Trouble};
use ve_theme::Tone;

/// The action that makes a device that is there this input, in place of the one that is gone.
const USE_NEW: &str = "use-new-device";
/// Its button, and what a click does.
const USE_NEW_LABEL: &str = "Use it as this input";
const USE_NEW_TIP: &str = "Gives this name and setup to the new device";
/// Why it is off while a request is on its way.
const WAITS: &str = "the last request has not been answered yet.";

/// Another thread than a realtime one.
const NOT_REALTIME: &str = "The system does not run the recording ahead of other programs. A busy computer can lose samples.";
/// What a backend that asks the system for a realtime thread has in its name. The others never get one, which alone is
/// no trouble.
const RUNS_AHEAD: &str = "wasapi";
/// What a quirk's text names when it is about rates and bits: they are its only quirks a chosen format can meet.
const QUIRK_OF_RATES: &str = "kHz";
/// What a backend that goes through the system's mixer, and so through its effects, has in its name.
const SHARED: &str = "shared";

/// The trouble of the card of `view`, the worst first. `off` tells why nothing of the input changes now.
pub(crate) fn trouble(view: &View, off: Option<&str>) -> Vec<Trouble> {
    let Some(card) = view.card() else {
        return replacement(view).map(|listed| new_device(view, listed, off)).into_iter().collect();
    };
    let stream = view.readings.as_ref().filter(|readings| readings.running());
    let stream = stream.and_then(|readings| readings.counters.as_ref());
    let mut lines = refused(card);
    if stream.is_none() {
        lines.extend(shared_clock(card));
    }
    if let Some(stream) = stream {
        lines.extend(effects(card, stream));
        lines.extend(late(stream).then(|| warning(NOT_REALTIME.to_owned())));
    }
    lines
}

/// What `action` of a line of [trouble] asks of the card of `view`; nothing while `off` tells why nothing changes.
pub(crate) fn act(view: &View, action: &'static str, off: Option<&str>) -> Option<Act> {
    if action != USE_NEW || off.is_some() {
        return None;
    }
    replacement(view).map(|listed| Act::Bind(listed.key.clone()))
}

/// A line without a button.
fn warning(text: String) -> Trouble {
    Trouble { tone: Tone::Warn, text, help: None }
}

/// Whether the thread of `stream` can be too late for the device: the system refused it a realtime one, or it has none
/// and samples were lost or late already.
fn late(stream: &CountersOwned) -> bool {
    let lost = stream.overruns.get() > 0 || stream.stalls.get() > 0;
    !stream.info.realtime && (lost || stream.info.backend.contains(RUNS_AHEAD))
}

/// The device that can stand in for the one that is gone: there, nobody's input, and of the kind this input takes.
fn replacement(view: &View) -> Option<&Listed> {
    if !matches!(view.reached, Some(Ok(Reach::Absent))) {
        return None;
    }
    let place = view.place.as_ref()?.as_ref().ok()?;
    let last = view.seen.as_ref().map(|card| card.probe.endpoint.id.as_str());
    if place.bound(last).is_some_and(|bound| bound.present) {
        // Its own device is there and only not open.
        return None;
    }
    let mut free = place.others().filter(|listed| listed.role.is_none() && place.refuses(listed).is_none());
    free.next()
}

/// The line that offers `listed` in place of the device of `view` that is gone; its button is off while `off` says why.
fn new_device(view: &View, listed: &Listed, off: Option<&str>) -> Trouble {
    Trouble {
        tone: Tone::Warn,
        text: format!("{} of {} is connected and is no input yet.", listed.name, listed.device),
        help: Some(Help {
            action: USE_NEW,
            label: USE_NEW_LABEL.to_owned(),
            tip: USE_NEW_TIP.to_owned(),
            off: off.or(view.waiting.map(|_name| WAITS)).map(str::to_owned),
        }),
    }
}

/// The chosen rate and bits the device refuses, with a line for each quirk known of that; none while they work.
// The table of quirks says in words alone what each is about, so its text decides.
fn refused(card: &Card) -> Vec<Trouble> {
    let format = card.notices.iter().find_map(|notice| match notice {
        NoticeOwned::NotTaken { format } => Some(format),
        _ => None,
    });
    let Some(format) = format else {
        return Vec::new();
    };
    let refuses = format!("This device does not take {}.", words::format(format));
    let known = card.probe.quirks.iter().filter(|quirk| quirk.what.contains(QUIRK_OF_RATES));
    let known: Vec<Trouble> = known.map(|quirk| warning(format!("{refuses} Known of it: {}.", quirk.what))).collect();
    if known.is_empty() {
        return vec![warning(format!("{refuses} Pick another rate or bits in Set up."))];
    }
    known
}

/// The device's other inputs and outputs that run at another rate and can keep the chosen one from working. What only the
/// holder of the card's reservation uses does not count: it lets the whole card go when a recording asks.
fn shared_clock(card: &Card) -> impl Iterator<Item = Trouble> {
    card.notices.iter().filter_map(|notice| match notice {
        NoticeOwned::SameDevice { other, rate } if stays_held(card, other) => {
            let runs = other.shared_rate.map_or_else(String::new, |rate| format!(" at {}", words::rate(rate)));
            Some(warning(format!(
                "{} is in use{runs} and shares the device's clock. The device may refuse {}: stop what uses it.",
                other.name,
                words::rate(*rate)
            )))
        }
        _ => None,
    })
}

/// Whether `other`, of the same device as `card`, stays in use once the holder of the reservation let go.
fn stays_held(card: &Card, other: &SameDeviceOwned) -> bool {
    let holder = card.state.reserved.as_ref().and_then(|holder| holder.process);
    let mut left = other.clone();
    left.sessions.retain(|session| holder != Some(session.process));
    left.held()
}

/// The line of the system's effects, where they act on the samples of `stream`.
fn effects(card: &Card, stream: &CountersOwned) -> Option<Trouble> {
    let effects = &card.probe.effects;
    let acts = !effects.properties.is_empty() && effects.off != Some(true) && stream.info.backend.contains(SHARED);
    acts.then(|| {
        warning("The system changes this input's sound before it is recorded. Turn its effects off in the sound settings.".to_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_audio_in::{
        AudioInput as _, Container, EffectOwned, FakeEndpoint, FakeInput, Format, HolderOwned, Mode, Period, SessionOwned, SessionState,
        SetupOwned, StreamInfoOwned, UMC202HD_ID,
    };
    use exact_units::{Count, Nanos};
    use sw_audio_in::Readings;
    use sw_audio_in::place::Place;

    const AT_96K: Format = Format::int(96_000, 2, Container::bounded(32), 24).with_mask(0x3);

    /// The fake card with nothing to tell.
    fn card() -> Card {
        let input = FakeInput::new(FakeEndpoint::umc202hd());
        Card {
            probe: input.probe(UMC202HD_ID).expect("the fake answers"),
            probed: None,
            state: input.state(UMC202HD_ID).expect("the fake answers"),
            notices: Vec::new(),
            format: Some(AT_96K),
            period: Period::Default,
            setup: SetupOwned::default(),
            here: None,
            takes: None,
        }
    }

    fn up(card: Card) -> View {
        View {
            role: "audio0".to_owned(),
            reached: Some(Ok(Reach::Up(Box::new(card)))),
            ..View::default()
        }
    }

    /// `card` while a stream of `backend` runs.
    fn streaming(card: Card, backend: &str, realtime: bool) -> View {
        let counters = CountersOwned {
            info: StreamInfoOwned {
                mode: Mode::Exclusive,
                endpoint: UMC202HD_ID.to_owned(),
                format: AT_96K,
                period: Nanos::new(10_000_000),
                buffer: Count::new(1_920),
                backend: backend.to_owned(),
                realtime,
            },
            started: None,
            blocks: Count::new(0),
            frames: Count::new(0),
            position: None,
            start_offset: None,
            queued: None,
            gaps: Count::new(0),
            gaps_flagged: Count::new(0),
            frames_lost: Count::new(0),
            overruns: Count::new(0),
            overrun_frames: Count::new(0),
            stalls: Count::new(0),
            state_changes: Count::new(0),
            events_lost: Count::new(0),
            padding_marks: Count::new(0),
            silent_blocks: Count::new(0),
            timestamp_errors: Count::new(0),
            stopped: None,
        };
        View {
            readings: Some(Readings { counters: Some(counters), ..Readings::default() }),
            ..up(card)
        }
    }

    fn texts(view: &View) -> Vec<String> {
        trouble(view, None).into_iter().map(|line| line.text).collect()
    }

    #[test]
    fn a_card_that_pipewire_holds_has_no_line() {
        let mut card = card();
        let holder = HolderOwned {
            application: "PipeWire".to_owned(),
            device: "UMC202HD 192k".to_owned(),
            priority: -20,
            process: Some(1966),
            process_name: "wireplumber".to_owned(),
        };
        card.state.reserved = Some(holder.clone());
        card.notices = vec![NoticeOwned::Reserved { holder }];
        assert_eq!(texts(&up(card)), Vec::<String>::new(), "PipeWire lets go when a recording asks");
    }

    #[test]
    fn a_quirk_has_a_line_only_when_the_chosen_format_is_refused() {
        let mut card = card();
        card.probe.quirks = eventfull_audio_in::quirks(card.probe.quirks[0].usb, Some("10.0.26100.10248"));
        assert_eq!(texts(&up(card.clone())), Vec::<String>::new(), "96 kHz works, so its quirks change nothing");
        card.notices = vec![NoticeOwned::NotTaken { format: AT_96K }];
        let lines = texts(&up(card));
        assert_eq!(lines.len(), 1, "the quirk about knobs is not about the format: {lines:?}");
        assert!(lines[0].contains("192 kHz only"), "it says what the device takes: {lines:?}");
    }

    #[test]
    fn a_refused_format_has_a_line_when_nothing_is_known_of_the_device() {
        let mut card = card();
        card.probe.quirks = Vec::new();
        card.notices = vec![NoticeOwned::NotTaken { format: AT_96K }];
        let lines = texts(&up(card));
        assert!(lines.len() == 1 && lines[0].contains("Pick another"), "no recording can start: {lines:?}");
    }

    #[test]
    fn a_shared_clock_has_a_line_only_when_it_can_refuse_the_rate() {
        let mut card = card();
        let mut other = card.state.same_device[0].clone();
        other.sessions = vec![SessionOwned { process: 1966, name: String::new(), state: SessionState::Active }];
        assert_eq!(texts(&up(card.clone())), Vec::<String>::new(), "a clock shared with nothing in use is a detail");
        card.notices = vec![NoticeOwned::SameDevice { other: other.clone(), rate: AT_96K.rate }];
        let lines = texts(&up(card.clone()));
        assert!(lines.len() == 1 && lines[0].contains(&other.name), "it names what is in use: {lines:?}");
        assert_eq!(
            texts(&streaming(card.clone(), "alsa hw", true)),
            Vec::<String>::new(),
            "a stream that runs got its rate"
        );
        card.state.reserved = Some(HolderOwned {
            application: "PipeWire".to_owned(),
            device: "UMC202HD 192k".to_owned(),
            priority: -20,
            process: Some(1966),
            process_name: "wireplumber".to_owned(),
        });
        assert_eq!(texts(&up(card)), Vec::<String>::new(), "its holder lets the whole card go");
    }

    #[test]
    fn effects_have_a_line_only_when_they_act_on_the_samples() {
        let mut card = card();
        card.probe.effects.properties = vec![EffectOwned {
            property: "stream effect".to_owned(),
            value: "noise suppression".to_owned(),
        }];
        let exclusive = texts(&streaming(card.clone(), "wasapi exclusive", true));
        assert_eq!(exclusive, Vec::<String>::new(), "an exclusive stream goes past them");
        assert_eq!(texts(&streaming(card.clone(), "wasapi shared", true)).len(), 1, "a shared one goes through them");
        card.probe.effects.off = Some(true);
        assert_eq!(texts(&streaming(card, "wasapi shared", true)), Vec::<String>::new(), "turned off, they do nothing");
    }

    #[test]
    fn a_thread_that_is_not_realtime_has_a_line_where_it_should_be_or_lost_samples() {
        assert_eq!(texts(&streaming(card(), "wasapi exclusive", false)), [NOT_REALTIME], "the system refused it");
        let mut view = streaming(card(), "alsa hw", false);
        assert_eq!(texts(&view), Vec::<String>::new(), "it never has one there, and nothing was lost");
        let counters = view.readings.as_mut().and_then(|readings| readings.counters.as_mut());
        counters.expect("it streams").overruns = Count::new(1);
        assert_eq!(texts(&view), [NOT_REALTIME], "this computer was too late once");
        assert_eq!(texts(&up(card())), Vec::<String>::new(), "no stream runs");
    }

    #[test]
    fn a_new_device_is_offered_only_while_the_old_one_is_missing() {
        let listed = |key: &str, device: &str| Listed {
            key: key.to_owned(),
            device: device.to_owned(),
            name: "IN 1".to_owned(),
            present: true,
            label: None,
            role: None,
        };
        let place = Place {
            role: "audio0".to_owned(),
            takes: Some("UMC202HD".to_owned()),
            endpoints: vec![listed("sound:webcam", "Webcam"), listed("sound:new", "UMC202HD")],
            unlisted: None,
        };
        let mut view = View {
            place: Some(Ok(place)),
            reached: Some(Ok(Reach::Absent)),
            ..View::default()
        };
        let action = trouble(&view, None)[0].help.as_ref().expect("a button").action;
        let asked = Some(Act::Bind("sound:new".to_owned()));
        assert_eq!(act(&view, action, None), asked, "the one this input takes, not the webcam");
        let recording = Some("The input records now: stop it first.");
        let help = trouble(&view, recording)[0].help.clone().expect("a button");
        assert_eq!(help.off.as_deref(), recording, "the button says why it is off");
        assert_eq!(act(&view, action, recording), None, "a recording keeps its device");

        let mut own = listed("sound:own", "UMC202HD");
        own.role = Some("audio0".to_owned());
        if let Some(Ok(place)) = &mut view.place {
            place.endpoints.push(own);
        }
        assert_eq!(texts(&view), Vec::<String>::new(), "its own device is there, only not open");
        view.reached = Some(Ok(Reach::Up(Box::new(card()))));
        assert_eq!((texts(&view), act(&view, action, None)), (Vec::new(), None), "its device is there");
    }
}
