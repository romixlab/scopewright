//! What a press of a button sends to the dongles, and what they answer.

use super::ask::Question;
use super::member::Request;
use super::run::{Running, has_left};
use super::{Done, Farm};
use egui::Context;
use sw_api::Caller;
use sw_device_panels::firmware;
use sw_dfu::{Latest, version_text};
use sw_panels::Failed;
use sw_portwright_farm::{Act, Outcome, Target};
use ww_api::prelude::MaxLen;
use ww_si::Millis;

/// Connects the device of `role`.
async fn connect(caller: Caller, role: String) -> Result<(), Failed> {
    let role = sw_api::sw_api_types::RoleOwned(MaxLen::new(role).map_err(|_too_long| Failed::new("the role is too long"))?);
    caller.hub().connect(&caller.cx(), role).await?;
    Ok(())
}

impl Farm {
    /// The dongle of `key` answered `request` with `result`.
    pub(super) fn answered(&mut self, key: &str, request: Request, result: &Result<(), String>, now: Millis<u64>) {
        if let Some(member) = self.members.get_mut(key) {
            member.answered(result);
        }
        if let Some(running) = &mut self.running {
            running.answered(key, request, result, now);
        }
    }

    /// No request waits: a dongle that still waits for one had it lost on its way.
    pub(super) fn tell_lost(&mut self, now: Millis<u64>) {
        let lost = self.members.iter().filter_map(|(key, member)| Some((key.clone(), member.request()?)));
        for (key, request) in lost.collect::<Vec<_>>() {
            self.answered(&key, request, &Err("The request was lost on its way.".to_owned()), now);
        }
        if let Some(running) = self.running.as_mut().filter(|running| running.is_beginning()) {
            running.updates_began(Err("The request was lost on its way.".to_owned()));
        }
    }

    /// Carries out what `question` asked about.
    pub(super) fn start(&mut self, question: Question, now: Millis<u64>) {
        let mut running = Running::new(question);
        if running.batch.act() == Act::Update {
            self.update(&mut running);
        }
        self.running = Some(running);
        self.ask_next(now);
    }

    /// Has the session update the dongles, one after the other; one that left is where they stop.
    fn update(&mut self, running: &mut Running) {
        let Latest::Found(release) = self.firmwares.latest() else {
            return running.updates_began(Err("The latest release is not known any more.".to_owned()));
        };
        let roles = running.to_update(|target| !has_left(&self.listing, &target.key));
        if roles.is_empty() {
            return running.updates_over();
        }
        let (version, is_anyway) = (version_text(&release.version), running.is_anyway);
        let sent = self.feed.send(|| {
            sw_panels::spawn(&self.api, "farm.update", move |caller| async move {
                let began = firmware::update(&caller, roles, version, is_anyway).await;
                Ok(Done::Began(began.map_err(|why| why.to_string())))
            })
        });
        if let Err(full) = sent {
            running.updates_began(Err(full.to_string()));
        }
    }

    /// Moves the press under way on: settles what the dongles say by now, and asks the next ones.
    pub(super) fn advance(&mut self, ctx: &Context, now: Millis<u64>) {
        let Some(running) = &mut self.running else { return };
        if running.batch.is_over() {
            return;
        }
        if running.batch.act() == Act::Update {
            running.look_at_updates(&self.firmwares);
        } else {
            running.look(&self.listing, &self.members, now);
        }
        // the deadline of a dongle that does not do it, and the steps of an update
        ctx.request_repaint_after(Millis::<u64>::new(100).into());
        self.ask_next(now);
        let is_quiet = |running: &Running| !running.was_asked && running.is_done();
        // its tile, which is in sight, shows what it did
        if self.running.as_ref().is_some_and(is_quiet) {
            self.running = None;
        }
    }

    /// Asks the dongles whose turn it is to be cut or cycled.
    fn ask_next(&mut self, now: Millis<u64>) {
        loop {
            let Some(running) = self.running.as_mut().filter(|running| running.batch.act() != Act::Update) else {
                return;
            };
            let act = running.batch.act();
            let targets = running.batch.next();
            if targets.is_empty() {
                return;
            }
            for target in targets {
                self.ask_one(act, &target, now);
            }
        }
    }

    /// Asks one dongle of a press, unless it cannot do it now: then the press says so at once.
    fn ask_one(&mut self, act: Act, target: &Target, now: Millis<u64>) {
        let key = target.key.as_str();
        let settled = match (self.listing.get(key), self.members.get(key)) {
            (Some(dongle), Some(member)) if !dongle.is_gone() => {
                let standing = member.standing(dongle);
                let holds = if act == Act::Cut {
                    member.holds_switch(&standing)
                } else {
                    member.holds_cycle(&standing)
                };
                match holds {
                    _ if member.request().is_some() => Some(Outcome::Refused("Another request to it is under way.".to_owned())),
                    Some(why) => Some(Outcome::Refused(why)),
                    None if act == Act::Cut && !member.power().is_on() => Some(Outcome::Done),
                    None => None,
                }
            }
            _ => Some(Outcome::Left),
        };
        match settled {
            Some(outcome) => {
                if let Some(running) = &mut self.running {
                    running.batch.settle(key, outcome);
                }
            }
            None => self.send(key, if act == Act::Cut { Request::Switch(false) } else { Request::Cycle }, now),
        }
    }

    /// Sends `request` to the dongle of `key`; one that cannot be sent is told as refused.
    pub(super) fn send(&mut self, key: &str, request: Request, now: Millis<u64>) {
        if let Err(why) = self.try_send(key, request) {
            self.answered(key, request, &Err(why), now);
        }
    }

    fn try_send(&mut self, key: &str, request: Request) -> Result<(), String> {
        let Some(member) = self.members.get_mut(key) else { return Ok(()) };
        let answer = {
            let key = key.to_owned();
            move |result: Result<(), Failed>| Ok(Done::Answered(key, request, result.map_err(|why| why.to_string())))
        };
        let api = &self.api;
        let sent = match request {
            Request::Switch(on) => {
                let call = member.switch(on)?;
                self.feed.send(|| sw_panels::spawn(api, "farm.switch", |_| async move { answer(call.await) }))
            }
            Request::Cycle => {
                let call = member.cycle()?;
                self.feed.send(|| sw_panels::spawn(api, "farm.cycle", |_| async move { answer(call.await) }))
            }
            Request::Connect => {
                let role = self.listing.get(key).and_then(|dongle| dongle.role.clone()).ok_or("It has no role.")?;
                let call = |caller| async move { answer(connect(caller, role).await) };
                self.feed.send(|| sw_panels::spawn(api, "farm.connect", call))
            }
        };
        sent.map_err(|full| full.to_string())?;
        member.asks(request);
        Ok(())
    }
}
