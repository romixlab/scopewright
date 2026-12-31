//! `scopewright self` and `--self-check` (PLAT-52): the install's kept releases, through vhrd_egui's ve_release.
//!
//! An install is a root folder with a folder per release and `state.toml`, which names the current, good and trial
//! release; the launcher reads it at every start (ve_launch). `self install` adds the release folder the running
//! program sits in, `self switch` changes the current release, `self releases` lists them. On Linux the root is
//! `~/.local/lib/scopewright` and an install also places the launcher, the desktop entry and the icon, which
//! `self uninstall` removes with the root (PLAT-51); on Windows the installer places the launcher and the Start menu
//! entry, passes its folder as `--root`, and its uninstaller removes them.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use std::{error, fmt, fs};

use crate::cli::{Root, SelfCommand};
use crate::self_skill::{self, NotDone};
use sw_agent_skill::SkillError;
use ve_basics::BuildInfo;
use ve_launch::{Launched, LaunchedError};
use ve_release::layout::{Layout, LayoutError, LocalBuild, RELEASE_TOML, ReleaseId, ReleaseInfo, Source, State, StateError};

/// The app's program in each release folder.
const PROGRAM: &str = sw_launch::LAUNCHER.program;

/// The files of a release folder `self install --local` copies, at most.
const LOCAL_FILES_MAX: usize = 64;

/// The install's names on Linux: the launcher on `PATH`, the desktop entry and the icon, as an update places them.
#[cfg(target_os = "linux")]
const LINUX: ve_release::install::App<'static> = scopewright::updates::LINUX_INSTALL;

/// Why a `self` command or the self-check failed.
#[derive(Debug)]
pub enum SelfError {
    /// The running program's own path is unknown.
    OwnPath(io::Error),
    /// The folder the program runs from could not be read.
    Folder {
        /// The folder.
        path: PathBuf,
        /// The cause.
        source: io::Error,
    },
    /// The install's folders or state could not be read or changed.
    Layout(LayoutError),
    /// The launcher's variables are malformed.
    Launched(LaunchedError),
    /// The launcher started a release whose files are not all there.
    Incomplete {
        /// The release.
        release: ReleaseId,
        /// The file missing.
        missing: PathBuf,
    },
    /// The launcher, desktop entry or icon could not be placed or removed, or no install is there to remove.
    #[cfg(target_os = "linux")]
    Place(ve_release::install::InstallError),
    /// The variable that names the person's folders is not set.
    NoHome(&'static str),
    /// The skill for coding agents was not looked for or changed.
    Skill(NotDone),
    /// This system has no install of its own.
    #[cfg(not(any(windows, target_os = "linux")))]
    Unsupported,
}

impl fmt::Display for SelfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OwnPath(e) => write!(f, "the program's own path is unknown: {e}"),
            Self::Folder { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Layout(e) => write!(f, "{e}"),
            Self::Launched(e) => write!(f, "the launcher's variables are malformed: {e}"),
            Self::Incomplete { release, missing } => {
                write!(f, "release {release} lacks {}", missing.display())
            }
            #[cfg(target_os = "linux")]
            Self::Place(e) => write!(f, "{e}"),
            Self::NoHome(var) => write!(f, "{var} is not set, so the install folder is unknown"),
            Self::Skill(e) => write!(f, "{e}"),
            #[cfg(not(any(windows, target_os = "linux")))]
            Self::Unsupported => f.write_str("this system has no install of its own; Linux and Windows have"),
        }
    }
}

impl error::Error for SelfError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::OwnPath(e) | Self::Folder { source: e, .. } => Some(e),
            Self::Skill(e) => Some(e),
            Self::Layout(e) => Some(e),
            Self::Launched(e) => Some(e),
            #[cfg(target_os = "linux")]
            Self::Place(e) => Some(e),
            Self::Incomplete { .. } | Self::NoHome(_) => None,
            #[cfg(not(any(windows, target_os = "linux")))]
            Self::Unsupported => None,
        }
    }
}

impl From<LayoutError> for SelfError {
    fn from(e: LayoutError) -> Self {
        Self::Layout(e)
    }
}

impl From<SkillError> for SelfError {
    fn from(e: SkillError) -> Self {
        Self::Skill(e.into())
    }
}

impl From<NotDone> for SelfError {
    fn from(e: NotDone) -> Self {
        Self::Skill(e)
    }
}

impl From<StateError> for SelfError {
    fn from(e: StateError) -> Self {
        Self::Layout(e.into())
    }
}

#[cfg(target_os = "linux")]
impl From<ve_release::install::InstallError> for SelfError {
    fn from(e: ve_release::install::InstallError) -> Self {
        Self::Place(e)
    }
}

/// Runs `scopewright self`, its answer to `out`.
///
/// # Errors
///
/// The install could not be found, read or changed.
pub fn run(command: &SelfCommand, build: &BuildInfo, out: &mut dyn Write) -> Result<(), SelfError> {
    match command {
        SelfCommand::Install { local, root } => install(&Place::of(root)?, build, *local, out),
        SelfCommand::Releases { root } => write_releases(&Place::of(root)?.layout(), out),
        SelfCommand::Switch { id, root } => switch(&Place::of(root)?, id, out),
        SelfCommand::Skill(args) => self_skill::run(args, &Place::of(&args.root)?.layout(), out),
        #[cfg(target_os = "linux")]
        SelfCommand::Uninstall => uninstall(&Place::of(&Root::default())?, out),
    }
}

/// `self uninstall`: removes the launcher, the desktop entry, the icon and the root with every kept release.
/// Settings, logs and projects live elsewhere and stay.
#[cfg(target_os = "linux")]
fn uninstall(place: &Place, out: &mut dyn Write) -> Result<(), SelfError> {
    // its links would lead nowhere
    self_skill::leave(&place.layout(), out)?;
    let removed = ve_release::install::uninstall(&place.home, &LINUX)?.removed;
    if removed.is_empty() {
        say(out, format_args!("nothing to remove: no install in this home folder"))?;
    }
    for path in &removed {
        say(out, format_args!("removed {}", path.display()))?;
    }
    place.refreshed(out)?;
    say(out, format_args!("settings, logs and projects stay"))
}

/// `self install`: adds the folder this program runs from and places what lies outside the root.
fn install(place: &Place, build: &BuildInfo, local: bool, out: &mut dyn Write) -> Result<(), SelfError> {
    let from = own_folder()?;
    let layout = place.layout();
    let id = add_release(&layout, &from, build, local, SystemTime::now())?;
    place.placed(&id, out)?;
    self_skill::follow(&layout, out)?;
    let how = if local { "on trial until its window has come up" } else { "good" };
    say(out, format_args!("installed release {id} in {}, {how}", layout.root().display()))
}

/// `self switch`: makes the kept release `id` the current one.
fn switch(place: &Place, id: &str, out: &mut dyn Write) -> Result<(), SelfError> {
    let layout = place.layout();
    let id = ReleaseId::new(id).map_err(LayoutError::BadId)?;
    layout.switch(&id)?;
    place.placed(&id, out)?;
    self_skill::follow(&layout, out)?;
    let how = if layout.state()?.trial.is_some() {
        "on trial"
    } else {
        "the good release"
    };
    say(out, format_args!("release {id} runs from the next start, {how}"))
}

/// Adds the release folder `from` to `layout` and makes it current. A published release is added once and counts
/// as good at once: a person installed it. A local build gets a new id `VERSION-COMMIT-localN` and runs on trial.
///
/// # Errors
///
/// The folder could not be read or copied, or the state could not be changed.
fn add_release(layout: &Layout, from: &Path, build: &BuildInfo, local: bool, now: SystemTime) -> Result<ReleaseId, SelfError> {
    let commit = (build.git_sha != "unknown").then_some(build.git_sha);
    if local {
        return add_local(layout, from, (build.version, commit), now);
    }
    let info = ReleaseInfo {
        version: build.version.to_owned(),
        commit: commit.map(str::to_owned),
        source: Source::Installer,
        installed: now,
    };
    let id = ReleaseId::of(&info.version, commit).map_err(LayoutError::BadId)?;
    if !layout.release_dir(&id).is_dir() {
        layout.add_dir(from, &info)?;
    }
    layout.switch(&id)?;
    ve_release::trial::mark_good(layout, &id)?;
    Ok(id)
}

/// Adds the build in the folder `from`, of the given version and commit, as a new release on trial.
fn add_local(layout: &Layout, from: &Path, (version, commit): (&str, Option<&str>), now: SystemTime) -> Result<ReleaseId, SelfError> {
    let files = top_files(from)?;
    let id = layout.add_local_build(&LocalBuild { files: &files, version, commit, now })?;
    // the files at the top alone are kept so far
    sw_agent_skill::carry(from, &layout.release_dir(&id))?;
    layout.switch(&id)?;
    Ok(id)
}

/// The regular files at the top of `dir` but a kept release's `release.toml`, at most [`LOCAL_FILES_MAX`].
fn top_files(dir: &Path) -> Result<Vec<PathBuf>, SelfError> {
    let at = |source| SelfError::Folder { path: dir.to_owned(), source };
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).map_err(at)? {
        let entry = entry.map_err(at)?;
        if entry.file_type().map_err(at)?.is_file() && entry.file_name() != RELEASE_TOML {
            files.push(entry.path());
        }
        if files.len() > LOCAL_FILES_MAX {
            let why = format!("more than {LOCAL_FILES_MAX} files: not a release folder");
            return Err(at(io::Error::other(why)));
        }
    }
    Ok(files)
}

/// The folder the running program sits in.
fn own_folder() -> Result<PathBuf, SelfError> {
    let exe = std::env::current_exe().map_err(SelfError::OwnPath)?;
    exe.parent()
        .map(Path::to_owned)
        .ok_or_else(|| SelfError::OwnPath(io::Error::other("it has no folder")))
}

/// Writes one line per kept release, newest first: id, version, source, marks.
fn write_releases(layout: &Layout, out: &mut dyn Write) -> Result<(), SelfError> {
    let state = layout.state()?;
    let kept = layout.releases()?;
    if kept.is_empty() {
        return say(out, format_args!("no release is kept in {}", layout.root().display()));
    }
    for release in kept {
        let (version, source) = match &release.info {
            Ok(info) => (info.version.clone(), source_text(info.source)),
            Err(why) => ("?".to_owned(), format!("unreadable: {why}")),
        };
        let marks = marks(&state, &release.id).join(", ");
        say(out, format_args!("{:<32} {version:<16} {source:<24} {marks}", release.id.as_str()))?;
    }
    Ok(())
}

/// What a release is to the install: current, good, on trial, failed.
fn marks(state: &State, id: &ReleaseId) -> Vec<&'static str> {
    let is = |slot: &Option<ReleaseId>| slot.as_ref() == Some(id);
    let mut marks = Vec::new();
    for (on, mark) in [
        (is(&state.current), "current"),
        (is(&state.good), "good"),
        (is(&state.trial), "on trial"),
        (state.failed.contains(id), "failed its trial"),
    ] {
        if on {
            marks.push(mark);
        }
    }
    marks
}

/// Where a release came from, in words.
fn source_text(source: Source) -> String {
    match source {
        Source::Manifest { serial } => format!("published (serial {serial})"),
        Source::Local => "local build".to_owned(),
        Source::Installer => "installed".to_owned(),
    }
}

/// Writes one line to `out`.
fn say(out: &mut dyn Write, line: fmt::Arguments<'_>) -> Result<(), SelfError> {
    writeln!(out, "{line}").map_err(|source| SelfError::Folder { path: PathBuf::from("<stdout>"), source })
}

/// Runs `scopewright --self-check`: says which build runs and, when the launcher started it, which release of which
/// install, and checks that this release folder holds its program, its launcher and the decoder worker.
///
/// # Errors
///
/// The launcher's variables are malformed, the install's state is unreadable, or a file of the release is missing.
pub fn self_check(build: &BuildInfo, out: &mut dyn Write) -> Result<(), SelfError> {
    let launched = Launched::from_env().map_err(SelfError::Launched)?;
    let Some(launched) = launched else {
        say(out, format_args!("scopewright {} ({}): self-check passed", build.version, build.git_sha))?;
        return say(out, format_args!("not started by a launcher: no install around it"));
    };
    let install = launched.install(PROGRAM);
    let state = install.state()?;
    install.release_info(&launched.release)?;
    let dir = install.release_dir(&launched.release);
    for file in [PROGRAM, sw_launch::LAUNCHER_FILE, sw_decode::WORKER_FILE] {
        let path = dir.join(file);
        if !path.is_file() {
            return Err(SelfError::Incomplete { release: launched.release.clone(), missing: path });
        }
    }
    let marks = marks(&state, &launched.release).join(", ");
    say(out, format_args!("scopewright {} ({}): self-check passed", build.version, build.git_sha))?;
    say(out, format_args!("release {} of {}: {marks}", launched.release, launched.root.display()))
}

/// The install a `self` command works on.
struct Place {
    #[cfg(target_os = "linux")]
    home: ve_release::install::Home,
    #[cfg(windows)]
    root: PathBuf,
}

impl Place {
    /// The install `root` names, or the person's own.
    fn of(root: &Root) -> Result<Self, SelfError> {
        #[cfg(windows)]
        {
            let root = match &root.root {
                Some(root) => root.clone(),
                None => {
                    let local = std::env::var_os("LOCALAPPDATA").ok_or(SelfError::NoHome("LOCALAPPDATA"))?;
                    PathBuf::from(local).join("Programs").join(scopewright::DISPLAY_NAME)
                }
            };
            Ok(Self { root })
        }
        #[cfg(target_os = "linux")]
        {
            let _ = root;
            let home = ve_release::install::Home::from_env().ok_or(SelfError::NoHome("HOME"))?;
            Ok(Self { home })
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let _ = root;
            Err(SelfError::Unsupported)
        }
    }

    /// The install's release folders and state.
    fn layout(&self) -> Layout {
        #[cfg(windows)]
        {
            Layout::new(&self.root, PROGRAM)
        }
        #[cfg(target_os = "linux")]
        {
            self.home.layout(&LINUX)
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            Layout::new(PathBuf::new(), PROGRAM)
        }
    }

    /// Places what lives outside the root for the current release `id`: on Linux the launcher, the desktop entry
    /// and the icon, then the desktop caches; on Windows the installer placed the launcher already.
    #[cfg_attr(windows, expect(clippy::unnecessary_wraps, reason = "Linux places files, which can fail"))]
    fn placed(&self, id: &ReleaseId, out: &mut dyn Write) -> Result<(), SelfError> {
        #[cfg(target_os = "linux")]
        {
            let placed = ve_release::install::place(&self.home, &LINUX, id)?;
            for warning in &placed.warnings {
                say(out, format_args!("warning: {warning}"))?;
            }
            self.refreshed(out)?;
        }
        let _ = (self, id, out);
        Ok(())
    }

    /// Tells the desktop about a changed entry and icon, with a warning per cache tool that failed.
    #[cfg(target_os = "linux")]
    fn refreshed(&self, out: &mut dyn Write) -> Result<(), SelfError> {
        for refresh in ve_release::install::refresh_caches(&self.home) {
            if let ve_release::install::Refresh::Failed(tool, why) = refresh {
                say(out, format_args!("warning: {tool} failed: {why}"))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(git_sha: &'static str) -> BuildInfo {
        BuildInfo { git_sha, ..ve_basics::build_info!() }
    }

    /// A release folder with the program and the launcher, as a package unpacks.
    fn package(dir: &Path) {
        fs::create_dir_all(dir).expect("a package folder");
        for file in [PROGRAM, sw_launch::LAUNCHER_FILE, sw_decode::WORKER_FILE, "scopewright.svg"] {
            fs::write(dir.join(file), file).expect("a package file");
        }
        let skill = dir.join(sw_agent_skill::SKILL_FOLDER);
        fs::create_dir_all(&skill).expect("the skill's folder");
        fs::write(skill.join("SKILL.md"), "the skill").expect("the skill");
    }

    #[test]
    fn an_installed_release_is_current_and_good() {
        let scratch = tempfile::tempdir().expect("a scratch folder");
        package(&scratch.path().join("pkg"));
        let layout = Layout::new(scratch.path().join("root"), PROGRAM);
        let b = build("ab12cd3");
        let id = add_release(&layout, &scratch.path().join("pkg"), &b, false, SystemTime::now()).expect("installed");
        assert_eq!(id.as_str(), format!("{}-ab12cd3", b.version));
        let state = layout.state().expect("a state");
        assert_eq!(state.current.as_ref(), Some(&id), "current");
        assert_eq!(state.good.as_ref(), Some(&id), "good");
        assert_eq!(state.trial, None, "not on trial");
        assert_eq!(layout.release_info(&id).expect("release.toml").source, Source::Installer);
        let again = add_release(&layout, &scratch.path().join("pkg"), &b, false, SystemTime::now()).expect("again");
        assert_eq!(again, id, "installing the same release again keeps it");
        assert_eq!(layout.releases().expect("kept").len(), 1, "one folder");
    }

    #[test]
    fn a_local_build_is_a_new_release_on_trial_and_a_switch_goes_back() {
        let scratch = tempfile::tempdir().expect("a scratch folder");
        let pkg = scratch.path().join("pkg");
        package(&pkg);
        let layout = Layout::new(scratch.path().join("root"), PROGRAM);
        let b = build("ab12cd3");
        let first = add_release(&layout, &pkg, &b, false, SystemTime::now()).expect("installed");
        let local = add_release(&layout, &pkg, &b, true, SystemTime::now()).expect("a local build");
        assert_eq!(local.as_str(), format!("{first}-local1"));
        assert!(
            layout.release_dir(&local).join(sw_agent_skill::SKILL_FOLDER).join("SKILL.md").is_file(),
            "with the skill"
        );
        let state = layout.state().expect("a state");
        assert_eq!(state.current.as_ref(), Some(&local), "the local build runs next");
        assert_eq!(state.trial.as_ref(), Some(&local), "on trial");
        assert_eq!(marks(&state, &first), ["good"]);
        assert_eq!(marks(&state, &local), ["current", "on trial"]);

        layout.switch(&first).expect("back");
        let state = layout.state().expect("a state");
        assert_eq!(marks(&state, &first), ["current", "good"]);
        let mut listed = Vec::new();
        write_releases(&layout, &mut listed).expect("a list");
        let listed = String::from_utf8(listed).expect("text");
        assert!(listed.contains("local build") && listed.contains("installed"), "{listed}");
    }

    #[test]
    fn a_build_without_git_has_no_commit() {
        let scratch = tempfile::tempdir().expect("a scratch folder");
        package(&scratch.path().join("pkg"));
        let layout = Layout::new(scratch.path().join("root"), PROGRAM);
        let b = build("unknown");
        let id = add_release(&layout, &scratch.path().join("pkg"), &b, false, SystemTime::now()).expect("installed");
        assert_eq!(id.as_str(), b.version);
    }

    #[test]
    fn the_installers_entries_carry_the_windows_app_user_model_id() {
        let iss = include_str!("../../../../deploy/scopewright.iss");
        let define = format!("#define AppUserModelId \"{}\"", scopewright::APP_USER_MODEL_ID);
        assert!(iss.contains(&define), "deploy/scopewright.iss lacks {define}");
        assert_eq!(iss.matches("AppUserModelID: \"{#AppUserModelId}\"").count(), 2, "both entries carry it");
    }

    #[test]
    fn each_system_hands_a_link_over_as_one_argument() {
        let scheme = sw_address::SCHEME;
        let entry = include_str!("../../../../deploy/scopewright.desktop");
        assert!(entry.contains(&format!("\nMimeType=x-scheme-handler/{scheme};\n")), "{entry}");
        assert!(entry.contains("\nExec=scopewright %u\n"), "one address: {entry}");

        let iss = include_str!("../../../../deploy/scopewright.iss");
        let key = format!(r"Software\Classes\{scheme}");
        assert!(iss.contains(&format!("Subkey: \"{key}\"; ValueType: string; ValueName: \"URL Protocol\"")));
        let command = r#"ValueData: """{app}\Scopewright.exe"" ""%1""""#;
        assert!(iss.contains(command), "the address in quotes");
        assert!(iss.contains("Flags: uninsdeletekey"), "an uninstall takes it away");

        let script = include_str!("../../../../deploy/macos/links.applescript");
        assert!(script.contains(&format!("does not start with \"{scheme}:\"")), "nothing else is passed on");
        assert!(script.contains("quoted form of link"), "one word for the shell");
        let register = include_str!("../../../../deploy/macos/register-links.sh");
        assert!(register.contains(&format!("\"CFBundleURLSchemes\":[\"{scheme}\"]")));
    }

    #[test]
    fn a_folder_without_the_program_is_refused() {
        let scratch = tempfile::tempdir().expect("a scratch folder");
        let pkg = scratch.path().join("pkg");
        fs::create_dir_all(&pkg).expect("a folder");
        let layout = Layout::new(scratch.path().join("root"), PROGRAM);
        let refused = add_release(&layout, &pkg, &build("ab12cd3"), false, SystemTime::now());
        assert!(matches!(refused, Err(SelfError::Layout(LayoutError::NoProgram(_)))), "{refused:?}");
        assert_eq!(layout.state().expect("a state").current, None, "nothing installed");
    }
}
