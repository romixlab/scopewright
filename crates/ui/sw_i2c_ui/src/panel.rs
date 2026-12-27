//! The commander's panel: reaches its bus as the session's devices and roles change, keeps the rows the person
//! edits, sends a row's transaction or the register editor's, and saves the rows as the bus's list; never blocks.

use crate::registers::Registers;
use crate::request::{self, Bus, Done, Target};
use crate::rows::{self, Last, Row};
use crate::table::{self, View};
use egui::Ui;
use sw_api::sw_library_api::{I2cListOwned, I2cTransactionOwned};
use sw_api::sw_session_api::ChangeKind;
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Failure, Spec};
use ve_theme::{Tip, Tone, UiExt as _};

/// The commander of one bus of the device of one role.
pub struct CommanderPanel {
    api: Api,
    role: String,
    bus: String,
    feed: Feed<Done, Failed, Changes>,
    reached: Option<Result<Bus, String>>,
    /// The list as saved; `None` until read.
    saved: Option<I2cListOwned>,
    view: View,
    registers: Registers,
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
            view: View::default(),
            registers: Registers::default(),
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
        let (api, role, bus) = (&self.api, self.role.clone(), self.bus.clone());
        let load = move |api| sw_panels::answered(request::load(api, role.clone(), bus.clone()));
        for done in self.feed.poll(ui.ctx(), || sw_panels::run(api, Spec::read("i2c.load"), load)) {
            self.finish(done);
        }
        if self.feed.commands_waiting() == 0 {
            // a send lost on its way says no row: none waits, so no row waits for its answer
            for row in &mut self.rows {
                if matches!(row.last, Some(Last::Waiting { .. })) {
                    row.last = Some(Last::Failed("no answer came".to_owned()));
                }
            }
            self.registers.lost();
        }
        if let Some(failed) = &self.failed {
            ve_theme::props::notice(ui, Tone::Crit, failed.as_str());
        }
        let up = self.bus(ui);
        self.registers.follow(self.reached.as_ref());
        match self.view {
            View::Transactions => self.transactions(ui, up),
            View::Registers => {
                ui.horizontal(|ui| {
                    table::views(ui, &mut self.view);
                    self.registers.bar(ui);
                });
                self.registers.ui(ui);
            }
        }
        self.send_register();
    }

    /// Draws the rows with their bar and does what the person asked for; `up` when the bus can be sent to.
    fn transactions(&mut self, ui: &mut Ui, up: bool) {
        let mut asks = Vec::new();
        let saved = self.saved.is_some();
        let unsaved = self.unsaved();
        let removed = self.removed.as_ref().map(|(_, row)| row);
        ui.horizontal(|ui| {
            table::views(ui, &mut self.view);
            table::bar(ui, (&self.rows, removed), saved, unsaved, &mut asks);
        });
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
                let about = format!("No device is connected as {}", self.role);
                Tip::new("No device").text(about).show(ui.label("No device connected."));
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

    /// Sends the transaction of the row `row`.
    fn send(&mut self, row: u64) {
        let Some(transaction) = self.rows.iter().find(|kept| kept.id == row).map(Row::transaction) else {
            return;
        };
        self.ticket = self.ticket.saturating_add(1);
        let ticket = self.ticket;
        let sent = transaction.and_then(|transaction| self.call(&transaction, Target::Row { row, ticket }));
        if let Some(row) = self.rows.iter_mut().find(|kept| kept.id == row) {
            row.last = Some(match sent {
                Ok(()) => Last::Waiting { ticket },
                Err(why) => Last::Failed(format!("not sent: {why}")),
            });
        }
    }

    /// Sends the transaction the register editor asks for next, if any.
    fn send_register(&mut self) {
        let Some((ticket, transaction)) = self.registers.take() else {
            return;
        };
        if let Err(why) = self.call(&transaction, Target::Register { ticket }) {
            self.registers.answered(ticket, Err(why));
        }
    }

    /// Calls the bus with `transaction`; the answer comes for `target`.
    fn call(&mut self, transaction: &I2cTransactionOwned, target: Target) -> Result<(), String> {
        let Some(Ok(Bus::Up(methods))) = &self.reached else {
            return Err("the bus cannot be reached".to_owned());
        };
        let call = sw_i2c::call(transaction).map_err(|e| e.to_string())?;
        let path = methods.path(call.0).ok_or_else(|| "the bus has no such call".to_owned())?.to_vec();
        let (api, role) = (&self.api, self.role.clone());
        let send = |api| sw_panels::answered(request::send(api, role, path, call, target));
        let sent = self.feed.send(|| sw_panels::spawn(api, "i2c.send", send));
        sent.map_err(|_full| "too many requests wait".to_owned())
    }

    fn save(&mut self) {
        let list = match rows::list(&self.rows) {
            Ok(list) => list,
            Err(why) => {
                self.failed = Some(format!("Not saved: {why}"));
                return;
            }
        };
        let (api, role, bus) = (&self.api, self.role.clone(), self.bus.clone());
        let save = |api| sw_panels::answered(request::save(api, role, bus, list));
        let sent = self.feed.send(|| sw_panels::spawn(api, "i2c.save", save));
        if sent.is_err() {
            self.failed = Some("Not saved: too many requests wait".to_owned());
        }
    }

    fn finish(&mut self, done: Result<Done, Failure<Failed>>) {
        let done = match done {
            Ok(done) => done,
            Err(failure) => {
                self.failed = Some(format!("A request failed: {failure}"));
                return;
            }
        };
        match done {
            Done::Loaded { bus, list } => {
                self.reached = Some(bus);
                match list {
                    Ok(list) => self.loaded(list),
                    Err(why) => self.failed = Some(format!("The saved list cannot be read: {why}")),
                }
            }
            Done::Sent { target: Target::Register { ticket }, result } => self.registers.answered(ticket, result),
            Done::Sent { target: Target::Row { row, ticket }, result } => {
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
