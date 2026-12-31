//! The button that makes a lane of the filter in force (NET-7).

use egui::{Button, Ui};
use sw_api::sw_analyses_api::{Analyses as _, PacketsSettingsOwned};
use sw_api::sw_api_types::TrackRef;
use sw_api::sw_session_api::{JobId, Session as _};
use sw_net::Filter;
use sw_panels::{Api, Failed};
use ve_basics::calls::im_promise::Promise;
use ve_theme::{Tip, Tone};
use ww_api::prelude::MaxLen;

/// What the button says.
const LABEL: &str = "Make a lane";

/// The lane last asked for.
#[derive(Default)]
pub(crate) struct LaneMaker {
    making: Option<Promise<JobId, Failed>>,
    /// Why it was not made.
    failed: Option<String>,
}

impl LaneMaker {
    /// Takes the answer of the session.
    pub(crate) fn poll(&mut self) {
        let Some(making) = &mut self.making else { return };
        if making.is_waiting() {
            return;
        }
        self.failed = making.take().and_then(Result::err).map(|failure| failure.to_string());
        self.making = None;
    }

    /// The button for a lane of the packets of `track` that pass the filter `in_force`, beside the line where one is `typed`.
    pub(crate) fn button(&mut self, ui: &mut Ui, api: &Api, (track, in_force, typed): (TrackRef, &str, &str)) {
        let off = self.making.is_some().then(|| "The lane is being made.".to_owned()).or_else(|| off(in_force, typed));
        let button = ui.add_enabled(off.is_none(), Button::new(LABEL));
        let does = format!("Puts the packets that pass {in_force} on a lane of their own under the capture. It is saved with the project.");
        let button = Tip::new(LABEL).text(does).off_because(off.as_deref()).show(button);
        if button.clicked() {
            self.make(api, (track, in_force));
        }
    }

    fn make(&mut self, api: &Api, (track, filter): (TrackRef, &str)) {
        self.failed = None;
        match MaxLen::new(filter.to_owned()) {
            Ok(filter) => {
                let settings = PacketsSettingsOwned { filter, label: None };
                self.making = Some(sw_panels::spawn(api, "session.analyses.start", move |caller| async move {
                    let session = caller.session();
                    Ok(session.analyses().start(&caller.cx(), track, None, settings.into()).await?)
                }));
            }
            Err(error) => self.failed = Some(error.to_string()),
        }
    }

    /// Says under the line why the last lane was not made.
    pub(crate) fn failure(&self, ui: &mut Ui) {
        if let Some(why) = &self.failed {
            ve_theme::props::notice(ui, Tone::Crit, format!("The lane was not made: {why}"));
        }
    }
}

/// Why no lane can be made of the filter `in_force` while `typed` stands in the line.
fn off(in_force: &str, typed: &str) -> Option<String> {
    if let Err(why) = Filter::parse(typed) {
        return Some(format!("The filter is wrong. {why}"));
    }
    if !in_force.trim().is_empty() {
        return None;
    }
    Some(if typed.trim().is_empty() {
        "The filter is empty, and the lane of the capture has every packet. Write a filter and press Enter.".to_owned()
    } else {
        "The filter is not in force yet. Press Enter in its line.".to_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_is_off_with_the_reason_until_a_filter_is_in_force() {
        let said = |in_force, typed| off(in_force, typed).unwrap_or_default();
        assert!(said("", "").contains("empty"));
        assert!(said("", "udp").contains("not in force yet"));
        assert!(said("udp", "udp.prot").contains("no field is called udp.prot"));
        assert_eq!(off("udp", "udp"), None);
        assert_eq!(off("udp", "tcp"), None, "the lane is of the one in force");
    }
}
