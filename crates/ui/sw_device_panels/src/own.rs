//! The questions of a panel that calls its device, or the hub, by itself instead of through a [DevicePanel](crate::DevicePanel):
//! a terminal, the tile of a bus, the card of a sound card, the list of devices (DEV-27). Its calls go out on the caller here,
//! which asks before a dangerous one, and the panel draws the question at the place of the call.

use crate::question::{self, About, PanelApi, Questions};
use egui::{Context, Ui};
use std::time::Duration;
use sw_api::sw_api_types::ApprovalOwned;
use sw_api::sw_session_api::ChangeKind;
use sw_commands::Commands;
use sw_panels::{Api, Changes, Failed, following, run, spawn};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use ve_theme::Tone;

/// How long after the questions could not be read they are read again.
const READ_AGAIN: Duration = Duration::from_secs(1);

/// What a call about the questions answers.
enum Told {
    /// The person's open questions.
    Open(Result<Vec<ApprovalOwned>, Failed>),
    /// Whether an answer was given.
    Given(Result<(), Failed>),
}

/// The caller of a panel that calls by itself, and the questions before its dangerous calls.
pub struct OwnQuestions {
    api: Api,
    /// The window's own commands: the calls are for the project that it shows.
    commands: Commands,
    feed: Feed<Told, Failed, Changes>,
    questions: Questions,
}

impl OwnQuestions {
    /// The questions of the calls on the caller of `panel_api`; [PanelApi::asking_all] gives one that leaves nothing out.
    pub fn new(panel_api: PanelApi) -> Self {
        let PanelApi { api, asking, lanes } = panel_api;
        Self {
            feed: following(api.clone(), |kind| matches!(kind, ChangeKind::Approval(_))),
            api,
            commands: lanes.commands().clone(),
            questions: Questions::new(asking),
        }
    }

    /// The command API whose dangerous calls wait for the person's answer here.
    pub const fn api(&self) -> &Api {
        &self.api
    }

    /// Takes the questions that came. First in each frame; `waits` while a call of the panel is on its way.
    pub fn poll(&mut self, ctx: &Context, waits: bool) {
        self.questions.follow(&self.commands);
        let api = &self.api;
        let read = || {
            run(
                api,
                Spec::read("questions.read"),
                |caller| async move { Ok(Told::Open(question::open(&caller).await)) },
            )
        };
        for told in self.feed.poll(ctx, read) {
            match told {
                Ok(Told::Open(open)) => {
                    if open.is_err() {
                        self.feed.read_within(ctx, READ_AGAIN);
                    }
                    self.questions.take(open);
                }
                Ok(Told::Given(Ok(()))) => {}
                Ok(Told::Given(Err(failed))) => self.questions.not_answered(failed.to_string()),
                Err(failure) => self.questions.not_answered(failure.to_string()),
            }
        }
        if !waits {
            self.questions.rest();
        }
    }

    /// Draws the question `about` what the panel called, while a call of it `waits`, and gives the person's answer.
    pub fn ui(&mut self, ui: &mut Ui, about: About<'_>, waits: bool) {
        if let Some(why) = self.questions.cannot_ask() {
            ve_theme::props::notice(ui, Tone::Warn, format!("Dangerous requests run without asking: {why}."));
        }
        if !waits {
            return;
        }
        let Some((id, send)) = self.questions.ui(ui, about) else { return };
        let answer = question::said(send);
        let give = move |caller| async move { Ok::<_, Failed>(Told::Given(question::give(caller, id, answer).await)) };
        match self.feed.send(|| spawn(&self.api, "questions.answer", give)) {
            Ok(()) => self.questions.answering(id),
            Err(full) => self.questions.not_answered(full.to_string()),
        }
    }
}
