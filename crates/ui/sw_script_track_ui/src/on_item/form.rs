//! The form of a script that waits for an item (SCR-15): the track, the condition, what is done and how often. It writes no script:
//! a mark, a notice and a stop come with the app.

use super::{WAIT_FOR_IT, Waits};
use crate::calls::{Call, WaitCall};
use crate::needs::Missing;
use crate::shipped::{ACTS, Act};
use crate::stage::Stage;
use egui::{Button, ComboBox, Context, DragValue, Id, Ui};
use std::time::Duration;
use sw_api_types::{EntryRef, SessionTime, TrackId};
use sw_filter_ui::{Asking, FilterLine, Name};
use sw_lane_filter::Fields;
use sw_panels::Started;
use sw_script_api::{ENTRY_SETTINGS_MAX, ScriptEntryInfoOwned, ScriptInfoOwned};
use sw_script_track::{ACTS_PER_MINUTE, ACTS_PER_MINUTE_MAX};
use ve_theme::{Tip, Tone, UiExt as _};
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::units::Item;

/// The width of the form, in points.
const WIDTH_PX: f32 = 460.0;
/// The name of the work that reads what a track offers.
const TASK: &str = "timeline.item_fields";
/// How soon the form looks whether that was read.
const LOOK_AGAIN: Duration = Duration::from_millis(100);
/// What the field of the condition is to a screen reader.
const CONDITION: &str = "Condition";
const ABOUT: &str = "Which items match, written as the filter of a lane: id == 0x123 && length > 4, port in [80, 443], error. Tab \
                     writes the name offered first, the arrow keys choose another.";
/// Why no recording can be started by an item.
const NO_START: &str = "An item comes from a recording, so one goes on already. Start it by hand, and let the match mark or stop it";
/// What the choice of a program is called.
const RUN: &str = "Run a script";
/// Why there is none to choose.
const NO_PROGRAM: &str = "The project has no program. \"Run a script here\" in a lane's menu makes one";

/// What a track offers a condition.
struct Offered {
    fields: Fields,
    names: Vec<Name>,
}

/// What became of the form in a frame.
pub(crate) enum Went {
    On,
    Closed,
    Asked(Call),
}

/// What the form needs of the session in a frame.
pub(crate) struct Around<'a> {
    pub(crate) entries: &'a [ScriptEntryInfoOwned],
    pub(crate) missing: &'a Missing,
}

/// The form while it is open.
pub(crate) struct Form {
    /// The entry it changes; `None` makes a new one.
    entry: Option<EntryRef>,
    /// Where the flag of a new one stands; `None` for now.
    at: Option<SessionTime>,
    waits: Waits,
    line: FilterLine,
    act: Act,
    /// The limit, kept while only the first match counts.
    per_minute: Count<Item, u64>,
    /// The recorded tracks with their names, as of when it opened.
    tracks: Vec<(TrackId, String)>,
    offered: Option<(TrackId, Result<Offered, String>)>,
    reading: Started<(TrackId, Result<Fields, String>)>,
    is_sent: bool,
    refused: Option<String>,
}

impl Form {
    /// The form for a new entry that waits for an item of `track`, with its flag `at` a time.
    pub(crate) fn new(track: TrackId, at: Option<SessionTime>, tracks: Vec<(TrackId, String)>) -> Self {
        Self::with(Waits::new(track), (None, at), (Act::Mark, tracks))
    }

    /// The form of `entry`, which may not wait for an item yet.
    pub(crate) fn of(entry: &ScriptEntryInfoOwned, tracks: Vec<(TrackId, String)>) -> Self {
        let first = tracks.first().map_or(TrackId(0), |(track, _)| *track);
        let waits = Waits::of(entry).unwrap_or_else(|| Waits::new(first).with_rest(entry));
        Self::with(waits, (Some(entry.entry), None), (Act::Script(entry.script), tracks))
    }

    fn with(waits: Waits, (entry, at): (Option<EntryRef>, Option<SessionTime>), (act, tracks): (Act, Vec<(TrackId, String)>)) -> Self {
        Self {
            entry,
            at,
            line: FilterLine::new(waits.filter.clone(), true),
            act,
            per_minute: waits.per_minute.unwrap_or(ACTS_PER_MINUTE),
            waits,
            tracks,
            offered: None,
            reading: Started::default(),
            is_sent: false,
            refused: None,
        }
    }

    /// Says `why` the session did not take it.
    pub(crate) fn refuse(&mut self, why: String) {
        (self.refused, self.is_sent) = (Some(why), false);
    }

    /// Draws it, with what is `around` it in the session of `stage`.
    pub(crate) fn show(&mut self, stage: Stage<'_>, around: &Around<'_>) -> Went {
        self.read(stage);
        let mut is_open = true;
        let window = egui::Window::new("When an item matches")
            .id(Id::unique("sw_script_track_ui.on_item"))
            .open(&mut is_open)
            .collapsible(false)
            .resizable(false)
            .default_width(WIDTH_PX);
        let went = window.show(stage.ctx, |ui| {
            ui.set_width(WIDTH_PX);
            self.contents(ui, stage, around)
        });
        match went.and_then(|shown| shown.inner) {
            _ if !is_open => Went::Closed,
            Some(went) => went,
            None => Went::On,
        }
    }

    /// Takes what the track offers, and reads it for another track: never on the thread that draws.
    fn read(&mut self, stage: Stage<'_>) {
        for read in self.reading.poll() {
            let (track, fields) = read.unwrap_or_else(|failed| (self.waits.track, Err(failed.to_string())));
            let offered = fields.map(|fields| {
                let names = fields.offered().iter().map(|field| Name { text: field.name.clone(), about: field.about.clone() });
                Offered { names: names.collect(), fields }
            });
            self.offered = Some((track, offered));
        }
        let track = self.waits.track;
        if self.offered.as_ref().is_some_and(|(of, _)| *of == track) {
            return;
        }
        stage.ctx.request_repaint_after(LOOK_AGAIN);
        let Some(api) = stage.api.filter(|_| self.reading.is_empty()) else {
            return;
        };
        let commands = stage.commands.clone();
        let read = move |_caller| async move {
            let of = commands.clone();
            Ok((track, commands.blocking(TASK, move || of.filter_fields(track)).await?))
        };
        // full only while one is under way, which was asked
        self.reading.start(|| sw_panels::spawn(api, TASK, read)).ok();
    }

    fn contents(&mut self, ui: &mut Ui, stage: Stage<'_>, around: &Around<'_>) -> Went {
        self.track(ui);
        let is_right = self.condition(ui, stage);
        ui.separator();
        self.acts(ui, &stage.commands.programs_shown(), around.missing);
        ui.separator();
        self.how_often(ui);
        ui.separator();
        ui.muted_label(
            "It works while you record, and only once you agreed to what it does. It reads what was recorded and never slows it.",
        );
        if let Some(why) = &self.refused {
            ve_theme::props::notice(ui, Tone::Crit, format!("Nothing waits for the item: {why}"));
        }
        self.buttons(ui, (stage, around), is_right)
    }

    /// The choice of the track.
    fn track(&mut self, ui: &mut Ui) {
        let Self { tracks, waits, .. } = self;
        let name = |track: TrackId| {
            let found = tracks.iter().find(|(of, _)| *of == track);
            found.map_or("a track that is gone", |(_, name)| name.as_str())
        };
        ui.horizontal(|ui| {
            let label = ui.label("Track");
            let shown = ComboBox::from_id_salt("track").selected_text(name(waits.track)).show_ui(ui, |ui| {
                for (track, name) in tracks.iter() {
                    ui.selectable_value(&mut waits.track, *track, name.as_str());
                }
            });
            let about = "Whose items are looked at, in each recording that has the track";
            Tip::new("Track").text(about).show(shown.response.labelled_by(label.id));
        });
    }

    /// The condition; whether it is one.
    fn condition(&mut self, ui: &mut Ui, stage: Stage<'_>) -> bool {
        ui.label(CONDITION);
        let offered = self.offered.as_ref().filter(|(of, _)| *of == self.waits.track).map(|(_, offered)| offered);
        let offered = match offered {
            Some(Ok(offered)) => Some(offered),
            Some(Err(why)) => {
                ve_theme::props::notice(ui, Tone::Warn, format!("No condition can be asked of this track: {why}"));
                None
            }
            None => {
                ui.muted_label("Reading what its items have...");
                None
            }
        };
        let commands = stage.commands;
        let check = |text: &str| match offered {
            Some(offered) if !text.trim().is_empty() => commands.check_filter(&offered.fields, text),
            _ => Ok(()),
        };
        let asking = Asking {
            label: CONDITION,
            hint: "Such as id == 0x123",
            about: ABOUT,
            names: offered.map_or(&[], |offered| offered.names.as_slice()),
            unread: None,
            check: &check,
        };
        // Enter only leaves the field: what a script does is agreed to by a click
        self.line.ui(ui, &asking, |_, _| {});
        let is_right = offered.is_some() && self.line.is_right(&asking) && !self.line.typed().trim().is_empty();
        if let Some(offered) = offered {
            self.line.examples(ui, &offered.fields.examples());
            self.line.names(ui, &offered.names);
        }
        is_right
    }

    /// The choice of what is done for an item that matches.
    fn acts(&mut self, ui: &mut Ui, programs: &[ScriptInfoOwned], missing: &Missing) {
        ui.strong("Then");
        for (act, shown) in ACTS {
            let radio = ui.radio_value(&mut self.act, act, shown.name);
            Tip::new(shown.name).text(shown.does).show(radio);
        }
        let start = ui.add_enabled(false, egui::RadioButton::new(false, "Start a recording"));
        Tip::new("Start a recording")
            .text("Begins a recording at the match")
            .off_because(Some(NO_START))
            .show(start);
        ui.horizontal(|ui| {
            let chosen = match self.act {
                Act::Script(script) => Some(script),
                _ => None,
            };
            let none = programs.is_empty().then_some(NO_PROGRAM);
            let radio = ui.add_enabled(none.is_none(), egui::RadioButton::new(chosen.is_some(), RUN));
            let does = "Starts a program of the project. scripts.entries.here tells it the time of the item";
            if Tip::new(RUN).text(does).off_because(none).show(radio).clicked()
                && chosen.is_none()
                && let Some(first) = programs.first()
            {
                self.act = Act::Script(first.script);
            }
            let Some(chosen) = chosen else { return };
            let name = programs.iter().find(|info| info.script == chosen);
            let name = name.map_or("a script that is gone", |info| info.name.as_str());
            let shown = ComboBox::from_id_salt("script").selected_text(name).show_ui(ui, |ui| {
                for info in programs {
                    let off = missing.get(&info.script).map(String::as_str);
                    let entry = ui.add_enabled(off.is_none(), Button::selectable(info.script == chosen, info.name.as_str()));
                    if Tip::new(info.name.as_str()).text("Starts this one").off_because(off).show(entry).clicked() {
                        self.act = Act::Script(info.script);
                    }
                }
            });
            Tip::new("Script").text("The program that each match starts").show(shown.response);
        });
    }

    /// The choice of the limit.
    fn how_often(&mut self, ui: &mut Ui) {
        ui.strong("How often");
        let mut is_once = self.waits.per_minute.is_none();
        let once = ui.radio_value(&mut is_once, true, "At the first match of a recording");
        Tip::new("At the first match")
            .text("Later ones are counted and do nothing. The next recording begins anew")
            .show(once);
        ui.horizontal(|ui| {
            let each = ui.radio_value(&mut is_once, false, "At each match, at most");
            Tip::new("At each match").text("What comes more often is counted and does nothing").show(each);
            let mut shown = self.per_minute.get(); // spirit-level: allow(C0036) a field takes a plain number
            let field = DragValue::new(&mut shown).range(1..=ACTS_PER_MINUTE_MAX.get());
            let field = ui.add_enabled(!is_once, field);
            let off = is_once.then_some("Choose \"At each match\" first");
            let field = Tip::new("Times a minute")
                .text("The most times in any 60 s, by the time of the items")
                .off_because(off)
                .show(field);
            if field.changed() {
                self.per_minute = Count::new(shown);
            }
            ui.label("times a minute");
        });
        self.waits.per_minute = (!is_once).then_some(self.per_minute);
    }

    fn buttons(&mut self, ui: &mut Ui, (stage, around): (Stage<'_>, &Around<'_>), is_right: bool) -> Went {
        let mut went = Went::On;
        ui.horizontal(|ui| {
            let label = if self.entry.is_some() { "Change it" } else { WAIT_FOR_IT };
            let asked = self.asked(stage, around, is_right);
            let put = ui.add_enabled(asked.is_ok(), Button::new(label));
            let does = "Puts it on the timeline, in the lane of the scripts. Undo takes it back";
            let off = asked.as_ref().err().map(String::as_str);
            if Tip::new(label).text(does).off_because(off).show(put).clicked()
                && let Ok(call) = asked
            {
                (self.is_sent, self.refused) = (true, None);
                went = Went::Asked(Call::Wait(Box::new(call)));
            }
            if Tip::new("Cancel").text("Closes this and changes nothing").show(ui.button("Cancel")).clicked() {
                went = Went::Closed;
            }
        });
        went
    }

    /// The command it stands for, or why it is none yet.
    fn asked(&self, stage: Stage<'_>, around: &Around<'_>, is_right: bool) -> Result<WaitCall, String> {
        if self.is_sent {
            return Err("The session is answering".to_owned());
        }
        if let Some(why) = stage.commands.no_scripts() {
            return Err(why.to_owned());
        }
        if !is_right {
            return Err("Write a condition that the items of the track can be asked first".to_owned());
        }
        // as it is now: what changed since the form opened stays
        let entry = self.entry.map(|of| around.entries.iter().find(|entry| entry.entry == of).cloned());
        if matches!(entry, Some(None)) {
            return Err("It is gone from the timeline. Undo brings it back".to_owned());
        }
        let waits = Waits {
            filter: self.line.typed().trim().to_owned(),
            ..self.waits.clone()
        };
        let settings =
            MaxLen::new(waits.settings()).map_err(|_long| format!("With its settings it has at most {ENTRY_SETTINGS_MAX} bytes"))?;
        Ok(WaitCall {
            entry: entry.flatten(),
            at: self.at.unwrap_or_else(|| stage.commands.now()),
            act: self.act,
            passes: waits.passes(),
            settings,
        })
    }

    /// Whether the person left it with Esc; a list of names it shows takes the key first.
    pub(crate) fn leaves(&mut self, ctx: &Context) -> bool {
        self.line.leaves(ctx)
    }
}
