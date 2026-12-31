//! A frame of the panel: how captures get their rights here, the sources, what a capture sees, and its start or what runs.

use crate::model::Model;
use crate::widget::Chosen;
use egui::{Checkbox, ScrollArea, Ui};
use sw_api::sw_traffic_api::{TrafficProgramOwned, TrafficRunOwned, TrafficSourceOwned, TrafficSourcesOwned, TrafficWay};
use sw_commands::Commands;
use sw_module_form::{Groups, ModuleForm};
use sw_panels::Api;
use sw_traffic::words;
use ve_theme::props::notice;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// Why Record is off without a program.
const NO_PROGRAM: &str = "No module in use makes packets of a capture. Allow one on the Modules page of the settings.";
/// What the switch for other PCs does.
const OTHERS: &str = "Takes every packet that reaches a network card (promiscuous mode), not only those of this PC. Most \
                      switches and Wi-Fi cards let few of them through.";

/// The live traffic of this PC.
pub(crate) struct TrafficPanel {
    commands: Commands,
    model: Model,
    /// The settings of the program with this id and version.
    form: Option<((String, String), ModuleForm)>,
}

impl TrafficPanel {
    /// The panel, read through the `api` and the `commands` of its window.
    pub(crate) fn new((api, commands): (Api, Commands)) -> Self {
        let model = Model::new(api, commands.focused());
        Self { commands, model, form: None }
    }

    pub(crate) fn ui(&mut self, ui: &mut Ui, chosen: &mut Chosen) {
        self.model.follow(ui.ctx(), &self.commands);
        let Some(seen) = self.model.seen().cloned() else {
            match self.model.failure() {
                Some(why) => drop(notice(ui, Tone::Crit, why)),
                None => drop(ui.muted_label("Reading the network cards.")),
            }
            return;
        };
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            match &seen.running {
                Some(run) => self.runs(ui, run),
                None => self.offer(ui, &seen, chosen),
            }
            if let Some(why) = self.model.failure() {
                notice(ui, Tone::Crit, why);
            }
        });
    }

    /// What is captured now, and Stop.
    fn runs(&mut self, ui: &mut Ui, run: &TrafficRunOwned) {
        let why = self.model.is_busy().then_some("The capture ends.");
        let tip = "Ends the capture. The packets stay on the tape, and other inputs go on";
        if ui.add(ActionButton::new("Stop", tip).primary().disabled_because(why)).clicked() {
            self.model.stop();
        }
        if run.is_open {
            notice(ui, Tone::Warn, format!("Captured now: {}", run.what.as_str()));
        } else {
            notice(ui, Tone::Accent, "The capture starts. The system may ask for an administrator's password.");
            ui.label(run.what.as_str());
        }
        ui.label(run.goes_to.as_str());
        let items = format!("{} items", run.items.get());
        Tip::new("Items recorded")
            .text("The packets, and one item for each network card or USB bus")
            .show(ui.label(items));
        if let Some(lost) = lost(run) {
            notice(ui, Tone::Warn, lost);
        }
    }

    /// The sources to tick, what a capture of them sees, and Record.
    fn offer(&mut self, ui: &mut Ui, seen: &TrafficSourcesOwned, chosen: &mut Chosen) {
        if let Some(why) = &seen.ended {
            notice(ui, Tone::Warn, format!("The last capture ended: {}", why.as_str()));
        }
        let tone = match seen.way {
            TrafficWay::Asks => Tone::Accent,
            _ => Tone::Warn,
        };
        notice(ui, tone, seen.about.as_str());
        for source in seen.sources.iter() {
            source_row(ui, source, chosen);
        }
        if let Some(note) = &seen.note {
            ui.muted_label(note.as_str());
        }
        let can = |id: &&String| seen.sources.iter().any(|source| source.id.as_str() == id.as_str() && source.refused.is_none());
        let ready: Vec<String> = chosen.sources.iter().filter(can).cloned().collect();
        ui.checkbox(&mut chosen.others, "Packets for other PCs too").on_hover_text(OTHERS);
        let program = seen.programs.first();
        self.settings(ui, program, chosen);
        ui.separator();
        if let Some(what) = words::chosen(&ready, chosen.others) {
            ui.strong("Record captures");
            ui.label(what);
        }
        if let Some(program) = program {
            ui.label(words::goes_to(program.label.as_str(), program.has_network));
            // the module's own words, and told so
            let reason = format!("The module says: \"{}\"", program.reason.as_str());
            Tip::new("Reason of the module")
                .text("Whoever made the module wrote this. Scopewright did not check it")
                .show(ui.muted_label(reason));
        }
        let why = why_not(program.is_some(), ready.is_empty(), self.model.is_busy());
        let tip = "Records the packets of the ticked sources onto the tape until Stop";
        if ui.add(ActionButton::new("Record", tip).primary().disabled_because(why)).clicked() {
            self.model.record(&ready, chosen);
        }
    }

    /// The settings of `program`, without what is captured: that is ticked above.
    fn settings(&mut self, ui: &mut Ui, program: Option<&TrafficProgramOwned>, chosen: &mut Chosen) {
        let Some(program) = program else {
            self.form = None;
            return;
        };
        let of = (program.id.to_string(), program.version.to_string());
        if self.form.as_ref().is_none_or(|(made, _)| *made != of) {
            self.form = self.commands.traffic_settings(&of.0).map(|settings| {
                let ids: Vec<String> = settings.groups.iter().map(|group| group.id.clone()).collect();
                let (group, field) = &settings.sources;
                let mut form = ModuleForm::new(&settings.groups, &ids).drawn(group, field);
                // settings of an earlier version that do not read any more go back to the module's own
                form.set_own(serde_json::from_str::<Groups>(&chosen.settings).unwrap_or_default());
                (of, form)
            });
        }
        let Some((_, form)) = &mut self.form else { return };
        ui.collapsing(format!("Settings of {}", program.label.as_str()), |ui| {
            if form.ui(ui, None) {
                chosen.settings = form.text();
            }
        });
    }
}

/// The row of `source`: its tick, what it is, and why it can't be captured.
fn source_row(ui: &mut Ui, source: &TrafficSourceOwned, chosen: &mut Chosen) {
    let id = source.id.as_str();
    let mut on = chosen.sources.contains(id);
    ui.horizontal_wrapped(|ui| {
        let tick = ui.add_enabled(source.refused.is_none(), Checkbox::new(&mut on, source.name.as_str()));
        let tick = tick.on_hover_text("Record captures the packets of the ticked sources");
        let tick = match &source.refused {
            Some(why) => tick.on_disabled_hover_text(why.as_str()),
            None => tick,
        };
        if tick.changed() {
            if on {
                chosen.sources.insert(id.to_owned());
            } else {
                chosen.sources.remove(id);
            }
        }
        ui.label(source.about.as_str());
        if let Some(link) = &source.link {
            Tip::new("Link type").text("What its packets begin with").show(ui.muted_label(link.as_str()));
        }
        let (state, tip) = if source.is_up {
            ("on", "It is on")
        } else {
            ("off", "It is off or has no cable. A capture begins, and packets come once it is on")
        };
        Tip::new("State").text(tip).show(ui.muted_label(state));
    });
    if let Some(why) = &source.refused {
        ui.muted_label(why.as_str());
    }
}

/// Why Record is off.
fn why_not(has_program: bool, is_none_ticked: bool, is_busy: bool) -> Option<&'static str> {
    if !has_program {
        Some(NO_PROGRAM)
    } else if is_none_ticked {
        Some("Tick a network card or a USB bus that can be captured.")
    } else {
        is_busy.then_some("The capture starts.")
    }
}

/// What was lost of `run`, in words.
fn lost(run: &TrafficRunOwned) -> Option<String> {
    let more = if run.is_loss_unknown {
        " More were lost, and nobody counted them."
    } else {
        ""
    };
    let lost = run.lost.get();
    (lost > 0 || run.is_loss_unknown).then(|| format!("{lost} packets were lost: this PC did not keep up. The tape has a gap there.{more}"))
}
