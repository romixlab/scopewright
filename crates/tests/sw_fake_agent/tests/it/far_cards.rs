//! The cards for another PC (AI-32, AI-38): the look there and the starts, with a script in place of `ssh` that runs on this PC
//! what it is told to run there.

use crate::remote::{script, shown, with_remote};
use crate::tile::{is_off, looked, press, restored};
use crate::{Bench, FAKE, until};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use std::path::PathBuf;
use sw_agent::{PROOF_WORD, Preset, TileId};
use sw_agent_ui::AgentWidget;
use ve_widget::Widget as _;

const BUILD: &str = "ann@build.example.org";

/// What the `ssh` of the tests does at a look: as told, or it does not get in without a question.
const LOOKS: &str = "PATH=\"${0%/*}/bin\"";
const ASKS: &str = "exit 255";

/// Another PC that has the programs in `bin`, where Claude was started before; `ssh` does `look` at a look, and notes each.
struct There {
    bench: Bench,
    bin: PathBuf,
}

impl There {
    fn new(look: &str) -> Self {
        let bench = Bench::new();
        with_remote(&bench, Preset::Claude, "claude".to_owned());
        let bin = bench.folder.path().join("bin");
        std::fs::create_dir(&bin).expect("a scratch folder");
        // The person's shell there: it runs what it is given, or stays when it is given nothing.
        script(
            &bench.folder.path().join("shell"),
            "for word; do last=$word; done\n[ $# = 0 ] || exec /bin/sh -c \"$last\"\n\
             echo \"a shell mcp=${SCOPEWRIGHT_MCP:+set} is up\"\nexec cat\n",
        );
        let there = Self { bench, bin };
        there.ssh(look);
        there
    }

    /// Lets `ssh` do `look` at a look from now on.
    fn ssh(&self, look: &str) {
        let start = "PATH=\"${0%/*}/bin:$PATH\"";
        let text = format!(
            "printf '%s\\n' \"$@\" >\"$0.args\"\nis_look=no\nfor word; do\n  [ \"$word\" = BatchMode=yes ] && is_look=yes\n  last=$word\ndone\n\
             if [ $is_look = yes ]; then\n  echo look >>\"$0.looks\"\n  {look}\nelse\n  {start}\nfi\n\
             SHELL=\"${{0%/*}}/shell\"\nexport PATH SHELL\nexec /bin/sh -c \"$last\"\n"
        );
        // Written beside it and moved: the old one may run.
        let new = self.bench.folder.path().join("ssh.new");
        script(&new, &text);
        std::fs::rename(&new, self.bench.folder.path().join("ssh")).expect("the same disk");
    }

    fn program(&self, name: &str, text: &str) {
        script(&self.bin.join(name), text);
    }

    /// How often the app looked there.
    fn looks(&self) -> usize {
        std::fs::read_to_string(self.bench.folder.path().join("ssh.looks")).map_or(0, |looks| looks.lines().count())
    }

    /// A new tile with this PC looked at and the other one picked, once the page has `words` about it.
    fn picked(&self, words: &str) -> Harness<'static, AgentWidget> {
        let mut h = self.bench.tile();
        looked(&mut h);
        h.run_steps(4);
        assert_eq!(self.looks(), 0, "nothing connects before a PC is picked");
        press(&mut h, BUILD, 0);
        says(&mut h, words);
        h
    }
}

/// Waits until the page has a text with `words`.
fn says(h: &mut Harness<'_, AgentWidget>, words: &str) {
    until(words, || {
        h.step();
        (h.query_all_by_label_contains(words).count() > 0).then_some(())
    });
}

#[test]
fn the_hosts_of_the_ssh_settings_are_offered_and_none_that_is_an_option() {
    let there = There::new(ASKS);
    let settings = there.bench.folder.path().join("ssh_config");
    std::fs::write(&settings, "Host lab *.example.org -oProxyCommand=x\n  HostName lab.example.org\n").expect("a scratch file");
    there.bench.commands.agents().offer_hosts_of(settings);
    let mut h = there.bench.tile();
    looked(&mut h);
    assert!(h.query_by_label("-oProxyCommand=x").is_none());
    press(&mut h, "lab", 0);
    says(&mut h, "ssh asks in the tile");
    press(&mut h, "Shell", 0);
    shown(&mut h, "a shell mcp=set is up");
    let args = std::fs::read_to_string(there.bench.folder.path().join("ssh.args")).expect("it ran");
    assert!(args.contains("\n--\nlab\n"), "the host stands alone, after the options: {args}");
}

#[test]
fn an_agent_starts_from_its_card_and_joins_and_a_missing_one_says_so() {
    let there = There::new(LOOKS);
    there.program("scopewright", &format!("[ \"$2\" = --help ] && echo {PROOF_WORD} && exit\nexec {FAKE} mcp\n"));
    there.program("codex", &format!("exec {FAKE} --server $SCOPEWRIGHT_MCP\n"));
    let mut h = there.picked("The app looked at build");
    assert!(is_off(&h, "Claude") && is_off(&h, "Gemini"));
    assert!(h.query_by_label("How to install Claude").is_some());
    assert!(!is_off(&h, "Codex") && !is_off(&h, "Shell"));

    press(&mut h, "Codex", 0);
    shown(&mut h, "ready");
    assert_eq!(there.bench.actors(), ["person", "Codex@build"], "under the name with its PC");
    assert_eq!(there.looks(), 1, "the answer is kept");
    let kept = serde_json::to_string(h.state()).expect("a tile is kept");
    assert!(!kept.contains("build"), "the project names no PC: {kept}");
    assert!(h.state().widget_text().text().starts_with("Codex@build"));
}

#[test]
fn a_program_installed_since_is_found_with_another_look() {
    let there = There::new(LOOKS);
    let mut h = there.picked("The app looked at build");
    assert!(is_off(&h, "Gemini"));
    there.program("gemini", "exit 0\n");
    press(&mut h, "Look again there", 0);
    until("the program", || {
        h.step();
        (there.looks() == 2 && h.query_by_label("How to install Gemini").is_none()).then_some(())
    });
    says(&mut h, "The app looked at build");
    assert!(!is_off(&h, "Gemini"));
}

#[test]
fn cards_stay_on_where_ssh_would_ask_and_claude_goes_on_there() {
    let there = There::new(ASKS);
    there.program("claude", "echo \"args: $* end\"\nexit 255\n");
    let mut h = there.picked("ssh asks in the tile");
    for name in ["Claude", "Codex", "Gemini", "Shell"] {
        assert!(!is_off(&h, name), "{name}");
    }
    press(&mut h, "Claude", 0);
    let first = shown(&mut h, " end");
    assert!(first.contains("mcp.json") && first.contains("--session-id"), "{first}");
    says(&mut h, "Claude@build was cut off");
    let kept = serde_json::to_string(h.state()).expect("a tile is kept");
    let of_tile: serde_json::Value = serde_json::from_str(&kept).expect("it is JSON");
    let tile: TileId = serde_json::from_value(of_tile["tile"].clone()).expect("it has a number");
    drop(h);
    there.bench.commands.agents().end(tile);

    let mut again = restored(&there.bench, &kept);
    looked(&mut again);
    says(&mut again, "Claude@build is not running");
    press(&mut again, "Resume", 0);
    let resumed = shown(&mut again, " end");
    assert!(resumed.contains("--resume"), "{resumed}");
    assert_eq!(there.looks(), 1, "a start needs no look");
}

#[test]
fn gemini_and_a_shell_there_get_the_variables() {
    for (name, words) in [("Gemini", "args= mcp=set end"), ("Shell", "a shell mcp=set is up")] {
        let there = There::new(LOOKS);
        there.program("gemini", "echo \"args=$* mcp=${SCOPEWRIGHT_MCP:+set} end\"\nexec cat\n");
        let mut h = there.picked("The app looked at build");
        press(&mut h, name, 0);
        shown(&mut h, words);
        assert_eq!(there.bench.actors(), ["person"], "{name} has no agent by itself");
        assert!(h.state().widget_text().text().starts_with(&format!("{name}@build")));
    }
}
