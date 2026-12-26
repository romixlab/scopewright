//! An updater in memory, for tests: it writes nothing, follows a script and keeps what it was asked.

use std::collections::BTreeMap;
use std::future::poll_fn;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::task::{Poll, Waker};
use wire_weaver::call::{BoxFuture, Source};
use ww_si::Bytes;

use crate::{Cause, FirmwareUpdater, Flash, Release, Run, Step, VersionOwned};

/// The size of its image.
const SIZE: Bytes<u32> = Bytes::new(214 * 1024);
/// How much of it is written while a write is held or breaks.
const PART: Bytes<u32> = Bytes::new(90 * 1024);
/// The steps in their order.
const STEPS: [Step; 4] = [Step::Check, Step::Restart, Step::Write, Step::Back];

/// What an update of a device does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Script {
    /// It takes every step.
    #[default]
    Works,
    /// It stays at this step until it gets another script.
    HoldsAt(Step),
    /// This step fails, for this reason.
    FailsAt(Step, &'static str),
}

#[derive(Debug, Default)]
struct State {
    /// Why the latest release cannot be looked up.
    offline: Option<&'static str>,
    script: Script,
    /// The devices with a script of their own, by serial.
    own: BTreeMap<String, Script>,
    /// The devices asked for, by serial, in their order.
    asked: Vec<String>,
    /// What broken writes left, by serial.
    left: BTreeMap<String, Flash>,
    held: Vec<Waker>,
}

/// An updater of any device. Its latest release is 0.25.0.
#[derive(Debug, Default)]
pub struct FakeUpdater(Mutex<State>);

impl FakeUpdater {
    /// Its latest release.
    pub fn release() -> Release {
        Release {
            version: VersionOwned::new(0, 25, 0),
            published: "9 Dec 2026".to_owned(),
            notes: vec!["The meter keeps its window.".to_owned()],
            takes: None,
        }
    }

    /// Every device without a script of its own follows `script` from now on, also one that is held.
    pub fn play(&self, script: Script) {
        self.change(|state| state.script = script);
    }

    /// The device of `serial` follows `script` from now on.
    pub fn play_for(&self, serial: &str, script: Script) {
        self.change(|state| drop(state.own.insert(serial.to_owned(), script)));
    }

    /// The latest release cannot be looked up from now on, for this reason; with `None` it can.
    pub fn go_offline(&self, why: Option<&'static str>) {
        self.change(|state| state.offline = why);
    }

    /// The serials of the devices it was asked to update, in their order.
    pub fn asked(&self) -> Vec<String> {
        self.state().asked.clone()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, change: impl FnOnce(&mut State)) {
        let held = {
            let mut state = self.state();
            change(&mut state);
            std::mem::take(&mut state.held)
        };
        held.into_iter().for_each(Waker::wake);
    }

    /// Waits while the device of `serial` is held at `step`; then the reason if the step fails.
    async fn step(&self, serial: &str, step: Step) -> Result<(), Cause> {
        poll_fn(|cx| {
            let mut state = self.state();
            match state.own.get(serial).copied().unwrap_or(state.script) {
                Script::HoldsAt(held) if held == step => {
                    state.held.push(cx.waker().clone());
                    Poll::Pending
                }
                Script::FailsAt(failing, why) if failing == step => Poll::Ready(Err(Cause::Updater(why.into()))),
                Script::Works | Script::HoldsAt(_) | Script::FailsAt(..) => Poll::Ready(Ok(())),
            }
        })
        .await
    }
}

impl FirmwareUpdater for FakeUpdater {
    fn latest(&self) -> BoxFuture<'_, Result<Release, Source>> {
        let latest = match self.state().offline {
            Some(why) => Err(why.into()),
            None => Ok(Self::release()),
        };
        Box::pin(std::future::ready(latest))
    }

    fn waiting(&self, serial: &str) -> Option<Flash> {
        self.state().left.get(serial).copied()
    }

    fn update<'a>(&'a self, serial: &'a str, release: &'a Release, run: Run) -> BoxFuture<'a, Result<VersionOwned, Cause>> {
        Box::pin(async move {
            self.state().asked.push(serial.to_owned());
            for step in STEPS {
                run.at(step);
                if step == Step::Write {
                    run.wrote(PART, SIZE);
                    // from here on the old firmware is gone
                    self.state().left.insert(serial.to_owned(), Flash::Partial);
                }
                self.step(serial, step).await?;
                if step == Step::Write {
                    run.wrote(SIZE, SIZE);
                    self.state().left.remove(serial);
                }
            }
            Ok(release.version.clone())
        })
    }
}
