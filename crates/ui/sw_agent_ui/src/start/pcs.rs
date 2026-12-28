//! "Runs on", on top of the Agent panel and of the start page: this PC, one an agent was started on before, or a host of the
//! ssh settings (AI-32, AI-38). And what the cards say of a program on another PC, which are the ones of this PC.

use super::cards::State;
use super::looked::Look;
use super::remote::named;
use super::shared::{Pc, look_again};
use super::{Asked, Choice, Place, StartPage, field};
use crate::sign::Sign;
use egui::Ui;
use sw_agent::{Preset, Remote, RemoteError};
use ve_theme::icons::ph;
use ve_theme::loading::Spinner;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// What this PC is called.
const HERE: &str = "This PC";

/// The other PCs that show without a click; the rest lies under a fold.
const SHOWN: usize = 3;

/// What Gemini needs on another PC, where the app gives it no server.
const GEMINI_THERE: &str = "Gemini takes no MCP server for one start: add one to its settings on that PC. The app gives it the \
                            server's command line in SCOPEWRIGHT_MCP";

/// Draws the PC called `name`; whether it was picked, which `is_picked` was already.
fn pc_ui(ui: &mut Ui, name: &str, about: &str, is_picked: bool) -> bool {
    let label = ui.selectable_label(is_picked, name);
    Tip::new(name).text(about).show(label).clicked() && !is_picked
}

/// `pcs` in those that show at once, with the `picked` one among them, and the rest.
fn split(mut pcs: Vec<Pc>, picked: Option<&Pc>) -> (Vec<Pc>, Vec<Pc>) {
    let mut rest = pcs.split_off(pcs.len().min(SHOWN));
    if let Some(picked) = picked.filter(|picked| pcs.iter().all(|pc| pc.host != picked.host)) {
        rest.retain(|pc| pc.host != picked.host);
        pcs.push(picked.clone());
    }
    (pcs, rest)
}

/// Draws `pcs`; the one that was picked.
fn list(ui: &mut Ui, pcs: &[Pc], picked: Option<&Pc>) -> Option<Pc> {
    let mut chosen = None;
    for pc in pcs {
        let about = format!(
            "Programs run on {}, over ssh, and work on this project. The app looks once which ones it has",
            pc.host
        );
        if pc_ui(ui, &pc.host, &about, picked.is_some_and(|picked| picked.host == pc.host)) {
            chosen = Some(pc.clone());
        }
    }
    chosen
}

/// Draws `rest` under a fold, with the field `search` for a part of a name; the one that was picked.
fn rest_ui(ui: &mut Ui, rest: &[Pc], search: &mut String) -> Option<Pc> {
    if rest.is_empty() {
        return None;
    }
    let word = if rest.len() == 1 { "PC" } else { "PCs" };
    // spirit-level: allow(ui-more-count) the header of a fold that opens to every PC
    let header = format!("{} more {word}", rest.len());
    let (header, chosen) = ve_basics::fold_rest(ui, "sw_agent_ui-pcs", header, |ui| {
        field(ui, search, ("Find a PC", "A part of its name", "Shows the PCs with this text in their name"));
        let part = search.trim().to_lowercase();
        let found: Vec<Pc> = rest.iter().filter(|pc| pc.host.to_lowercase().contains(&part)).cloned().collect();
        if found.is_empty() {
            ui.muted_label("None of these PCs has that in its name");
        }
        list(ui, &found, None)
    });
    Tip::new("More PCs")
        .text("Shows or hides the other PCs you used and the hosts of your ssh settings")
        .show(header);
    chosen.flatten()
}

impl StartPage {
    /// Where the cards start a program.
    pub(super) fn place(&self) -> Place {
        if self.picks.pc.is_some() { Place::There } else { Place::Here }
    }

    /// The other PCs to pick from: those used before, the last one first, then the hosts of the ssh settings.
    fn pcs(&self) -> Vec<Pc> {
        let used = self.known.remotes.iter().rev();
        let used = used.map(|remote| Pc {
            host: remote.host.trim().to_owned(),
            folder: remote.folder.clone(),
        });
        let named = self.known.hosts.iter().map(|host| Pc { host: host.clone(), folder: String::new() });
        let mut pcs: Vec<Pc> = Vec::new();
        for pc in used.chain(named) {
            if pcs.iter().all(|other| other.host != pc.host) {
                pcs.push(pc);
            }
        }
        pcs
    }

    /// Draws the PCs to pick from, and how the look at the picked one stands.
    pub(super) fn pcs_ui(&mut self, ui: &mut Ui) {
        ui.muted_label("Runs on");
        let is_here = self.picks.pc.is_none();
        if pc_ui(ui, HERE, "Programs run on this PC", is_here) {
            self.pick(None);
        }
        let pcs = self.pcs();
        if pcs.is_empty() && self.is_known {
            ui.muted_label("The hosts of your ssh settings show here. All settings has a form for any other PC.");
        }
        let picked = self.picks.pc.clone();
        let (shown, rest) = split(pcs, picked.as_ref());
        let chosen = list(ui, &shown, picked.as_ref());
        let chosen = rest_ui(ui, &rest, &mut self.search).or(chosen);
        if chosen.is_some() {
            self.pick(chosen);
        }
        self.look_ui(ui);
    }

    /// Lets the cards start on `pc`, or on this one.
    fn pick(&mut self, pc: Option<Pc>) {
        self.picks.pc = pc;
        // what is known of it comes with the next frame
        self.there = None;
    }

    /// Why the app cannot look at the picked PC, where nothing starts either.
    pub(super) fn blind(&self) -> Option<&str> {
        let pc = self.picks.pc.as_ref()?;
        let host = || self.far_of(pc, Preset::Shell).check().err().map(RemoteError::text);
        self.build.0.or(self.known.closed.as_deref()).or_else(host)
    }

    /// Draws how the look at the picked PC stands, and the button for another one.
    fn look_ui(&self, ui: &mut Ui) {
        let Some(pc) = &self.picks.pc else { return };
        let (name, blind) = (pc.short(), self.blind());
        let is_waiting = blind.is_none() && matches!(self.there, None | Some(Look::Runs));
        let words = match (blind, &self.there) {
            (Some(why), _) => why.to_owned(),
            (None, None | Some(Look::Runs)) => format!("Looking which programs {name} has"),
            (None, Some(Look::Has(_))) => format!("The app looked at {name}"),
            (None, Some(Look::Asks)) => format!("The app did not get into {name} without a question: ssh asks in the tile"),
            (None, Some(Look::Unknown(why))) => format!("The app does not know which programs {name} has: {why}"),
        };
        ui.horizontal_wrapped(|ui| {
            if is_waiting {
                ui.add(Spinner::small().waiting_for(words.as_str()));
            }
            ui.muted_label(words);
            let off = blind.or_else(|| is_waiting.then_some("The app looks there now"));
            let does = "Looks once more which programs that PC has, such as after you installed one";
            let again = ActionButton::icon(ph::ARROW_CLOCKWISE, "Look again there", does);
            if ui.add(again.disabled_because(off)).clicked() {
                look_again(ui.ctx(), &pc.host);
            }
        });
    }

    /// Draws the folder that programs start in on the picked PC.
    pub(super) fn pc_folder_ui(&mut self, ui: &mut Ui) {
        if let Some(pc) = &mut self.picks.pc {
            let tip = "The folder on that PC a program starts in; ~ is your home folder there";
            field(ui, &mut pc.folder, ("Folder on that PC", "Your home folder there", tip));
        }
    }

    /// `preset` on `pc`: as it was started there last, else by its own command, in the folder set.
    pub(super) fn far_of(&self, pc: &Pc, preset: Preset) -> Remote {
        let known = self.known.remotes.iter().rev();
        let mut known = known.filter(|known| known.preset == preset && known.host.trim() == pc.host);
        if let Some(known) = known.next() {
            return Remote { folder: pc.folder.clone(), ..known.clone() };
        }
        let new = named(&Remote {
            name: String::new(),
            host: pc.host.clone(),
            preset,
            command: Remote::own_command(preset).to_owned(),
            folder: pc.folder.clone(),
        });
        // two PCs may have the same short name, and one of the same name is replaced
        let is_other = |known: &Remote| known.name == new.name && known.host.trim() != pc.host;
        if self.known.remotes.iter().any(is_other) {
            Remote { name: format!("{} on {}", preset.name(), pc.host), ..new }
        } else {
            new
        }
    }

    /// What the card of `preset` says on `pc`, when none starts now.
    pub(super) fn state_there(&self, pc: &Pc, preset: Preset) -> State {
        // a command of the person's own may be anywhere
        let is_own = || self.far_of(pc, preset).is_own_command();
        match (&self.there, preset.install_page()) {
            (Some(Look::Has(programs)), Some(page)) if !programs.has(preset) && is_own() => State::Missing(page),
            (Some(Look::Asks), _) => State::Asks,
            _ => State::There,
        }
    }

    /// Why `preset` cannot start on `pc`.
    pub(super) fn off_there(&self, pc: &Pc, preset: Preset) -> Option<&str> {
        if self.build.0.is_some() {
            return self.build.0;
        }
        if preset == Preset::Other {
            return Some("Type the command under On another PC below, and start it there");
        }
        let missing = matches!(self.state_there(pc, preset), State::Missing(_))
            .then_some("Its program was not found on that PC. Its page tells how to install it; look again there once you did");
        let check = || self.far_of(pc, preset).check().err().map(RemoteError::text);
        self.far_off().or_else(check).or(missing)
    }

    /// What a click on the card of `preset` does on `pc`, and what the person should know of it.
    pub(super) fn does_there(&self, pc: &Pc, preset: Preset) -> String {
        let mut does = format!("Opens a tile and starts it there, in {}, over ssh.", self.whole_place());
        if self.state_there(pc, preset) == State::Asks {
            does.push_str(" The app did not get in without a question: ssh asks it in the tile.");
        }
        if preset == Preset::Gemini {
            does.push(' ');
            does.push_str(GEMINI_THERE);
            does.push('.');
        }
        does
    }

    /// Draws `preset` on `pc` in the start page: its button, and what is known of its program there.
    pub(super) fn far_row(&mut self, ui: &mut Ui, pc: &Pc, preset: Preset) -> Option<Asked> {
        let state = self.state_there(pc, preset);
        let does = self.does_there(pc, preset);
        let start = ActionButton::new(preset.name(), does).disabled_because(self.off_there(pc, preset));
        let is_clicked = ui
            .horizontal_wrapped(|ui| {
                ui.add(Sign::of(preset, preset.name()));
                let is_clicked = ui.add(start).clicked();
                match state {
                    State::Missing(page) => {
                        ui.badge("not found", Tone::Warn, format!("The login shell of {} does not find its program", pc.host));
                        super::install_link(ui, preset.name(), page);
                    }
                    State::Asks => _ = ui.muted_label("ssh asks in the tile"),
                    State::Plain | State::Starting | State::There => _ = ui.muted_label(format!("on {}", pc.short())),
                }
                is_clicked
            })
            .inner;
        if preset == Preset::Gemini {
            ui.muted_label(GEMINI_THERE);
        }
        if !is_clicked {
            return None;
        }
        self.picks.far = self.far_of(pc, preset);
        Some(Asked::Start(Choice { preset, resumes: false, place: Place::There }))
    }
}

#[cfg(test)]
mod tests {
    use super::{Look, Pc, Place, StartPage, State, split};
    use sw_agent::{FarPrograms, Preset, Remote};

    fn pc(host: &str) -> Pc {
        Pc { host: host.to_owned(), folder: "~/new".to_owned() }
    }

    fn on(host: &str, preset: Preset, command: &str) -> Remote {
        Remote {
            name: format!("{} on build", preset.name()),
            host: host.to_owned(),
            preset,
            command: command.to_owned(),
            folder: "~/old".to_owned(),
        }
    }

    /// A page whose cards start on `build`, where the look stands as `there`.
    fn page(there: Option<Look>) -> StartPage {
        let mut page = StartPage { is_known: true, there, ..StartPage::default() };
        page.picks.pc = Some(pc("build"));
        page
    }

    #[test]
    fn the_pcs_are_those_used_before_then_the_hosts_of_ssh_each_once() {
        let mut page = StartPage::default();
        assert_eq!((page.place(), page.pcs()), (Place::Here, Vec::new()));
        page.known.remotes = vec![on("lab", Preset::Claude, "claude"), on("build", Preset::Codex, "codex")];
        page.known.hosts = vec!["desk".to_owned(), "lab".to_owned()];
        let pcs = page.pcs();
        let hosts: Vec<_> = pcs.iter().map(|pc| (pc.host.as_str(), pc.folder.as_str())).collect();
        assert_eq!(hosts, [("build", "~/old"), ("lab", "~/old"), ("desk", "")], "with the folder used there last");
    }

    #[test]
    fn the_picked_pc_shows_and_no_pc_is_lost() {
        let hosts = |pcs: &[Pc]| pcs.iter().map(|pc| pc.host.clone()).collect::<Vec<_>>();
        let pcs: Vec<Pc> = ["a", "b", "c", "d", "e"].map(pc).into();
        let (shown, rest) = split(pcs.clone(), None);
        assert_eq!((hosts(&shown).concat(), hosts(&rest).concat()), ("abc".to_owned(), "de".to_owned()));
        let (shown, rest) = split(pcs.clone(), Some(&pc("e")));
        assert_eq!((hosts(&shown).concat(), hosts(&rest).concat()), ("abce".to_owned(), "d".to_owned()));
        let (shown, _) = split(pcs, Some(&pc("b")));
        assert_eq!(hosts(&shown).concat(), "abc");
        let (shown, _) = split(Vec::new(), Some(&pc("gone")));
        assert_eq!(hosts(&shown), ["gone"], "one forgotten since is still where programs start");
    }

    #[test]
    fn a_program_starts_as_it_did_there_before_in_the_folder_set() {
        let mut page = page(None);
        page.known.remotes = vec![on("build", Preset::Codex, "~/bin/codex"), on("lab", Preset::Codex, "codex")];
        let build = pc("build");
        let codex = page.far_of(&build, Preset::Codex);
        assert_eq!((codex.command.as_str(), codex.folder.as_str()), ("~/bin/codex", "~/new"));
        let claude = page.far_of(&build, Preset::Claude);
        assert_eq!((claude.command.as_str(), claude.name.as_str()), ("claude", "Claude on build"));
        page.known.remotes = vec![on("ann@build.example.org", Preset::Claude, "claude")];
        assert_eq!(
            page.far_of(&pc("bob@build.example.com"), Preset::Claude).name,
            "Claude on bob@build.example.com",
            "the other one of that name stays"
        );
    }

    #[test]
    fn every_program_starts_there_before_the_look_says_anything() {
        for there in [None, Some(Look::Runs), Some(Look::Unknown("no answer".to_owned()))] {
            let page = page(there);
            for preset in [Preset::Claude, Preset::Codex, Preset::Gemini, Preset::Shell] {
                assert_eq!(page.off_there(&pc("build"), preset), None, "{preset:?}");
                assert_eq!(page.state_there(&pc("build"), preset), State::There);
            }
        }
        let asks = page(Some(Look::Asks));
        assert_eq!(asks.off_there(&pc("build"), Preset::Claude), None);
        assert_eq!(asks.state_there(&pc("build"), Preset::Shell), State::Asks);
        assert!(asks.does_there(&pc("build"), Preset::Claude).contains("ssh asks it in the tile"));
    }

    #[test]
    fn a_program_that_pc_lacks_is_off_unless_the_person_has_a_command_for_it() {
        let mut page = page(Some(Look::Has(FarPrograms::new(vec![Preset::Claude]))));
        let build = pc("build");
        assert_eq!(page.off_there(&build, Preset::Claude), None);
        assert_eq!(page.off_there(&build, Preset::Shell), None);
        assert!(matches!(page.state_there(&build, Preset::Codex), State::Missing(page) if page.starts_with("https://")));
        assert!(page.off_there(&build, Preset::Codex).expect("no program").contains("not found on that PC"));
        page.known.remotes = vec![on("build", Preset::Codex, "~/bin/codex")];
        assert_eq!(page.off_there(&build, Preset::Codex), None);
    }

    #[test]
    fn a_host_that_looks_like_an_option_is_neither_looked_at_nor_started_on() {
        let mut page = page(None);
        let option = pc("-oProxyCommand=x");
        page.picks.pc = Some(option.clone());
        assert!(page.blind().expect("no host").contains("starts with none of"));
        assert!(page.off_there(&option, Preset::Shell).expect("no host").contains("starts with none of"));
    }

    #[test]
    fn the_note_of_gemini_says_what_its_settings_there_need() {
        let page = page(None);
        assert!(page.does_there(&pc("build"), Preset::Gemini).contains("SCOPEWRIGHT_MCP"));
        assert!(!page.does_there(&pc("build"), Preset::Claude).contains("SCOPEWRIGHT_MCP"));
    }
}
