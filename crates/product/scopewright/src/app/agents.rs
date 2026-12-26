//! What the app tells the agents' tiles, and the programs' end with it (AI-25, AI-27).

use super::App;
use sw_settings::McpSettings;
use ve_dash::Message;
use ve_theme::Tone;

impl App {
    /// Takes agents on a socket in `dir` when `settings` turns it on; a socket that does not open is a warning. A
    /// change of the settings later closes it and takes agents again with the new ones.
    pub fn take_agents(&mut self, settings: McpSettings, dir: std::io::Result<std::path::PathBuf>) {
        if let Some(old) = self.agents.take() {
            old.close();
        }
        let dir = match dir {
            Ok(dir) => dir,
            Err(error) => return self.warn_no_agents(&sw_serve::HostError::Folder(error)),
        };
        self.agents_on = Some((dir.clone(), settings));
        if !settings.socket {
            self.end_no_agents("Agents cannot connect: the setting is off");
            return self.tell_tiles();
        }
        let host = self.session.take_agents(settings, &dir);
        match host {
            Ok(host) => {
                self.agents = Some(host);
                self.end_no_agents("Agents can connect again");
            }
            Err(error) => self.warn_no_agents(&error),
        }
        self.tell_tiles();
    }

    /// Warns that agents cannot connect, for `error`: once, whatever kept them from it before.
    fn warn_no_agents(&mut self, error: &sw_serve::HostError) {
        let warning = Message::new(Tone::Warn, format!("Agents cannot connect: {error}"));
        if let Some(told) = &self.agents_off {
            told.change(warning);
        } else {
            self.agents_off = Some(self.main.shell.messages().push(warning));
        }
    }

    /// Ends the warning that agents cannot connect, if there is one, with what became of it.
    fn end_no_agents(&mut self, now: &str) {
        if let Some(told) = self.agents_off.take() {
            told.change(Message::new(Tone::Neutral, now));
        }
    }

    /// Tells the agents' host that this app has the focus, in whichever of its windows: a program that names no window gets the
    /// app that had it last (SCR-3).
    pub(super) fn tell_focus(&self, ctx: &egui::Context) {
        let Some(host) = &self.agents else { return };
        if ctx.input(|input| input.raw.viewports.values().any(|window| window.focused == Some(true))) {
            host.note_focus();
        }
    }

    /// Tells the tiles which window their agents connect to and whether a new conversation greets. Call it whenever the
    /// agents' socket opens or closes, and when the settings change.
    pub(super) fn tell_tiles(&self) {
        let window = self.agents.as_ref().map(|host| host.window().number());
        let agents = self.session.commands().agents();
        agents.set_window(window);
        agents.set_greets(self.agents_on.as_ref().is_some_and(|(_, settings)| settings.greet));
    }

    /// Follows a change of the agents' settings, once agents were taken. The socket opens again only for one it serves with:
    /// the agents connected to it would lose it.
    pub(super) fn follow_agents(&mut self) {
        let settings = self.values.values().mcp;
        let Some((dir, running)) = &mut self.agents_on else { return };
        if *running == settings {
            return;
        }
        let is_served_alike = McpSettings { greet: settings.greet, ..*running } == settings;
        *running = settings;
        if is_served_alike {
            return self.tell_tiles();
        }
        let dir = dir.clone();
        self.take_agents(settings, Ok(dir));
    }

    /// Asks every agent's program to end, with the app; wait for them once the projects are closed.
    pub(super) fn end_programs(&self) -> sw_agent::Ends {
        self.session.commands().agents().end_all()
    }
}
