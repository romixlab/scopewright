//! The recording fold: Record and Stop, the take's length, and the card's readings as its API serves them: levels,
//! the clock fitted against the host, the stream and its continuity counters. Live while it records; the last
//! recording's, shaded, after.

use crate::look::{self, row, toned};
use crate::meters;
use crate::notices;
use crate::numbers;
use crate::take;
use crate::view::{Asked, View};
use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, Ui, WidgetInfo, WidgetType, pos2, vec2};
use eventfull_audio_in::{ChannelLevel, ClockFitted, ClockReadingOwned, CountersOwned, InputKind, LevelsOwned, TakeOwned};
use sw_audio_in::meter::{Bar, FLOOR};
use sw_audio_in::{Act, Phase, words};
use ve_dash::Readout;
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};

/// The level marks under the bars, in dBFS.
const MARKS: [f32; 6] = [-90.0, -72.0, -54.0, -36.0, -18.0, 0.0];
/// Height of a level bar, in points.
const BAR_HEIGHT: f32 = 14.0;
/// Width of the numbers beside the bars, in points.
const NUMBERS_WIDTH: f32 = 170.0;
/// The numbers beside a bar, left to right.
const COLUMNS: [&str; 3] = ["peak", "rms", "held"];
/// Height of the clock's plot, in points.
const PLOT_HEIGHT: f32 = 90.0;
/// Width of the stream's queue gauge, in points.
const GAUGE_WIDTH: f32 = 200.0;

/// The recording fold of `view` in `phase`.
pub(crate) fn fold(ui: &mut Ui, view: &View, phase: Phase, asked: &mut Option<Asked>) {
    let readings = view.readings.as_ref().filter(|readings| readings.counters.is_some());
    let running = readings.is_some_and(sw_audio_in::Readings::running);
    let title = match (running, readings) {
        (false, Some(_)) => "Last recording",
        (true, _) | (false, None) => "Recording",
    };
    let header = |ui: &mut Ui| {
        Tip::new(title)
            .text("Record and Stop, and the card's readings while it records, served by its API")
            .show(ui.label(title));
        match readings.and_then(|readings| readings.counters.as_ref()) {
            Some(counters) => {
                if running {
                    ui.badge("recording", Tone::Crit, "The card records into the project");
                }
                ui.label(RichText::new(words::length(counters.frames, counters.info.format.rate)).strong().monospace());
                let kept = readings.and_then(|readings| readings.take.as_ref());
                take::summary(ui, counters, kept, (view.role.as_str(), running));
            }
            None => {
                ui.muted_label("nothing recorded yet");
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(act) = record_or_stop(ui, view, phase, running) {
                *asked = Some(Asked::Act(act));
            }
        });
    };
    look::fold(ui, "recording", false, header, |ui| {
        let Some(readings) = readings else {
            ui.muted_label("Levels, the clock against the host and the stream's counters show here while the card records.");
            return;
        };
        if !running {
            ui.multiply_opacity(look::KEPT_OPACITY);
        }
        if let Some(levels) = &readings.levels {
            self::levels(ui, view, levels);
        }
        if let Some(clock) = &readings.clock {
            self::clock(ui, view, clock);
        }
        if let Some(counters) = &readings.counters {
            stream(ui, counters);
            continuity(ui, counters, readings.take.as_ref());
            if let Some(take) = &readings.take {
                take::strip(ui, take, counters.info.format.rate);
            }
        }
    });
}

/// Record or Stop, as the card stands; the call clicked.
fn record_or_stop(ui: &mut Ui, view: &View, phase: Phase, running: bool) -> Option<Act> {
    if running {
        let stop = ActionButton::new("Stop", "Stops the recording and closes the take")
            .danger()
            .disabled_because(view.waiting.map(waits));
        return ui.add(stop).clicked().then_some(Act::Stop);
    }
    let why = record_why(view, phase);
    let record = ActionButton::new("Record", "Records the card into the project: a new take")
        .primary()
        .disabled_because(why);
    ui.add(record).clicked().then_some(Act::Record)
}

/// Why a request cannot be sent: one waits.
fn waits(_name: &'static str) -> &'static str {
    "A request waits for its answer"
}

/// Why a recording cannot start now, every reason in one sentence each; `None` when it can.
fn record_why(view: &View, phase: Phase) -> Option<String> {
    let Some(card) = view.card() else {
        return Some(match crate::place::unlisted(view) {
            Some(why) => format!("No sound card is listed: {why}"),
            None => "No device is connected for this role: plug it in".to_owned(),
        });
    };
    let mut why = Vec::new();
    if phase == Phase::Probing {
        why.push("The card is being probed: wait for the probe to end.".to_owned());
    }
    if card.format.is_none() {
        why.push("No format is set: pick one under Recording settings.".to_owned());
    }
    for row in notices::rows(view).iter().filter(|row| row.blocks()) {
        why.push(format!("{} ({})", row.main, row.tag));
    }
    if view.waiting.is_some() {
        why.push("A request waits for its answer.".to_owned());
    }
    (!why.is_empty()).then(|| why.join("\n"))
}

/// Each channel's name beside its bar: the driver's, else the input the setup says is wired to it.
fn channel_names(card: &sw_audio_in::Card) -> Vec<String> {
    if !card.probe.channel_names.is_empty() {
        return card.probe.channel_names.clone();
    }
    let input = |kind: InputKind| match kind {
        InputKind::Mic => "Mic",
        InputKind::Line => "Line",
        InputKind::Instrument => "Inst",
        InputKind::NotGiven | InputKind::Unknown(_) => "",
    };
    card.setup.channels.iter().map(|channel| input(channel.input).to_owned()).collect()
}

/// The levels of each channel: a bar of the rms, paler to the peak, a line at the held peak, and the numbers.
fn levels(ui: &mut Ui, view: &View, levels: &LevelsOwned) {
    let t = Tokens::of_ui(ui);
    ui.horizontal(|ui| {
        ui.small("Levels, dBFS");
        ui.small(format!("peak and rms over {}, served by {}'s API", words::millis(levels.window), view.role));
    });
    let names: Vec<String> = view.card().or(view.seen.as_ref()).map(channel_names).unwrap_or_default();
    let mut bars = Rect::NOTHING;
    let mut columns = [0.0; COLUMNS.len()];
    for (at, channel) in levels.channels.iter().enumerate() {
        ui.horizontal(|ui| {
            let name = names
                .get(at)
                .filter(|name| !name.is_empty())
                .map_or_else(|| (at + 1).to_string(), |name| format!("{} {name}", at + 1));
            let (label, _) = ui.allocate_exact_size(vec2(look::NAME_WIDTH, BAR_HEIGHT), Sense::hover());
            ui.painter().text(
                label.left_center(),
                egui::Align2::LEFT_CENTER,
                name,
                egui::TextStyle::Body.resolve(ui.style()),
                t.colors.text,
            );
            let width = (ui.available_width() - NUMBERS_WIDTH).max(BAR_HEIGHT);
            let (rect, bar) = ui.allocate_exact_size(vec2(width, BAR_HEIGHT), Sense::hover());
            bars = bars.union(rect);
            let painter = ui.painter();
            painter.rect_filled(rect, t.radius.s, t.colors.surface_raised);
            let to = |level: f32| rect.left() + rect.width() * ((level.max(FLOOR) - FLOOR) / -FLOOR).clamp(0.0, 1.0);
            let span = |level: f32| Rect::from_min_max(rect.left_top(), pos2(to(level), rect.bottom()));
            let moving = view.bars.as_ref().and_then(|bars| bars.channels().get(at).copied());
            let level = moving.unwrap_or_else(|| Bar::at(channel));
            painter.rect_filled(span(level.peak.get()), t.radius.s, t.colors.accent.gamma_multiply(0.4));
            painter.rect_filled(span(level.rms.get()), t.radius.s, t.colors.accent);
            let held = to(level.held.get());
            painter.vline(held, rect.y_range(), Stroke::new(t.stroke.thick, t.colors.accent));
            painter.vline(rect.right(), rect.y_range(), Stroke::new(t.stroke.thick, t.colors.crit));
            bar.widget_info(|| {
                let name = format!("Level of channel {}", at + 1);
                let mut info = WidgetInfo::labeled(WidgetType::ProgressIndicator, true, name);
                info.value = Some(f64::from(level.peak.get()));
                info
            });
            Tip::new(format!("Level of channel {}", at + 1))
                .text(format!("At full scale: {} samples", words::grouped(channel.full_scale.get())))
                .show(bar);
            columns = level_numbers(ui, at, channel);
        });
    }
    if ui.is_rect_visible(bars) {
        meters::note_drawn(ui.ctx(), &view.role);
    }
    if bars.is_positive() {
        level_marks(ui, bars, columns);
    }
    let full: u64 = levels.channels.iter().map(|channel| channel.full_scale.get()).sum();
    ui.small(format!(
        "At full scale: {} samples. Bar: rms, pale to the peak; line: the highest peak of the last {}.",
        words::grouped(full),
        seconds(levels.hold)
    ));
    ui.add_space(t.space.s);
}

/// The numbers of the channel at `at`, a column each; where each column ends.
fn level_numbers(ui: &mut Ui, at: usize, channel: &ChannelLevel) -> [f32; COLUMNS.len()] {
    let levels = [channel.peak, channel.rms, channel.held];
    let mut ends = [0.0; COLUMNS.len()];
    for ((end, column), level) in ends.iter_mut().zip(COLUMNS).zip(levels) {
        let name = format!("{column} of channel {}", at + 1);
        *end = ui.add(Readout::new(&name, numbers::level(level))).rect.right();
    }
    ends
}

/// The scale under `bars`, and the name of each number under its column, which ends where `columns` says.
fn level_marks(ui: &mut Ui, bars: Rect, columns: [f32; COLUMNS.len()]) {
    let muted = Tokens::of_ui(ui).colors.text_muted;
    let small = egui::TextStyle::Small.resolve(ui.style());
    let (marks, _) = ui.allocate_exact_size(vec2(ui.available_width(), BAR_HEIGHT), Sense::hover());
    for mark in MARKS {
        let at = pos2(bars.left() + bars.width() * (mark - FLOOR) / -FLOOR, marks.center().y);
        let text = words::signed(f64::from(mark), 0);
        ui.painter().text(at, egui::Align2::CENTER_CENTER, text, small.clone(), muted);
    }
    for (name, end) in COLUMNS.into_iter().zip(columns) {
        let at = pos2(end, marks.center().y);
        ui.painter().text(at, egui::Align2::RIGHT_CENTER, name, small.clone(), muted);
    }
}

/// The device's clock against the host's: the fit now, whether it is trusted, and how it got there.
fn clock(ui: &mut Ui, view: &View, clock: &ClockReadingOwned) {
    let t = Tokens::of_ui(ui);
    ui.horizontal(|ui| {
        ui.small("Clock against the host");
        ui.small(format!("fit of device frames to host time, served by {}'s API", view.role));
    });
    let Some(fit) = &clock.estimate else {
        ui.muted_label("Not fitted yet: it needs three blocks with host times apart.");
        return;
    };
    ui.horizontal_wrapped(|ui| {
        clock_numbers(ui, fit);
        if fit.trusted {
            ui.badge("trusted", Tone::Good, "The estimate's error is within the trusted bound");
        } else {
            ui.badge("settling", Tone::Warn, "The estimate's error is still above the trusted bound");
        }
        ui.small(format!("error under {} ppm after {}", eventfull_audio_in::TRUSTED_PPM, seconds(fit.trusted_after)));
    });
    plot(ui, clock);
    ui.add_space(t.space.s);
}

/// The numbers of `fit`, each in a column of its own.
fn clock_numbers(ui: &mut Ui, fit: &ClockFitted) {
    let t = Tokens::of_ui(ui);
    let muted = t.colors.text_muted;
    let error = Readout::new("Clock error", numbers::clock_error(fit.ppm)).size(t.type_scale.title.size);
    Tip::new("Clock error")
        .text("The device's rate against the nominal one, in parts per million")
        .show(ui.add(error));
    ui.label("±");
    let within = Readout::new("Estimate's error", numbers::estimate_error(fit.ppm_error));
    Tip::new("Estimate's error")
        .text("How far the estimate can be off either way, in parts per million")
        .show(ui.add(within));
    ui.muted_label("rate");
    let rate = Readout::new("Fitted rate", numbers::fitted_rate(fit.rate)).color(muted);
    Tip::new("Fitted rate").text("Frames a second by the host's clock").show(ui.add(rate));
    ui.muted_label("· residual");
    let residual = Readout::new("Residual", numbers::residual(fit.residual)).color(muted);
    Tip::new("Residual").text("How far the blocks lie from the fit, rms").show(ui.add(residual));
    ui.muted_label("rms");
}

/// The fit over the stream: the estimate as a line in its error band, the moment it became trusted.
fn plot(ui: &mut Ui, clock: &ClockReadingOwned) {
    let t = Tokens::of_ui(ui);
    let points = &clock.history;
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return;
    };
    let (low, high) = points.iter().fold((f64::MAX, f64::MIN), |(low, high), point| {
        let (ppm, error) = (point.ppm.get(), point.ppm_error.get());
        (low.min(ppm - error), high.max(ppm + error))
    });
    let pad = ((high - low) * 0.1).max(1.0);
    let (low, high) = (low - pad, high + pad);
    let (outer, _) = ui.allocate_exact_size(vec2(ui.available_width(), PLOT_HEIGHT + BAR_HEIGHT), Sense::hover());
    let rect = Rect::from_min_max(
        pos2(outer.left() + look::NAME_WIDTH, outer.top()),
        pos2(outer.right() - NUMBERS_WIDTH, outer.top() + PLOT_HEIGHT),
    );
    let painter = ui.painter();
    painter.rect_filled(rect, t.radius.s, t.colors.surface_raised);
    // spirit-level: allow(exact-units-in-bodies) the plot's width: host nanoseconds as a float, only to place pixels
    let span = last.after.get().max(first.after.get() + 1) as f64;
    // spirit-level: allow(exact-units-in-bodies) a point of the history to a pixel: plain floats are the plot's scale
    let at = |after: u64, ppm: f64| -> Pos2 {
        let x = rect.left() + rect.width() * (after as f64 / span) as f32;
        let y = rect.bottom() - rect.height() * ((ppm - low) / (high - low)) as f32;
        pos2(x, y)
    };
    let band = t.colors.accent.gamma_multiply(0.25);
    for pair in points.windows(2) {
        let [a, b] = pair else {
            continue;
        };
        let quad = vec![
            at(a.after.get(), a.ppm.get() + a.ppm_error.get()),
            at(b.after.get(), b.ppm.get() + b.ppm_error.get()),
            at(b.after.get(), b.ppm.get() - b.ppm_error.get()),
            at(a.after.get(), a.ppm.get() - a.ppm_error.get()),
        ];
        painter.add(egui::Shape::convex_polygon(quad, band, Stroke::NONE));
    }
    let line: Vec<Pos2> = points.iter().map(|point| at(point.after.get(), point.ppm.get())).collect();
    painter.add(egui::Shape::line(line, Stroke::new(t.stroke.thick, t.colors.accent)));
    let small = egui::TextStyle::Small.resolve(ui.style());
    painter.text(
        pos2(rect.left() - t.space.s, rect.top()),
        egui::Align2::RIGHT_TOP,
        words::signed(high, 0),
        small.clone(),
        t.colors.text_muted,
    );
    painter.text(
        pos2(rect.left() - t.space.s, rect.bottom()),
        egui::Align2::RIGHT_BOTTOM,
        words::signed(low, 0),
        small.clone(),
        t.colors.text_muted,
    );
    let below = rect.bottom() + BAR_HEIGHT / 2.0;
    painter.text(pos2(rect.left(), below), egui::Align2::LEFT_CENTER, "0:00", small.clone(), t.colors.text_muted);
    painter.text(
        pos2(rect.right(), below),
        egui::Align2::RIGHT_CENTER,
        clock_time(last.after),
        small.clone(),
        t.colors.text_muted,
    );
    if let Some(since) = clock.trusted_since {
        let x = at(since.get().min(last.after.get()), low).x;
        painter.vline(x, rect.y_range(), Stroke::new(t.stroke.thin, t.colors.text_muted));
        let text = format!("{} trusted from here", clock_time(since));
        painter.text(pos2(x, below), egui::Align2::CENTER_CENTER, text, small.clone(), t.colors.text_muted);
    }
    legend(ui, pos2(rect.right() + t.space.m, rect.top() + t.space.s), band);
}

/// The plot's legend at `legend`: the estimate's line and the band of its error in `band`.
fn legend(ui: &Ui, legend: Pos2, band: Color32) {
    let t = Tokens::of_ui(ui);
    let painter = ui.painter();
    let small = egui::TextStyle::Small.resolve(ui.style());
    painter.hline(legend.x..=legend.x + t.space.m, legend.y, Stroke::new(t.stroke.thick, t.colors.accent));
    painter.text(
        pos2(legend.x + t.space.l, legend.y),
        egui::Align2::LEFT_CENTER,
        "estimate, ppm",
        small.clone(),
        t.colors.text_muted,
    );
    let swatch = Rect::from_center_size(pos2(legend.x + t.space.m / 2.0, legend.y + BAR_HEIGHT * 1.5), vec2(t.space.m, t.space.s));
    painter.rect_filled(swatch, 0.0, band);
    painter.text(
        pos2(legend.x + t.space.l, swatch.center().y),
        egui::Align2::LEFT_CENTER,
        "± its error",
        small,
        t.colors.text_muted,
    );
}

/// The stream as the backend reports it: its buffer and period, position, thread.
fn stream(ui: &mut Ui, counters: &CountersOwned) {
    let t = Tokens::of_ui(ui);
    let info = &counters.info;
    let rate = u64::from(info.format.rate.get());
    ui.horizontal(|ui| {
        ui.small("Stream");
        ui.small(format!("what {} reports, from the stream", info.backend));
    });
    // spirit-level: allow(exact-units-in-bodies) the period in whole frames at the stream's rate, for the words
    let period_frames = info.period.get() * rate / 1_000_000_000;
    row(ui, "Buffer", |ui| {
        let buffer = u64::from(info.buffer.get());
        let buffer_span = exact_units::Nanos::new(buffer * 1_000_000_000 / rate.max(1));
        ui.label(format!(
            "{} frames, {} · period {} frames, {}",
            words::grouped(buffer),
            words::millis(buffer_span),
            words::grouped(period_frames),
            words::millis(info.period)
        ));
        if let Some(queued) = counters.queued {
            let share = queued.get() as f32 / info.buffer.get().max(1) as f32;
            let (rect, gauge) = ui.allocate_exact_size(vec2(GAUGE_WIDTH, BAR_HEIGHT * 0.7), Sense::hover());
            ui.painter().rect_filled(rect, t.radius.s, t.colors.surface_raised);
            let fill = Rect::from_min_max(rect.left_top(), pos2(rect.left() + rect.width() * share.clamp(0.0, 1.0), rect.bottom()));
            ui.painter().rect_filled(fill, t.radius.s, t.colors.accent);
            Tip::new("Queue")
                .text(format!("{} frames queued in the device's buffer", words::grouped(u64::from(queued.get()))))
                .show(gauge);
            ui.add(Readout::new("Queue of the buffer", numbers::queue(queued, info.buffer)));
        }
    });
    row(ui, "Position", |ui| {
        let offset = counters.start_offset.map_or(0, |offset| offset.get());
        let offset = format!("· start offset {} frames", words::grouped(offset));
        match counters.position {
            Some(at) => {
                ui.label("frame");
                ui.add(Readout::new("Position", numbers::position(at)));
                ui.label(offset);
            }
            None => {
                ui.label(format!("frame not reported {offset}"));
            }
        }
    });
    row(ui, "Thread", |ui| {
        let thread = if info.realtime {
            "realtime"
        } else {
            "not realtime: the system did not raise it"
        };
        ui.label(format!("{thread} · {}", info.backend));
    });
    ui.add_space(t.space.s);
}

/// The continuity counters of `take`, from the stream's events and block flags; a counter above 0 in warning.
fn continuity(ui: &mut Ui, counters: &CountersOwned, take: Option<&TakeOwned>) {
    let t = Tokens::of_ui(ui);
    ui.horizontal(|ui| {
        ui.small("Continuity");
        let of = take.map_or_else(|| "counted since Record".to_owned(), |take| format!("of take {}", take.number.get()));
        ui.small(format!("{of}, from the stream's events and block flags"));
    });
    let cells: [(u64, &str); 8] = [
        (counters.gaps_flagged.get(), "gaps the device flagged"),
        (counters.frames_lost.get(), "frames lost"),
        (counters.overruns.get(), "overruns"),
        (counters.stalls.get(), "stalls, no data 2 periods"),
        (counters.padding_marks.get(), "padding marks"),
        (counters.events_lost.get(), "events lost, queue full"),
        (counters.silent_blocks.get(), "silent buffers"),
        (counters.timestamp_errors.get(), "timestamp errors"),
    ];
    egui::Grid::new("audio-input-continuity")
        .num_columns(4)
        .min_col_width((ui.available_width() / 4.0 - t.space.m).max(0.0))
        .show(ui, |ui| {
            for (at, (count, what)) in cells.iter().enumerate() {
                ui.vertical(|ui| {
                    let number = RichText::new(words::grouped(*count)).monospace();
                    if *count == 0 {
                        ui.label(number);
                    } else {
                        toned(ui, Tone::Warn, number);
                    }
                    ui.small(*what);
                });
                if at % 4 == 3 {
                    ui.end_row();
                }
            }
        });
}

/// A span in whole seconds, or tenths below ten: `150 s`, `3 s`, `2.5 s`.
fn seconds(span: exact_units::Nanos<u64>) -> String {
    // spirit-level: allow(exact-units-in-bodies) the digits of the span in seconds, for the words
    let seconds = span.get() as f64 / 1e9;
    // spirit-level: allow(exact-units-in-bodies) tenths only below ten seconds, where they still say something
    if seconds >= 10.0 || seconds.fract() == 0.0 {
        format!("{seconds:.0} s")
    } else {
        format!("{seconds:.1} s")
    }
}

/// A host time since the first block as minutes and seconds: `2:30`.
fn clock_time(since: exact_units::Nanos<u64>) -> String {
    // spirit-level: allow(exact-units-in-bodies) whole seconds of the span, for the words
    let seconds = since.get() / 1_000_000_000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
