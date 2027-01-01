//! Whether the person allowed the panel what it sets, and the question before the first time.
//!
//! A panel file can come with a project from anyone. So until the person allowed it with the list of what it sets and
//! calls, its controls are off. A panel with another list asks again and marks what is new. The permission grants
//! nothing more: each call still passes the gate, and a dangerous one still asks each time.

use crate::ask::Ask;
use egui::Ui;
use sw_commands::Commands;
use sw_panel_files::PanelOwned;
use sw_panel_files::allow::{Wanted, single, wanted, whole};
use sw_panels::{Api, Failed, Started};
use ve_device::PanelButton;
use ve_theme::props::notice;
use ve_theme::{Tone, UiExt as _};

/// Why the controls of a panel are off before its permission.
pub(crate) const NOT_ALLOWED: &str = "Allow this panel first: the list of what it sets is above";

/// What a panel sets, and whether it may.
pub(crate) struct Allowance {
    commands: Commands,
    api: Api,
    wanted: Vec<Wanted>,
    /// What the permission for all of it is kept under, then for each alone.
    parts: Vec<String>,
    is_allowed: bool,
    /// The lines of the list, and whether each is new since the person allowed another list.
    lines: Vec<(String, bool)>,
    /// The project that was asked about.
    stores: Option<u64>,
    sent: Started<()>,
    failed: Option<String>,
}

impl Allowance {
    /// What the panel `panel` of the file `name` sets.
    pub(crate) fn new(commands: Commands, api: Api, (name, panel): (&str, &PanelOwned)) -> Self {
        let wanted = wanted(panel);
        let parts = [whole(name, &wanted)].into_iter().chain(wanted.iter().map(|one| single(name, one)));
        Self {
            parts: parts.collect(),
            wanted,
            commands,
            api,
            is_allowed: false,
            lines: Vec::new(),
            stores: None,
            sent: Started::new(),
            failed: None,
        }
    }

    /// Whether the panel may set what it lists.
    pub(crate) fn is_allowed(&self) -> bool {
        self.is_allowed
    }

    /// Looks the permission up: for another project, and each frame until it is there.
    pub(crate) fn poll(&mut self) {
        for ended in self.sent.poll() {
            self.failed = ended.err().map(|failure| failure.to_string());
        }
        let stores = self.commands.stores();
        if self.is_allowed && self.stores == Some(stores) {
            return;
        }
        let Some((all, each)) = self.parts.split_first() else { return };
        self.is_allowed = self.wanted.is_empty() || self.commands.has_allowed_panel(all);
        if !self.is_allowed && self.stores != Some(stores) {
            let known: Vec<bool> = each.iter().map(|part| self.commands.has_allowed_panel(part)).collect();
            // with no earlier permission nothing stands out as new
            let is_changed = known.contains(&true);
            let lines = self.wanted.iter().map(Wanted::line).zip(known);
            self.lines = lines.map(|(line, is_known)| (line, is_changed && !is_known)).collect();
        }
        self.stores = Some(stores);
    }

    /// Keeps the permission on this PC.
    pub(crate) fn allow(&mut self) {
        if !self.sent.is_empty() {
            return;
        }
        let (api, commands, parts) = (&self.api, self.commands.clone(), self.parts.clone());
        let started = self.sent.start(|| {
            sw_panels::spawn(api, "panel.allow", move |_| async move {
                commands.allow_panel(&parts).await;
                Ok::<_, Failed>(())
            })
        });
        self.failed = started.err().map(|full| full.to_string());
    }

    /// Draws the list with its button while the panel is not allowed.
    pub(crate) fn ui(&self, ui: &mut Ui, asks: &mut Vec<Ask>) {
        if let Some(why) = &self.failed {
            notice(ui, Tone::Crit, format!("The permission was not kept: {why}"));
        }
        if self.is_allowed {
            return;
        }
        notice(ui, Tone::Warn, "This panel is a file of the project. It sets nothing before you allow it:");
        for (line, is_new) in &self.lines {
            ui.label(if *is_new { format!("new: {line}") } else { line.clone() });
        }
        ui.horizontal_wrapped(|ui| {
            let about = "Lets the controls of this panel do what the list says, in this project on this PC. \
                         A call that restarts a device or loses data still asks each time.";
            if ui.add(PanelButton::new("Allow this panel", about)).clicked() {
                asks.push(Ask::Allow);
            }
            ui.muted_label("Another list asks again.");
        });
    }
}
