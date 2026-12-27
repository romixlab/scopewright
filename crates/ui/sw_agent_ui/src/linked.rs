//! How an agent's tile knows whether its agent is connected to the app, and which projects it worked in (AI-30). The app says it from the
//! connection itself; the agent is not asked. The light and the words of the tab show it (`title.rs`); a line comes only
//! for a connection that failed, with what to do.

use crate::foot::{Front, sleeps};
use core::task::Waker;
use core::time::Duration;
use egui::{Context, Ui};
use sw_across::WindowId;
use sw_agent::{Link, Preset, Seat};
use sw_api::sw_api_types::SessionTime;
use sw_commands::Commands;
use ve_theme::props::Group;
use ve_theme::{ActionButton, Tone, UiExt as _};
use ww_si::Nanos;

/// How long an agent may take to connect before the tile says why it may not have: a cold start of Claude with several
/// servers takes a few seconds.
const CONNECT_MAX: Nanos<i64> = Nanos::new(20_000_000_000);

/// Why the buttons are off while they sleep.
const ASLEEP: &str = "this just appeared. The buttons wake after half a second, so a click meant for the terminal ends nothing";

/// How an agent is connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum State {
    /// It joined the app.
    Joined,
    /// It may still come.
    Connecting,
    /// It did not come, or cannot.
    Never,
    /// It was connected and is no more.
    Lost,
}

/// What the tile says of its agent's connection.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Line {
    state: State,
    /// The names of the open projects it worked in.
    projects: Vec<String>,
    /// Why there is no connection and what to do, once it failed.
    why: Option<String>,
}

impl Line {
    /// Whether the agent is connected.
    pub(crate) const fn is_joined(&self) -> bool {
        matches!(self.state, State::Joined)
    }

    /// The words of the tab; `None` for an agent that is connected, as it should be.
    pub(crate) const fn words(&self) -> Option<&'static str> {
        match self.state {
            State::Joined => None,
            State::Connecting => Some("connecting"),
            State::Never | State::Lost => Some("not connected"),
        }
    }

    /// The connection, for the card of the light: it is to the app, whichever projects the agent works in.
    pub(crate) const fn about(&self) -> &'static str {
        match self.state {
            State::Joined => "Connected to Scopewright",
            State::Connecting => "Connecting to Scopewright",
            State::Never => "Not connected to Scopewright",
            State::Lost => "Not connected to Scopewright any more",
        }
    }

    /// The open projects the agent worked in, the second line of the card; `None` before its first call for one.
    pub(crate) fn worked_in(&self) -> Option<String> {
        (!self.projects.is_empty()).then(|| format!("Worked in: {}", self.projects.join(", ")))
    }

    /// Why there is no connection and what to do, once it failed.
    pub(crate) fn why(&self) -> Option<&str> {
        self.why.as_deref()
    }

    /// An agent that worked in `projects` and whose connection is `state`.
    #[cfg(test)]
    pub(crate) fn of(state: State, projects: &[&str]) -> Self {
        Self {
            state,
            projects: projects.iter().map(|name| (*name).to_owned()).collect(),
            why: None,
        }
    }
}

/// The connection of one tile's agent.
#[derive(Default)]
pub(crate) struct Linked {
    /// Wakes the window the tile is in.
    waker: Option<(WindowId, Waker)>,
    line: Option<Line>,
    /// The failure whose buttons show.
    front: Option<Front<State>>,
    /// The failure the person put away; another one shows again.
    put_away: Option<State>,
}

impl Linked {
    /// Takes in how the program of `seat` is connected; nothing for a program that is over, a shell of this PC, or a command
    /// that never connected. The window of `ctx` is drawn when that changes.
    pub(crate) fn look(&mut self, ctx: &Context, commands: &Commands, seat: &Seat) {
        self.line = self.found(ctx, commands, seat);
        let state = self.line.as_ref().map(|line| line.state);
        self.put_away = self.put_away.filter(|away| Some(*away) == state);
    }

    fn found(&mut self, ctx: &Context, commands: &Commands, seat: &Seat) -> Option<Line> {
        // one on another PC finds the server in its variables, so an agent the person starts in it may connect
        if seat.preset == Preset::Shell && seat.host.is_none() {
            return None;
        }
        let (now, agents) = (commands.now(), commands.agents());
        let link = agents.link(seat.tile, now, self.waker(ctx))?;
        let takes_agents = agents.host().window.is_some();
        let (state, why) = state(link, (seat.preset, seat.short_host()), (now, takes_agents))?;
        if let Some(rest) = rest(link, now) {
            ctx.request_repaint_after(rest);
        }
        let projects = commands.worked_in(seat.tile);
        Some(Line { state, projects, why })
    }

    /// How the agent is connected; `None` where there is nothing to say.
    pub(crate) const fn line(&self) -> Option<&Line> {
        self.line.as_ref()
    }

    /// Whether the connection failed and the person did not put that away.
    pub(crate) fn wants(&self) -> bool {
        self.line.as_ref().is_some_and(|line| line.why.is_some() && self.put_away != Some(line.state))
    }

    /// Draws why the agent `name` is not connected, with what to do; whether the person ends its program.
    pub(crate) fn ui(&mut self, ui: &mut Ui, name: &str) -> bool {
        let Some(Line { state, why: Some(why), .. }) = &self.line else {
            return false;
        };
        let state = *state;
        let off = sleeps(&mut self.front, state, ui.ctx()).then_some(ASLEEP);
        let (badge, about) = match state {
            State::Lost => ("connection ended", "The agent was connected to Scopewright and is no more; its program goes on"),
            State::Never | State::Joined | State::Connecting => ("not connected", "The agent cannot see or do anything in Scopewright"),
        };
        let card = Group::untitled().raised().edge(Some(Tone::Warn)).show(ui, |ui| {
            // A reason wraps: what to do is in its last words.
            ui.horizontal_wrapped(|ui| {
                ui.badge(badge, Tone::Warn, about);
                ui.label(why.as_str());
            });
            ui.horizontal_wrapped(|ui| {
                let ends = format!("Ends the program of {name}. Its text stays, with Resume and Start again");
                let end = ui.add(ActionButton::new("End the program", ends).disabled_because(off)).clicked();
                let puts_away = "Puts this away; the tab goes on saying that the agent is not connected";
                let away = ui.add(ActionButton::new("Dismiss", puts_away).disabled_because(off)).clicked();
                (end, away)
            })
            .inner
        });
        let (is_ended, is_put_away) = card.inner;
        if is_put_away {
            self.put_away = Some(state);
        }
        is_ended
    }

    /// The waker of the window of `ctx`, which is another one after the tile moved.
    fn waker(&mut self, ctx: &Context) -> &Waker {
        let window = WindowId::of(ctx);
        if self.waker.as_ref().is_some_and(|(of, _)| *of != window) {
            self.waker = None;
        }
        &self.waker.get_or_insert_with(|| (window, ve_basics::calls::waker(ctx))).1
    }
}

/// The time until the wait of `link` is over at `now`; `None` when it waits no more.
fn rest(link: Link, now: SessionTime) -> Option<Duration> {
    let Link::Awaited { since, .. } = link else { return None };
    let left = CONNECT_MAX.get().saturating_sub(now.raw().saturating_sub(since.raw()));
    u64::try_from(left).ok().filter(|left| *left > 0).map(Duration::from_nanos)
}

/// How an agent of `preset` with `link` is connected at `now`, in an app that takes agents or not, and why not once that
/// failed; `host` is the other PC it runs on.
fn state(link: Link, (preset, host): (Preset, Option<&str>), (now, takes_agents): (SessionTime, bool)) -> Option<(State, Option<String>)> {
    let is_open = match link {
        Link::Joined => return Some((State::Joined, None)),
        // an agent the person started in a shell is over
        Link::Lost if preset == Preset::Shell => return None,
        Link::Lost => return Some((State::Lost, Some(lost(preset)))),
        // A command may be any program: nothing says that it should connect.
        Link::Awaited { .. } if matches!(preset, Preset::Other | Preset::Shell) => return None,
        Link::Awaited { is_open, .. } => is_open,
    };
    if takes_agents && rest(link, now).is_some() {
        return Some((State::Connecting, None));
    }
    let why = match host {
        Some(host) if takes_agents && !is_open => why_far(preset, host),
        _ => why(preset, (takes_agents, is_open)),
    };
    Some((State::Never, Some(why)))
}

/// What to do about an agent of `preset` whose connection ended.
fn lost(preset: Preset) -> String {
    match preset {
        Preset::Claude => "Type /mcp in the terminal to connect it again".to_owned(),
        Preset::Codex | Preset::Gemini | Preset::Shell | Preset::Other => {
            "Start the agent again to connect it; Resume goes on with its conversation".to_owned()
        }
    }
}

/// As [why] for an agent on the PC `host`, of which no connection came.
fn why_far(preset: Preset, host: &str) -> String {
    if preset == Preset::Gemini {
        return format!(
            "Gemini takes no MCP server from the app on another PC. Add one to its settings on {host}: SCOPEWRIGHT_MCP holds its \
             command line there"
        );
    }
    let name = preset.name();
    format!(
        "Nothing came from {host} yet. Answer the questions of ssh and of {name} in the terminal first. Then look at what may \
         stop it: this PC's firewall, the rules of the tailnet, or none of scopewright, socat and nc on {host}"
    )
}

/// Why no connection of an agent of `preset` joined, as far as the app sees, and what to do.
fn why(preset: Preset, (takes_agents, is_open): (bool, bool)) -> String {
    let name = preset.name();
    if !takes_agents {
        return "Scopewright takes no agents now. Turn on mcp.socket in Settings, Agents, then start the agent again".to_owned();
    }
    if is_open {
        return format!("{name} started Scopewright's MCP server but asked it for nothing yet");
    }
    match preset {
        Preset::Gemini => {
            "Gemini did not start Scopewright's MCP server. Press Connect on the start page once, then start it again".to_owned()
        }
        Preset::Claude | Preset::Codex | Preset::Shell | Preset::Other => format!(
            "{name} did not start Scopewright's MCP server. Answer its questions in the terminal first; /mcp there lists its \
             servers"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::{Link, Nanos, Preset, SessionTime, State, rest, state};

    fn at(seconds: i64) -> SessionTime {
        SessionTime::new(Nanos::new(seconds * 1_000_000_000))
    }

    const fn awaited(is_open: bool) -> Link {
        Link::Awaited { since: SessionTime::new(Nanos::new(0)), is_open }
    }

    /// How `link` shows after `seconds`, and the reason.
    fn told(link: Link, preset: Preset, seconds: i64, takes_agents: bool) -> Option<(State, String)> {
        let (state, why) = state(link, (preset, None), (at(seconds), takes_agents))?;
        Some((state, why.unwrap_or_default()))
    }

    #[test]
    fn an_agent_has_twenty_seconds_to_connect() {
        assert_eq!(told(awaited(false), Preset::Claude, 19, true), Some((State::Connecting, String::new())));
        assert!(rest(awaited(false), at(19)).is_some_and(|rest| rest.as_secs() == 1), "drawn again then");
        let (state, why) = told(awaited(false), Preset::Claude, 20, true).expect("a line");
        assert_eq!((state, rest(awaited(false), at(20))), (State::Never, None));
        assert!(why.contains("did not start Scopewright's MCP server"), "{why}");
        let (_, why) = told(awaited(true), Preset::Codex, 20, true).expect("a line");
        assert!(why.starts_with("Codex started"), "{why}");
        let (_, why) = told(awaited(false), Preset::Gemini, 20, true).expect("a line");
        assert!(why.contains("Press Connect"), "{why}");
    }

    #[test]
    fn one_on_another_pc_is_told_what_may_stop_it() {
        let link = awaited(false);
        let (_, why) = state(link, (Preset::Gemini, Some("build")), (at(20), true)).expect("a line");
        assert!(why.expect("why not").contains("SCOPEWRIGHT_MCP"), "Gemini gets no server there");
        let (_, why) = state(link, (Preset::Claude, Some("build")), (at(20), true)).expect("a line");
        assert!(why.is_some_and(|why| why.contains("from build") && why.contains("firewall")));
    }

    #[test]
    fn an_app_that_takes_no_agents_says_so_at_once() {
        let (state, why) = told(awaited(false), Preset::Claude, 0, false).expect("a line");
        assert_eq!(state, State::Never);
        assert!(why.contains("mcp.socket"), "{why}");
    }

    #[test]
    fn a_command_is_told_of_only_once_it_joined() {
        assert_eq!(told(awaited(false), Preset::Other, 60, true), None);
        for link in [awaited(false), Link::Lost] {
            assert_eq!(told(link, Preset::Shell, 60, true), None, "a shell needs no connection");
        }
        assert_eq!(told(Link::Joined, Preset::Shell, 60, true), Some((State::Joined, String::new())));
        assert_eq!(told(Link::Joined, Preset::Other, 60, true), Some((State::Joined, String::new())));
        assert_eq!(told(Link::Lost, Preset::Other, 60, true).map(|(state, _)| state), Some(State::Lost));
    }
}
