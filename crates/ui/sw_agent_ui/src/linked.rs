//! The line above an agent's terminal that says whether the agent is connected, and to which project (AI-30). The app says
//! it from the connection itself; the agent is not asked.

use core::task::Waker;
use core::time::Duration;
use egui::{Label, RichText, Ui};
use sw_agent::{Link, Preset, Seat};
use sw_api::sw_api_types::SessionTime;
use sw_commands::Commands;
use sw_panels::across::WindowId;
use ve_theme::{Tip, Tone, UiExt as _};
use ww_si::Nanos;

/// How long an agent may take to connect before the line says why it may not have: a cold start of Claude with several
/// servers takes a few seconds.
const CONNECT_MAX: Nanos<i64> = Nanos::new(20_000_000_000);

/// What the line says.
#[derive(Debug, PartialEq, Eq)]
struct Line {
    badge: &'static str,
    tone: Tone,
    /// What the badge means.
    about: &'static str,
    said: Said,
}

/// What stands beside the badge.
#[derive(Debug, PartialEq, Eq)]
enum Said {
    /// The project's name.
    Project,
    /// Why there is no connection and what to do.
    Why(String),
}

/// The line of one tile.
#[derive(Default)]
pub(crate) struct Linked {
    /// Wakes the window the tile is in.
    waker: Option<(WindowId, Waker)>,
}

impl Linked {
    /// Draws the line for the program of `seat`; nothing for a program that is over, a shell, or a command that never
    /// connected.
    pub(crate) fn ui(&mut self, ui: &mut Ui, commands: &Commands, seat: &Seat) {
        if seat.preset == Preset::Shell {
            return;
        }
        let (now, agents) = (commands.now(), commands.agents());
        let Some(link) = agents.link(seat.tile, now, self.waker(ui.ctx())) else {
            return;
        };
        let takes_agents = agents.host().window.is_some();
        let Some(line) = line(link, (seat.preset, seat.host.as_deref()), (now, takes_agents)) else {
            return;
        };
        if let Some(rest) = rest(link, now) {
            ui.ctx().request_repaint_after(rest);
        }
        // A reason wraps: what to do is in its last words.
        ui.horizontal_wrapped(|ui| {
            ui.badge(line.badge, line.tone, line.about);
            match line.said {
                Said::Project => {
                    let info = commands.session_info(seat.session);
                    let name = info.as_ref().map_or("a project that closed", |info| info.name.as_str());
                    let shown = ui.add(Label::new(RichText::new(name).strong()).truncate());
                    Tip::new(name).text("The project of this tile: the agent works on it").show(shown);
                }
                Said::Why(why) => {
                    let shown = ui.label(why);
                    Tip::new(line.badge).text(line.about).show(shown);
                }
            }
        });
    }

    /// The waker of the window of `ctx`, which is another one after the tile moved.
    fn waker(&mut self, ctx: &egui::Context) -> &Waker {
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

/// What to say of `link` of an agent of `preset` at `now`, in an app that takes agents or not; `host` is the other PC it
/// runs on.
fn line(link: Link, (preset, host): (Preset, Option<&str>), (now, takes_agents): (SessionTime, bool)) -> Option<Line> {
    let is_open = match link {
        Link::Joined => {
            return Some(Line {
                badge: "connected",
                tone: Tone::Good,
                about: "The agent joined Scopewright and can call its commands. What acts on a device asks you first",
                said: Said::Project,
            });
        }
        Link::Lost => {
            return Some(Line {
                badge: "connection ended",
                tone: Tone::Warn,
                about: "The agent was connected to Scopewright and is no more; its program goes on",
                said: Said::Why(lost(preset)),
            });
        }
        // A command may be any program: nothing says that it should connect.
        Link::Awaited { .. } if preset == Preset::Other => return None,
        Link::Awaited { is_open, .. } => is_open,
    };
    if takes_agents && rest(link, now).is_some() {
        return Some(Line {
            badge: "connecting",
            tone: Tone::Neutral,
            about: "The agent starts Scopewright's MCP server, which joins it to the project of this tile",
            said: Said::Project,
        });
    }
    Some(Line {
        badge: "not connected",
        tone: Tone::Warn,
        about: "The agent cannot see or do anything in Scopewright",
        said: Said::Why(match host {
            Some(host) if takes_agents && !is_open => why_far(preset, host),
            _ => why(preset, (takes_agents, is_open)),
        }),
    })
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
    use super::{Link, Nanos, Preset, Said, SessionTime, line, rest};

    fn at(seconds: i64) -> SessionTime {
        SessionTime::new(Nanos::new(seconds * 1_000_000_000))
    }

    const fn awaited(is_open: bool) -> Link {
        Link::Awaited { since: SessionTime::new(Nanos::new(0)), is_open }
    }

    /// The badge and the reason of `link` after `seconds`.
    fn told(link: Link, preset: Preset, seconds: i64, takes_agents: bool) -> Option<(&'static str, String)> {
        let line = line(link, (preset, None), (at(seconds), takes_agents))?;
        let why = match line.said {
            Said::Project => String::new(),
            Said::Why(why) => why,
        };
        Some((line.badge, why))
    }

    #[test]
    fn an_agent_has_twenty_seconds_to_connect() {
        assert_eq!(told(awaited(false), Preset::Claude, 19, true), Some(("connecting", String::new())));
        assert!(rest(awaited(false), at(19)).is_some_and(|rest| rest.as_secs() == 1), "drawn again then");
        let (badge, why) = told(awaited(false), Preset::Claude, 20, true).expect("a line");
        assert_eq!((badge, rest(awaited(false), at(20))), ("not connected", None));
        assert!(why.contains("did not start Scopewright's MCP server"), "{why}");
        let (_, why) = told(awaited(true), Preset::Codex, 20, true).expect("a line");
        assert!(why.starts_with("Codex started"), "{why}");
        let (_, why) = told(awaited(false), Preset::Gemini, 20, true).expect("a line");
        assert!(why.contains("Press Connect"), "{why}");
    }

    #[test]
    fn one_on_another_pc_is_told_what_may_stop_it() {
        let link = awaited(false);
        let line = line(link, (Preset::Claude, Some("build")), (at(20), true)).expect("a line");
        assert!(matches!(line.said, Said::Why(why) if why.contains("from build") && why.contains("firewall")));
    }

    #[test]
    fn an_app_that_takes_no_agents_says_so_at_once() {
        let (badge, why) = told(awaited(false), Preset::Claude, 0, false).expect("a line");
        assert_eq!(badge, "not connected");
        assert!(why.contains("mcp.socket"), "{why}");
    }

    #[test]
    fn a_command_is_told_of_only_once_it_joined() {
        assert_eq!(told(awaited(false), Preset::Other, 60, true), None);
        assert_eq!(told(Link::Joined, Preset::Other, 60, true), Some(("connected", String::new())));
        assert_eq!(told(Link::Lost, Preset::Other, 60, true).map(|(badge, _)| badge), Some("connection ended"));
    }
}
