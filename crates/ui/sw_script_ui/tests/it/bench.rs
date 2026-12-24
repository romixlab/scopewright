//! A session with one dongle, the Rhai language, and the scripts a test makes.

use egui::{Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::sync::{Arc, Mutex};
use sw_actors::{Connection, Joining};
use sw_agent::{Preset, Program, Seat, Shown, TellError, TileId, Token};
use sw_api::Scopewright as _;
use sw_api_types::{ActorKind, Face};
use sw_commands::Served;
use sw_panel_testkit::{Bench, Opened, until};
use sw_script_api::{NewScriptOwned, ScriptId, ScriptRevision, ScriptRunOwned, ScriptUse, Scripts as _, TextChangeOwned};
use sw_script_rhai::Rhai;
use sw_script_ui::ScriptWidget;
use sw_settings::ScriptsSettings;
use wire_weaver::{CallContext, ConnectionId};
use ww_api::prelude::MaxLen;

pub(crate) const SIZE: Vec2 = vec2(640.0, 560.0);

/// The editor, by its label.
pub(crate) const TEXT: &str = "Script text";

/// The connection of the agent that writes scripts.
const AGENT: Connection = Connection(1);

const TILE: TileId = TileId(7);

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
        let bench = Bench::start();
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

    /// An agent called Claude in a tile of the project, and the tile's hold on it.
    pub(crate) fn agent_tile(&self) -> (Arc<Prompt>, Shown) {
        let agents = self.0.commands.agents();
        let seat = Seat {
            tile: TILE,
            session: self.0.commands.focused(),
            name: "Claude".to_owned(),
            preset: Preset::Claude,
            host: None,
        };
        let shown = agents.sit(seat, Token::random().expect("random numbers")).expect("there is room");
        let prompt = Arc::new(Prompt::default());
        agents.started(TILE, prompt.clone());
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
