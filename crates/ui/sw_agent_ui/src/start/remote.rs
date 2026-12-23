//! The page's part for an agent on another PC (AI-32): the ones started before, and the fields of a new one.

use super::{Asked, Choice, Place, StartPage, WEB, field};
use egui::{ComboBox, Ui};
use sw_agent::{Preset, Remote};
use ve_theme::segments::{Segment, Segments};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _, props};

/// What the page has for agents on other PCs.
pub(super) struct Far {
    /// The fields.
    pub(super) draft: Remote,
    /// The name of the one to forget at the next look at this PC.
    pub(super) forgets: Option<String>,
}

impl Default for Far {
    fn default() -> Self {
        let draft = Remote {
            name: String::new(),
            host: String::new(),
            preset: Preset::Claude,
            command: command_of(Preset::Claude).to_owned(),
            folder: String::new(),
        };
        Self { draft, forgets: None }
    }
}

/// The command filled in for `preset`.
fn command_of(preset: Preset) -> &'static str {
    preset.program().unwrap_or_default()
}

/// The name of `draft`: the typed one, or one made of what it starts and where.
#[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "a browser starts none"))]
pub(super) fn named(draft: &Remote) -> Remote {
    let typed = draft.name.trim();
    let name = if typed.is_empty() {
        format!("{} on {}", draft.preset.name(), draft.short_host())
    } else {
        typed.to_owned()
    };
    Remote { name, ..draft.clone() }
}

/// `remote` in one line.
fn line_of(remote: &Remote) -> String {
    let Remote { host, command, folder, .. } = remote;
    let folder = if folder.trim().is_empty() {
        "the home folder"
    } else {
        folder.trim()
    };
    format!("{} on {}, in {folder}", command.trim(), host.trim())
}

impl StartPage {
    /// The agent on another PC the tile ran last; `None` for a program of this one.
    pub(crate) fn far(&self) -> Option<&Remote> {
        self.known.kept.as_ref()?.remote.as_ref()
    }

    /// Why no agent starts on another PC now.
    pub(super) fn far_off(&self) -> Option<&str> {
        if WEB.is_some() {
            WEB
        } else if self.starting.is_some() {
            Some("The program starts already")
        } else if !self.is_known {
            Some("The app still looks at this PC")
        } else {
            self.known.closed.as_deref()
        }
    }

    /// Draws what the tile ran on another PC, for one whose program does not run.
    pub(crate) fn far_line(ui: &mut Ui, remote: &Remote) {
        let line = ui.muted_label(line_of(remote));
        Tip::new("On another PC").text("What Resume and Start again run, over ssh").show(line);
    }

    /// Draws the part of the page; what the person asked for.
    pub(super) fn far_ui(&mut self, ui: &mut Ui) -> Option<Asked> {
        ui.section_header("On another PC", "An agent that ssh starts there and that works on this project with you");
        ui.muted_label("It sees the files of that PC, not of this one. It connects back to this app over your tailnet.");
        if let Some(why) = &self.known.closed {
            props::notice(ui, Tone::Warn, why.as_str());
        }
        let mut asked = None;
        for remote in self.known.remotes.clone().iter().rev() {
            asked = self.kept_ui(ui, remote).or(asked);
        }
        self.draft_ui(ui);
        let draft = &self.far.draft;
        let off = self.far_off().or_else(|| draft.check().err().map(sw_agent::RemoteError::text));
        let start = ActionButton::new("Start on that PC", "Connects with ssh in this tile and runs the command there");
        if ui.add(start.disabled_because(off)).clicked() {
            asked = Some(Asked::Start(Choice { preset: draft.preset, resumes: false, place: Place::There }));
        }
        asked
    }

    /// Draws `remote`, which was started before.
    fn kept_ui(&mut self, ui: &mut Ui, remote: &Remote) -> Option<Asked> {
        let mut asked = None;
        ui.horizontal_wrapped(|ui| {
            let start = ActionButton::new(remote.name.as_str(), "Starts it in this tile, with a new conversation");
            if ui.add(start.disabled_because(self.far_off())).clicked() {
                self.far.draft = remote.clone();
                asked = Some(Asked::Start(Choice { preset: remote.preset, resumes: false, place: Place::There }));
            }
            ui.muted_label(line_of(remote));
            if ui.add(ActionButton::new("Edit", "Fills the fields below with it")).clicked() {
                self.far.draft = remote.clone();
            }
            let forget = ActionButton::new("Forget", "Takes it off this list. Nothing changes on that PC");
            if ui.add(forget).clicked() {
                self.far.forgets = Some(remote.name.clone());
                asked = Some(Asked::Look);
            }
        });
        asked
    }

    /// Draws the fields.
    fn draft_ui(&mut self, ui: &mut Ui) {
        let draft = &mut self.far.draft;
        let tip = "The PC as ssh takes it. ssh asks for a password or about an unknown PC in the terminal";
        field(ui, &mut draft.host, ("PC", "A host of your ssh settings, or user@host", tip));
        let hosts = &self.known.hosts;
        let why = hosts.is_empty().then_some("Your ssh settings, ~/.ssh/config, name no host");
        let choice = ui.add_enabled_ui(why.is_none(), |ui| {
            let choice = ComboBox::from_id_salt("sw_agent_ui-hosts").selected_text("From your ssh settings");
            choice.show_ui(ui, |ui| {
                for host in hosts {
                    ui.selectable_value(&mut draft.host, host.clone(), host);
                }
            })
        });
        Tip::new("Hosts of ssh")
            .text("The hosts your ssh settings name; a click fills in one")
            .off_because(why)
            .show(choice.inner.response);

        let segment = |preset: Preset, tip: &str| {
            let segment = Segment::text(preset.name(), tip).named(format!("{} there", preset.name()));
            (preset, segment)
        };
        let presets = Remote::PRESETS.map(|preset| match preset {
            Preset::Other => segment(preset, "Any command: it finds the MCP server for its agent in SCOPEWRIGHT_MCP_CONFIG"),
            preset => segment(preset, "Scopewright adds the arguments that connect it"),
        });
        let picked = Segments::new("sw_agent_ui.far").choice(&draft.preset, presets).show(ui).picked;
        if let Some(preset) = picked.filter(|preset| *preset != draft.preset) {
            if [command_of(draft.preset), ""].contains(&draft.command.trim()) {
                command_of(preset).clone_into(&mut draft.command);
            }
            draft.preset = preset;
        }
        let tip = "The command line that starts the agent there. The shell of that PC reads it, and the arguments of Claude or \
                   Codex follow it";
        field(ui, &mut draft.command, ("Command line there", "Such as claude", tip));
        let tip = "The folder on that PC the command starts in; ~ is your home folder there";
        field(ui, &mut draft.folder, ("Folder there", "Your home folder there", tip));
        let tip = "What this list calls it. One of the same name is replaced";
        field(ui, &mut draft.name, ("Name", "Such as Claude on build", tip));
    }
}

#[cfg(test)]
mod tests {
    use super::{Far, StartPage, line_of, named};
    use sw_agent::Preset;

    #[test]
    fn an_agent_without_a_name_is_called_after_its_program_and_pc() {
        let mut draft = Far::default().draft;
        draft.host = "ann@build-1.example.org".to_owned();
        assert_eq!(named(&draft).name, "Claude on build-1");
        assert_eq!(line_of(&draft), "claude on ann@build-1.example.org, in the home folder");
        draft.name = " mine ".to_owned();
        assert_eq!(named(&draft).name, "mine");
    }

    #[test]
    fn nothing_starts_there_before_this_pc_was_looked_at_or_while_no_way_leads_back() {
        let mut page = StartPage::default();
        assert!(page.far_off().expect("not yet").contains("still looks"));
        page.is_known = true;
        assert_eq!(page.far_off(), None);
        page.known.closed = Some("no tailnet".to_owned());
        assert_eq!(page.far_off(), Some("no tailnet"));
        page.starting = Some(Preset::Shell);
        assert!(page.far_off().expect("busy").contains("starts already"));
    }
}
