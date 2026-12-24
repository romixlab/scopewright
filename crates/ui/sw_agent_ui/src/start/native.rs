//! The page's work off the UI's thread: what this PC has, the start of a program, and the command that connects Gemini.

use super::folder::{Folder, From, own};
use super::shared::{Project, changed, offer_far, offer_folder, project, project_of};
use super::{Choice, Known, Last, Place, StartPage};
use crate::ended::{Past, conversation};
use crate::running::{OnEnd, Running, TerminalArea};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::SystemTime;
use sw_agent::{Command, Conversation, Here, KeptHere, Preset, Remote, Seat, ShellEnv, Shown, TileId, Token, expanded};
use sw_api::sw_api_types::SessionId;
use sw_commands::Commands;
use sw_panels::{Api, Failed};
use ve_basics::calls::im_promise::Promise;

mod local;
mod remote;

/// The login shell's environment, asked for once per app. It holds the person's keys: never logged.
static ENV: OnceLock<ShellEnv> = OnceLock::new();

/// Held while this PC's file of the tiles is read, changed and written: two tiles may start at once.
// spirit-level: allow(static-interior-mutability) a lock of one file of this PC, so there is one per process; it holds no state
static KEEPING: Mutex<()> = Mutex::new(());

/// The tiles whose program starts now, each with its project. App-wide: a tile built again in another window waits for the
/// start of the tile it was built from.
// spirit-level: allow(static-interior-mutability) a tile built again has no owner in common with the one before it
static STARTING: Mutex<Vec<(TileId, SessionId, Preset)>> = Mutex::new(Vec::new());

/// A tile's entry in [STARTING], for as long as its start takes.
struct Starting(TileId, SessionId);

impl Starting {
    fn new(tile: TileId, session: SessionId, preset: Preset) -> Self {
        STARTING.lock().unwrap_or_else(PoisonError::into_inner).push((tile, session, preset));
        Self(tile, session)
    }
}

impl Drop for Starting {
    fn drop(&mut self) {
        let mut all = STARTING.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(at) = all.iter().position(|(tile, session, _)| (*tile, *session) == (self.0, self.1)) {
            all.swap_remove(at);
        }
    }
}

/// What starts now in `tile` of the project of `session`.
pub(crate) fn starting(tile: TileId, session: SessionId) -> Option<Preset> {
    let all = STARTING.lock().unwrap_or_else(PoisonError::into_inner);
    all.iter().find(|(of, its, _)| (*of, *its) == (tile, session)).map(|(_, _, preset)| *preset)
}

/// The programs that start now in the project of `session`.
pub(super) fn starts(session: SessionId) -> Vec<Preset> {
    let all = STARTING.lock().unwrap_or_else(PoisonError::into_inner);
    all.iter().filter(|(_, its, _)| *its == session).map(|(_, _, preset)| *preset).collect()
}

/// The login shell's environment; the first call waits for it.
fn env() -> &'static ShellEnv {
    ENV.get_or_init(ShellEnv::ask)
}

/// What the page waits for.
#[derive(Default)]
pub(super) struct Jobs {
    look: Option<Promise<Known, Failed>>,
    start: Option<Promise<Begun, Failed>>,
    connect: Option<Promise<Arc<Running>, Failed>>,
    /// The start the page shows is of the tile this one was built from.
    awaits: bool,
}

/// A program that began.
pub(crate) struct Begun {
    /// Who runs in the tile: its name may have got a number.
    pub(crate) seat: Seat,
    /// The tile's hold on the program.
    pub(crate) shown: Shown,
    /// The program.
    pub(crate) running: Arc<Running>,
    /// What this PC keeps of the start.
    kept: KeptHere,
    /// Another tile ran the same program in the same folder.
    is_shared: bool,
    /// Why the start is not kept.
    trouble: Option<String>,
}

/// What a start needs of the page.
struct Order {
    tile: TileId,
    session: SessionId,
    choice: Choice,
    typed: String,
    /// The project it is for.
    project: Project,
    /// The folder on the page.
    folder: String,
    /// How it came there.
    from: From,
    given: Option<PathBuf>,
    /// The page's fields for [Place::There].
    far: Remote,
    /// The tile's last start as the page knows it, for an app that keeps no file.
    kept: Option<KeptHere>,
}

impl StartPage {
    /// Looks at this PC for the page of `tile`: the environment, the programs, the folder and the tile's last start.
    pub(crate) fn look(&mut self, (commands, api): (&Commands, &Api), tile: Option<TileId>) {
        self.is_known = false;
        let project = project(commands);
        let commands = commands.clone();
        let given = self.picks.given.clone();
        let forgets = self.forgets.take();
        self.jobs.look = Some(sw_panels::spawn(api, "agents.look", move |_caller| async move {
            let agents = commands.agents().clone();
            let host = agents.host();
            let look = move || {
                let unforgotten = forgets.and_then(|name| remote::forget(host.kept_in.as_deref(), &name));
                let (here, trouble) = read(host.kept_in.as_deref());
                let named = |program: &str| given.get(program).or_else(|| here.programs.get(program)).map(PathBuf::as_path);
                let known = Known {
                    trouble: unforgotten.or(trouble),
                    ..known((&here, host.app.as_deref()), named, (tile, project))
                };
                remote::known(known, &here, (env(), &agents))
            };
            Ok(commands.blocking("sw-agent-look", look).await?)
        }));
    }

    /// Starts `choice` in `tile`, for the project the window shows now. [Self::poll] gives the program once it began.
    pub(crate) fn begin(&mut self, (commands, api, ctx): (&Commands, &Api, &egui::Context), (tile, choice): (TileId, Choice)) {
        self.failed = None;
        self.starting = Some(choice.preset);
        let order = Order {
            tile,
            session: commands.focused(),
            choice,
            typed: self.typed.clone(),
            project: project_of(commands, commands.focused()),
            folder: self.folder.clone(),
            from: self.from,
            given: choice.preset.program().and_then(|program| self.picks.given.get(program)).cloned(),
            far: super::remote::named(&self.picks.far),
            kept: self.known.kept.clone(),
        };
        let starting = Starting::new(tile, order.session, choice.preset);
        let (commands, ctx) = (commands.clone(), ctx.clone());
        self.jobs.start = Some(sw_panels::spawn(api, "agents.start", move |_caller| async move {
            let table = commands.clone();
            let work = move || {
                // Gone once the program is in the table, or did not start.
                let _starting = starting;
                begin(&table, order, &ctx)
            };
            Ok(commands.blocking("sw-agent-start", work).await??)
        }));
    }

    /// Shows the start of `preset` by the tile this one was built from.
    pub(crate) fn await_start(&mut self, preset: Preset) {
        if self.starting.is_none() {
            self.starting = Some(preset);
            self.jobs.awaits = true;
        }
    }

    /// Whether the page shows the start of another tile, whose program it does not get from [Self::poll].
    pub(crate) fn awaits(&self) -> bool {
        self.jobs.awaits
    }

    /// The start of the other tile is over, and `failed` when it left no program.
    pub(crate) fn awaited(&mut self, failed: Option<String>) {
        if core::mem::take(&mut self.jobs.awaits) {
            self.starting = None;
            self.failed = failed;
        }
    }

    /// Runs the command that connects Gemini, which the person saw.
    pub(crate) fn connect(&mut self, (commands, api, ctx): (&Commands, &Api, &egui::Context)) {
        let Some(Ok(command)) = self.known.connect.clone() else { return };
        self.connecting.is_starting = true;
        let (commands, ctx) = (commands.clone(), ctx.clone());
        self.jobs.connect = Some(sw_panels::spawn(api, "agents.connect", move |_caller| async move {
            let run = move || {
                let variables = env().for_program(&command.program);
                Running::start(command, (variables, home()), (&ctx, Box::new(|| {})), None)
            };
            Ok(commands.blocking("sw-agent-connect", run).await??)
        }));
    }

    /// Takes in what is ready; the program that began, for the tile to show.
    pub(crate) fn poll(&mut self, ctx: &egui::Context) -> Option<Begun> {
        match self.jobs.look.as_mut().and_then(Promise::take) {
            Some(Ok(known)) => {
                self.learn(ctx, known);
                if core::mem::take(&mut self.tells) {
                    changed(ctx);
                }
            }
            Some(Err(why)) => {
                self.is_known = true;
                self.failed = Some(format!("The app could not look for the programs: {why}"));
            }
            None => {}
        }
        self.poll_connect(ctx);
        let begun = self.jobs.start.as_mut().and_then(Promise::take)?;
        self.jobs.start = None;
        let preset = self.starting.take();
        match begun {
            Ok(begun) => {
                changed(ctx);
                self.known.kept = Some(begun.kept.clone());
                self.show_own();
                if let Some(remote) = &begun.kept.remote {
                    self.known.remotes.retain(|known| known.name != remote.name);
                    self.known.remotes.push(remote.clone());
                }
                self.known.is_shared = begun.is_shared;
                self.known.trouble.clone_from(&begun.trouble);
                Some(begun)
            }
            Err(why) => {
                self.failed = Some(format!("{} did not start: {why}", preset.map_or("The program", Preset::name)));
                None
            }
        }
    }

    /// Takes in the terminal of the command that connects Gemini; one the person closed meanwhile goes, and its program ends.
    fn poll_connect(&mut self, ctx: &egui::Context) {
        if !self.connecting.is_starting {
            self.jobs.connect = None;
            return;
        }
        let Some(ran) = self.jobs.connect.as_mut().and_then(Promise::take) else {
            return;
        };
        self.connecting.is_starting = false;
        match ran {
            Ok(running) => {
                // Two pages of one window may run it at once, and a tile has no number before its first start: the place of
                // the program in memory is no other's while it lives.
                let id = ("connect", Arc::as_ptr(&running).addr());
                self.connecting.area = Some(Box::new(TerminalArea::new(running, id, ctx)));
            }
            Err(why) => self.failed = Some(format!("Gemini was not connected: {why}")),
        }
    }

    /// Fills the page with what this PC has; what the person typed meanwhile stays.
    fn learn(&mut self, ctx: &egui::Context, known: Known) {
        if let Some((project, folder)) = &known.chosen {
            offer_folder(ctx, project, folder);
        }
        if self.typed.trim().is_empty() {
            self.typed = known.kept.as_ref().and_then(|kept| kept.typed.clone()).unwrap_or_default();
        }
        if let Some(remote) = known.kept.as_ref().and_then(|kept| kept.remote.as_ref()) {
            offer_far(ctx, remote);
        }
        self.known = known;
        self.is_known = true;
        // one the person typed meanwhile stays
        if self.from == From::Project {
            self.show_own();
        }
    }

    /// Shows the folder the tile's program ran in last, if a new conversation starts there too.
    fn show_own(&mut self) {
        if let Some(folder) = self.known.kept.as_ref().and_then(own) {
            (self.folder, self.from) = (folder.display().to_string(), From::Tile);
        }
    }
}

/// This PC's `file` of the tiles, and why it could not be read; empty without one.
fn read(file: Option<&Path>) -> (Here, Option<String>) {
    match file.map(Here::read) {
        Some(Ok(here)) => (here, None),
        Some(Err(why)) => (Here::default(), Some(format!("What this PC keeps of its agents was not read: {why}"))),
        None => (Here::default(), None),
    }
}

/// What `here` and this PC have for the page of `tile` in `project`; `app` is the app's own program, and `named`
/// the file the person named for a program.
fn known<'a>(
    (here, app): (&Here, Option<&Path>),
    named: impl Fn(&str) -> Option<&'a Path>,
    (tile, project): (Option<TileId>, Project),
) -> Known {
    let env = env();
    let path = env.path().map(OsStr::new);
    let programs = Preset::ALL.into_iter().filter_map(|preset| {
        let program = preset.program()?;
        Some((preset, sw_agent::find(program, path, named(program))))
    });
    let programs: Vec<_> = programs.collect();
    let kept = tile.and_then(|tile| here.tiles.get(&tile)).cloned();
    let chosen = project.file.as_deref().and_then(|file| here.folder_of(file)).map(Path::to_owned);
    Known {
        fallback: env.fallback.map(|why| why.to_string()),
        connect: connect(&programs, app),
        programs,
        is_shared: tile.zip(kept.as_ref()).is_some_and(|(tile, kept)| is_shared(here, tile, kept)),
        chosen: chosen.map(|folder| (project, folder)),
        kept,
        lasts: lasts(here),
        ..Known::default()
    }
}

/// The tiles of `here` with a conversation to go on with, the one started last first.
fn lasts(here: &Here) -> Vec<Last> {
    let resumes = |tile: TileId, kept: &KeptHere| {
        let past = Past::of(Some(kept), is_shared(here, tile, kept));
        kept.preset.is_some_and(|preset| conversation(preset, past).is_ok())
    };
    let kept = here.tiles.iter().filter(|(tile, kept)| resumes(**tile, kept));
    let mut lasts: Vec<_> = kept.map(|(tile, kept)| Last { tile: *tile, kept: kept.clone() }).collect();
    lasts.sort_by_key(|last| core::cmp::Reverse(last.kept.used));
    lasts
}

/// The command that connects the Gemini of `programs` to the program `app`, or why there is none: Gemini keeps the path for
/// good, so it must lead to a file. `None` without a Gemini.
fn connect(programs: &[(Preset, Result<PathBuf, sw_agent::NotFound>)], app: Option<&Path>) -> Option<Result<Command, &'static str>> {
    let gemini = programs.iter().find(|(preset, _)| *preset == Preset::Gemini)?.1.as_ref().ok()?;
    let app = app
        .filter(|app| app.is_file())
        .ok_or("The app's program is not where it was at its start: start the app again");
    Some(app.map(|app| sw_agent::connect_gemini(gemini, app)))
}

/// Whether another tile of `here` ran the same program on the same PC in the folder of `tile`, whose start was `kept`: then the folder's last conversation
/// may be the other's. One with an id or a typed line of its own is no matter.
fn is_shared(here: &Here, tile: TileId, kept: &KeptHere) -> bool {
    let others = here.tiles.iter().filter(|(other, _)| **other != tile);
    let others = others.filter(|(_, other)| other.preset == kept.preset);
    let mut others = others.filter(|(_, other)| other.conversation.is_none() && other.typed.is_none());
    others.any(|(_, other)| match (&kept.remote, &other.remote) {
        (Some(kept), Some(other)) => kept.is_beside(other),
        (None, None) => kept.folder.is_some() && other.folder == kept.folder,
        _ => false,
    })
}

/// The person's home folder.
fn home() -> Option<PathBuf> {
    std::env::home_dir()
}

/// The person's shell.
fn shell(env: &ShellEnv) -> String {
    let system = if cfg!(windows) { "powershell.exe" } else { "/bin/sh" };
    env.variables.get("SHELL").cloned().unwrap_or_else(|| system.to_owned())
}

/// The program of `preset` on this PC and the arguments typed for it; `typed` is the command line of [Preset::Other], and
/// `named` the file the person named for the program.
fn program(preset: Preset, (typed, named): (&str, Option<&Path>), env: &ShellEnv) -> Result<(PathBuf, Vec<String>), String> {
    let mut words = match preset {
        Preset::Other => sw_agent::split(typed).map_err(|error| error.to_string())?,
        Preset::Shell => vec![shell(env)],
        Preset::Claude | Preset::Codex | Preset::Gemini => preset.program().into_iter().map(str::to_owned).collect(),
    }
    .into_iter();
    let first = words.next().ok_or("no program is named")?;
    if first.contains(['/', '\\']) {
        return Ok((expanded(&first, home().as_deref()), words.collect()));
    }
    let found = sw_agent::find(&first, env.path().map(OsStr::new), named).map_err(|error| error.to_string())?;
    Ok((found, words.collect()))
}

/// A UUID (version 4) of 128 random bits, as Claude takes for a conversation's id.
fn uuid(high: u64, low: u64) -> String {
    let version = (high & !0xf000) | 0x4000;
    let variant = (low & !(0b11 << 62)) | (0b10 << 62);
    let (time, middle, version) = (version >> 32, (version >> 16) & 0xffff, version & 0xffff);
    format!("{time:08x}-{middle:04x}-{version:04x}-{:04x}-{:012x}", variant >> 48, variant & 0xffff_ffff_ffff)
}

/// The conversation of a program that starts anew; only Claude takes an id.
fn new_conversation(preset: Preset) -> Result<Conversation, String> {
    let random = || TileId::random().map_err(|error| format!("the system gives no random number: {error}"));
    let id = if preset == Preset::Claude {
        uuid(random()?.0, random()?.0)
    } else {
        String::new()
    };
    Ok(Conversation::New(id))
}

/// The conversation `order` starts with, from what `here` has of the tile now: another tile may have run in its folder
/// since the page was drawn.
fn wanted(order: &Order, here: &Here) -> Result<Conversation, String> {
    let preset = order.choice.preset;
    if !order.choice.resumes {
        return new_conversation(preset);
    }
    let kept = here.tiles.get(&order.tile).or(order.kept.as_ref());
    let is_shared = kept.is_some_and(|kept| is_shared(here, order.tile, kept));
    conversation(preset, Past::of(kept, is_shared)).map_err(str::to_owned)
}

/// A new random token.
fn random() -> Result<Token, String> {
    Token::random().map_err(|error| format!("the system gives no random number: {error}"))
}

/// What this PC keeps of the start of `order` in `folder` of this PC or of `remote`, with `conversation` and the mark `run`.
fn kept(order: &Order, (folder, remote): (Option<Folder>, Option<Remote>), (conversation, run): (Conversation, &Token)) -> KeptHere {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    KeptHere {
        preset: Some(order.choice.preset),
        conversation: match conversation {
            Conversation::New(id) => Some(id).filter(|id| !id.is_empty()),
            Conversation::Resume(id) => id,
            Conversation::Pick => None,
        },
        is_folder_chosen: folder.as_ref().is_some_and(|folder| folder.is_chosen),
        folder: folder.map(|folder| folder.path),
        typed: (order.choice.preset == Preset::Other && remote.is_none()).then(|| order.typed.clone()),
        remote,
        run: Some(run.to_text()),
        used: since.map_or(0, |since| since.as_secs()),
    }
}

/// Keeps the start `kept` of `order` in this PC's `file`: whether another tile ran in its folder, and why it is not kept.
fn keep(file: Option<&Path>, order: &Order, kept: &KeptHere) -> (bool, Option<String>) {
    let _one_at_a_time = KEEPING.lock().unwrap_or_else(PoisonError::into_inner);
    let (mut here, unread) = read(file);
    if let Some(remote) = &kept.remote {
        here.keep_remote(remote.clone());
    } else if let Some(file) = order.project.file.as_deref().filter(|_| order.from == From::Person) {
        here.keep_folder(file, kept.folder.as_deref().filter(|_| kept.is_folder_chosen));
    }
    let given = order.given.clone().filter(|_| kept.remote.is_none());
    if let Some((program, given)) = order.choice.preset.program().zip(given) {
        here.programs.insert(program.to_owned(), given);
    }
    here.tiles.insert(order.tile, kept.clone());
    let written = file.map_or(Ok(()), |file| here.write(file));
    let trouble = written.err().map(|why| format!("Resume will not know this start: {why}"));
    (is_shared(&here, order.tile, kept), trouble.or(unread))
}

/// The agent on another PC that `order` starts; `None` for a program of this one.
fn remote_of(order: &Order, here: &Here) -> Option<Remote> {
    match order.choice.place {
        Place::Here => None,
        Place::There => Some(order.far.clone()),
        Place::Same => here.tiles.get(&order.tile).or(order.kept.as_ref())?.remote.clone(),
    }
}

/// Starts `order`. It blocks: on the shell, the disk and the system.
///
/// # Errors
///
/// Why it did not start, in words for the tile.
fn begin(commands: &Commands, order: Order, ctx: &egui::Context) -> Result<Begun, String> {
    let agents = commands.agents();
    let kept_in = agents.host().kept_in;
    let (here, _said_when_kept) = read(kept_in.as_deref());
    let preset = order.choice.preset;
    let remote = remote_of(&order, &here);
    let conversation = wanted(&order, &here)?;
    let (token, run) = (random()?, remote::run_of(&order, &here)?);
    let talk = (&conversation, &token);
    let (command, folder, far) = if let Some(remote) = &remote {
        let (command, far) = remote::command(remote, (agents, &here, env()), (talk, &run))?;
        (command, None, Some(far))
    } else {
        let (command, folder) = local::command(&order, (agents, &here), talk)?;
        (command, Some(folder), None)
    };
    let host = remote.as_ref().map(Remote::short_host);
    let seat = Seat {
        tile: order.tile,
        session: order.session,
        name: host.as_ref().map_or_else(|| preset.name().to_owned(), |host| format!("{}@{host}", preset.name())),
        preset,
        host,
    };
    let shown = agents.sit(seat, token.clone()).map_err(|error| error.to_string())?;
    let on_end: OnEnd = Box::new(agents.on_end(&token));
    let place = (env().for_program(&command.program), folder.as_ref().map(|folder| folder.path.clone()).or_else(home));
    let running = Running::start(command, place, (ctx, on_end), far)?;
    agents.started(order.tile, running.clone());
    let (_, seat, _) = agents.show(order.tile, order.session).ok_or("the project closed")?;
    let kept = kept(&order, (folder, remote), (conversation, &run));
    let (is_shared, trouble) = keep(kept_in.as_deref(), &order, &kept);
    Ok(Begun { seat, shown, running, kept, is_shared, trouble })
}

#[cfg(test)]
mod tests {
    use super::{Order, connect, is_shared, keep, kept, lasts, uuid, wanted};
    use crate::start::folder::{Folder, From};
    use crate::start::shared::Project;
    use crate::start::{Choice, Place};
    use std::path::PathBuf;
    use sw_agent::{Conversation, Here, KeptHere, Preset, Remote, TileId, Token};
    use sw_api::sw_api_types::SessionId;

    /// The start of Codex in `folder`.
    fn in_folder(folder: &str) -> KeptHere {
        KeptHere {
            preset: Some(Preset::Codex),
            folder: Some(folder.into()),
            ..KeptHere::default()
        }
    }

    /// Codex in `folder` of another PC.
    fn build(folder: &str) -> Remote {
        Remote {
            name: "build".to_owned(),
            host: "build".to_owned(),
            preset: Preset::Codex,
            command: "codex".to_owned(),
            folder: folder.to_owned(),
        }
    }

    fn order(preset: Preset) -> Order {
        Order {
            tile: TileId(7),
            session: SessionId(1),
            choice: Choice { preset, resumes: true, place: Place::Same },
            typed: "aider --x".to_owned(),
            project: Project {
                session: SessionId(1),
                file: Some("/bench/a.wwt".into()),
                folder: Some("/bench".into()),
            },
            folder: String::new(),
            from: From::Project,
            given: None,
            far: build("~/work"),
            kept: None,
        }
    }

    #[test]
    fn a_new_conversation_of_claude_has_a_uuid_of_version_4() {
        assert_eq!(uuid(0, 0), "00000000-0000-4000-8000-000000000000");
        assert_eq!(uuid(u64::MAX, u64::MAX), "ffffffff-ffff-4fff-bfff-ffffffffffff");
    }

    #[test]
    fn gemini_is_never_connected_to_a_program_that_is_gone() {
        let programs = [(Preset::Gemini, Ok(PathBuf::from("/usr/bin/gemini")))];
        let gone = std::env::temp_dir().join("sw-no-such-folder/scopewright (deleted)");
        let why = connect(&programs, Some(&gone)).expect("Gemini is there").expect_err("the app is gone");
        assert!(why.contains("start the app again"), "{why}");
        let app = std::env::current_exe().expect("this program has a path");
        let command = connect(&programs, Some(&app)).expect("Gemini is there").expect("the app is there");
        assert!(command.args.contains(&app.display().to_string()), "{command:?}");
    }

    #[test]
    fn a_typed_folder_is_kept_for_the_project_and_one_nobody_typed_is_not() {
        let scratch = tempfile::tempdir().expect("a scratch folder");
        let file = scratch.path().join("agents.json");
        let folder = |path: &str, is_chosen| Folder { path: path.into(), is_chosen };
        let run = Token::new([1; 16]);
        let start = |order: &Order, folder| {
            let kept = kept(order, (Some(folder), None), (Conversation::New(String::new()), &run));
            assert_eq!(keep(Some(&file), order, &kept).1, None, "written");
            Here::read(&file).expect("reads").folder_of("/bench/a.wwt".as_ref()).map(PathBuf::from)
        };
        let default = order(Preset::Shell);
        assert_eq!(start(&default, folder("/bench", false)), None);
        let typed = Order { from: From::Person, ..order(Preset::Shell) };
        assert_eq!(start(&typed, folder("/work", true)), Some("/work".into()));
        assert_eq!(start(&default, folder("/work", true)), Some("/work".into()), "a later start leaves it");
        assert_eq!(start(&typed, folder("/bench", false)), None, "typed back to the project's");
    }

    #[test]
    fn codex_shows_its_list_once_two_tiles_ran_in_the_folder() {
        let mut here = Here {
            tiles: [(TileId(7), in_folder("/work"))].into(),
            ..Here::default()
        };
        assert_eq!(wanted(&order(Preset::Codex), &here), Ok(Conversation::Resume(None)));
        let shell = KeptHere { preset: Some(Preset::Shell), ..in_folder("/work") };
        here.tiles.insert(TileId(8), shell);
        let beside_a_shell = wanted(&order(Preset::Codex), &here);
        assert_eq!(beside_a_shell, Ok(Conversation::Resume(None)), "a shell has no conversation");
        here.tiles.insert(TileId(8), in_folder("/work"));
        assert_eq!(wanted(&order(Preset::Codex), &here), Ok(Conversation::Pick));
    }

    #[test]
    fn the_last_ones_are_those_with_a_conversation_the_newest_first() {
        let used = |preset, used| KeptHere { preset: Some(preset), used, ..in_folder("/work") };
        let here = Here {
            tiles: [
                (TileId(1), used(Preset::Codex, 10)),
                (TileId(2), used(Preset::Gemini, 30)),
                (TileId(3), used(Preset::Shell, 40)),
                (TileId(4), used(Preset::Claude, 50)),
            ]
            .into(),
            ..Here::default()
        };
        let tiles: Vec<_> = lasts(&here).iter().map(|last| last.tile).collect();
        assert_eq!(tiles, [TileId(2), TileId(1)], "a shell has none, and this Claude's id is not known");
    }

    #[test]
    fn a_tile_with_an_id_of_its_own_shares_no_conversation() {
        let named = KeptHere { conversation: Some("6f1c".to_owned()), ..in_folder("/work") };
        let here = Here { tiles: [(TileId(8), named)].into(), ..Here::default() };
        assert!(!is_shared(&here, TileId(7), &in_folder("/work")));
    }

    #[test]
    fn a_folder_of_another_pc_is_not_the_same_one_of_this() {
        let there = |folder: &str| KeptHere {
            preset: Some(Preset::Codex),
            remote: Some(build(folder)),
            ..KeptHere::default()
        };
        let here = Here { tiles: [(TileId(8), there("/work"))].into(), ..Here::default() };
        assert!(!is_shared(&here, TileId(7), &in_folder("/work")));
        assert!(is_shared(&here, TileId(7), &there("/work")) && !is_shared(&here, TileId(7), &there("/other")));
    }

    #[test]
    fn what_was_typed_is_kept_for_a_command_and_the_id_for_claude() {
        let start = kept(
            &order(Preset::Other),
            (Some(Folder { path: "/work".into(), is_chosen: true }), None),
            (Conversation::New(String::new()), &Token::new([1; 16])),
        );
        assert_eq!((start.typed.as_deref(), start.conversation), (Some("aider --x"), None));
        let order = order(Preset::Claude);
        let start = kept(
            &order,
            (Some(Folder { path: "/work".into(), is_chosen: true }), None),
            (Conversation::New("6f1c".to_owned()), &Token::new([1; 16])),
        );
        assert_eq!((start.typed.as_ref(), start.conversation.as_deref()), (None, Some("6f1c")));
        assert_eq!(keep(None, &order, &start), (false, None), "an app that keeps nothing says nothing");
    }
}
