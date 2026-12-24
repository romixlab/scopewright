//! What is wrong with a sound card that only the card tells, as lines of the Record panel.
//!
//! A line stands only for what touches the recording: a fact that changes nothing, such as effects an exclusive stream
//! goes past or a program that lets go of the card when asked, stays in the technical details. Mute and gain have their
//! lines beside the gain.

use crate::view::{Asked, View};
use eventfull_audio_in::{CountersOwned, NoticeOwned};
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
/// What a quirk's text names when it is about rates and bits: they are its only quirks a chosen format can meet.
const QUIRK_OF_RATES: &str = "kHz";
/// What a backend that goes through the system's mixer, and so through its effects, has in its name.
const SHARED: &str = "shared";

/// The trouble of the card of `view`, the worst first.
pub(crate) fn trouble(view: &View) -> Vec<Trouble> {
    let Some(card) = view.card() else {
        return replacement(view).map(|listed| new_device(view, listed)).into_iter().collect();
    };
    let stream = view.readings.as_ref().filter(|readings| readings.running());
    let stream = stream.and_then(|readings| readings.counters.as_ref());
    let mut lines = quirks(card);
    if stream.is_none() {
        lines.extend(shared_clock(card));
    }
    if let Some(stream) = stream {
        lines.extend(effects(card, stream));
        lines.extend((!stream.info.realtime).then(|| warning(NOT_REALTIME.to_owned())));
    }
    lines
}

/// What `action` of a line of [trouble] asks of the card of `view`.
pub(crate) fn act(view: &View, action: &'static str) -> Option<Asked> {
    if action != USE_NEW {
        return None;
    }
    replacement(view).map(|listed| Asked::Act(Act::Bind(listed.key.clone())))
}

/// A line without a button.
fn warning(text: String) -> Trouble {
    Trouble { tone: Tone::Warn, text, help: None }
}

/// The device that can stand in for the one that is gone: there, nobody's input, and of the kind this input takes.
fn replacement(view: &View) -> Option<&Listed> {
    if !matches!(view.reached, Some(Ok(Reach::Absent))) {
        return None;
    }
    let place = view.place.as_ref()?.as_ref().ok()?;
    let mut free = place.others().filter(|listed| listed.role.is_none() && place.refuses(listed).is_none());
    free.next()
}

/// The line that offers `listed` in place of the device of `view` that is gone.
fn new_device(view: &View, listed: &Listed) -> Trouble {
    Trouble {
        tone: Tone::Warn,
        text: format!("{} of {} is connected and is no input yet.", listed.name, listed.device),
        help: Some(Help {
            action: USE_NEW,
            label: USE_NEW_LABEL.to_owned(),
            tip: USE_NEW_TIP.to_owned(),
            off: view.waiting.map(|_name| WAITS.to_owned()),
        }),
    }
}

/// What is known of the device that keeps the chosen rate and bits from working: a line each, none while they work.
// The table of quirks says in words alone what each is about, so its text decides.
fn quirks(card: &Card) -> Vec<Trouble> {
    let refused = card.notices.iter().find_map(|notice| match notice {
        NoticeOwned::NotTaken { format } => Some(format),
        _ => None,
    });
    let Some(format) = refused else {
        return Vec::new();
    };
    let known = card.probe.quirks.iter().filter(|quirk| quirk.what.contains(QUIRK_OF_RATES));
    known
        .map(|quirk| warning(format!("This device does not take {}. Known of it: {}.", words::format(format), quirk.what)))
        .collect()
}

/// The device's other inputs and outputs that run at another rate and can keep the chosen one from working.
fn shared_clock(card: &Card) -> impl Iterator<Item = Trouble> {
    card.notices.iter().filter_map(|notice| match notice {
        NoticeOwned::SameDevice { other, rate } => {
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
        AudioInput as _, Container, EffectOwned, FakeEndpoint, FakeInput, Format, HolderOwned, Period, SetupOwned, StreamInfoOwned,
        UMC202HD_ID,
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
        trouble(view).into_iter().map(|line| line.text).collect()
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
    fn a_shared_clock_has_a_line_only_when_it_can_refuse_the_rate() {
        let mut card = card();
        let other = card.state.same_device[0].clone();
        assert_eq!(texts(&up(card.clone())), Vec::<String>::new(), "a clock shared with nothing in use is a detail");
        card.notices = vec![NoticeOwned::SameDevice { other: other.clone(), rate: AT_96K.rate }];
        let lines = texts(&up(card.clone()));
        assert!(lines.len() == 1 && lines[0].contains(&other.name), "it names what is in use: {lines:?}");
        assert_eq!(texts(&streaming(card, "alsa", true)), Vec::<String>::new(), "a stream that runs got its rate");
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
    fn a_thread_that_is_not_realtime_has_a_line_while_it_runs() {
        assert_eq!(texts(&streaming(card(), "alsa", false)), [NOT_REALTIME], "a busy computer can lose samples");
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
        let action = trouble(&view)[0].help.as_ref().expect("a button").action;
        let asked = Some(Asked::Act(Act::Bind("sound:new".to_owned())));
        assert_eq!(act(&view, action), asked, "the one this input takes, not the webcam");
        view.reached = Some(Ok(Reach::Up(Box::new(card()))));
        assert_eq!((texts(&view), act(&view, action)), (Vec::new(), None), "its device is there");
    }
}
