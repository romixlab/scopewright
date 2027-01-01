//! The file of a panel in its tile: followed as the Data page follows an entry, drawn as the panel it writes or as its
//! text.

use crate::moves::Moves;
use crate::seats::Opening;
use crate::view::{Chosen, PanelView};
use egui::Ui;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use sw_api::sw_api_types::DataPathOwned;
use sw_commands::Commands;
use sw_data_ui::{EntryPanel, Followed, InFront, Look, OpenFile, Opened};
use sw_panel_files::file::{PanelFile, READ_MAX, name_of};
use sw_panels::{Api, Home, MadePanel};
use sw_plot_ui::{Reader, Reading};
use ve_device::Choice;
use ve_theme::Tone;
use ve_theme::props::{hint, notice};
use ve_widget::context::Context;
use ww_si::Bytes;

/// What the tile shows of the file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Face {
    /// The panel, drawn.
    #[default]
    Panel,
    /// The text that writes it.
    Text,
}

/// What lies at the path of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum There {
    /// Not looked at yet.
    Opening,
    File,
    /// A table or a grid, which no panel is.
    Other,
    Gone,
}

/// The file of one panel.
pub(crate) struct FileTile {
    commands: Commands,
    api: Api,
    path: DataPathOwned,
    followed: Followed,
    reading: Reading<Vec<u8>>,
    there: There,
    /// Why the bytes could not be read.
    unread: Option<String>,
    file: PanelFile,
    view: Option<PanelView>,
    /// What its maker told of a panel made in the window, until its device is known.
    made: Option<MadePanel>,
    /// The steps of arranging, on their way into the file.
    moves: Moves,
    /// The file in the viewer of the Data page, once the person looked at it.
    text: Option<EntryPanel>,
}

impl FileTile {
    /// The tile of the file at `path`; `None` in a window without the app's commands.
    pub(crate) fn open(cx: &Context, home: &Home, path: DataPathOwned) -> Option<Self> {
        let commands = sw_panels::commands(cx)?;
        let api = sw_panels::api(cx, home)?;
        let reader = Reader::new(api.runtime().clone(), commands.tasks());
        Some(Self {
            followed: Followed::new(api.clone(), reader.clone(), InFront::of(cx)?, path.clone()),
            reading: Reading::new(reader),
            made: None,
            moves: Moves::new(api.clone(), path.clone()),
            commands,
            api,
            path,
            there: There::Opening,
            unread: None,
            file: PanelFile::default(),
            view: None,
            text: None,
        })
    }

    /// The title of the panel, once its file was good.
    pub(crate) fn title(&self) -> Option<&str> {
        self.file.panel().map(|panel| panel.title.as_str())
    }

    /// The name of the panel: that of its file.
    fn name(&self) -> String {
        name_of(&self.path.0).unwrap_or(&self.path.0).to_owned()
    }

    /// Takes what is new of the file; it never blocks.
    fn poll(&mut self, ctx: &egui::Context, opening: &Opening<'_>) {
        let is_looked = self.look(ctx);
        let read = self.reading.poll();
        let is_read = (is_looked || read.is_some()) && !self.reading.is_reading();
        match read {
            Some(Ok(bytes)) => {
                self.unread = None;
                if self.file.take(&bytes) {
                    self.renew(ctx, opening);
                }
            }
            Some(Err(why)) => self.unread = Some(why),
            None => {}
        }
        self.moves.poll(self.file.text(), is_read);
        let trouble = self.no_places();
        if let Some(view) = &mut self.view {
            view.arranging.set_trouble(trouble);
            if self.moves.is_settled() {
                view.settle();
                view.arranging.settled();
            }
        }
    }

    /// Takes what lies at the path now and has a new file read. Whether anybody looked there since the last frame.
    fn look(&mut self, ctx: &egui::Context) -> bool {
        let mut is_looked = false;
        for look in self.followed.poll(ctx) {
            is_looked = true;
            match look {
                Look::Same => {}
                Look::Other(Opened::File(file)) => {
                    self.there = There::File;
                    self.reading.ask(move || whole(&file));
                }
                Look::Other(_) => self.there = There::Other,
                Look::Gone => self.there = There::Gone,
            }
        }
        is_looked
    }

    /// Why the file takes no new places now.
    fn no_places(&self) -> Option<String> {
        if let Some(why) = self.file.trouble() {
            return Some(format!("The file has an error, so its parts cannot be arranged: {}", sw_panels::shown(why)));
        }
        let is_lost = self.unread.is_some() || matches!(self.there, There::Gone | There::Other);
        is_lost.then(|| "The file of the panel cannot be read, so its parts cannot be arranged".to_owned())
    }

    /// Shows the panel that the file writes now.
    fn renew(&mut self, ctx: &egui::Context, opening: &Opening<'_>) {
        let Some(panel) = self.file.panel() else { return };
        let session = (self.commands.clone(), self.api.clone());
        let before = self.view.take();
        let is_first = before.is_none();
        let mut view = PanelView::new(session, (&self.name(), Arc::clone(panel)), opening.looks, before);
        if is_first && let Some(made) = sw_panels::take_made(ctx, &self.path.0) {
            view.arranging.switch();
            self.made = Some(made);
        }
        self.view = Some(view);
    }

    /// Has a panel made in the window work with the device that it was made at, where several have its API.
    fn place_made(&mut self, chosen: &mut Chosen) {
        let Some((made, view)) = self.made.as_ref().zip(self.view.as_ref()) else {
            return;
        };
        let Some(seat) = view.seats.iter().find(|seat| seat.entry.id == made.device) else {
            return;
        };
        if seat.offers.len() > 1 {
            chosen.roles.insert(made.device.clone(), made.role.clone());
        }
        if !seat.offers.is_empty() {
            self.made = None;
        }
    }

    /// A frame of the tile.
    pub(crate) fn ui(&mut self, ui: &mut Ui, opening: &Opening<'_>, (face, chosen): (&mut Face, &mut Chosen)) {
        self.poll(ui.ctx(), opening);
        self.place_made(chosen);
        let faces = Choice::new("Shown", "The panel, or the text of its file", Some(usize::from(*face == Face::Text)))
            .item("Panel", "Draws the panel that the file writes")
            .item("Text", "Shows the file itself");
        if let Some(wanted) = faces.show(ui).wanted {
            *face = if wanted == 0 { Face::Panel } else { Face::Text };
        }
        self.trouble(ui);
        match face {
            Face::Panel => {
                if let Some(view) = &mut self.view {
                    view.ui(ui, opening, chosen);
                    for step in view.arranging.take_steps() {
                        self.moves.ask(step);
                    }
                }
            }
            Face::Text => self.text_ui(ui, opening),
        }
    }

    /// Says what is wrong with the file, and that the panel under it is the last good one.
    fn trouble(&self, ui: &mut Ui) {
        self.followed.failed_ui(ui);
        match self.there {
            There::Opening => drop(hint(ui, "The panel is read")),
            There::Gone => self.followed.gone_ui(ui),
            There::Other => {
                notice(ui, Tone::Crit, format!("{} is no text file, so no panel", sw_panels::shown(&self.path.0)));
            }
            There::File => {}
        }
        if let Some(why) = &self.unread {
            notice(ui, Tone::Crit, format!("The file could not be read: {}", sw_panels::shown(why)));
        }
        if let Some(why) = self.file.trouble() {
            notice(ui, Tone::Crit, format!("{}, {}", sw_panels::shown(&self.path.0), sw_panels::shown(why)));
        }
        self.moves.failed_ui(ui);
        let is_old = self.file.trouble().is_some() || self.unread.is_some() || matches!(self.there, There::Gone | There::Other);
        if is_old && self.view.is_some() {
            hint(ui, "The panel shown is the last one without an error.");
        }
    }

    /// The file as the Data page shows it.
    fn text_ui(&mut self, ui: &mut Ui, opening: &Opening<'_>) {
        if self.text.is_none() {
            let reader = Reader::new(self.api.runtime().clone(), self.commands.tasks());
            self.text = InFront::of(opening.cx).map(|front| EntryPanel::new(self.api.clone(), reader, front, self.path.clone()));
        }
        if let Some(text) = &mut self.text {
            text.ui(ui);
        }
    }
}

/// The bytes of `file`, as far as a panel may have them. It reads the disk.
fn whole(file: &OpenFile) -> Result<Vec<u8>, String> {
    file.source.read(Bytes::new(0), READ_MAX)
}
