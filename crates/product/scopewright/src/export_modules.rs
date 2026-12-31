//! The module programs of this PC (DATA-14, FILE-15) in the window: the Settings window's page that lists them and lets the
//! person allow one, the start of it all with the app, and the hidden subcommand that confines a program before it runs.
//!
//! Only the page allows a program, by a click, and only the page turns off one that is allowed by its signature (DATA-23). No
//! command does either, so an agent, a tool or a script can't through Scopewright. What runs as the person outside it can
//! change the files of the list.

#[cfg(not(target_arch = "wasm32"))]
mod ask;
#[cfg(not(target_arch = "wasm32"))]
mod page;
#[cfg(not(target_arch = "wasm32"))]
mod signed;
#[cfg(not(target_arch = "wasm32"))]
mod withdrawn;

use ve_theme::props::Switch;
use ve_theme::settings::{Setting, SettingsUi};

/// The setting that lists the programs on PATH too (DATA-24).
pub(crate) const PATH_PROGRAMS: &str = "exports.path_programs";

/// The Settings window's page: its key, title and what it is about.
const PAGE: (&str, &str, &str) = (
    "export_programs",
    "Module programs",
    "The programs that write more export formats, read more files or work on tables: which there are, and what each may do",
);
/// The words that find the page's panel in the Settings window's search.
const KEYWORDS: [&str; 17] = [
    "export programs",
    "module",
    "plugin",
    "format",
    "permission",
    "allow",
    "signature",
    "withdrawn",
    "network",
    "read",
    "reader",
    "import",
    "file",
    "step",
    "table",
    "curve",
    "path",
];

/// The name of the list of withdrawn module programs among the texts of a manifest. The release workflow and the README of
/// `deploy/withdrawn-modules` name it too.
#[cfg(not(target_arch = "wasm32"))]
const WITHDRAWN: &str = "withdrawn-modules";
/// The name of its signature.
#[cfg(not(target_arch = "wasm32"))]
const WITHDRAWN_SIGNATURE: &str = "withdrawn-modules.minisig";

/// The first argument of the program where it runs as the relay of a module: it limits itself, then becomes the module.
#[cfg(not(target_arch = "wasm32"))]
pub const RELAY: &str = "export-module-relay";

/// Runs the relay where `args`, those of this process with its own name first, ask for it. It comes back only with why it
/// did not become the module; `None`: `args` ask for something else.
///
/// Called before anything else, while the process has one thread.
#[cfg(not(target_arch = "wasm32"))]
pub fn relay(args: impl IntoIterator<Item = std::ffi::OsString>) -> Option<eventfull_module_host::ConfineError> {
    let mut args = args.into_iter().skip(1);
    (args.next()? == RELAY).then(|| eventfull_module_host::relay_main(args))
}

/// Looks for module programs, of every contract, and lets `commands` start them, each through this very program. Those signed
/// with the release or the backup key of `keys` are allowed by that. The key of the nightlies is not among them: it lies in a
/// build service. Those that `withdrawn` names, the signed list of the build and its signature, do not start. What the person
/// has to know where the keys do not read.
///
/// # Errors
///
/// The system does not say where this program is. No program of a module is used then.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn start(
    commands: &sw_commands::Commands,
    keys: Option<crate::updates::KeyTexts<'_>>,
    withdrawn: Option<(&str, &str)>,
) -> std::io::Result<Option<String>> {
    let program = std::env::current_exe()?;
    let keys = keys.map(|keys| sw_export_programs::ModuleKeys::of(keys.release, keys.backup)).transpose();
    let warning = match keys {
        Ok(keys) => {
            if let Some(keys) = keys {
                commands.trust_module_keys(keys);
            }
            None
        }
        Err(error) => Some(format!("No signature of a module program counts: the build's release keys do not read: {error}")),
    };
    if let Some((list, signature)) = withdrawn {
        commands.module_programs().carry_withdrawn(sw_export_programs::WithdrawnTexts { list, signature });
    }
    commands.use_export_programs(eventfull_module_host::Relay { program, command: RELAY.into() });
    Ok(warning)
}

/// What takes the texts that an update check brings along with the manifest of a release: the list of withdrawn module programs
/// for those of `commands`. A channel that sends none changes nothing. It is called on the thread of the check.
#[cfg(not(target_arch = "wasm32"))]
pub fn on_attached(commands: &sw_commands::Commands) -> ve_self_update::OnAttached {
    let programs = std::sync::Arc::downgrade(commands.module_programs());
    ve_self_update::OnAttached::new(move |attached| {
        if let Some(programs) = programs.upgrade() {
            take_attached(&programs, attached);
        }
    })
}

/// Gives `programs` the list of withdrawn ones among the texts `attached` to a manifest, where there is one. It may wait for the
/// disk.
#[cfg(not(target_arch = "wasm32"))]
pub fn take_attached(programs: &std::sync::Arc<sw_export_programs::Programs>, attached: &ve_release::manifest::Attached) {
    let (list, signature) = (attached.get(WITHDRAWN), attached.get(WITHDRAWN_SIGNATURE));
    if list.is_none() && signature.is_none() {
        return;
    }
    // one without the other is damaged, which the page says
    let texts = sw_export_programs::WithdrawnTexts {
        list: list.unwrap_or_default(),
        signature: signature.unwrap_or_default(),
    };
    programs.refresh_withdrawn(texts);
}

/// A line for each program that came into use by its signature or was withdrawn, once each.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn take_news(commands: &sw_commands::Commands) -> Vec<String> {
    page::take_news(commands)
}

/// Declares the page on the Settings window. `on_path`: whether the programs on PATH are listed, and why that can't be changed
/// here where it can't. What the person chose of it, if they did.
#[cfg_attr(
    target_arch = "wasm32",
    expect(unused_variables, reason = "the page of a browser has nothing to keep")
)]
pub(crate) fn declare(ctx: &egui::Context, s: &mut SettingsUi<'_>, on_path: (bool, Option<String>)) -> Option<bool> {
    let (page, title, about) = PAGE;
    let mut chosen = None;
    s.category(page, title, about, |s| {
        chosen = path_switch(s, on_path);
        s.custom("export_programs.panel", &KEYWORDS, |ui| {
            #[cfg(not(target_arch = "wasm32"))]
            page::ui(ctx, ui);
            #[cfg(target_arch = "wasm32")]
            ui.add(
                ve_theme::ActionButton::new("Look for module programs", "Reads the folders of module programs")
                    .disabled_because(Some("A browser page starts no programs. Use Scopewright on a PC for more formats, files and steps")),
            );
        });
    });
    chosen
}

/// The row of [PATH_PROGRAMS], which `is_on` or not and can't be changed for the reason `fixed`; what the person chose.
fn path_switch(s: &mut SettingsUi<'_>, (is_on, fixed): (bool, Option<String>)) -> Option<bool> {
    let fixed = if cfg!(target_arch = "wasm32") {
        Some("A browser page starts no programs".to_owned())
    } else {
        fixed
    };
    let setting = Setting::new(PATH_PROGRAMS, "Programs on PATH")
        .description("Lists programs named scopewright-NAME in the folders of PATH too. None is started by that")
        .tooltip(format!("{PATH_PROGRAMS}: PATH names the folders in which this system looks for programs"))
        .disabled_because(fixed.clone())
        .default_text("on")
        .modified(!is_on);
    let mut now = is_on;
    let row = s.row(setting, |ui| {
        let switch = Switch::new(&mut now, "").tooltip("On: those programs are listed below. Off: no folder of PATH is read");
        ui.add(switch.disabled_because(fixed.clone()));
    });
    if row.is_some_and(|row| row.reset_clicked) {
        now = true;
    }
    (now != is_on).then_some(now)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::relay;

    #[test]
    fn only_its_own_first_argument_starts_the_relay() {
        for args in [
            &["scopewright"][..],
            &["scopewright", "check"],
            &["scopewright", "check", super::RELAY],
            &[super::RELAY],
        ] {
            assert!(relay(args.iter().map(Into::into)).is_none(), "{args:?}");
        }
    }
}
