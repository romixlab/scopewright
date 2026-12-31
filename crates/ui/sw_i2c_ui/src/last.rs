//! What was sent on the bus, newest first, whoever sent it: the person, an agent or a script (I2C-4). It comes from
//! the bus's I2C lane, so the transactions of an older project are there too.
//!
//! Missing: who sent a transaction, which the lane does not say.

use crate::bus::TileBus;
use crate::draft::{self, spelled};
use crate::lane::{self, News, Seen};
use crate::line::OneLine;
use crate::named;
use crate::sent::{Run, SentLine, SentLines, Timer};
use egui::{Align, Button, Context, Label, Layout, Rect, RichText, Role, ScrollArea, Sense, Stroke, TextStyle, Ui, UiBuilder, vec2};
use sw_api::sw_items::i2c::{I2cCallOwned, I2cOutcomeOwned, I2cPartOwned};
use sw_api::sw_library_api::I2cTransactionOwned;
use sw_api::sw_session_api::ChangeKind;
use sw_i2c::ChipAddress;
use sw_i2c::bench::RegisterTimer;
use sw_i2c::sent::again;
use sw_i2c::text::bytes_text;
use sw_item_text::{ItemText as _, i2c_outcome_text};
use sw_panels::{Changes, Failed, bus_source, clock};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use ve_theme::{Tip, Tone, UiExt as _, props};
use ww_si::Millis;

/// How many lines show before the fold.
const SHOWN: usize = 8;
/// Height of the list under the fold, in points.
const FOLD_HEIGHT: f32 = 240.0;
/// How long after a look that failed the next one is due.
const AGAIN: Millis<u32> = Millis::new(2_000);

/// What the tile keeps between frames for it.
#[derive(Default)]
pub(crate) struct LastSent {
    /// The looks at the lane; made in the first frame.
    feed: Option<Feed<News, Failed, Changes>>,
    /// How far each track was read; `None` before the first look.
    seen: Option<Vec<Seen>>,
    lines: SentLines,
    timers: Vec<Timer>,
    /// Why the last look failed.
    failed: Option<String>,
}

/// Whether a change of `kind` can bring a transaction, or take one away.
const fn shows(kind: &ChangeKind) -> bool {
    matches!(kind, ChangeKind::Items { .. } | ChangeKind::Tapes | ChangeKind::Sessions | ChangeKind::Gap)
}

impl LastSent {
    /// Draws it. A click puts a transaction into `line` and sends it again.
    pub(crate) fn ui(&mut self, ui: &mut Ui, bus: &mut TileBus, line: &mut OneLine) {
        if let Some(why) = &self.failed {
            props::notice(ui, Tone::Crit, format!("The last transactions cannot be read: {why}"));
        }
        if self.lines.lines().is_empty() {
            let text = if self.seen.is_some() {
                "Nothing was sent yet."
            } else {
                "Reading what was sent."
            };
            ui.muted_label(text);
            return;
        }
        let why = line.busy(bus);
        if let Some(clicked) = self.list(ui, bus, why.as_deref()) {
            line.put(&clicked);
            line.send(bus);
        }
        if self.lines.is_cut() {
            ui.muted_label("Older transactions are on the timeline.");
        }
    }

    /// Looks at the lane again when it changed, and takes what came of it.
    pub(crate) fn follow(&mut self, ctx: &Context, bus: &mut TileBus) {
        // the first look waits for the timers, so that their reads do not take the room of the others
        let Some(timers) = timers(bus) else { return };
        if timers != self.timers {
            self.lines.regroup(&timers);
            self.timers = timers;
        }
        let source = match bus_source(bus.bus().role(), bus.bus().path()) {
            Ok(source) => source,
            Err(why) => {
                self.failed = Some(why);
                return;
            }
        };
        let api = bus.api();
        let feed = self.feed.get_or_insert_with(|| sw_panels::following(api.clone(), shows));
        let seen = &self.seen;
        let look = || {
            let seen = seen.clone().unwrap_or_default();
            sw_panels::run(api, Spec::read("i2c.lane"), move |api| lane::look(api, source.clone(), seen.clone()))
        };
        let came = feed.poll(ctx, look);
        let failed = sw_panels::failed_read(feed, ctx, AGAIN);
        for news in came {
            match news {
                Ok(news) => {
                    if news.is_behind {
                        feed.read_within(ctx, Millis::<u32>::new(0).into());
                    }
                    self.failed = None;
                    if news.is_cut {
                        self.lines.cut();
                    }
                    self.lines.keep_tracks(|track| news.seen.iter().any(|seen| seen.track == track));
                    self.lines.take(news.moved, &self.timers);
                    self.seen = Some(news.seen);
                }
                Err(failure) => self.failed = Some(failure.to_string()),
            }
        }
        if failed.is_some() {
            self.failed = failed;
        }
    }

    /// The lines, the newest [SHOWN] first and the others under a fold; the transaction that was clicked. `why` says why
    /// none can be sent.
    fn list(&self, ui: &mut Ui, bus: &mut TileBus, why: Option<&str>) -> Option<I2cTransactionOwned> {
        let lines = self.lines.lines();
        let mut clicked = None;
        for (line, at) in lines.iter().rev().zip(1..=SHOWN) {
            clicked = row(ui, (line, at), bus, why).or(clicked);
        }
        let older = lines.len().saturating_sub(SHOWN);
        if older == 0 {
            return clicked;
        }
        let title = if older == 1 {
            "1 older one".to_owned()
        } else {
            format!("{older} older ones")
        };
        let (header, _) = ve_basics::fold_rest(ui, "i2c-last-older", title, |ui| {
            let height = row_height(ui);
            ScrollArea::vertical()
                .id_salt("i2c-last-older-rows")
                .max_height(FOLD_HEIGHT)
                .auto_shrink([false, true])
                .show_rows(ui, height, older, |ui, range| {
                    let shown = lines.iter().rev().zip(1..).skip(SHOWN + range.start).take(range.len());
                    for (line, at) in shown {
                        clicked = row(ui, (line, at), bus, why).or(clicked.take());
                    }
                });
        });
        Tip::new("Older ones").text("Shows the transactions before these").show(header);
        clicked
    }
}

/// The registers the bus's file has a timer for; `None` while the file or a map of theirs is on its way.
fn timers(bus: &mut TileBus) -> Option<Vec<Timer>> {
    let Some(file) = bus.file() else {
        // without a file there is no timer
        return bus.file_failure().map(|_why| Vec::new());
    };
    let map_of = |timer: &RegisterTimer| file.chip(ChipAddress::seven(timer.address)?)?.map.clone();
    let of_a_map = file.timers.iter().filter_map(|timer| Some((timer.clone(), map_of(timer)?)));
    let of_a_map: Vec<_> = of_a_map.collect();
    let mut timers = Vec::new();
    for (timer, map) in of_a_map {
        // a map that cannot be read names no register
        let Ok(map) = bus.map(&map)? else { continue };
        if let Some(register) = map.named(&timer.register) {
            timers.push(Timer {
                address: timer.address,
                pointer: map.pointer(register),
                every: timer.every,
            });
        }
    }
    Some(timers)
}

/// Room between the two lines of a transaction and the line between two of them, in points.
const ROW_GAP: f32 = 4.0;

/// The height of a transaction in the list.
fn row_height(ui: &Ui) -> f32 {
    2.0 * ui.text_style_height(&TextStyle::Body) + 2.0 * ROW_GAP
}

/// The transaction `at`, from 1: what was sent and the answer, below them when and what it means where a map knows it.
/// The transaction when it was clicked; `why` says why none can be sent.
fn row(ui: &mut Ui, (line, at): (&SentLine, usize), bus: &mut TileBus, why: Option<&str>) -> Option<I2cTransactionOwned> {
    let call = &line.last.call;
    let same = again(call);
    let text = same.as_ref().map_or_else(|| call.line(), draft::short);
    let why = match (&same, why) {
        (_, Some(why)) => Some(why),
        (None, None) => Some("It has more parts or bytes than the line above holds"),
        (Some(_), None) => None,
    };
    let height = row_height(ui);
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let t = ui.tokens();
    ui.painter().hline(area.x_range(), area.bottom(), Stroke::new(t.stroke.thin, t.colors.line));
    let (top, bottom) = area.shrink2(vec2(0.0, ROW_GAP / 2.0)).split_top_bottom_at_fraction(0.5);
    let sent = in_line(ui, top, ("sent", at), |ui| {
        let sent = ui.add_enabled(why.is_none(), Button::new(RichText::new(&text).monospace()).frame(false).truncate());
        named::name(&sent, Role::Button, &format!("Last {at}: {text}"));
        let about = match line.run {
            Some(_) => "A timer reads it. Its reads share one line here; the timeline shows each. A click sends it once.",
            None => "A click puts it into the line above and sends it again.",
        };
        let sent = Tip::new(call.line()).text(about).off_because(why).show(sent);
        from_the_right(ui, |ui| match line.run {
            Some(run) => every(ui, run),
            None => answer(ui, call, at),
        });
        sent.clicked()
    });
    in_line(ui, bottom, ("when", at), |ui| {
        let when = ui.muted_label(clock::text(line.last.at));
        Tip::new("When").text("When it was sent, as the timeline counts").show(when);
        if let Some(run) = line.run {
            let shown = ui.muted_label(format!("{} reads, {} missed", run.reads.get(), run.missed.get()));
            Tip::new("Reads").text("Reads of this timer, and those the chip did not answer").show(shown);
        }
        if let Some(meaning) = meaning(bus, call) {
            let about = "The register and its value, from the chip's register map";
            from_the_right(ui, |ui| {
                Tip::new("Meaning").text(about).show(ui.add(Label::new(meaning).truncate()));
            });
        }
    });
    same.filter(|_| sent)
}

/// Draws `content` on one line in `room`, from the left.
fn in_line<R>(ui: &mut Ui, room: Rect, salt: (&str, usize), content: impl FnOnce(&mut Ui) -> R) -> R {
    let layout = Layout::left_to_right(Align::Center);
    let mut line = ui.new_child(UiBuilder::new().id_salt(salt).max_rect(room).layout(layout));
    line.spacing_mut().interact_size.y = room.height();
    line.spacing_mut().button_padding = vec2(0.0, 0.0);
    content(&mut line)
}

/// Draws `content` at the right end of the line.
fn from_the_right(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    ui.with_layout(Layout::right_to_left(Align::Center), content);
}

/// How often a timer reads.
fn every(ui: &mut Ui, run: Run) {
    let good = ui.tokens().colors.good;
    let shown = ui.colored_label(good, format!("every {} ms", run.every.get()));
    Tip::new("Timer").text("The time between two reads").show(shown);
}

/// The answer of the transaction in line `at`: the bytes read, or why there are none.
fn answer(ui: &mut Ui, call: &I2cCallOwned, at: usize) {
    let colors = ui.tokens().colors.clone();
    let (text, whole) = answer_text(call);
    let color = if call.outcome == I2cOutcomeOwned::Done {
        colors.good
    } else {
        colors.crit
    };
    let shown = ui.add(Label::new(RichText::new(&text).monospace().color(color)).truncate());
    named::name(&shown, Role::Label, &format!("Answer of last {at}: {text}"));
    Tip::new("Answer").text(whole).show(shown);
}

/// The answer of `call`, a long one cut, and all of it.
fn answer_text(call: &I2cCallOwned) -> (String, String) {
    let said = match &call.outcome {
        I2cOutcomeOwned::Done => {
            let reads = call.parts.iter().filter_map(|part| match part {
                I2cPartOwned::Read { data, .. } => Some(data.as_slice()),
                I2cPartOwned::Write { .. } | I2cPartOwned::Unknown(_) => None,
            });
            let read = reads.collect::<Vec<_>>().concat();
            if !read.is_empty() {
                return (spelled(&read), bytes_text(&read));
            }
            i2c_outcome_text(&call.outcome)
        }
        I2cOutcomeOwned::Failed { error } => error.as_str().to_owned(),
        I2cOutcomeOwned::Nack { .. } | I2cOutcomeOwned::Unknown(_) => i2c_outcome_text(&call.outcome),
    };
    (said.clone(), said)
}

/// The bytes `call` wrote first, and those it read after them; `None` for another order.
fn written_and_read(call: &I2cCallOwned) -> Option<(&[u8], Option<&[u8]>)> {
    match call.parts.as_slice() {
        [I2cPartOwned::Write { data }] => Some((data, None)),
        [I2cPartOwned::Write { data }, I2cPartOwned::Read { data: read, .. }] => Some((data, Some(read))),
        _ => None,
    }
}

/// What `call` read or wrote, where the chip's map names the register: `Bus Voltage: 3.300 V`.
fn meaning(bus: &mut TileBus, call: &I2cCallOwned) -> Option<String> {
    let map = bus.file()?.chip(call.addr.into())?.map.clone()?;
    let map = bus.map(&map)?.ok()?;
    let (written, read) = written_and_read(call)?;
    let register = map.registers.iter().find(|register| written.starts_with(&map.pointer(register)))?;
    let (bytes, word) = match read {
        Some(read) => (read, ": "),
        None => (written.strip_prefix(map.pointer(register).as_slice())?, " set to "),
    };
    let raw = register.from_bus(bytes).filter(|_| call.outcome == I2cOutcomeOwned::Done);
    let value = raw.map(|raw| format!("{word}{}", register.text(raw))).unwrap_or_default();
    Some(format!("{}{value}", register.name))
}
