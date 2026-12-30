//! What the panel asks for and shows.

use crate::model::{self, Asked, STEP, Shown};
use crate::{bytes, list, tree};
use egui::{Key, ScrollArea, TextEdit, Ui};
use std::time::Duration;
use sw_api::sw_session_api::ChangeKind;
use sw_net::Filter;
use sw_net_api::PACKET_FILTER_MAX;
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use ve_theme::loading::SkeletonRows;
use ve_theme::{Tip, Tone};
use ww_si::Millis;

/// How soon a read that failed is made again.
const AGAIN: Millis<u32> = Millis::new(3_000);
/// Placeholder rows while the first packets are read.
const READING_ROWS: usize = 6;
/// The share of the panel's height that the list of packets takes while one is selected.
const LIST_SHARE: f32 = 0.5;

/// The packets of one track.
pub(crate) struct PacketsPanel {
    api: Api,
    reads: Feed<Shown, Failed, Changes>,
    asked: Asked,
    /// The filter as it is typed.
    typed: String,
    shown: Option<Shown>,
    /// Why the last read failed, until one goes through.
    unread: Option<String>,
    /// The row of the tree whose bytes are marked, from 0.
    // spirit-level: allow(exact-units-plain-number) a place in the list of rows
    row: Option<usize>,
}

impl PacketsPanel {
    /// The packets `asked` asks for, read through `api`.
    pub(crate) fn new(api: Api, asked: Asked) -> Self {
        let shows = |kind: &ChangeKind| matches!(kind, ChangeKind::Tapes | ChangeKind::Items { .. });
        Self {
            reads: sw_panels::following(api.clone(), shows),
            api,
            typed: asked.filter.clone(),
            asked,
            shown: None,
            unread: None,
            row: None,
        }
    }

    /// The filter in force.
    pub(crate) fn filter(&self) -> &str {
        &self.asked.filter
    }

    /// How many packets show.
    pub(crate) fn shown(&self) -> usize {
        self.shown.as_ref().map_or(0, |shown| shown.packets.len())
    }

    /// A frame: takes what was read, draws it, and asks for what the person chose.
    pub(crate) fn ui(&mut self, ui: &mut Ui) {
        let (api, asked) = (&self.api, &self.asked);
        let read = || {
            let asked = asked.clone();
            sw_panels::run(api, Spec::read("net.packets"), move |caller| model::read(caller, asked.clone()))
        };
        for done in self.reads.poll(ui.ctx(), read) {
            match done {
                Ok(shown) => (self.shown, self.unread) = (Some(shown), None),
                Err(failure) => self.unread = Some(failure.to_string()),
            }
        }
        if let Some(why) = sw_panels::failed_read(&mut self.reads, ui.ctx(), AGAIN) {
            self.unread = Some(why);
        }
        let mut next = self.asked.clone();
        self.filter_bar(ui, &mut next);
        if let Some(why) = &self.unread {
            ve_theme::props::notice(ui, Tone::Crit, format!("The packets could not be read: {why}"));
        }
        self.packets(ui, &mut next);
        self.detail(ui);
        if next != self.asked {
            if next.selected != self.asked.selected {
                self.row = None;
            }
            self.asked = next;
            self.reads.read_within(ui.ctx(), Duration::ZERO);
        }
    }

    /// The field of the filter: Enter applies it, and what is wrong with it stands below while it is typed.
    fn filter_bar(&mut self, ui: &mut Ui, next: &mut Asked) {
        let field = TextEdit::singleline(&mut self.typed)
            .hint_text("Filter, as udp.port == 53")
            .char_limit(PACKET_FILTER_MAX)
            .desired_width(f32::INFINITY);
        let answer = ui.add(field);
        answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Packet filter"));
        let is_entered = answer.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
        Tip::new("Packet filter")
            .text("Shows the packets that pass, by the field names of Wireshark: udp.port == 53. Enter applies it; empty shows all.")
            .show(answer);
        match Filter::parse(&self.typed) {
            Ok(_) if is_entered => {
                next.filter.clone_from(&self.typed);
                next.wanted = STEP;
            }
            Ok(_) => {}
            Err(why) => {
                ve_theme::props::notice(ui, Tone::Warn, why.to_string());
            }
        }
    }

    /// The list of packets.
    fn packets(&self, ui: &mut Ui, next: &mut Asked) {
        let Some(shown) = &self.shown else {
            ui.add(SkeletonRows::new(READING_ROWS).waiting_for("The packets of the capture"));
            return;
        };
        let share = if self.asked.selected.is_some() { LIST_SHARE } else { 1.0 };
        let height = ui.available_height() * share;
        ScrollArea::both().id_salt("packets").max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            if let Some(packet) = list::draw(ui, &shown.packets, self.asked.selected) {
                next.selected = Some(packet);
            }
            list::end(ui, shown, next);
        });
    }

    /// The selected packet: its tree, and its bytes with those of the row chosen marked.
    fn detail(&mut self, ui: &mut Ui) {
        let Some(detail) = self.shown.as_ref().and_then(|shown| shown.detail.as_ref()) else {
            return;
        };
        ui.separator();
        match detail {
            Ok(detail) => {
                ScrollArea::both().id_salt("packet").auto_shrink([false, true]).show(ui, |ui| {
                    if let Some(row) = tree::draw(ui, detail, self.row) {
                        self.row = Some(row);
                    }
                    let marked = self.row.and_then(|row| detail.rows.get(row));
                    bytes::draw(ui, detail, marked);
                });
            }
            Err(why) => {
                ve_theme::props::notice(ui, Tone::Crit, format!("The packet could not be read: {why}"));
            }
        }
    }
}
