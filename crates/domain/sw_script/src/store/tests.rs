//! The scripts of a project in memory: what a store plans, and what it makes of what the project holds.

use super::*;

const ROMAN: ActorId = ActorId(1);
const AGENT: ActorId = ActorId(2);

/// A project in memory: what it holds, and the store that follows it.
#[derive(Default)]
struct Bench {
    store: Store,
    held: Vec<Stored>,
    given: u32,
    version: u64,
    project: u64,
    /// As whom on another PC the next write is made.
    writes: FarText,
}

fn name(name: &str) -> Name {
    MaxLen::new(name.to_owned()).expect("short")
}

fn text(text: &str) -> MaxLen<String, SCRIPT_TEXT_MAX> {
    MaxLen::new(text.to_owned()).expect("short")
}

fn whole(whole: &str) -> TextChangeOwned {
    TextChangeOwned::Whole(text(whole))
}

fn paths(paths: &[&str]) -> BTreeSet<String> {
    paths.iter().map(|path| (*path).to_owned()).collect()
}

impl Bench {
    /// Writes `put` as `by`, as the project does.
    fn write(&mut self, put: Put, by: ActorId) -> ScriptId {
        let id = ScriptId(put.value.id);
        self.given = self.given.max(id.0);
        self.held.retain(|stored| Some(&stored.name) != put.had.as_ref());
        let agent = (by != ROMAN).then_some(by);
        self.held.push(Stored {
            name: put.name,
            value: put.value,
            is_old: false,
            changed_by: Some(by),
            agent,
            far: self.writes.clone(),
        });
        self.follow();
        id
    }

    fn follow(&mut self) {
        self.version += 1;
        let stamp = Stamp { project: self.project, version: self.version };
        self.store.follow(stamp, self.given, self.held.clone());
    }

    /// Keeps the script `number` in the way of an older version.
    fn keep_as_before(&mut self, number: u32, called: &str, used_as: ScriptPurpose, holds: &str) -> ScriptId {
        self.given = self.given.max(number);
        self.held.push(Stored {
            name: name(called),
            value: StoredScriptOwned { id: number, used_as, revision: 3, text: text(holds) },
            is_old: true,
            changed_by: Some(ROMAN),
            agent: None,
            far: FarText::Absent,
        });
        self.follow();
        ScriptId(number)
    }

    fn create(&mut self, called: &str, holds: &str, used_as: ScriptPurpose) -> ScriptId {
        let put = self.store.created(name(called), used_as, text(holds)).expect("it may be made");
        self.write(put, ROMAN)
    }

    fn edit(&mut self, script: ScriptId, to: &str, by: ActorId) {
        let base = self.revision(script);
        let put = self.store.edited(script, base, &whole(to)).expect("it may be changed");
        self.write(put, by);
    }

    fn revision(&self, script: ScriptId) -> ScriptRevision {
        self.store.get(script, &Known::default()).expect("it is there").info.revision
    }
}

#[test]
fn an_edit_from_an_older_revision_is_refused() {
    let mut bench = Bench::default();
    let id = bench.create("a", "1", ScriptPurpose::Program);
    bench.edit(id, "2", ROMAN);
    let refused = bench.store.edited(id, ScriptRevision(1), &whole("3"));
    assert_eq!(refused, Err(ScriptsError::Changed { now: ScriptRevision(2) }), "the first edit made revision 2");
    let read = bench.store.get(id, &Known::default()).expect("it is there");
    assert_eq!(read.text.as_str(), "2", "nothing was written");
}

#[test]
fn a_revision_never_comes_back_with_another_text() {
    let mut bench = Bench::default();
    let id = bench.create("a", "1", ScriptPurpose::Program);
    let before = bench.held.clone();
    bench.edit(id, "2", ROMAN);
    bench.held = before.clone();
    bench.follow();
    assert_eq!(bench.revision(id), ScriptRevision(3), "an undo is one more change");
    bench.held.clear();
    bench.follow();
    assert!(bench.store.is_empty(), "removed");
    bench.held = before;
    bench.follow();
    assert_eq!(bench.revision(id), ScriptRevision(4), "so is a script that comes back");
}

#[test]
fn two_scripts_never_share_a_name() {
    let mut bench = Bench::default();
    let id = bench.create("a", "", ScriptPurpose::Program);
    let second = bench.store.created(name("a"), ScriptPurpose::Program, text(""));
    assert_eq!(second, Err(ScriptsError::NameTaken), "the name is in use");
    assert!(bench.store.renamed(id, name("a")).is_ok(), "its own name is free to it");
}

#[test]
fn a_number_is_never_given_twice() {
    let mut bench = Bench::default();
    let first = bench.create("a", "", ScriptPurpose::Program);
    bench.held.clear();
    bench.follow();
    let second = bench.create("a", "", ScriptPurpose::Program);
    assert!(second > first, "{second:?} is not the number of the removed {first:?}");
}

#[test]
fn a_project_that_gave_its_greatest_number_takes_new_scripts() {
    let mut bench = Bench::default();
    let first = bench.create("a", "", ScriptPurpose::Program);
    bench.given = u32::MAX;
    bench.follow();
    let second = bench.create("b", "", ScriptPurpose::Program);
    bench.held.retain(|stored| stored.value.id != second.0);
    bench.follow();
    let third = bench.create("b", "", ScriptPurpose::Program);
    assert!(first != second && second != third && first != third, "{first:?}, {second:?}, {third:?}");
}

#[test]
fn an_older_state_never_replaces_a_newer_one() {
    let mut bench = Bench::default();
    let id = bench.create("a", "1", ScriptPurpose::Program);
    bench.store.follow(Stamp { project: 0, version: 0 }, 0, Vec::new());
    assert!(bench.store.get(id, &Known::default()).is_ok(), "the script stays");
}

#[test]
fn a_list_that_grew_is_not_seen() {
    let mut bench = Bench::default();
    let id = bench.create("a", "", ScriptPurpose::Program);
    assert_eq!(bench.store.saw(id, &paths(&["x"])), Ok(false), "nothing was seen yet");
    bench.store.sees(id, paths(&["x", "y"]));
    assert_eq!(bench.store.saw(id, &paths(&["x"])), Ok(true), "a shorter list needs no new look");
    assert_eq!(bench.store.saw(id, &paths(&["x", "z"])), Ok(false), "a longer one does");
}

#[test]
fn what_was_seen_is_not_kept_for_another_projects_script() {
    let mut bench = Bench::default();
    let id = bench.create("a", "1", ScriptPurpose::Program);
    bench.store.sees(id, paths(&["x"]));
    bench.project += 1;
    bench.held[0].value.text = text("2");
    bench.follow();
    assert_eq!(bench.store.saw(id, &paths(&["x"])), Ok(false), "another text under the same number");
}

#[test]
fn a_line_an_agent_changed_is_marked_until_the_person_runs_it() {
    let mut bench = Bench::default();
    let id = bench.create("a", "one\ntwo\nthree", ScriptPurpose::Program);
    bench.edit(id, "one\n2\nthree", AGENT);
    assert_eq!(bench.store.lines(id), Ok(&[None, Some(AGENT), None][..]), "the agent's line");
    bench.edit(id, "1\n2\n3", ROMAN);
    assert_eq!(bench.store.lines(id), Ok(&[None, Some(AGENT), None][..]), "the person's own edit hides it not");
    bench.store.runs(id);
    assert_eq!(bench.store.lines(id), Ok(&[None; 3][..]), "the person ran it");
}

#[test]
fn only_an_unknown_analysis_or_decoder_waits() {
    let mut bench = Bench::default();
    let analysis = bench.create("a", "fn analyse(i, s) {}", ScriptPurpose::Analysis);
    let program = bench.create("b", "print(1)", ScriptPurpose::Program);
    let mut known = Known::default();
    let waits = |id, known: &Known| bench.store.get(id, known).expect("it is there").info.waits;
    assert!(waits(analysis, &known), "nobody ran it here");
    assert!(!waits(program, &known), "a program runs only by hand");
    known.add("fn analyse(i, s) {}");
    assert!(!waits(analysis, &known), "its text is known now");
    assert!(bench.store.has_foreign(&known), "the program's text is not");
    known.add("print(1)");
    assert!(!bench.store.has_foreign(&known), "now all are");
}

#[test]
fn a_changed_analysis_is_told_once() {
    let mut bench = Bench::default();
    let id = bench.create("a", "1", ScriptPurpose::Analysis);
    bench.store.take_changed();
    let put = bench.store.renamed(id, name("b")).expect("free");
    bench.write(put, ROMAN);
    assert!(bench.store.take_changed().is_empty(), "a new name changes no result");
    bench.edit(id, "2", ROMAN);
    assert_eq!(bench.store.take_changed(), BTreeSet::from([id]), "a new text does");
    assert!(bench.store.take_changed().is_empty(), "it was told");
    bench.held.clear();
    bench.follow();
    assert_eq!(bench.store.take_changed(), BTreeSet::from([id]), "so does its removal");
}

#[test]
fn a_new_version_of_the_project_with_the_same_scripts_is_no_change() {
    let mut bench = Bench::default();
    bench.follow();
    let id = bench.create("a", "1", ScriptPurpose::Program);
    assert!(bench.store.take_is_changed(), "a script came");
    bench.follow();
    assert!(!bench.store.take_is_changed(), "something else in the project changed");
    bench.edit(id, "2", ROMAN);
    assert!(bench.store.take_is_changed(), "its text changed");
    let put = bench.store.renamed(id, name("b")).expect("free");
    bench.write(put, ROMAN);
    assert!(bench.store.take_is_changed(), "its name changed");
    bench.held.clear();
    bench.follow();
    assert!(bench.store.take_is_changed(), "it went");
}

#[test]
fn a_script_of_an_older_version_is_read_and_nothing_else() {
    let mut bench = Bench::default();
    let old = bench.keep_as_before(4, "sweep", ScriptPurpose::Program, "print(1)");
    let read = bench.store.get(old, &Known::default()).expect("it is read");
    assert!(read.info.is_old && read.text.as_str() == "print(1)", "{read:?}");
    let refused = [
        bench.store.edited(old, read.info.revision, &whole("2")).map(drop),
        bench.store.renamed(old, name("b")).map(drop),
        bench.store.to_remove(old).map(drop),
    ];
    for refused in refused {
        assert_eq!(refused, Err(ScriptsError::Old));
    }
    let new = bench.create("sweep", "", ScriptPurpose::Program);
    assert_eq!(new, ScriptId(5), "its name is free to a new one, its number is not");
}

#[test]
fn a_script_brought_in_starts_unseen_and_is_told() {
    let mut bench = Bench::default();
    let id = bench.keep_as_before(1, "level", ScriptPurpose::Analysis, "1");
    bench.follow();
    bench.store.take_changed();
    bench.store.sees(id, paths(&["x"]));
    let [(called, value)] = <[_; 1]>::try_from(bench.store.old()).expect("one");
    assert_eq!((ScriptId(value.id), value.revision), (id, 3), "its number and its revision are kept");
    bench.held.clear();
    bench.write(Put { had: None, name: called, value }, ROMAN);
    assert!(bench.store.old().is_empty());
    assert_eq!(bench.store.saw(id, &paths(&["x"])), Ok(false), "what was seen of the old one says nothing");
    assert_eq!(bench.store.take_changed(), BTreeSet::from([id]), "its results may start now");
}

#[test]
fn who_wrote_on_another_pc_stays_with_a_script() {
    let far = FarText::Of { program: "Claude".to_owned(), pc: "ann@build".to_owned() };
    let mut bench = Bench::default();
    let mut known = FarTexts::default();
    let script = bench.create("sweep", "one\n", ScriptPurpose::Program);
    assert!(bench.store.note_far(&known).is_empty());
    let edits = |bench: &mut Bench, to: &str, by: ActorId, far: FarText| {
        bench.writes = far;
        bench.edit(script, to, by);
        bench.writes = FarText::Absent;
    };
    edits(&mut bench, "one\ntwo\n", AGENT, far.clone());
    let new = bench.store.note_far(&known);
    assert_eq!(new, [(TextHash::of("one\ntwo\n"), far.clone())]);
    new.into_iter().for_each(|(hash, far)| known.add(hash, far));
    bench.store.runs(script);
    edits(&mut bench, "three\n", ROMAN, FarText::Absent);
    assert_eq!(bench.store.note_far(&known).len(), 1, "a text made from it is noted too");
    assert_eq!(bench.store.far(script), Ok(far.clone()), "a run and an edit of the person take nothing off");
    let put = bench.store.renamed(script, name("runs/sweep")).expect("free");
    bench.write(put, ROMAN);
    assert_eq!(bench.store.far(script), Ok(far.clone()), "nor does a move to another path");
    edits(&mut bench, "\n", ROMAN, FarText::Absent);
    bench.store.note_far(&known);
    assert_eq!(bench.store.far(script), Ok(FarText::Absent), "an empty text is nobody's");

    let copy = bench.create("copy", "one\ntwo\n", ScriptPurpose::Program);
    bench.store.note_far(&known);
    assert_eq!(bench.store.far(copy), Ok(far), "the text is known wherever it is");
}

/// A full list marks each script it does not name. Once it is cleared none is marked, until such an agent writes again.
#[test]
fn a_cleared_list_takes_the_mark_off_every_script() {
    let far = FarText::Of { program: "Claude".to_owned(), pc: "ann@build".to_owned() };
    let mut bench = Bench::default();
    let script = bench.create("sweep", "one\n", ScriptPurpose::Program);
    bench.store.note_far(&FarTexts::parse("full\n"));
    assert_eq!(bench.store.far(script), Ok(FarText::Unknown));
    bench.store.forget_far();
    assert!(bench.store.note_far(&FarTexts::default()).is_empty(), "nothing goes back to the list");
    assert_eq!(bench.store.far(script), Ok(FarText::Absent));
    bench.edit(script, "two\n", ROMAN);
    assert_eq!(bench.store.far(script), Ok(FarText::Absent), "the person's edit is their own");
    bench.writes = far.clone();
    bench.edit(script, "three\n", AGENT);
    assert_eq!(bench.store.far(script), Ok(far));
}

/// A script of an older version is known by its text, and stays so where the person brings it in.
#[test]
fn who_wrote_on_another_pc_stays_with_a_script_brought_in() {
    let far = FarText::Of { program: "Claude".to_owned(), pc: "ann@build".to_owned() };
    let mut bench = Bench::default();
    let mut known = FarTexts::default();
    known.add(TextHash::of("theirs"), far.clone());
    let script = bench.keep_as_before(4, "sweep", ScriptPurpose::Program, "theirs");
    bench.store.note_far(&known);
    assert_eq!(bench.store.far(script), Ok(far.clone()));
    bench.held.iter_mut().for_each(|stored| stored.is_old = false);
    bench.follow();
    assert_eq!(bench.store.far(script), Ok(far), "before the texts are looked at again too");

    // another project, with another script of this number
    bench.project += 1;
    bench.held.iter_mut().for_each(|stored| (stored.is_old, stored.value.text) = (true, text("mine")));
    bench.follow();
    assert!(bench.store.note_far(&known).is_empty());
    assert_eq!(bench.store.far(script), Ok(FarText::Absent));
}

#[test]
fn a_name_holds_the_script_there_alone() {
    let mut bench = Bench::default();
    assert!(bench.store.holds("a", None));
    let put = bench.store.created(name("a"), ScriptPurpose::Program, text("1")).expect("a free name");
    let first = put.value.clone();
    let id = bench.write(put, ROMAN);
    assert!(bench.store.holds("a", Some(&first)) && !bench.store.holds("a", None));
    let revision = bench.store.revision_of(id).expect("there");
    let put = bench.store.edited(id, revision, &whole("2")).expect("edited");
    bench.write(put, ROMAN);
    assert!(!bench.store.holds("a", Some(&first)), "another text");
}
