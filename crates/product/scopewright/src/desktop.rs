//! The program on a PC: the command line and the settings, then the log, the crash guard and the eframe window, the MCP
//! bridge, or the settings commands.

use crate::call_cli::CallArgs;
use crate::check_cli::CheckArgs;
use crate::cli::{self, Command};
use crate::display::{self, Display, Projects};
use crate::export_cli::ExportArgs;
use crate::link_cli::{self, Given};
use crate::self_skill::AtStart;
use crate::{call_cli, chart_cli, check_cli, config, export_cli, guide_cli, install, script_cli};
use core::error::Error;
use logweaver_marks::Text;
use scopewright::logging::{self, Log};
use scopewright::{APP_ID, App, DISPLAY_NAME, Layered, Sources};
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use vc_ui::{Exit, ExitError};
use ve_basics::BuildInfo;

/// The window at first start, in points.
const WINDOW: egui::Vec2 = egui::vec2(1100.0, 700.0);
/// The smallest window the layout still works in, in points.
const WINDOW_MIN: egui::Vec2 = egui::vec2(480.0, 320.0);

/// Runs what the command line asks for.
pub(crate) fn main() -> ExitCode {
    // before any thread: a relay limits its whole process
    scopewright::export_modules::relay(std::env::args_os()).map_or_else(run, |error| exit(Err(error.into())))
}

/// Runs the app itself, or the command given.
fn run() -> ExitCode {
    let build = scopewright::build_info();
    scopewright::session::embed_snapshots();
    let cli = cli::parse(&build);
    if let Err(why) = link_cli::alone(std::env::args_os().skip(1)) {
        return exit(Err(why.into()));
    }
    let tool = sw_settings::tool(build.version);
    let sources = config::sources(&tool, &cli);
    let Some(command) = &cli.command else {
        if cli.self_check {
            return exit(install::self_check(&build, &mut std::io::stdout()).map_err(Into::into));
        }
        let given = match Given::of(cli.file) {
            Ok(given) => given,
            Err(why) => return exit(Err(why.into())),
        };
        // an app has to start: a bad value falls back and is a warning in the window
        return window(build, Layered::load(tool, sources), (Data::new(cli.data), given)).unwrap_or_else(|error| exit(Err(error.into())));
    };
    let alone = [
        (cli.self_check, "--self-check stands alone: give it without a command"),
        (cli.data.is_some(), "--data is the window's: give it without a command"),
        (cli.file.is_some(), "a file is the window's: give it without a command"),
    ];
    match alone.into_iter().find(|(is_given, _)| *is_given) {
        Some((_, why)) => exit(Err(why.into())),
        None => run_command(command, &build, (&tool, &sources)),
    }
}

/// Runs `command`, with the settings of `sources`.
fn run_command(command: &Command, build: &BuildInfo, (tool, sources): (&vc_settings::Tool<sw_settings::Settings>, &Sources)) -> ExitCode {
    let (out, err) = (&mut std::io::stdout(), &mut std::io::stderr());
    let done = |()| ExitCode::SUCCESS;
    let ran: Result<ExitCode, Box<dyn Error>> = match command {
        // as text alone: `finish` ends quietly with 0 for a closed pipe, and to an agent that is a lost connection
        Command::Mcp { window } => sw_serve::stdio(*window).map(done).map_err(|error| error.to_string().into()),
        Command::Call(args) => call(args, (out, err)).map_err(Into::into),
        Command::Config { command } => config::config(tool, sources, command, out, err).map(done).map_err(Into::into),
        Command::Check(args) => check(args, (tool, sources), (out, err)).map_err(Into::into),
        Command::Script { command } => script_cli::run(command, out, err).map_err(Into::into),
        Command::Chart(args) => chart_cli::run(args, out, err).map(done).map_err(Into::into),
        Command::Guide(args) => guide_cli::run(args, out).map(done).map_err(Into::into),
        Command::Export(args) => export(args, (tool, sources), (out, err)).map_err(Into::into),
        Command::SelfManage { command } => install::run(command, build, out).map(done).map_err(Into::into),
    };
    ran.unwrap_or_else(|error| exit(Err(error)))
}

/// Makes the call that `args` name, or prints the help of `call`.
fn call(args: &CallArgs, (out, err): (&mut dyn Write, &mut dyn Write)) -> Result<ExitCode, ExitError> {
    if !args.asks_own_help() {
        return call_cli::run(args, out, err);
    }
    cli::print_help_of("call").map_err(|error| Exit::FAILURE.error("the help cannot be written").with_source(error))?;
    Ok(ExitCode::SUCCESS)
}

/// Runs the export that `args` name, with the settings of `sources`.
fn export(
    args: &ExportArgs,
    (tool, sources): (&vc_settings::Tool<sw_settings::Settings>, &Sources),
    (out, err): (&mut dyn Write, &mut dyn Write),
) -> Result<ExitCode, ExitError> {
    let settings = config::load(tool, sources, err)?.settings.exports;
    export_cli::run(args, &settings, out, err)
}

/// Checks the project that `args` name, or the settings of `sources` when they name none.
fn check(
    args: &CheckArgs,
    (tool, sources): (&vc_settings::Tool<sw_settings::Settings>, &Sources),
    (out, err): (&mut dyn Write, &mut dyn Write),
) -> Result<ExitCode, ExitError> {
    if args.project.is_some() {
        return check_cli::run(args, out, err);
    }
    config::check(tool, sources, out, err)?;
    Ok(ExitCode::SUCCESS)
}

/// The exit code of a run that ended with `ran`, and its error said on the console.
fn exit(ran: Result<(), Box<dyn Error>>) -> ExitCode {
    vc_ui::finish("scopewright", ran, |_| None).into()
}

/// Where the window keeps its state, its logs and what is not saved yet.
struct Data {
    /// The folder; `None` where the system names none.
    folder: Option<PathBuf>,
    /// The file of the window's state, for a folder given with `--data`; eframe finds its own otherwise.
    state: Option<PathBuf>,
}

impl Data {
    /// The folder `given` with `--data`, else the system's for the app.
    fn new(given: Option<PathBuf>) -> Self {
        // absolute: a later change of the working folder must not move it
        let given = given.map(|folder| std::path::absolute(&folder).unwrap_or(folder));
        Self {
            state: given.as_ref().map(|folder| folder.join("app.ron")),
            folder: given.or_else(|| eframe::storage_dir(APP_ID)),
        }
    }
}

/// Runs the app with the settings `layered` and its files in `data` until its window closes, what was `given` open in it; the exit code asks a watching launcher for a
/// restart when the badge's Restart closed it.
fn window(info: BuildInfo, layered: Layered, (data, given): (Data, Option<Given>)) -> eframe::Result<ExitCode> {
    // The log starts before the rest, so a start that fails is in it; without it the app still runs, and says so.
    let log = logging::install_bridges().and_then(|()| Log::start(data.folder.clone()));
    let no_log = log.as_ref().err().map(|error| format!("This run keeps no log: {error}"));
    if let Some(text) = &no_log {
        tracing::warn!("{text}");
    }
    let notices = log.as_ref().map(Log::notices).unwrap_or_default();
    logweaver_marks::info!("started {version}, commit {commit}", version = info.version, commit = info.git_sha);

    // The taskbar groups the window under the Start menu entry, which carries the same id (deploy/scopewright.iss).
    if let Err(error) = ve_launch::launch::set_app_id(scopewright::APP_USER_MODEL_ID) {
        let error = Text::format(format_args!("{error}"));
        logweaver_marks::warn!("the AppUserModelID was refused: {error}", error = error.as_str());
    }

    // A start that died before its first frame moves the saved state aside (ve_basics StartupGuard).
    let guard = ve_basics::StartupGuard::begin(data.folder.clone());
    if let Some(moved) = &guard.recovered {
        let moved = Text::format(format_args!("{}", moved.display()));
        logweaver_marks::warn!("last start failed before the first frame; saved state moved to {moved}", moved = moved.as_str());
    }

    // where the window was before a restart into another release (PLAT-48)
    let (launched, bad_launch) = scopewright::updates::launched();
    let placement = ve_update::PlacementStore::runtime().take_restarted(launched.as_ref().and_then(|l| l.watcher));
    let options = eframe::NativeOptions {
        viewport: viewport(placement),
        renderer: eframe::Renderer::Wgpu,
        persistence_path: data.state,
        // vsync off on Wayland, where a hidden window would block the event loop (vhrd_egui PLT-11)
        ..ve_native::native_options()
    };
    let relaunch = scopewright::updates::relaunch(launched.as_ref());
    let planned = relaunch.clone();
    let updates = scopewright::updates::UpdatesRead::of(&layered);
    // on Wayland each window has a thread of its own, so a slow or hidden one holds no other up (vhrd_egui PLT-25)
    let (shown_on, projects, folder) = (Display::of_process(), Projects::default(), data.folder.clone());
    let (held, last_run) = (projects.clone(), display::told(folder.as_deref()));
    let AtStart { skill, notices: renewed, warnings: not_renewed } = AtStart::of(launched.as_ref());
    let make = move |cx: &ve_native::WindowCx<'_>| -> Result<Box<dyn ve_native::WindowApp>, ve_native::AppError> {
        let mut app = App::new(cx, Some(guard), info, layered, data.folder)?;
        app.use_programs((crate::RELEASE_KEYS, crate::WITHDRAWN_MODULES), std::env::var_os("PATH"));
        held.hold(app.session().commands().clone());
        says_of_start(
            &mut app,
            &cx.egui_ctx,
            no_log.into_iter().chain(bad_launch).chain(not_renewed),
            notices.into_iter().chain(renewed),
        );
        app.use_skill(&cx.egui_ctx, skill);
        if let Some(projects) = last_run {
            app.tell_desktop_ended(display::TOLD, projects);
        }
        if let Some(given) = given {
            given.open(&mut app);
        }
        follow_updates(&mut app, &cx.egui_ctx, (&updates, launched.as_ref()), relaunch);
        Ok(Box::new(app))
    };
    let ran = display::outlived(shown_on.as_ref(), || ve_native::run_windows(APP_ID, options, make));
    if ran.is_none() {
        display::end(&projects, folder.as_deref());
    }
    if let Ok(log) = log
        && let Err(error) = log.finish()
    {
        // The log cannot hold its own failure: the console gets it.
        tracing::error!("the log ended with an error: {error}");
    }
    let Some(ran) = ran else {
        return Ok(ExitCode::from(sw_launch::DESKTOP_ENDED));
    };
    // the bar's Restart closed the window: the installed release starts in its place
    let code = planned.finish(&ve_update::PlacementStore::runtime()).unwrap_or_else(|error| {
        tracing::error!("the restart did not start the installed release: {error}");
        ExitCode::FAILURE
    });
    ran.map(|()| code)
}

/// The window as it opens, where `placement` says it was.
fn viewport(placement: Option<ve_update::Placement>) -> egui::ViewportBuilder {
    let viewport = egui::ViewportBuilder::default()
        .with_inner_size(WINDOW)
        .with_min_inner_size(WINDOW_MIN)
        .with_title(DISPLAY_NAME)
        .with_app_id(APP_ID)
        .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon_256.png")).unwrap_or_default());
    match placement {
        Some(p) => p.apply(viewport),
        None => viewport,
    }
}

/// Has `app` follow the releases, and tell how the run before `launched` ended.
fn follow_updates(
    app: &mut App,
    ctx: &egui::Context,
    (updates, launched): (&scopewright::updates::UpdatesRead, Option<&ve_launch::Launched>),
    relaunch: ve_update::Relaunch,
) {
    // the check that runs anyway brings the list of withdrawn module programs
    let attached = scopewright::export_modules::on_attached(app.session().commands());
    match scopewright::updates::start(ctx, updates, launched, (crate::RELEASE_KEYS, attached)) {
        Ok((source, warnings)) => {
            app.use_updates(ctx, source, relaunch);
            if let Err(error) = launched.map_or(Ok(()), |launched| app.take_crash(ctx, launched)) {
                app.warn(format!("How the last run ended is not known: {error}"));
            }
            for text in warnings {
                app.warn(text);
            }
        }
        Err(error) => app.warn(format!("Updates are off: the program's own path is unknown: {error}")),
    }
}

/// Has `app` say what went wrong before it was there, `warnings`, and the `notices` of its log, and follow the system's
/// stops from now on.
fn says_of_start(
    app: &mut App,
    ctx: &egui::Context,
    warnings: impl IntoIterator<Item = String>,
    notices: impl IntoIterator<Item = String>,
) {
    for text in warnings {
        app.warn(text);
    }
    for text in notices {
        app.tell(text);
    }
    #[cfg(unix)]
    if let Err(error) = app.follow_stops(ctx) {
        app.warn(format!("A logout will not close the open projects properly: {error}"));
    }
}

#[cfg(test)]
mod tests {
    use super::Data;
    use std::path::{Path, PathBuf};

    #[test]
    fn a_data_folder_given_holds_the_state_too_and_none_given_is_the_systems() {
        let given = Data::new(Some(PathBuf::from("try")));
        let folder = std::env::current_dir().expect("a working folder").join("try");
        assert_eq!(given.state, Some(folder.join("app.ron")));
        assert_eq!(given.folder, Some(folder));
        let own = Data::new(None);
        assert_eq!((own.folder, own.state), (eframe::storage_dir(super::APP_ID), None));
    }

    #[test]
    fn the_build_carries_the_release_keys_exactly_when_both_files_are_there() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../deploy/release-keys");
        let there = dir.join("release.pub").is_file() && dir.join("backup.pub").is_file();
        let keys = scopewright::updates::keys(crate::RELEASE_KEYS).expect("the build's key files read");
        assert_eq!(keys.is_some(), there, "deploy/release-keys");
        let nightly = keys.is_some_and(|keys| keys.has(ve_release::manifest::Channel::Nightly));
        assert_eq!(nightly, there && dir.join("nightly.pub").is_file(), "deploy/release-keys/nightly.pub");
    }

    #[test]
    fn the_build_carries_a_list_of_withdrawn_modules_that_its_keys_signed() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../deploy/withdrawn-modules");
        let there = ["list.txt", "list.txt.minisig"].map(|name| dir.join(name).is_file());
        assert_eq!(there[0], there[1], "a list and its signature go together");
        assert_eq!(crate::WITHDRAWN_MODULES.is_some(), there[0], "deploy/withdrawn-modules");
        let Some((list, signature)) = crate::WITHDRAWN_MODULES else {
            return;
        };
        let keys = crate::RELEASE_KEYS.expect("a build with a list has the keys");
        let keys = sw_export_programs::ModuleKeys::of(keys.release, keys.backup).expect("the build's key files read");
        assert_eq!(keys.withdrawn(list, signature).map(|list| list.to_text()).as_deref(), Ok(list));
    }
}
