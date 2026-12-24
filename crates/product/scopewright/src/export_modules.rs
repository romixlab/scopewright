//! The export programs of this PC (FILE-15) in the window: the Settings window's page that lists them and lets the
//! person allow one, the start of it all with the app, and the hidden subcommand that confines a program before it runs.
//!
//! Only the page allows a program, by a click. No command does, so an agent, a tool or a script can't.

#[cfg(not(target_arch = "wasm32"))]
mod ask;
#[cfg(not(target_arch = "wasm32"))]
mod page;

use ve_theme::settings::SettingsUi;

/// The Settings window's page: its key, title and what it is about.
const PAGE: (&str, &str, &str) = (
    "export_programs",
    "Export programs",
    "The programs that write more export formats: which there are, and what each may do",
);
/// The words that find the page's panel in the Settings window's search.
const KEYWORDS: [&str; 8] = ["export", "program", "module", "plugin", "format", "permission", "allow", "network"];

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

/// Shows the programs of `commands` in the Settings window of `ctx` from now on.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn show(ctx: &egui::Context, commands: &sw_commands::Commands) {
    page::keep(ctx, commands.clone());
}

/// Looks for export programs and lets `commands` start them, each through this very program.
///
/// # Errors
///
/// The system does not say where this program is. No export program is used then.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn start(commands: &sw_commands::Commands) -> std::io::Result<()> {
    let program = std::env::current_exe()?;
    commands.use_export_programs(eventfull_module_host::Relay { program, command: RELAY.into() });
    Ok(())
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
                ve_theme::ActionButton::new("Look for export programs", "Reads the folders of export programs")
                    .disabled_because(Some("A browser page starts no programs. Use Scopewright on a PC for more formats")),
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
