//! The notices fold: what the card says a person must know, each a row with its tag, its tone, what it means and
//! what to do, a button to the system's settings page where one helps; and, while the role has no device, what the
//! panel itself knows: the endpoint it waits for and how the last recording ended.

use crate::look;
use crate::system::{self, Page};
use crate::view::{Asked, View};
use egui::{Frame, Margin, RichText, Ui};
use eventfull_audio_in::{EventOwned, NoticeOwned, Rate, StopCauseOwned, TakeOwned};
use exact_units::{Count, Nanos, units};
use sw_audio_in::{Card, Phase, words};
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};

/// One notice as the panel shows it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Row {
    /// Its tag: `gain`, `held`, `privacy`.
    pub tag: &'static str,
    /// Critical when it keeps a recording from starting or ended one, else a warning.
    pub tone: Tone,
    /// What it means, a sentence.
    pub main: String,
    /// What to do about it.
    pub then: String,
    /// The settings page that helps, if one does.
    pub page: Option<Page>,
    /// Why its page cannot be opened from here; `None` where it can.
    pub closed: Option<&'static str>,
}

impl Row {
    /// Whether it keeps a recording from starting.
    pub fn blocks(&self) -> bool {
        self.tone == Tone::Crit && self.tag != "stopped"
    }
}

/// The rows of `view`: the card's notices while it is connected, what the panel knows while it is not; and how the
/// last recording ended when the device ended it.
pub(crate) fn rows(view: &View) -> Vec<Row> {
    let take = view.readings.as_ref().and_then(|readings| readings.take.as_ref());
    let mut rows = match (view.card(), view.seen.as_ref()) {
        (Some(card), _) => card.notices.iter().map(|notice| row(notice, card, take)).collect(),
        (None, Some(seen)) => vec![absent(seen, &view.role)],
        (None, None) => Vec::new(),
    };
    let told = rows.iter().any(|row| row.tag == "stopped");
    if let Some(counters) = view.readings.as_ref().and_then(|readings| readings.counters.as_ref())
        && let Some(cause) = &counters.stopped
        && *cause != StopCauseOwned::Caller
        && !told
    {
        let at = counters.position.map_or(counters.frames.get(), |position| position.get());
        let length = words::length(counters.frames, counters.info.format.rate);
        rows.push(Row {
            tag: "stopped",
            tone: Tone::Crit,
            main: format!("The stream stopped at frame {}: {}.", words::grouped(at), stop_cause(cause)),
            then: take.map_or_else(
                || format!("At {length}. The take is closed and kept up to that frame; Record starts a new take once the device is back."),
                |take| {
                    let (number, next) = (take.number.get(), take.number.get().saturating_add(1));
                    format!(
                        "At {length}. Take {number} is closed and kept up to that frame; Record starts take {next} once the device is \
                         back."
                    )
                },
            ),
            page: None,
            closed: None,
        });
    }
    rows
}

/// Why a stream stopped, as the notices say it.
pub(crate) fn stop_cause(cause: &StopCauseOwned) -> String {
    match cause {
        StopCauseOwned::Caller => "Stop was asked".to_owned(),
        StopCauseOwned::DeviceGone => "the device went away".to_owned(),
        StopCauseOwned::Invalidated { code } => format!("the system took the stream back (code {code:#x})"),
        StopCauseOwned::Failed { call, code } => format!("{call} failed (code {code:#x})"),
        StopCauseOwned::Unknown(_) => "for a reason of a newer wire revision".to_owned(),
    }
}

/// The row of a role whose device went away: the endpoint it waits for, as last seen.
fn absent(seen: &Card, role: &str) -> Row {
    let endpoint = &seen.probe.endpoint;
    let usb = endpoint.usb.as_ref().map(|usb| words::usb_tail(&usb.to_string()));
    let of = usb.unwrap_or_else(|| endpoint.device.clone());
    Row {
        tag: "absent",
        tone: Tone::Crit,
        main: format!("The endpoint is not connected: {} of {of} is gone.", endpoint.name),
        then: format!("Plug it back in and {role} takes it again as it was; another port is a new identity."),
        page: None,
        closed: None,
    }
}

/// The row of the card's `notice`; what its stream told is placed in `take`.
// spirit-level: allow(function-complexity) one row per notice of the card's contract, a split would scatter them
fn row(notice: &NoticeOwned, card: &Card, take: Option<&TakeOwned>) -> Row {
    let main = sentence(&notice.to_string());
    let closed = system::cannot_open(card.here);
    let row = |tag, tone, then: String, page| Row { tag, tone, main: main.clone(), then, page, closed };
    match notice {
        NoticeOwned::Absent { .. } => row(
            "absent",
            Tone::Crit,
            "Plug it in, or turn it on in the system's sound settings.".to_owned(),
            Some(Page::Sound),
        ),
        NoticeOwned::Gain { hardware: true, .. } => row(
            "gain",
            Tone::Warn,
            "Set to 0 dB under Recording settings; the system's sound settings show the same level.".to_owned(),
            Some(Page::Sound),
        ),
        NoticeOwned::Gain { hardware: false, .. } => row(
            "gain",
            Tone::Warn,
            "The system scales in software, which this exclusive stream bypasses; set it to 0 dB to match.".to_owned(),
            Some(Page::Sound),
        ),
        NoticeOwned::Muted => row(
            "muted",
            Tone::Warn,
            "Unmute under Recording settings, or in the system's sound settings.".to_owned(),
            Some(Page::Sound),
        ),
        NoticeOwned::Held { .. } => row(
            "held",
            Tone::Crit,
            "Close the program. The notice goes when the system reports its session ended.".to_owned(),
            None,
        ),
        NoticeOwned::ConsentDenied => row(
            "privacy",
            Tone::Crit,
            "Settings › Privacy & security › Microphone › Let desktop apps access your microphone.".to_owned(),
            Some(Page::Privacy),
        ),
        NoticeOwned::ConsentUnreadable => row(
            "privacy",
            Tone::Warn,
            "The system did not say whether desktop programs may use the microphone: a recording may be silent.".to_owned(),
            Some(Page::Privacy),
        ),
        NoticeOwned::SameDevice { other, .. } => {
            let rate = other.shared_rate.map_or_else(|| "its rate".to_owned(), words::rate);
            row("clock", Tone::Warn, format!("Stop the playback on {}, or record at {rate}.", other.name), None)
        }
        NoticeOwned::NotTaken { .. } => {
            let then = format!("Pick one of the {} formats the device took, or probe again.", card.probe.formats.len());
            row("format", Tone::Crit, then, None)
        }
        NoticeOwned::Stream { event } => stream(event, main, card.format.map(|format| format.rate), take),
        NoticeOwned::Changed { .. } => row("changed", Tone::Warn, "The card is probed again once the stream closes.".to_owned(), None),
        NoticeOwned::Reserved { .. } => row(
            "reserved",
            Tone::Neutral,
            "A recording asks it to let go, and gives the card back when it stops.".to_owned(),
            None,
        ),
        NoticeOwned::Unknown(_) => row("notice", Tone::Warn, "This app does not know this notice yet.".to_owned(), None),
    }
}

/// The row of a running stream's `event`, its place told at `rate` when known: where `take` marks it, else where the
/// device stood.
fn stream(event: &EventOwned, main: String, rate: Option<Rate>, take: Option<&TakeOwned>) -> Row {
    let marked = take.and_then(|take| take.marks.iter().rev().find(|mark| mark.event == *event)).map(|mark| mark.at);
    let stood = match event {
        EventOwned::Discontinuity { at, .. } | EventOwned::Overrun { at, .. } | EventOwned::Padding { at, .. } => {
            Some(Count::new(at.get()))
        }
        _ => None,
    };
    let place = rate.zip(marked.or(stood)).map(|(rate, at)| (rate, words::length(at, rate)));
    let at = place.as_ref().map(|(_, at)| format!("At {at}. ")).unwrap_or_default();
    let goes_on = format!("{at}The take is marked there; the recording goes on.");
    let (tag, tone, then) = match event {
        EventOwned::Discontinuity { lost, .. } => ("gap", Tone::Warn, gap(*lost, place.as_ref())),
        EventOwned::Overrun { .. } => ("overrun", Tone::Warn, goes_on),
        EventOwned::Stalled { .. } => ("stall", Tone::Warn, goes_on),
        EventOwned::StateChanged { .. } => {
            let from = place.map_or_else(|| "From there".to_owned(), |(_, at)| format!("From {at} on"));
            ("gain", Tone::Warn, format!("{from} the device scales the samples differently."))
        }
        EventOwned::EventsLost { .. } => ("lost", Tone::Warn, "Some of the stream's events were not kept.".to_owned()),
        EventOwned::Padding { .. } => ("padding", Tone::Warn, goes_on),
        EventOwned::Stopped { .. } => ("stopped", Tone::Crit, "The take is closed and kept up to there.".to_owned()),
        EventOwned::Started { .. } | EventOwned::StartOffset { .. } | EventOwned::Unknown(_) => ("stream", Tone::Warn, goes_on),
    };
    Row { tag, tone, main, then, page: None, closed: None }
}

/// What a gap of `lost` frames at `place` means: where, how long, and that the take keeps it.
fn gap(lost: Option<Count<units::Frame, u64>>, place: Option<&(Rate, String)>) -> String {
    let keeps = "The take keeps a gap there; time after it stays right.";
    let Some((rate, at)) = place else {
        return keeps.to_owned();
    };
    let span = lost.map(|lost| Nanos::new(lost.get().saturating_mul(1_000_000_000) / u64::from(rate.get()).max(1)));
    let long = span.map(|span| format!(", {}", words::millis(span))).unwrap_or_default();
    format!("At {at}{long}. {keeps}")
}

/// `text` as a sentence: its first letter in capitals, a full stop at its end.
fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    let mut out: String = chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default();
    if !out.ends_with('.') {
        out.push('.');
    }
    out
}

/// What the fold's title says of `rows`: which keep a recording from starting, or that it goes on.
fn summary(rows: &[Row], phase: Phase) -> String {
    let blocking = rows.iter().filter(|row| row.blocks()).count();
    match (rows.len(), blocking) {
        (0, _) => String::new(),
        (_, 0) if phase == Phase::Recording => {
            if rows.iter().all(|row| row.tag == "gap" || row.tag == "gain") {
                "the recording goes on; the take marks them".to_owned()
            } else {
                "the recording goes on".to_owned()
            }
        }
        (_, 0) => "none keeps a recording from starting".to_owned(),
        (2, 2) => "both keep a recording from starting".to_owned(),
        (_, 1) => "1 keeps a recording from starting".to_owned(),
        (_, many) => format!("{many} keep a recording from starting"),
    }
}

/// The notices fold.
pub(crate) fn fold(ui: &mut Ui, rows: &[Row], phase: Phase, asked: &mut Option<Asked>) {
    let summary = summary(rows, phase);
    let title = format!("Notices ({})", rows.len());
    let about = "What scales, mutes, holds or limits the input, and what happened to a recording";
    look::fold(
        ui,
        "notices",
        false,
        |ui| look::title(ui, &title, &summary, about),
        |ui| {
            if rows.is_empty() {
                Tip::new("No notices")
                    .text("Nothing scales, mutes, holds or limits this input now")
                    .show(ui.muted_label("No notices: the card records as it is set."));
            }
            for row in rows {
                if let Some(page) = notice(ui, row) {
                    *asked = Some(Asked::Open(page));
                }
            }
        },
    );
}

/// Room a notice row keeps at its right for its settings button, in points.
const BUTTON_ROOM: f32 = 170.0;
/// Narrowest a notice's text gets, in points.
const TEXT_MIN: f32 = 160.0;

/// Draws `row`; the settings page asked for, if its button was clicked.
fn notice(ui: &mut Ui, row: &Row) -> Option<Page> {
    let t = Tokens::of_ui(ui);
    let base = row.tone.color(&t);
    let ink = t.legible(base, ui.visuals().panel_fill);
    let margin = Margin {
        left: (t.space.s + t.space.xs) as i8,
        right: t.space.s as i8,
        top: t.space.xs as i8,
        bottom: t.space.xs as i8,
    };
    let mut opened = None;
    let shown = Frame::new().fill(base.gamma_multiply(0.12)).inner_margin(margin).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.badge(
                row.tag,
                row.tone,
                if row.blocks() {
                    "Keeps a recording from starting"
                } else {
                    "A warning"
                },
            );
            let room = if row.page.is_some() { BUTTON_ROOM } else { 0.0 };
            ui.vertical(|ui| {
                ui.set_max_width((ui.available_width() - room).max(TEXT_MIN));
                ui.label(RichText::new(row.main.as_str()).color(ink));
                ui.label(RichText::new(row.then.as_str()).small().color(t.colors.text_muted));
            });
            if let Some(page) = row.page {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let open = ActionButton::new(page.button(), format!("Opens {} in the system's settings", page.uri()))
                        .disabled_because(row.closed);
                    if ui.add(open).clicked() {
                        opened = Some(page);
                    }
                });
            }
        });
    });
    let rect = shown.response.rect;
    ui.painter().rect_filled(
        egui::Rect::from_min_max(rect.left_top(), egui::pos2(rect.left() + t.stroke.thick, rect.bottom())),
        0.0,
        base,
    );
    ui.add_space(t.space.xs);
    opened
}
