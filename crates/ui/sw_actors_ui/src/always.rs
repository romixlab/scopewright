//! What is always allowed on this PC (AI-42), for the Settings window: each grant kept with a person's "Always on this PC",
//! when it was given and last used, and its Take back.
//!
//! Another Scopewright of this person may change the list, so it is read again while it shows.

use crate::{approvals, model};
use egui::Ui;
use std::future::Future;
use sw_api::Caller;
use sw_api::sw_api_types::{GrantId, KeptGrantOwned, KeptGrantsOwned};
use sw_api::sw_session_api::ChangeKind;
use sw_panels::{Api, Changes, Failed, shown_name};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Failure, Spec};
use ve_theme::loading::SkeletonRows;
use ve_theme::props::notice;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};
use ww_si::Millis;

/// How often the list is read again while it shows, and after a read that failed.
const READ_EVERY: Millis<u32> = Millis::new(3_000);

/// Placeholder rows while the first read runs.
const READING_ROWS: usize = 2;

/// What a finished call gives the panel.
enum Done {
    /// The list, or why the app gives none.
    Read(Result<KeptGrantsOwned, String>),
    /// A grant was taken back, or why it was not.
    TakenBack(Result<(), String>),
}

/// The list of what is always allowed on this PC.
pub struct AlwaysPanel {
    api: Api,
    feed: Feed<Done, Failed, Changes>,
    shown: Option<KeptGrantsOwned>,
    /// Why the last read or Take back failed.
    failed: Option<String>,
}

fn read(api: Caller) -> impl Future<Output = Result<Done, Failed>> + Send + 'static {
    async move {
        let cx = api.cx();
        let kept = api.actors().kept_grants(&cx).await;
        Ok(Done::Read(kept.map_err(|error| error.to_string())))
    }
}

impl AlwaysPanel {
    /// The list, read and changed through `api` as the person at it.
    pub fn new(api: Api) -> Self {
        let feed = sw_panels::following(api.clone(), |what| matches!(what, ChangeKind::Grants));
        Self { api, feed, shown: None, failed: None }
    }

    /// A frame of the list; never blocks.
    pub fn ui(&mut self, ui: &mut Ui) {
        let api = &self.api;
        for done in self.feed.poll(ui.ctx(), || sw_panels::run(api, Spec::read("actors.kept_grants"), read)) {
            self.finish(done);
        }
        self.feed.read_within(ui.ctx(), READ_EVERY.into());
        ui.ctx().request_repaint_after(READ_EVERY.into());
        ui.section_header("Always allowed on this PC", "What you answered with “Always on this PC”");
        ui.muted_label(
            "“Always on this PC” at an agent's question adds a line here. It counts in every project and after a restart, for \
             that program on that PC, until you take it back. No agent and no script can add one through Scopewright. A program \
             that runs as you, such as an agent with a terminal, can change the file of this list.",
        );
        if let Some(why) = &self.failed {
            notice(ui, Tone::Crit, why.as_str());
        }
        let Some(shown) = &self.shown else {
            ui.add(SkeletonRows::new(READING_ROWS).waiting_for("What is always allowed on this PC"));
            return;
        };
        if let Some(why) = &shown.trouble {
            notice(ui, Tone::Warn, sw_panels::shown(why.as_str()));
        } else if shown.grants.is_empty() {
            ui.muted_label("Nothing is always allowed on this PC.");
        }
        let mut taken = None;
        for grant in shown.grants.iter() {
            ui.push_id(("always", grant.id.0), |ui| {
                if ui.horizontal_wrapped(|ui| row(ui, grant)).inner {
                    taken = Some(grant.id);
                }
            });
        }
        if let Some(grant) = taken {
            self.take_back(grant);
        }
    }

    fn take_back(&mut self, grant: GrantId) {
        let api = &self.api;
        let revoke = move |api: Caller| async move {
            match model::send(api, model::Command::Revoke(grant), String::new()).await? {
                model::Done::Sent { result, .. } => Ok(Done::TakenBack(result)),
                model::Done::Read(_) => Ok(Done::TakenBack(Ok(()))),
            }
        };
        if self.feed.send(|| sw_panels::run(api, Spec::command("actors.take_back"), revoke)).is_err() {
            self.failed = Some("It was not taken back: too many commands wait".to_owned());
        }
    }

    fn finish(&mut self, done: Result<Done, Failure<Failed>>) {
        self.failed = match done {
            Ok(Done::Read(Ok(kept))) => {
                self.shown = Some(kept);
                // what a Take back came to stays until the next one
                return;
            }
            Ok(Done::TakenBack(Ok(()))) => None,
            Ok(Done::TakenBack(Err(why))) => Some(format!("It was not taken back, so it still counts: {why}")),
            Ok(Done::Read(Err(why))) => Some(format!("What is always allowed could not be read: {why}")),
            Err(failure) => Some(format!("A command failed: {failure}")),
        };
    }
}

/// The line of `grant`; whether its Take back was clicked.
fn row(ui: &mut Ui, grant: &KeptGrantOwned) -> bool {
    let program = shown_name(&grant.program);
    let pc = grant.pc.as_ref().map_or_else(|| "this PC".to_owned(), |pc| shown_name(pc));
    let who = ui.strong(format!("{program} on {pc}"));
    Tip::new("Program")
        .text("The agent's program and the PC it runs on. The same program on another PC still asks")
        .show(who);
    approvals::effects(ui, grant.effects);
    let (what, about) = match (&grant.role, &grant.device) {
        _ if grant.files => {
            let about = "It reads any file of this PC that you can read, also outside the app's folders, and does nothing else unasked";
            ("reads files of this PC".to_owned(), about.to_owned())
        }
        (role, Some(key)) => {
            let key = sw_panels::shown(key.0.as_str());
            let role = role.as_ref().map_or("a device", |role| role.0.as_str());
            (
                format!("on {role}"),
                format!("This one device, under any name: {key}. {role} is its name when you allowed it"),
            )
        }
        (_, None) => ("in the app".to_owned(), "Commands of the app that reach no device".to_owned()),
    };
    Tip::new(if grant.files { "Files" } else { "Device" }).text(about).show(ui.label(&what));
    let given = ui.muted_label(format!("allowed {}", sw_panels::clock::day_and_time(grant.given.coord)));
    Tip::new("Allowed").text("When a person allowed it").show(given);
    let used = grant.used.map_or_else(
        || "never used".to_owned(),
        |used| format!("last used {}", sw_panels::clock::day_and_time(used.coord)),
    );
    Tip::new("Last used")
        .text("When a call last ran because of it, to about an hour")
        .show(ui.muted_label(used));
    // spirit-level: allow(ui-destructive-unconfirmed) taking back only narrows what an agent may do; its next such call asks again
    ui.add(ActionButton::new(
        "Take back",
        match grant.files {
            true => format!("{program}'s next file outside the app's folders asks you again"),
            false => format!("{program}'s next such call {what} asks you again"),
        },
    ))
    .clicked()
}
