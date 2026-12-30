//! The panel of one bus: reaches it as the session's devices and roles change, follows its frames, and sends one.

use crate::draft::Draft;
use crate::frames::{self, Shown};
use crate::receiving::Receiving;
use crate::request::{self, Done, Reach};
use crate::send;
use egui::{Context, Ui};
use sw_api::sw_session_api::ChangeKind;
use sw_can::table::FrameTable;
use sw_dbc::Database;
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Failure, Follow, Spec};
use ve_theme::{Tone, UiExt as _};

/// One CAN bus of the device of one role.
pub struct CanPanel {
    api: Api,
    role: String,
    bus: String,
    feed: Feed<Done, Failed, Changes>,
    reached: Option<Result<Reach, String>>,
    receiving: Receiving,
    shown: Shown,
    /// The file that names the messages.
    names: Option<Database>,
    draft: Draft,
    /// Whether a frame waits for its answer.
    is_sending: bool,
    /// What the last send came to.
    last: Option<Result<String, String>>,
}

impl CanPanel {
    /// The panel of the bus at the path `bus` ("can\[0\]") of the device of `role`, over `api`, the command API behind its
    /// gate, its frames shown as `shown` says.
    pub fn new(api: Api, role: String, bus: String, shown: Shown) -> Self {
        let feed = sw_panels::following(api.clone(), |kind| matches!(kind, ChangeKind::Devices | ChangeKind::Roles));
        Self {
            api,
            role,
            bus,
            feed,
            reached: None,
            receiving: Receiving::default(),
            shown,
            names: None,
            draft: Draft::default(),
            is_sending: false,
            last: None,
        }
    }

    /// How its frames are shown.
    pub const fn shown(&self) -> Shown {
        self.shown
    }

    /// Names the messages in the table by `names`, a DBC file; `None` for their identifiers alone.
    pub fn name_by(&mut self, names: Option<Database>) {
        self.names = names;
    }

    /// The frames since the table was cleared.
    pub fn table(&self) -> &FrameTable {
        self.receiving.table()
    }

    /// Takes the answers and the frames that came. Call it before each [Self::ui], and also while the panel is hidden.
    pub fn logic(&mut self, ctx: &Context) {
        let (api, role, bus) = (&self.api, self.role.clone(), self.bus.clone());
        let load = move |api| sw_panels::answered(request::load(api, role.clone(), bus.clone()));
        for done in self.feed.poll(ctx, || sw_panels::run(api, Spec::read("can.load"), load)) {
            self.finish(done);
        }
        if self.feed.commands_waiting() == 0 {
            self.is_sending = false;
        }
        if let Some(Ok(Reach::Up { rx })) = &self.reached
            && self.receiving.wants_open(ctx)
        {
            let (caller, role, rx) = (sw_panels::caller(&self.api), self.role.clone(), rx.clone());
            let open = move || request::rx(caller.clone(), role.clone(), rx.clone());
            self.receiving.open(Follow::spawn(self.api.runtime(), "can.rx", open));
        }
        self.receiving.poll(ctx);
    }

    fn finish(&mut self, done: Result<Done, Failure<Failed>>) {
        match done {
            Ok(Done::Loaded(reached)) => {
                if !matches!(reached, Ok(Reach::Up { .. })) || self.reached.as_ref() != Some(&reached) {
                    self.receiving.close();
                }
                self.reached = Some(reached);
            }
            Ok(Done::Sent(sent)) => {
                self.is_sending = false;
                self.last = Some(sent.map(|()| "Sent".to_owned()).map_err(|why| format!("Not sent: {why}")));
            }
            Err(failure) => self.last = Some(Err(format!("A request failed: {failure}"))),
        }
    }

    /// Draws the bus's state, the send bar and the table, and sends what the person asked for.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.state(ui);
        let busy = match &self.reached {
            Some(Ok(Reach::Up { .. })) if self.is_sending => Some("A frame waits for its answer"),
            Some(Ok(Reach::Up { .. })) => None,
            _ => Some("The bus cannot be reached"),
        };
        if send::bar(ui, &mut self.draft, busy) {
            self.send();
        }
        sw_panels::outcome(ui, self.last.as_ref());
        if frames::bar(ui, &mut self.shown, self.receiving.table()) {
            self.receiving.clear();
        }
        frames::rows(ui, self.shown, self.receiving.table(), self.names.as_ref());
    }

    /// Says why no frame can come.
    fn state(&self, ui: &mut Ui) {
        let (role, bus) = (&self.role, &self.bus);
        match (&self.reached, self.receiving.trouble()) {
            (None, _) => drop(ui.muted_label(format!("Reaching {role} {bus}…"))),
            (Some(Err(why)), _) => drop(ve_theme::props::notice(ui, Tone::Crit, format!("{role} {bus} cannot be reached: {why}"))),
            (Some(Ok(Reach::Absent)), _) => drop(ui.label(format!("No device is connected as {role}."))),
            (Some(Ok(Reach::Up { .. })), Some(why)) => drop(ve_theme::props::notice(ui, Tone::Warn, format!("No frames come: {why}"))),
            (Some(Ok(Reach::Up { .. })), None) => {}
        }
    }

    fn send(&mut self) {
        let frame = match self.draft.frame() {
            Ok(frame) => frame,
            Err(why) => {
                self.last = Some(Err(format!("Not sent: {why}")));
                return;
            }
        };
        let (api, role, bus) = (&self.api, self.role.clone(), self.bus.clone());
        let sent = self
            .feed
            .send(|| sw_panels::spawn(api, "can.send", |api| sw_panels::answered(request::send(api, role, bus, frame))));
        match sent {
            Ok(()) => self.is_sending = true,
            Err(full) => self.last = Some(Err(format!("Not sent: {full}"))),
        }
    }
}
