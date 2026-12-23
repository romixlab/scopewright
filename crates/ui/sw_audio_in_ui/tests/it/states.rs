//! The seven states of the design (`prj/P2482-scopewright/design/audio-input-ui/`), each drawn from the fake card as
//! its API reads and readings as a recording of the UMC202HD serves them, with the times fixed: no card, idle,
//! probing, recording clean, recording with notices, device gone, blocked.

use super::{AT_96K, Bench, SIZE, blocked, db, turned_down};
use egui_kittest::Harness;
use eventfull_audio_in::{
    ChannelLevel, ChannelSetupOwned, ClockFitted, ClockPoint, ClockReadingOwned, CountersOwned, EventOwned, FakeEndpoint, InputKind,
    LevelsOwned, NoticeOwned, ProbeCause, Probed, SessionOwned, SessionState, StopCauseOwned, StreamInfoOwned, TakeOwned, VolumeOwned,
};
use exact_units::{Count, Fixed, Index, Nanos};
use sw_audio_in::place::{Listed, Place};
use sw_audio_in::{Act, Card, Reach, Readings};
use sw_audio_in_ui::{Form, View, draw};

/// When the kept probe was taken: 20 Dec 2026, 14:02:11 UTC.
const TAKEN: Nanos<u64> = Nanos::new(1_797_775_331_000_000_000);

/// Frames a second of the takes.
const RATE: u64 = 96_000;

/// A snapshot of `view` in `theme`, drawn as the panel draws it, named `name` and the theme.
fn snapshot(name: &str, view: View, theme: egui::Theme) {
    let form = view.card().or(view.seen.as_ref()).map(Form::of).unwrap_or_default();
    let mut h = Harness::builder().with_size(SIZE).wgpu().build_ui_state(
        |ui, (view, form): &mut (View, Form)| {
            draw(ui, view, form);
        },
        (view, form),
    );
    ve_theme::setup(&h.ctx);
    h.ctx.set_theme(theme);
    h.run_steps(4);
    let shade = match theme {
        egui::Theme::Dark => "dark",
        egui::Theme::Light => "light",
    };
    h.snapshot_options(format!("{name}_{shade}"), &sw_ui_testkit::snapshot_options());
}

/// The card of `endpoint` with 96 kHz set and the hardware set up as on the bench, its probe taken at [`TAKEN`].
pub(crate) fn card_of(endpoint: FakeEndpoint) -> Card {
    let bench = Bench::new(endpoint);
    bench.act(Act::Format(Some(AT_96K)));
    let line = ChannelSetupOwned {
        input: InputKind::Line,
        gain: Some(db(12.0)),
        phantom: Some(false),
        pad: None,
        note: "piezo on bracket A, knob at 2 o'clock".to_owned(),
    };
    let inst = ChannelSetupOwned {
        input: InputKind::Instrument,
        phantom: Some(false),
        ..ChannelSetupOwned::default()
    };
    bench.act(Act::Setup(eventfull_audio_in::SetupOwned { channels: vec![line, inst] }));
    let mut card = bench.card();
    card.probed = Some(Probed { taken: TAKEN, cause: ProbeCause::First, count: Count::new(1) });
    card
}

/// The UMC202HD turned down to −12 dB while firefox.exe plays on its output at 48 kHz.
fn idle_card() -> Card {
    let mut endpoint = turned_down();
    for other in &mut endpoint.state.same_device {
        other.sessions = vec![SessionOwned {
            process: 4711,
            name: "firefox.exe".to_owned(),
            state: SessionState::Active,
        }];
    }
    card_of(endpoint)
}

/// The role on the endpoint of `card`, labelled "bench mic", beside a webcam's microphone; `present` while it is there.
fn place(card: &Card, present: bool) -> Place {
    let endpoint = &card.probe.endpoint;
    let bound = Listed {
        key: format!("sound:{}", endpoint.id),
        device: endpoint.device.clone(),
        name: endpoint.name.clone(),
        present,
        label: Some("bench mic".to_owned()),
        role: present.then(|| "audio0".to_owned()),
    };
    let webcam = Listed {
        key: "sound:webcam".to_owned(),
        device: "HD Webcam".to_owned(),
        name: "Microphone".to_owned(),
        present: true,
        label: None,
        role: None,
    };
    Place {
        role: "audio0".to_owned(),
        takes: Some(endpoint.device.clone()),
        endpoints: vec![bound, webcam],
        unlisted: None,
    }
}

/// A view of `card` connected.
pub(crate) fn up(card: Card) -> View {
    View {
        role: "audio0".to_owned(),
        place: Some(Ok(place(&card, true))),
        seen: Some(card.clone()),
        reached: Some(Ok(Reach::Up(Box::new(card)))),
        ..View::default()
    }
}

/// A view of the role without its device, `seen` kept.
pub(crate) fn gone(seen: Card) -> View {
    View {
        role: "audio0".to_owned(),
        place: Some(Ok(place(&seen, false))),
        seen: Some(seen),
        reached: Some(Ok(Reach::Absent)),
        ..View::default()
    }
}

/// A ppm.
pub(crate) fn ppm(value: f64) -> eventfull_audio_in::Ppm {
    Fixed::try_new(value).expect("finite")
}

/// Readings of a take of `frames` at 96 kHz, every counter 0, stopped by `stopped` when it ended.
pub(crate) fn readings(frames: u64, stopped: Option<StopCauseOwned>) -> Readings {
    let seconds = frames / RATE;
    let level = |value: f32| Fixed::try_new(value).expect("finite");
    let levels = LevelsOwned {
        at: Index::new(frames),
        window: Nanos::new(100_000_000),
        hold: Nanos::new(3_000_000_000),
        channels: vec![
            ChannelLevel {
                peak: level(-8.4),
                rms: level(-23.1),
                held: level(-6.1),
                full_scale: Count::new(0),
            },
            ChannelLevel {
                peak: level(-88.2),
                rms: level(-96.5),
                held: level(-86.0),
                full_scale: Count::new(0),
            },
        ],
    };
    let history = (0..=20u64)
        .map(|step| {
            let after = seconds * step / 20;
            let settle = 1.0 / (1.0 + step as f64);
            ClockPoint {
                after: Nanos::new(after * 1_000_000_000),
                ppm: ppm(-192.2 + 40.0 * settle),
                ppm_error: ppm(5.8 + 60.0 * settle),
            }
        })
        .collect();
    let clock = ClockReadingOwned {
        nominal: Fixed::new(96_000),
        estimate: Some(ClockFitted {
            rate: Fixed::try_new(95_981.55).expect("finite"),
            ppm: ppm(-192.2),
            ppm_error: ppm(5.8),
            residual: Nanos::new(289_000),
            trusted_after: Nanos::new(150_000_000_000),
            trusted: true,
        }),
        trusted_since: Some(Nanos::new(150_000_000_000)),
        history,
    };
    let counters = CountersOwned {
        info: StreamInfoOwned {
            endpoint: "fake:umc202hd".to_owned(),
            format: AT_96K,
            period: Nanos::new(10_000_000),
            buffer: Count::new(1_920),
            backend: "wasapi exclusive".to_owned(),
            realtime: true,
        },
        started: Some(Nanos::new(0)),
        blocks: Count::new(frames / 960),
        frames: Count::new(frames),
        position: Some(Index::new(frames)),
        start_offset: Some(Count::new(0)),
        queued: Some(Count::new(710)),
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
        stopped,
    };
    Readings {
        levels: Some(levels),
        counters: Some(counters),
        clock: Some(clock),
        take: Some(take(frames, &[])),
    }
}

/// Take 3 of `frames`, its sealed data at the size a piezo's take packs to, marked with `marks`, each at its frame.
fn take(frames: u64, marks: &[(u64, EventOwned)]) -> TakeOwned {
    let mut take = TakeOwned::new(Count::new(3));
    take.length = Count::new(frames);
    take.stored = Count::new(frames * 465 / 100);
    for (at, event) in marks {
        assert!(take.mark(Count::new(*at), event), "a person must know of it");
    }
    take
}

#[test]
fn no_card() {
    snapshot("01_no_card", gone(card_of(FakeEndpoint::umc202hd())), egui::Theme::Dark);
}

#[test]
fn card_idle() {
    snapshot("02_card_idle", up(idle_card()), egui::Theme::Dark);
}

#[test]
fn card_idle_light() {
    snapshot("02_card_idle", up(idle_card()), egui::Theme::Light);
}

#[test]
fn probing() {
    let view = View {
        probing: Some(3.0),
        waiting: Some("audio-in.probe"),
        ..up(idle_card())
    };
    snapshot("03_probing", view, egui::Theme::Dark);
}

#[test]
fn recording_clean() {
    let view = View {
        readings: Some(readings(28_800_000, None)),
        ..up(card_of(FakeEndpoint::umc202hd()))
    };
    snapshot("04_recording_clean", view, egui::Theme::Dark);
}

#[test]
fn recording_with_notices() {
    let mut card = card_of(FakeEndpoint::umc202hd());
    let volume = VolumeOwned {
        master: db(-6.0),
        scalar: Fixed::try_new(0.5).expect("finite"),
        channels: vec![db(-6.0); 2],
    };
    card.state.volume = Some(volume.clone());
    let turned = EventOwned::StateChanged { volume, mute: false };
    card.notices.push(NoticeOwned::Stream { event: turned.clone() });
    let gap = EventOwned::Discontinuity {
        at: Index::new(23_040_000),
        lost: Some(Count::new(960)),
        flagged: true,
    };
    card.notices.push(NoticeOwned::Stream { event: gap.clone() });
    let mut readings = readings(28_800_000, None);
    readings.take = Some(take(28_800_000, &[(15_465_600, turned), (23_040_000, gap)]));
    if let Some(counters) = &mut readings.counters {
        counters.gaps = Count::new(1);
        counters.gaps_flagged = Count::new(1);
        counters.frames_lost = Count::new(960);
        counters.state_changes = Count::new(1);
    }
    snapshot("05_recording_notices", View { readings: Some(readings), ..up(card) }, egui::Theme::Dark);
}

#[test]
fn device_gone() {
    let mut readings = readings(18_007_680, Some(StopCauseOwned::DeviceGone));
    let stop = EventOwned::Stopped { cause: StopCauseOwned::DeviceGone };
    readings.take = Some(take(18_007_680, &[(18_007_680, stop)]));
    let view = View {
        readings: Some(readings),
        ..gone(card_of(FakeEndpoint::umc202hd()))
    };
    snapshot("06_device_gone", view, egui::Theme::Dark);
}

#[test]
fn blocked_card() {
    snapshot("07_blocked", up(card_of(blocked())), egui::Theme::Dark);
}
