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

use ve_theme::settings::SettingsUi;

/// The Settings window's page: its key, title and what it is about.
const PAGE: (&str, &str, &str) = (
    "export_programs",
    "Module programs",
    "The programs that write more export formats, read more files or work on tables: which there are, and what each may do",
);
/// The words that find the page's panel in the Settings window's search.
const KEYWORDS: [&str; 15] = [
    "export programs",
    "module",
    "plugin",
    "format",
    "permission",
    "allow",
    "signature",
    "network",
    "read",
    "reader",
    "import",
    "file",
    "step",
    "table",
    "curve",
];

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
/// build service. What the person has to know where the keys do not read.
///
/// # Errors
///
/// The system does not say where this program is. No program of a module is used then.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn start(commands: &sw_commands::Commands, keys: Option<crate::updates::KeyTexts<'_>>) -> std::io::Result<Option<String>> {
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
    commands.use_export_programs(eventfull_module_host::Relay { program, command: RELAY.into() });
    Ok(warning)
}

/// A line for each signed program that came into use, once each.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn take_news(commands: &sw_commands::Commands) -> Vec<String> {
    page::take_news(commands)
}

/// Declares the page on the Settings window.
#[cfg_attr(
    target_arch = "wasm32",
    expect(unused_variables, reason = "the page of a browser has nothing to keep")
)]
pub(crate) fn declare(ctx: &egui::Context, s: &mut SettingsUi<'_>) {
    let (page, title, about) = PAGE;
    s.category(page, title, about, |s| {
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
