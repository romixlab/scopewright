//! The area `data` through the gate (DATA-1, DATA-9).

use crate::Bench;
use std::sync::Arc;
use sw_actors::default_policy;
use sw_actors_api::{Actors as _, ApprovalFilter};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{
    ActorKind, ActorMatch, AnswerOwned, DataPathOwned, DataPlaceOwned, DataRefOwned, Decision, DeviceMatchOwned, Effects, MarkerKind,
    PolicyOwned, RuleOwned, SessionTime, TargetOwned, WidgetSourceOwned,
};
use sw_api::sw_data_api::{
    Data as _, DataError, EntryQueryOwned, EntrySort, ImportAsOwned, ImportFromOwned, NewImportOwned, NewPlaceOwned, PartWanted, PathError,
    TakeOutOwned,
};
use sw_layouts_api::Layouts as _;
use sw_session_api::{FilePathOwned, History as _, Session as _};
use sw_settings::{AgentsSettings, DataAsk, DataAsks};
use sw_view_api::View as _;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, ErrorKind};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

pub(crate) fn path(path: &str) -> DataPathOwned {
    DataPathOwned(MaxLen::new(path.to_owned()).expect("a short path"))
}

fn all_of(place: DataPlaceOwned, under: Option<&str>) -> EntryQueryOwned {
    EntryQueryOwned {
        place,
        under: under.map(path),
        kind: None,
        text: None,
        sort: EntrySort::Path,
    }
}

#[tokio::test(start_paused = true)]
async fn a_new_project_and_this_pc_list_no_entries() {
    let bench = Bench::new();
    let cx = Bench::agent();
    for place in [DataPlaceOwned::Project, DataPlaceOwned::Pc] {
        let page = bench.served.data().list(&cx, all_of(place, Some("data/sweeps")), None).await.expect("readable");
        assert!(page.entries.is_empty());
        assert_eq!((page.left_out.get(), page.next), (0, None));
    }
    assert!(bench.served.data().settings(&cx, None).await.expect("readable").settings.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_place_not_attached_and_a_path_of_no_root_are_refused() {
    let bench = Bench::new();
    let cx = Bench::person();
    let nowhere = DataPlaceOwned::Attached(MaxLen::new("lab".to_owned()).expect("a short name"));
    let listed = bench.served.data().list(&cx, all_of(nowhere, None), None).await;
    assert!(matches!(listed, Err(CallError::Api(DataError::Path { why: PathError::NoPlace }))), "{listed:?}");
    let listed = bench.served.data().list(&cx, all_of(DataPlaceOwned::Project, Some("etc/passwd")), None).await;
    assert!(matches!(listed, Err(CallError::Api(DataError::Path { why: PathError::Malformed }))), "{listed:?}");
}

/// The gate refuses an agent before the command runs; the person's call reaches it, and is told it is not built.
#[tokio::test(start_paused = true)]
async fn no_agent_opens_a_file_outside_the_app() {
    let bench = Bench::new();
    let at = DataRefOwned { place: DataPlaceOwned::Project, path: path("files/tool.sh") };
    let agents = bench.served.data().open_outside(&Bench::agent(), at.clone()).await;
    let persons = bench.served.data().open_outside(&Bench::person(), at).await;
    assert_eq!(agents.expect_err("refused").kind(), Some(ErrorKind::Denied));
    assert_ne!(persons.expect_err("no store of entries is built").kind(), Some(ErrorKind::Denied));
}

/// Has agents ask before `acts`, and write anywhere while `write_anywhere`.
pub(crate) fn use_asks(bench: &Bench, acts: &[DataAsk], write_anywhere: bool) {
    let data_asks = DataAsks::from(acts.to_vec());
    bench
        .commands
        .use_agents_settings(AgentsSettings { write_anywhere, data_asks, ..AgentsSettings::default() });
}

pub(crate) fn in_project(at: &str) -> DataRefOwned {
    DataRefOwned { place: DataPlaceOwned::Project, path: path(at) }
}

fn file(path: &str) -> FilePathOwned {
    FilePathOwned(MaxLen::new(path.to_owned()).expect("a short path"))
}

/// A call of the area, by what it does.
#[derive(Debug, Clone, Copy)]
enum Does {
    /// Takes the table `data/gain` out to this path.
    TakesOut(&'static str),
    KeepsOnPc,
    Removes,
    ReadsAFile,
    /// Takes in the file at this path of this PC.
    ImportsFromDisk(&'static str),
    ImportsKept,
    Attaches(&'static str),
    /// Opens this entry in a tile.
    Opens(&'static str),
    /// Opens a widget of this entry.
    OpensAWidget(&'static str),
}

/// The person answers the next question with `answer`; the call and the files it names.
pub(crate) async fn answer_next(bench: &Bench, answer: AnswerOwned) -> (String, Vec<String>) {
    let approval = bench.pending().await.remove(0);
    assert_eq!(approval.args_hidden.get(), 0, "what can be let is shown whole");
    let answered = bench.served.actors().answer(&Bench::person(), approval.id, answer).await;
    answered.expect("the person answers");
    let files = approval.instructions.iter().map(|file| file.0.to_string()).collect();
    (approval.path.to_string(), files)
}

/// The entry `entry` taken out to `to`.
fn taking(entry: &str, to: &str) -> TakeOutOwned {
    TakeOutOwned {
        entries: MaxLen::new(vec![in_project(entry)]).expect("one entry"),
        to: file(to),
        format: None,
        replace: false,
    }
}

/// What the gate made of a call.
#[derive(Debug, PartialEq, Eq)]
enum Went {
    /// It reached the command, which this version may not have built.
    ToTheCommand,
    /// It was denied, for this reason.
    Denied(String),
}

/// `answer` as [Went].
fn went<T, E: core::fmt::Display>(answer: Result<T, CallError<E>>) -> Went {
    match answer {
        Err(error) if error.kind() == Some(ErrorKind::Denied) => Went::Denied(error.to_string()),
        _ => Went::ToTheCommand,
    }
}

impl Does {
    /// Makes the call as the caller of `cx`.
    async fn by(self, served: &sw_commands::Served, cx: &CallContext) -> Went {
        let data = served.data();
        let gain = || MaxLen::new(vec![path("data/bench/gain")]).expect("one path");
        let import = |from| NewImportOwned {
            from,
            becomes: ImportAsOwned::File,
            path: path("files/run.csv"),
            conditions: MaxLen::default(),
            note: MaxLen::default(),
            replace: false,
        };
        match self {
            Self::TakesOut(to) => went(data.take_out(cx, taking("data/gain", to)).await),
            Self::Opens(entry) => went(data.open(cx, in_project(entry), None, None, None).await),
            Self::OpensAWidget(entry) => {
                let kind = MaxLen::new("text".to_owned()).expect("a short kind");
                let source = Some(WidgetSourceOwned::Data(in_project(entry)));
                went(served.layouts().open_widget(cx, kind, source, None, None, None).await)
            }
            Self::KeepsOnPc => went(data.keep_on_pc(cx, gain(), false).await),
            Self::Removes => went(data.remove(cx, gain()).await),
            Self::ReadsAFile => went(data.read_file(cx, in_project("files/notes.md"), PartWanted::BytesFrom(ww_si::Bytes::new(0))).await),
            Self::ImportsFromDisk(from) => went(data.import(cx, import(ImportFromOwned::Disk(file(from)))).await),
            Self::ImportsKept => went(data.import(cx, import(ImportFromOwned::Kept(path("files/raw.csv")))).await),
            Self::Attaches(at) => {
                let name = MaxLen::new("lab".to_owned()).expect("a short name");
                went(data.attach(cx, NewPlaceOwned { name, path: file(at) }).await)
            }
        }
    }

    /// Whether the agent's call waits for the person, who then lets it run; the call and the files the question names.
    async fn asks(self, bench: &Bench) -> (String, Vec<String>) {
        self.asks_for(bench, Bench::agent()).await
    }

    /// [Self::asks] for the caller of `cx`.
    async fn asks_for(self, bench: &Bench, cx: CallContext) -> (String, Vec<String>) {
        let served = Arc::clone(&bench.served);
        let call = tokio::spawn(async move { self.by(&served, &cx).await });
        let asked = answer_next(bench, AnswerOwned::Once).await;
        assert_eq!(call.await.expect("the task ends"), Went::ToTheCommand, "{self:?} runs once let");
        asked
    }

    /// The agent's call goes to the command, and nobody was asked.
    async fn runs(self, bench: &Bench) {
        self.runs_for(bench, &Bench::agent()).await;
    }

    /// [Self::runs] for the caller of `cx`.
    async fn runs_for(self, bench: &Bench, cx: &CallContext) {
        assert_eq!(self.by(&bench.served, cx).await, Went::ToTheCommand, "{self:?}");
        let all = ApprovalFilter { actor: None, pending: false };
        let asked = bench.served.actors().approvals(&Bench::person(), all).await.expect("readable");
        assert!(asked.is_empty(), "{self:?} asks nobody: {asked:?}");
    }

    /// Why the call of `cx` is denied, with nobody asked.
    async fn denied(self, bench: &Bench, cx: &CallContext) -> String {
        let Went::Denied(why) = self.by(&bench.served, cx).await else {
            panic!("{self:?} is denied");
        };
        let all = ApprovalFilter { actor: None, pending: false };
        let asked = bench.served.actors().approvals(&Bench::person(), all).await.expect("readable");
        assert!(asked.is_empty(), "{self:?} asks nobody: {asked:?}");
        why
    }
}

#[tokio::test(start_paused = true)]
async fn an_agent_is_asked_nothing_about_data_by_default() {
    let bench = Bench::on_files();
    let calls = [Does::TakesOut("gain.csv"), Does::KeepsOnPc, Does::Removes, Does::ReadsAFile];
    for call in calls.into_iter().chain([Does::ImportsFromDisk("/lab/run.csv"), Does::ImportsKept]) {
        call.runs(&bench).await;
    }
}

#[tokio::test(start_paused = true)]
async fn each_act_the_person_listed_asks_them_first() {
    for (act, asking, going) in [
        (
            DataAsk::Remove,
            vec![(Does::Removes, "data.remove")],
            vec![Does::TakesOut("gain.csv"), Does::ReadsAFile],
        ),
        (
            DataAsk::TakeOut,
            vec![(Does::TakesOut("gain.csv"), "data.take_out"), (Does::KeepsOnPc, "data.keep_on_pc")],
            vec![Does::Removes, Does::ReadsAFile],
        ),
        (
            DataAsk::ReadFile,
            vec![
                (Does::ReadsAFile, "data.read_file"),
                (Does::ImportsKept, "data.import"),
                (Does::Opens("files/notes.md"), "data.open"),
                (Does::OpensAWidget("files/notes.md"), "layouts.open_widget"),
            ],
            vec![Does::Removes, Does::TakesOut("gain.csv"), Does::Opens("data/gain")],
        ),
    ] {
        let bench = Bench::on_files();
        crate::data_tables::fill(&bench, &Bench::person(), false, &[1.0]).await.expect("the person's table");
        use_asks(&bench, &[act], false);
        for call in going {
            call.runs(&bench).await;
        }
        for (call, path) in asking {
            assert_eq!(call.asks(&bench).await.0, path, "{act:?}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_person_is_asked_nothing_about_their_own_data() {
    let bench = Bench::on_files();
    use_asks(&bench, &[DataAsk::Remove, DataAsk::TakeOut, DataAsk::ReadFile], false);
    for call in [
        Does::TakesOut("/lab/gain.csv"),
        Does::Removes,
        Does::ReadsAFile,
        Does::Attaches("/lab"),
    ] {
        assert_eq!(call.by(&bench.served, &Bench::person()).await, Went::ToTheCommand, "{call:?}");
    }
}

/// The person puts a rule of their own in front of the policy: `decision` before an agent persists.
async fn write_rule(bench: &Bench, decision: Decision) {
    let own = RuleOwned {
        actor: ActorMatch::Kind(ActorKind::Agent),
        device: DeviceMatchOwned::Any,
        effects: Effects::PERSIST,
        decision,
    };
    let rules = core::iter::once(own).chain(default_policy().rules.into_inner()).collect();
    let policy = PolicyOwned { rules: MaxLen::new(rules).expect("few rules") };
    bench.served.actors().set_policy(&Bench::person(), policy).await.expect("the person sets it");
}

#[tokio::test(start_paused = true)]
async fn a_rule_the_person_wrote_holds_over_the_setting() {
    let bench = Bench::on_files();
    write_rule(&bench, Decision::Ask).await;
    for call in [Does::TakesOut("gain.csv"), Does::KeepsOnPc] {
        call.asks(&bench).await;
    }
    let bench = Bench::on_files();
    write_rule(&bench, Decision::Refuse).await;
    for call in [Does::TakesOut("gain.csv"), Does::KeepsOnPc] {
        assert!(call.denied(&bench, &Bench::agent()).await.contains("the policy refuses"), "{call:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_other_calls_that_persist_ask_as_before() {
    let bench = Bench::on_files();
    assert_eq!(Does::Attaches("/lab").asks(&bench).await.0, "data.attach");
}

#[tokio::test(start_paused = true)]
async fn an_agent_takes_data_out_only_to_a_folder_it_may_write() {
    let bench = Bench::on_files();
    for to in ["/lab/gain.csv", "../gain.csv"] {
        Does::TakesOut(to).denied(&bench, &Bench::agent()).await;
    }
    use_asks(&bench, &[], true);
    Does::TakesOut("/lab/gain.csv").runs(&bench).await;
}

#[tokio::test(start_paused = true)]
async fn a_file_that_agents_follow_is_taken_out_only_after_a_yes() {
    let bench = Bench::on_files();
    for to in ["CLAUDE.md", "notes/agents.md"] {
        let (path, files) = Does::TakesOut(to).asks(&bench).await;
        assert_eq!((path.as_str(), files), ("data.take_out", vec![to.to_owned()]));
    }
}

#[tokio::test(start_paused = true)]
async fn an_agent_on_another_pc_is_ruled_as_one_on_this_pc() {
    let bench = Bench::on_files();
    let far = crate::ended::far(&bench);
    for to in ["/lab/gain.csv", "../gain.csv"] {
        Does::TakesOut(to).denied(&bench, &far).await;
    }
    use_asks(&bench, &[], true);
    let calls = [Does::TakesOut("/lab/gain.csv"), Does::KeepsOnPc, Does::ImportsKept];
    for call in calls.into_iter().chain([Does::Removes, Does::ReadsAFile]) {
        call.runs_for(&bench, &far).await;
    }
    let from_disk = Does::ImportsFromDisk("/lab/run.csv").asks_for(&bench, far).await;
    assert_eq!(from_disk.0, "data.import", "it reads a file outside the app's folders");
    assert_eq!(Does::Attaches("/lab").asks_for(&bench, far).await.0, "data.attach");
    use_asks(&bench, &[DataAsk::TakeOut], true);
    assert_eq!(Does::KeepsOnPc.asks_for(&bench, far).await.0, "data.keep_on_pc");
    let (_, files) = Does::TakesOut("CLAUDE.md").asks_for(&bench, far).await;
    assert_eq!(files, ["CLAUDE.md"], "a file agents follow");
}

#[tokio::test(start_paused = true)]
async fn an_agent_takes_nothing_out_to_a_hidden_file() {
    let bench = Bench::on_files();
    for reach in [false, true] {
        use_asks(&bench, &[], reach);
        for to in [".claude/settings.json", ".git/hooks/pre-commit", "a/.b/gain.csv", ".mcp.json"] {
            let why = Does::TakesOut(to).denied(&bench, &Bench::agent()).await;
            assert!(why.contains("begins with a dot"), "{to}: {why}");
        }
        let under_its_name = bench.served.data().take_out(&Bench::agent(), taking("files/.mcp.json", "out")).await;
        assert!(matches!(went(under_its_name), Went::Denied(why) if why.contains("begins with a dot")));
    }
}

#[tokio::test(start_paused = true)]
async fn an_agent_takes_nothing_out_over_a_project_or_among_the_persons() {
    let bench = Bench::on_files();
    use_asks(&bench, &[], true);
    let folders = sw_paths::Folders::under(bench.root.path().to_owned());
    std::fs::create_dir_all(folders.projects()).expect("the projects folder");
    std::fs::write(folders.projects().join("run.wwt"), "a project").expect("a file");
    let why = Does::TakesOut("run.wwt").denied(&bench, &Bench::agent()).await;
    assert!(why.contains("a project's file is not written over"), "{why}");
    let untitled = folders.untitled().join("gain.csv");
    let to = untitled.to_str().expect("text");
    let refused = bench.served.data().take_out(&Bench::agent(), taking("data/gain", to)).await;
    assert!(matches!(went(refused), Went::Denied(why) if why.contains("only a person writes there")));
}

#[tokio::test(start_paused = true)]
async fn an_agent_asks_before_it_takes_back_an_entry_under_the_rule_for_removing() {
    let bench = Bench::on_files();
    let mark = async || {
        let name = MaxLen::new("boot".to_owned()).expect("short");
        let target = TargetOwned::Time(SessionTime::new(Nanos::new(20)));
        let marked = bench.served.view().mark(&Bench::person(), target, name, MarkerKind::Flag).await;
        marked.expect("the person's marker")
    };
    let free = mark().await;
    let revert = bench.served.session().history().revert(&Bench::agent(), free).await;
    assert_eq!(went(revert), Went::ToTheCommand, "nothing asks by default");

    use_asks(&bench, &[DataAsk::Remove], false);
    let (served, entry) = (Arc::clone(&bench.served), mark().await);
    let call = tokio::spawn(async move { went(served.session().history().revert(&Bench::agent(), entry).await) });
    let approval = bench.pending().await.remove(0);
    assert_eq!(approval.path.as_str(), "session.history.revert");
    let answered = bench.served.actors().answer(&Bench::person(), approval.id, AnswerOwned::Once).await;
    answered.expect("the person answers");
    assert_eq!(call.await.expect("the task ends"), Went::ToTheCommand);
}
