//! The settings of the project that a panel shows and sets.

use crate::entries::Revision;
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_api::sw_data_api::{Data as _, SETTING_KEY_MAX, SETTING_VALUE_MAX};
use sw_commands::Commands;
use sw_panel_files::setting;
use sw_panels::{Api, Failed, Started};
use sw_settings::project_keys;
use ve_basics::calls::im_promise::Spec;
use ve_device::State;
use ww_api::prelude::MaxLen;

/// A setting that was sent, and why it was refused, if it was.
type Ended = (&'static str, Result<String, String>);

/// The settings in use in the project in front.
pub(crate) struct ProjectSettings {
    commands: Commands,
    api: Api,
    /// What was read last, and the same by its keys.
    read: Option<(Arc<sw_settings::Settings>, serde_json::Value)>,
    /// When a setting was another one last.
    pub(crate) changed: Revision,
    sent: Started<Ended>,
    waiting: Vec<&'static str>,
    refused: BTreeMap<&'static str, String>,
    last: Option<Result<String, String>>,
}

impl ProjectSettings {
    pub(crate) fn new(commands: Commands, api: Api) -> Self {
        Self {
            commands,
            api,
            read: None,
            changed: Revision::default(),
            sent: Started::new(),
            waiting: Vec::new(),
            refused: BTreeMap::new(),
            last: None,
        }
    }

    /// Reads the settings where they changed, and takes the answers to what was set.
    pub(crate) fn poll(&mut self, now: Revision) {
        for ended in self.sent.poll() {
            match ended {
                Ok((key, answer)) => self.answered(key, answer),
                // the calls answer their own failures; only the end of the session cancels one
                Err(failure) => {
                    self.waiting.clear();
                    self.last = Some(Err(failure.to_string()));
                }
            }
        }
        let settings = self.commands.settings_of(self.commands.focused());
        if self.read.as_ref().is_some_and(|(known, _)| Arc::ptr_eq(known, &settings)) {
            return;
        }
        let by_key = setting::by_key(&settings);
        self.read = Some((settings, by_key));
        self.changed = now;
    }

    /// The value of `key` as a field shows it; `None` where none is set.
    pub(crate) fn text(&self, key: &str) -> Option<String> {
        let (_, all) = self.read.as_ref()?;
        setting::text_at(all, key)
    }

    /// The state of the control that sets `key`.
    pub(crate) fn state(&self, key: &str) -> State {
        if self.waiting.iter().any(|waiting| *waiting == key) {
            return State::busy("asked");
        }
        self.refused.get(key).map_or(State::Ready, |why| State::refused(why.clone()))
    }

    /// What the last change came to.
    pub(crate) fn last(&self) -> Option<&Result<String, String>> {
        self.last.as_ref()
    }

    /// Sets `key` of the project to what the person typed, by the command that the Data page sends.
    pub(crate) fn set(&mut self, key: &'static str, text: &str) {
        if self.waiting.contains(&key) {
            return;
        }
        match asked(key, text) {
            Ok((name, value)) => self.send(key, (name, value), text.to_owned()),
            Err(why) => self.answered(key, Err(why)),
        }
    }

    fn send(&mut self, key: &'static str, (name, value): (Key, Value), said: String) {
        let api = &self.api;
        let started = self.sent.start(|| {
            sw_panels::run(api, Spec::command("panel.set_setting"), move |caller| {
                let (name, value, said) = (name.clone(), value.clone(), said.clone());
                async move {
                    let answer = caller.data().set_setting(&caller.cx(), name, Some(value)).await;
                    let answer = answer.map_err(|error| Failed::from(error).to_string());
                    Ok((key, answer.map(|()| format!("The setting {key} of the project is {said}."))))
                }
            })
        });
        match started {
            Ok(()) => self.waiting.push(key),
            Err(full) => self.answered(key, Err(full.to_string())),
        }
    }

    fn answered(&mut self, key: &'static str, answer: Result<String, String>) {
        self.waiting.retain(|waiting| *waiting != key);
        match &answer {
            Ok(_) => drop(self.refused.remove(key)),
            Err(why) => drop(self.refused.insert(key, why.clone())),
        }
        self.last = Some(answer);
    }
}

type Key = MaxLen<String, SETTING_KEY_MAX>;
type Value = MaxLen<String, SETTING_VALUE_MAX>;

/// What the command takes for `key` and the typed `text`.
fn asked(key: &str, text: &str) -> Result<(Key, Value), String> {
    let value = project_keys::typed(key, text)?;
    let name = Key::new(key.to_owned()).map_err(|error| error.to_string())?;
    Ok((name, Value::new(value).map_err(|error| error.to_string())?))
}

#[cfg(test)]
mod tests {
    use super::asked;

    #[test]
    fn a_wrong_value_is_not_sent() {
        assert!(asked("timeline.fold_lanes", "true").is_ok());
        assert!(asked("timeline.fold_lanes", "perhaps").is_err());
    }
}
