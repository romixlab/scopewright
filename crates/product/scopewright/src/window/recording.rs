//! A window's Record panel (REC-21): what opens and closes it, and the toasts of the sound inputs' takes that lead to it.

use eframe::egui;
use sw_api::sw_api_types::SourceRefOwned;
use ve_theme::panel::Shown;

use super::Window;
use crate::inputs::{self, Inputs};
use crate::pages::{Page, RECORD_TOOL};
use crate::record_panel;

impl Window {
    /// The window, also telling of what happens in the sound inputs' takes (DEV-20), calling through `api`.
    pub(crate) fn telling_takes(mut self, api: sw_panels::Api) -> Self {
        self.inputs = Some(Inputs::new(api));
        self
    }

    /// Follows what records and takes what the sound cards answered, the panel open or not.
    pub(super) fn poll_record(&mut self, ctx: &egui::Context) {
        if let Some(why) = self.record.poll(ctx) {
            self.warn(why);
        }
        if let Some(toasts) = &mut self.inputs {
            toasts.poll(ctx);
        }
    }

    /// Opens the Record panel, at `input` where one is named; nothing records by it (REC-20).
    pub(crate) fn record_at(&mut self, ctx: &egui::Context, input: Option<&SourceRefOwned>) {
        self.shell.chrome_mut().open_tool(RECORD_TOOL);
        if let Some(input) = input {
            self.record.open_at(input);
        }
        // this frame drew the left panel as it was
        ctx.request_repaint();
    }

    /// Opens the Record panel at the input a toast, a tile or a layout of an earlier version asks for; the page a click
    /// in the panel leads to.
    pub(super) fn follow_record(&mut self, ctx: &egui::Context) -> Option<Page> {
        let toast = self.inputs.as_mut().and_then(|toasts| toasts.show(ctx));
        // all are taken, so none waits for a later frame
        let (tile, old) = (inputs::asked(ctx, self.commands.focused()), record_panel::take_old_tiles(&mut self.shell));
        if let Some(input) = toast.or(tile).or(old) {
            self.record_at(ctx, Some(&input));
        }
        self.record.takes_devices().then_some(Page::Devices)
    }

    /// Whether the left panel shows the Record panel.
    pub(super) fn is_record_open(&mut self) -> bool {
        let shell = self.shell.chrome_mut();
        shell.tool() == Some(RECORD_TOOL) && shell.left_panel_state().shown == Shown::Open
    }

    /// After the record key was pressed in an earlier frame: closes the Record panel where the left panel shows it,
    /// else opens it there.
    pub(super) fn toggle_record(&mut self, ctx: &egui::Context) {
        let frame = ctx.cumulative_frame_nr();
        if self.record_pressed.take_if(|pressed| *pressed != frame).is_none() {
            return;
        }
        let open = self.is_record_open();
        let shell = self.shell.chrome_mut();
        if open {
            shell.close_tool();
        } else {
            shell.open_tool(RECORD_TOOL);
        }
    }
}
