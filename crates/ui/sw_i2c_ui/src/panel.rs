//! The commander's panel: reaches its bus as the session's devices and roles change, keeps the rows the person
//! edits, sends a row's transaction and saves the rows as the bus's list; never blocks.

use crate::request::{self, Bus, Done};
use crate::rows::{self, Last, Row};
use crate::table;
use egui::Ui;
use sw_api::sw_library_api::I2cListOwned;
use sw_api::sw_session_api::ChangeKind;
use sw_panels::Changes;
use sw_tree::Api;
use ve_basics::calls::Feed;
use ve_theme::{Tone, UiExt as _};

/// The commander of one bus of the device of one role.
pub struct CommanderPanel {
    api: Api,
    role: String,
    bus: String,
    feed: Feed<Done, Changes>,
    reached: Option<Result<Bus, String>>,
    /// The list as saved; `None` until read.
    saved: Option<I2cListOwned>,
    rows: Vec<Row>,
    /// The row removed last and where it stood, for Undo remove.
    removed: Option<(usize, Row)>,
    /// The id of the last row made.
    row_id: u64,
    /// The ticket of the last send; 0 is never one.
    ticket: u64,
    /// What the last action that failed came to, shown until the next one succeeds.
    failed: Option<String>,
}

/// What the person asked for in a frame.
pub(crate) enum Ask {
    Send(u64),
    Remove(u64),
    UndoRemove,
    Add,
    Save,
}

impl CommanderPanel {
    /// The commander of the bus at the path `bus` ("i2c\[0\]") of the device of `role`, over `api`, the command API
    /// behind its gate.
    pub fn new(api: Api, role: String, bus: String) -> Self {
        let feed = sw_panels::following(api.clone(), |kind| matches!(kind, ChangeKind::Devices | ChangeKind::Roles));
        Self {
            api,
            role,
            bus,
            feed,
            reached: None,
            saved: None,
            rows: Vec::new(),
            removed: None,
            row_id: 0,
            ticket: 0,
            failed: None,
        }
    }

    /// How many rows it holds.
    pub fn rows(&self) -> usize {
        self.rows.len()
    }

    /// Whether the rows differ from the list saved.
    pub fn unsaved(&self) -> bool {
        self.saved.as_ref().is_some_and(|saved| rows::list(&self.rows).as_ref() != Ok(saved))
    }

    /// A frame: takes the answers that came, draws the rows and sends what the person asked for.
    pub fn ui(&mut self, ui: &mut Ui) {
        let (api, role, bus) = (self.api.clone(), self.role.clone(), self.bus.clone());
        for done in self.feed.poll(ui.ctx(), || request::load(api, role, bus)) {
            self.finish(done);
        }
        if let Some(failed) = &self.failed {
            ve_theme::props::notice(ui, Tone::Crit, failed.as_str());
        }
        let up = self.bus(ui);
        let mut asks = Vec::new();
        let saved = self.saved.is_some();
        let unsaved = self.unsaved();
        let removed = self.removed.as_ref().map(|(_, row)| row);
        table::bar(ui, (&self.rows, removed), saved, unsaved, &mut asks);
        table::rows(ui, &mut self.rows, up, &mut asks);
        for ask in asks {
            self.ask(ask);
        }
    }

    /// Draws where the bus stands when it can't be used; whether it can.
    fn bus(&self, ui: &mut Ui) -> bool {
        match &self.reached {
            None => {
                ui.muted_label(format!("Reaching {} {}…", self.role, self.bus));
            }
            Some(Err(why)) => {
                ve_theme::props::notice(ui, Tone::Crit, format!("{} {} cannot be reached: {why}", self.role, self.bus));
            }
            Some(Ok(Bus::Absent)) => {
                ui.label("No device connected.").on_hover_text(format!("No device is connected as {}", self.role));
            }
            Some(Ok(Bus::Up(_))) => return true,
        }
        false
    }

    fn ask(&mut self, ask: Ask) {
        match ask {
            Ask::Send(row) => self.send(row),
            Ask::Remove(row) => {
                if let Some(at) = self.rows.iter().position(|kept| kept.id == row) {
                    self.removed = Some((at, self.rows.remove(at)));
                }
            }
            Ask::UndoRemove => {
                if let Some((at, row)) = self.removed.take() {
                    self.rows.insert(at.min(self.rows.len()), row);
                }
            }
            Ask::Add => {
                self.row_id = self.row_id.saturating_add(1);
                self.rows.push(Row::new(self.row_id));
            }
            Ask::Save => self.save(),
        }
    }

    fn send(&mut self, row: u64) {
        let Some(Ok(Bus::Up(methods))) = &self.reached else { return };
        let Some(at) = self.rows.iter().position(|kept| kept.id == row) else {
            return;
        };
        let call = self.rows[at]
            .transaction()
            .and_then(|transaction| sw_i2c::call(&transaction).map_err(|e| e.to_string()));
        let path = call.as_ref().ok().and_then(|(method, _)| methods.path(*method)).map(<[u32]>::to_vec);
        let (Ok(call), Some(path)) = (call, path) else {
            self.rows[at].last = Some(Last::Failed("not sent: the row names no transaction".to_owned()));
            return;
        };
        self.ticket = self.ticket.saturating_add(1);
        let sent = self.feed.send(request::send(self.api.clone(), self.role.clone(), path, call, row, self.ticket));
        self.rows[at].last = Some(match sent {
            Ok(()) => Last::Waiting { ticket: self.ticket },
            Err(_full) => Last::Failed("not sent: too many requests wait".to_owned()),
        });
    }

    fn save(&mut self) {
        let list = match rows::list(&self.rows) {
            Ok(list) => list,
            Err(why) => {
                self.failed = Some(format!("Not saved: {why}"));
                return;
            }
        };
        let sent = self.feed.send(request::save(self.api.clone(), self.role.clone(), self.bus.clone(), list));
        if sent.is_err() {
            self.failed = Some("Not saved: too many requests wait".to_owned());
        }
    }

    fn finish(&mut self, done: Done) {
        match done {
            Done::Loaded { bus, list } => {
                self.reached = Some(bus);
                match list {
                    Ok(list) => self.loaded(list),
                    Err(why) => self.failed = Some(format!("The saved list cannot be read: {why}")),
                }
            }
            Done::Sent { row, ticket, result } => {
                let waiting = Some(Last::Waiting { ticket });
                if let Some(row) = self.rows.iter_mut().find(|kept| kept.id == row && kept.last == waiting) {
                    row.last = Some(result.map_or_else(Last::Failed, Last::Replied));
                }
            }
            Done::Saved(Ok(list)) => {
                self.saved = Some(list);
                self.failed = None;
            }
            Done::Saved(Err(why)) => self.failed = Some(format!("Not saved: {why}")),
        }
    }

    /// The list read from the library: it takes the rows' place unless the person changed them; rows that already
    /// make it keep their answers.
    fn loaded(&mut self, list: I2cListOwned) {
        if !self.unsaved() && rows::list(&self.rows).as_ref() != Ok(&list) {
            self.removed = None;
            self.rows = list
                .transactions
                .iter()
                .map(|transaction| {
                    self.row_id = self.row_id.saturating_add(1);
                    Row::saved(self.row_id, transaction)
                })
                .collect();
        }
        self.saved = Some(list);
    }
}
