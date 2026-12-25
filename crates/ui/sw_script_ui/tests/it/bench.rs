//! A session with one dongle, the Rhai language, and the scripts a test makes.

use egui::{Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::sync::{Arc, Mutex};
use sw_actors::{Actors, Connection, Joining, Settings as Grants};
use sw_agent::{Preset, Program, Seat, Shown, TellError, TileId, Token};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{History as _, Project as _, ProjectPathOwned, Session as _};
use sw_api_types::{ActorKind, Face};
use sw_commands::{Commands, Limits, Served};
use sw_mock_portwright::MockPortwright;
use sw_panel_testkit::{Bench, Opened, until};
use sw_script_api::{
    CheckReportOwned, NewScriptOwned, ScriptId, ScriptRevision, ScriptRunId, ScriptRunOn, ScriptRunOwned, ScriptRunSpec, ScriptUse,
    Scripts as _, TextChangeOwned,
};
use sw_script_rhai::Rhai;
use sw_script_ui::ScriptWidget;
use sw_session_host::{Clock as _, SystemClock, Threads};
use sw_settings::ScriptsSettings;
use wire_weaver::{CallContext, ConnectionId};
use ww_api::prelude::MaxLen;

pub(crate) const SIZE: Vec2 = vec2(640.0, 560.0);

/// The editor, by its label.
pub(crate) const TEXT: &str = "Script text";

/// The connection of the agent that writes scripts.
const AGENT: Connection = Connection(1);

/// The tile of the first agent.
pub(crate) const TILE: TileId = TileId(7);

/// The prompt of an agent in a tile: it keeps the lines put there.
#[derive(Default)]
pub(crate) struct Prompt(Mutex<Vec<String>>);

impl Prompt {
    pub(crate) fn lines(&self) -> Vec<String> {
        self.0.lock().expect("no test panicked").clone()
    }
}

impl Program for Prompt {
    fn end(&self) {}

    fn paste(&self, line: &str) -> Result<(), TellError> {
        self.0.lock().expect("no test panicked").push(line.to_owned());
        Ok(())
    }
}

/// The session.
pub(crate) struct Session(Bench);

impl Session {
    pub(crate) fn start() -> Self {
        Self::with_scripts(Bench::start())
    }

    /// A session with its project on files below `folder`.
    pub(crate) fn on_files(folder: &std::path::Path) -> Self {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("roman", Grants::default(), clock.now()).expect("the person joins");
        let place = (sw_paths::Folders::under(folder.to_owned()), [1; 16], Limits::default());
        let commands = Commands::on_files(Arc::new(actors), clock, Arc::new(Threads), place.0, place.1, place.2);
        let bench = Bench {
            commands: commands.expect("an untitled project"),
            mock: MockPortwright::start(),
        };
        bench.plug();
        Self::with_scripts(bench)
    }

    fn with_scripts(bench: Bench) -> Self {
        bench.commands.use_scripts(Arc::new(Rhai), ScriptsSettings::default());
        let agent = Joining {
            name: "claude-code",
            kind: ActorKind::Agent,
            face: Face::Mcp,
            client: None,
        };
        bench.commands.actors().join(AGENT, &agent, bench.commands.clock().now()).expect("the agent joins");
        Self(bench)
    }

    /// A session of an app without a script language, as on the web.
    pub(crate) fn without_language() -> Self {
        Self(Bench::start())
    }

    fn served(&self) -> Served {
        self.0.commands.clone().served()
    }

    /// A script of the person called `name`.
    pub(crate) fn script(&self, name: &str, used_as: ScriptUse, text: &str) -> ScriptId {
        let new = NewScriptOwned {
            name: MaxLen::new(name.to_owned()).expect("a name"),
            used_as,
            text: MaxLen::new(text.to_owned()).expect("a text"),
        };
        block_on(self.served().scripts().create(&CallContext::local(), new)).expect("the script is made")
    }

    /// The names of the project's scripts.
    pub(crate) fn names(&self) -> Vec<String> {
        let all = block_on(self.served().scripts().list(&CallContext::local())).expect("the scripts are listed");
        all.iter().map(|info| info.name.to_string()).collect()
    }

    /// Whether the project has work that is not saved.
    pub(crate) fn is_unsaved(&self) -> bool {
        let commands = &self.0.commands;
        commands.session_info(commands.focused()).expect("it is open").unsaved
    }

    /// The project is saved to `file`, as from the menu.
    pub(crate) fn save_as(&self, file: &std::path::Path) {
        let path = ProjectPathOwned(MaxLen::new(file.to_str().expect("a path in UTF-8").to_owned()).expect("a short path"));
        block_on(self.served().session().project().save_as(&CallContext::local(), path)).expect("it is saved");
    }

    /// The project is saved to the file it has.
    pub(crate) fn save(&self) {
        block_on(self.served().session().project().save(&CallContext::local())).expect("it is saved");
    }

    /// The person's last change of the project is undone.
    pub(crate) fn undo(&self) {
        block_on(self.served().session().history().undo(&CallContext::local())).expect("it is undone");
    }

    pub(crate) fn text(&self, script: ScriptId) -> String {
        block_on(self.served().scripts().get(&CallContext::local(), script))
            .expect("the script is there")
            .text
            .to_string()
    }

    /// The agent replaces the text of `script`.
    pub(crate) fn agent_writes(&self, script: ScriptId, text: &str) -> ScriptRevision {
        let mut cx = CallContext::local();
        cx.connection = ConnectionId(AGENT.0);
        let text = TextChangeOwned::Whole(MaxLen::new(text.to_owned()).expect("a text"));
        block_on(async {
            let base = self.served().scripts().get(&cx, script).await?.info.revision;
            self.served().scripts().edit(&cx, script, base, text).await
        })
        .expect("the agent edits")
    }

    pub(crate) fn remove(&self, script: ScriptId) {
        block_on(self.served().scripts().remove(&CallContext::local(), script)).expect("the script goes");
    }

    pub(crate) fn runs(&self) -> Vec<ScriptRunOwned> {
        block_on(self.served().scripts().runs(&CallContext::local()))
            .expect("the runs are listed")
            .into_inner()
    }

    /// Somebody runs `script` apart from the tile.
    pub(crate) fn run(&self, script: ScriptId) -> ScriptRunId {
        let (cx, served) = (CallContext::local(), self.served());
        block_on(async {
            let CheckReportOwned { revision, list, .. } = served.scripts().check(&cx, script).await?;
            let spec = ScriptRunSpec { script, revision, on: ScriptRunOn::Session, seen: Some(list) };
            served.scripts().run(&cx, spec).await
        })
        .expect("it starts")
    }

    /// Somebody lets the held `run` go on, apart from the tile.
    pub(crate) fn goes_on(&self, run: ScriptRunId) {
        block_on(self.served().scripts().pause(&CallContext::local(), run, false)).expect("it goes on");
    }

    pub(crate) fn stop(&self, run: ScriptRunId) {
        block_on(self.served().scripts().stop(&CallContext::local(), run)).expect("it is told to stop");
    }

    /// Takes the dongle away, with its commands.
    pub(crate) fn unplug(&self) {
        self.0.unplug();
    }

    pub(crate) fn plug(&self) {
        self.0.plug();
    }

    /// The mode of the dongle's plug VBUS, as its debug text.
    pub(crate) fn mode(&self) -> String {
        self.0.mock.look(|state| format!("{:?}", state.plug_vbus_mode))
    }

    /// An agent called Claude in a tile of the project, and the tile's hold on it.
    pub(crate) fn agent_tile(&self) -> (Arc<Prompt>, Shown) {
        self.agent_in(TILE, "Claude")
    }

    /// An agent called `name` in `tile` of the project, and the tile's hold on it.
    pub(crate) fn agent_in(&self, tile: TileId, name: &str) -> (Arc<Prompt>, Shown) {
        let agents = self.0.commands.agents();
        let seat = Seat {
            tile,
            session: self.0.commands.focused(),
            name: name.to_owned(),
            preset: Preset::Claude,
            host: None,
        };
        let shown = agents.sit(seat, Token::random().expect("random numbers")).expect("there is room");
        let prompt = Arc::new(Prompt::default());
        agents.started(tile, prompt.clone());
        (prompt, shown)
    }

    /// The tile without a script.
    pub(crate) fn tile(&self) -> Harness<'static, Opened> {
        self.0.show(Box::new(ScriptWidget::default()), SIZE)
    }

    /// The tile with `script`, once its text and its check are there.
    pub(crate) fn opened(&self, script: ScriptId) -> Harness<'static, Opened> {
        let mut h = self.0.show(Box::new(ScriptWidget::of(script)), SIZE);
        until(&mut h, "the script", |h| h.query_by_label(TEXT).is_some());
        h
    }
}

pub(crate) fn is_disabled(h: &Harness<'_, Opened>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

/// Masks what names the version of the commands: it differs from release to release.
pub(crate) fn mask_version(h: &mut Harness<'_, Opened>) {
    let version = By::new().predicate(|node| node.label().or(node.value()).is_some_and(|text| text.contains("// scopewright ")));
    let places: Vec<_> = h.query_all(version).map(|node| node.rect()).collect();
    places.into_iter().for_each(|rect| h.mask(rect));
}

/// Types `text` at the end of the editor's text.
pub(crate) fn write(h: &mut Harness<'_, Opened>, text: &str) {
    h.get_by_label(TEXT).focus();
    h.run_steps(2);
    h.get_by_label(TEXT).type_text(text);
    h.run_steps(2);
}
