//! The app in a browser page (PLAT-6): its device, its files and how it draws.

use eframe::egui;
use std::path::PathBuf;
use std::sync::Arc;
use sw_api::sw_session_api::DemoKind;
use sw_session_ui::Picker;
use ve_dash::Message;
use ve_theme::Tone;
use wire_weaver::call::BoxFuture;

use super::App;
use crate::pages::Page;

impl App {
    /// Lists the one device at the WebSocket address `url`, connects it and opens its view: the device a browser page is
    /// about (PLAT-6). Its connections run on `spawn`. One that cannot be connected is a warning, and shows
    /// on the Devices page, where it can be connected again.
    /// The start page's demo loop does not play beside it. `told` hears once whether the view is open, or why not.
    pub fn open_device_at(&mut self, ctx: &egui::Context, url: &str, spawn: sw_devices::Spawn, told: impl Fn(Result<(), &str>) + 'static) {
        sw_timeline_ui::end_demo(ctx);
        let key = self.session.reach_device(url, spawn);
        let api = self.session.commands().caller().promises(self.host.calls.clone());
        if self.reaching.open((&api, key), Box::new(told)).is_err() {
            self.warn(format!("{url} was not connected: another device is being connected"));
        }
    }

    /// Warns of a page's device that did not open, and ends the warning once it is connected.
    pub(super) fn follow_page_device(&mut self, ctx: &egui::Context) {
        for error in self.reaching.failed() {
            // The bottom bar cuts a long text: the Devices page says it whole, and connects the device again.
            let text = "The page's device did not open: the Devices page says why";
            self.reaching.warned(self.main.shell.messages().push(Message::new(Tone::Warn, text)));
            sw_devices_ui::show_problem(ctx, format!("The page's device did not open: {error}"));
            self.show_page(Page::Devices);
        }
        if !sw_devices_ui::shows_problem(ctx) {
            self.reaching.end_warning(|key| self.main.has_device(key));
        }
    }

    /// Says on the start page that no other device can be reached: the page came from a board, and every board accepts its
    /// own page alone (PLAT-6).
    pub fn keep_to_page_device(&self, ctx: &egui::Context) {
        sw_timeline_ui::keep_to_page_device(ctx);
    }

    /// Opens the demo `which`, as its button on the start page does.
    pub fn open_demo(&mut self, which: DemoKind) {
        self.main.tabs.open_demo(which);
    }

    /// Opens the project file that `file` gives once it is read, such as one of the page's own server (PLAT-86). A link given
    /// too waits for it.
    pub fn open_fetched(&mut self, file: BoxFuture<'static, Result<PathBuf, String>>) {
        self.main.links.fetch(file);
    }

    /// Shows how the browser page draws in the bottom bar and in the Settings window, with the choice to change it
    /// (PLAT-6). A backend that was asked for or offered and did not start is a warning.
    pub fn show_drawing(&self, ctx: &egui::Context, drawing: crate::Drawing) {
        if let Some(told) = drawing.fell_back() {
            self.warn(told);
        }
        crate::drawing::show(ctx, drawing);
    }

    /// Opens and saves projects as files of the browser page the app runs in (PLAT-6), and firmware files for the Log panel: `files` reads what the person
    /// picked through `picker`, writes the files the browser lets the page write and gives back downloads.
    ///
    /// Returns what says whether a project holds unsaved changes, for the page to ask before it closes.
    pub fn use_page(&mut self, picker: Arc<dyn Picker>, files: Arc<dyn sw_commands::PageFiles>) -> impl Fn() -> bool + use<> {
        let commands = self.session.commands().clone();
        commands.use_page_files(Arc::clone(&files));
        self.open_firmware_from(Arc::clone(&picker), files);
        self.use_picker(picker);
        move || !commands.unfinished().is_empty()
    }
}
