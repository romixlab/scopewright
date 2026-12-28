//! Which scripts of the project need a device that is not connected: a menu that offers one says so, and what to connect.

use crate::stage::Stage;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use sw_api::Caller;
use sw_panels::{Failed, Started};
use sw_script_api::{CheckReportOwned, FindingOwned, ScriptId, ScriptRevision, Scripts as _};
use wire_weaver::ww_api::mount::MountPresenceOwned;

/// How often it is read again while a menu may be open, in seconds of egui's time.
const LOOK_EVERY: f64 = 1.0;
/// Most scripts looked at for one menu: a check of a long one takes a while. Those after them are offered as they are.
const LOOKED_MAX: usize = 128;
/// What the paths of the commands of devices begin with.
const DEVICES: &str = "devices.";
/// How the check of a script ends its warning about a name no device has: such a call has no path.
const NOT_CONNECTED: &str = "is connected";

/// Why a script cannot be used now, by script; one that can is not in it.
pub(crate) type Missing = BTreeMap<ScriptId, String>;

/// The scripts at their revisions, and the roles whose device is connected.
type Of = (Vec<(ScriptId, ScriptRevision)>, BTreeSet<String>);

/// What was read of the scripts, and what of.
type Read = (Of, Arc<Missing>);

/// What the scripts of the project need, read while a menu may be open.
#[derive(Default)]
pub(crate) struct Needs {
    read: Option<Read>,
    reading: Started<Option<Read>>,
    /// When, in egui's time, it is read again.
    again_at: f64,
}

impl Needs {
    /// Takes what was read, and reads again now and then while `is_menu` says that a menu may be open.
    pub(crate) fn follow(&mut self, stage: &Stage<'_>, is_menu: bool) {
        if let Some(read) = self.reading.poll().into_iter().flatten().flatten().next_back() {
            self.read = Some(read);
            stage.ctx.request_repaint();
        }
        let now = stage.ctx.input(|input| input.time);
        let Some(api) = stage.api.filter(|_| is_menu && self.reading.is_empty() && now >= self.again_at) else {
            return;
        };
        self.again_at = now + LOOK_EVERY;
        let programs = stage.commands.programs_shown();
        let scripts = programs.iter().take(LOOKED_MAX).map(|info| (info.script, info.revision)).collect();
        let was = self.read.as_ref().map(|(of, _)| of.clone());
        // full only while one is under way, which was asked
        self.reading
            .start(|| sw_panels::spawn(api, "scripts.check", |caller| look(caller, scripts, was)))
            .ok();
    }

    /// Why which script cannot be used now, as it was read last.
    pub(crate) fn missing(&self) -> Arc<Missing> {
        self.read.as_ref().map(|(_, missing)| Arc::clone(missing)).unwrap_or_default()
    }

    /// Forgets what was read: the timeline shows another project.
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }
}

/// What `scripts` need; `None` while they and the connected devices are as in `was`.
async fn look(api: Caller, scripts: Vec<(ScriptId, ScriptRevision)>, was: Option<Of>) -> Result<Option<Read>, Failed> {
    let there = roles_there(api.clone()).await?;
    let of = (scripts, there);
    if was.as_ref() == Some(&of) {
        return Ok(None);
    }
    let (cx, mut missing) = (api.cx(), Missing::new());
    for (script, _) in &of.0 {
        // one that cannot be checked says why where it is put or opened
        let Ok(report) = api.scripts().check(&cx, *script).await else {
            continue;
        };
        if let Some(why) = lacks(&report, &of.1) {
            missing.insert(*script, why);
        }
    }
    Ok(Some((of, Arc::new(missing))))
}

/// The device that the script of `report` needs and that is not `there`, as a sentence that says what to do.
fn lacks(report: &CheckReportOwned, there: &BTreeSet<String>) -> Option<String> {
    let mut roles = report.calls.iter().filter_map(|call| role(call.path.as_ref()?.as_str()));
    if let Some(role) = roles.find(|role| !there.contains(*role)) {
        return Some(format!("It uses {role}, which is not connected. Connect it first"));
    }
    let is_nameless = |finding: &&FindingOwned| finding.error.message.as_str().ends_with(NOT_CONNECTED);
    let found = report.findings.iter().find(is_nameless)?;
    Some(format!(
        "Its check says: {}. Connect it first, or name another in the script",
        found.error.message.as_str()
    ))
}

/// The role in the path of a device's command.
pub(crate) fn role(path: &str) -> Option<&str> {
    path.strip_prefix(DEVICES)?.split(['.', '[']).next().filter(|role| !role.is_empty() && *role != "*")
}

/// The roles whose device is connected.
pub(crate) async fn roles_there(api: Caller) -> Result<BTreeSet<String>, Failed> {
    let cx = api.cx();
    let mut there = BTreeSet::new();
    for index in api.devices_valid_indices(&cx).await?.iter() {
        let slot = api.devices(&cx, index).await?;
        if matches!(slot.presence(&cx).await?, MountPresenceOwned::Up { .. }) {
            there.insert(api.devices_key(&cx, index).await?.0.to_string());
        }
    }
    Ok(there)
}

#[cfg(test)]
mod tests {
    use super::{lacks, role};
    use std::collections::BTreeSet;
    use sw_api_types::Effects;
    use sw_script_api::{
        CallListId, CheckReportOwned, CommandCallOwned, FindingOwned, ScriptErrorOwned, ScriptRevision, Severity, TextPlace,
    };
    use ww_api::prelude::MaxLen;

    fn report(paths: &[&str], warnings: &[&str]) -> CheckReportOwned {
        let call = |path: &&str| CommandCallOwned {
            at: TextPlace { line: 1, column: 1 },
            path: Some(MaxLen::new((*path).to_owned()).expect("short")),
            effects: Effects::READ,
            changed_by: None,
            is_new: false,
        };
        let finding = |text: &&str| FindingOwned {
            severity: Severity::Warning,
            error: ScriptErrorOwned {
                at: None,
                message: MaxLen::new((*text).to_owned()).expect("short"),
            },
        };
        CheckReportOwned {
            revision: ScriptRevision(1),
            findings: MaxLen::new(warnings.iter().map(finding).collect()).expect("few"),
            calls: MaxLen::new(paths.iter().map(call).collect()).expect("few"),
            safe: MaxLen::default(),
            more: false,
            seen: false,
            list: CallListId(1),
        }
    }

    #[test]
    fn a_script_names_the_device_it_lacks() {
        let there = BTreeSet::from(["pw0".to_owned()]);
        assert_eq!(lacks(&report(&["devices.pw0.plug.vbus_cycle", "view.show"], &[]), &there), None);
        let why = lacks(&report(&["devices.pw0.plug.cc", "devices.scope.start"], &[]), &there).expect("one is not there");
        assert_eq!(why, "It uses scope, which is not connected. Connect it first");
        let why = lacks(&report(&[], &["no device with the name `psu` is connected"]), &there).expect("its check says so");
        assert!(why.contains("`psu`"), "{why}");
        assert_eq!(lacks(&report(&[], &["`x` is never used"]), &there), None);
    }

    #[test]
    fn the_role_of_a_command_is_its_devices() {
        assert_eq!(role("devices.pw0.plug.vbus_cycle"), Some("pw0"));
        assert_eq!(role("session.history.undo"), None);
        assert_eq!(role("devices.*.plug"), None);
    }
}
