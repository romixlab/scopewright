//! A project open in the app, exported by the running window: the window writes the file, as its export window does, and
//! this command brings it to where it is asked for.

use super::Ended;
use super::output::{Output, beside, writable};
use super::wanted::{Kind, Offer, Wanted};
use crate::agent::{Agent, strange};
use crate::told::Told;
use core::time::Duration;
use exact_units::Nanos;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use sw_project_reader::nanos_of_text;
use sw_serve::Window;
use sw_settings::project_keys::ProjectValue;
use vc_ui::{Exit, ExitError};

/// Tracks asked for at once, so that an answer stays within the window's limit.
const PAGE: usize = 50;
/// Most pages of tracks, or of settings, read.
const PAGES_MAX: usize = 1_000;
/// Between two looks at the job.
const LOOK_EVERY: Duration = Duration::from_millis(100);
/// How often a cancelled job is looked at before its file is left to the window.
const CANCEL_LOOKS_MAX: usize = 100;
/// The extension of a project's file, which its name in the app leaves out.
const PROJECT: &str = ".wwt";

/// A track of the open project with the runs that hold it.
struct Lane {
    name: String,
    /// One of its places, as the window's commands take it.
    place: Value,
    runs: Vec<Value>,
}

/// Exports what is `wanted` of the open project `name` to `output`, until Ctrl-C.
pub(super) async fn export(
    (name, window): (&str, Option<Window>),
    wanted: &Wanted,
    (output, out): (&Output, &mut dyn Write),
    told: &Told<'_>,
) -> Result<Ended, ExitError> {
    let asking = async {
        let mut agent = find((name, window), told).await?;
        let export = Export::ask(&mut agent, wanted, output, told).await?;
        Ok::<_, ExitError>((agent, export))
    };
    // before the job runs, the end of the connection ends every call, also one that waits for the person
    let (mut agent, export) = tokio::select! {
        asked = asking => asked?,
        _ = tokio::signal::ctrl_c() => return Ok(Ended::Stopped),
    };
    let is_stopped = tokio::select! {
        ended = export.follow(&mut agent, told) => {
            ended?;
            false
        }
        _ = tokio::signal::ctrl_c() => true,
    };
    if is_stopped {
        export.cancel(&mut agent, told).await?;
        return Ok(Ended::Stopped);
    }
    export.hand_over(output, out, told)?;
    Ok(Ended::Done)
}

/// The names of the open projects, each with where it lies.
pub(super) async fn projects(window: Option<Window>, told: &Told<'_>) -> Result<Vec<(String, String)>, ExitError> {
    let open = opened(window, told).await?.into_iter().map(|(_, project)| {
        let path = project["path"].as_str().unwrap_or("not saved yet").to_owned();
        (named(&project).to_owned(), path)
    });
    Ok(open.collect())
}

/// The numbers of the open projects, each with its name.
pub(super) async fn numbers(window: Option<Window>, told: &Told<'_>) -> Result<Vec<(String, String)>, ExitError> {
    let open = opened(window, told).await?;
    Ok(open.iter().map(|(_, project)| (project["id"].to_string(), named(project).to_owned())).collect())
}

/// The names of the tracks of the open project `name`.
pub(super) async fn names(to: (&str, Option<Window>), told: &Told<'_>) -> Result<Vec<String>, ExitError> {
    let mut agent = find(to, told).await?;
    Ok(lanes(&mut agent, told).await?.into_iter().map(|lane| lane.name).collect())
}

/// What the open project `name` sets (DATA-11).
pub(super) async fn settings(to: (&str, Option<Window>), told: &Told<'_>) -> Result<Vec<ProjectValue>, ExitError> {
    const PATH: &str = "data.settings";
    let mut agent = find(to, told).await?;
    let (mut all, mut after) = (Vec::new(), Value::Null);
    for _page in 0..PAGES_MAX {
        let page = agent.query(PATH, json!({ "after": after }), told).await?;
        for one in page["settings"].as_array().ok_or_else(|| strange(PATH))? {
            let text = |field: &str| one[field].as_str().map(str::to_owned).ok_or_else(|| strange(PATH));
            all.push(ProjectValue { key: text("key")?, value: text("value")? });
        }
        after = page["next"].clone();
        if after.is_null() {
            return Ok(all);
        }
    }
    Err(Exit::FAILURE.error(format!("the project has more than {PAGES_MAX} pages of settings")))
}

/// Every open project with its window: those of `window`, else of all that run.
async fn opened(window: Option<Window>, told: &Told<'_>) -> Result<Vec<(Window, Value)>, ExitError> {
    let dir = sw_serve::socket_dir()
        .map_err(|error| Exit::FAILURE.error("the folder of the windows' sockets cannot be used").with_source(error))?;
    let windows = window.map_or_else(|| sw_serve::running(&dir), |window| vec![window]);
    let (mut all, mut failed) = (Vec::new(), None);
    for one in windows {
        let listed = async { Agent::connect(told.command(), one, told).await?.query("session.list", json!({}), told).await };
        match listed.await {
            Ok(projects) => {
                let projects = projects.as_array().ok_or_else(|| strange("session.list"))?;
                all.extend(projects.iter().map(|project| (one, project.clone())));
            }
            // the socket of a window that crashed stays: the others may answer
            Err(error) => failed = Some(error),
        }
    }
    match failed {
        Some(error) if all.is_empty() => Err(error),
        None if all.is_empty() => Err(Exit::FAILURE.error("no running Scopewright takes agents: start the app first")),
        _ => Ok(all),
    }
}

/// A connection to the window that has the project `name` open, its calls for that project.
async fn find((name, window): (&str, Option<Window>), told: &Told<'_>) -> Result<Agent, ExitError> {
    let all = opened(window, told).await?;
    let sought = name.strip_suffix(PROJECT).unwrap_or(name);
    let is_it = |project: &Value| named(project).strip_suffix(PROJECT).unwrap_or(named(project)) == sought;
    let mut found = all.iter().filter(|(_, project)| is_it(project));
    let Some((window, project)) = found.next() else {
        let open: Vec<&str> = all.iter().map(|(_, project)| named(project)).collect();
        return Err(Exit::BAD_ARGS.error(format!("no open project is called {name}: open are {}", open.join(", "))));
    };
    if let Some((other, _)) = found.next() {
        let why = format!("several open projects are called {name}, in the windows {window} and {other}: ");
        return Err(Exit::BAD_ARGS.error(why + "give --window N, or save one under another name"));
    }
    let mut agent = Agent::connect(told.command(), *window, told).await?;
    agent.go_on_in(project["id"].clone());
    Ok(agent)
}

fn named(project: &Value) -> &str {
    project["name"].as_str().unwrap_or_default()
}

/// The tracks of the project of `agent`.
async fn lanes(agent: &mut Agent, told: &Told<'_>) -> Result<Vec<Lane>, ExitError> {
    const PATH: &str = "capture.tracks";
    let mut lanes: Vec<Lane> = Vec::new();
    let mut places: BTreeMap<String, usize> = BTreeMap::new();
    let mut after = Value::Null;
    for _page in 0..PAGES_MAX {
        let filter = json!({ "tape": null, "source": null, "name": null });
        let page = agent.query(PATH, json!({ "filter": filter, "after": after, "limit": PAGE }), told).await?;
        for info in page["tracks"].as_array().ok_or_else(|| strange(PATH))? {
            let place = &info["track"];
            let at = *places.entry(place["track"].to_string()).or_insert(lanes.len());
            if let Some(lane) = lanes.get_mut(at) {
                lane.runs.push(place["run"].clone());
                continue;
            }
            let name = info["name"].as_str().ok_or_else(|| strange(PATH))?;
            lanes.push(Lane {
                name: name.to_owned(),
                place: place.clone(),
                runs: vec![place["run"].clone()],
            });
        }
        after = page["next"].clone();
        if after.is_null() {
            return Ok(lanes);
        }
    }
    Err(Exit::FAILURE.error(format!("the project has more than {} tracks", PAGES_MAX * PAGE)))
}

/// Where the data of `lane` starts and just past where it ends, on the clock of the session.
async fn reach(agent: &mut Agent, lane: &Lane, told: &Told<'_>) -> Result<(i64, i64), ExitError> {
    let time = |value: &Value| value.as_str().and_then(|text| nanos_of_text(text).ok()).map(|time| time.get());
    let whole = agent.query("capture.summary", json!({ "track": lane.place, "range": null }), told).await?;
    let mut end = time(&whole["last"]);
    let mut start = time(&whole["first"]);
    let tapes = agent.query("session.tapes.list", json!({}), told).await?;
    let runs = tapes.as_array().into_iter().flatten().filter_map(|tape| tape["runs"].as_array()).flatten();
    for run in runs.filter(|run| lane.runs.contains(&run["run"])) {
        // the times of a run count from its start, also where the track begins later
        start = start.into_iter().chain(time(&run["start"])).min();
        end = end.into_iter().chain(time(&run["end"])).max();
    }
    let start = start.unwrap_or_default();
    Ok((start, end.map_or(start, |end| end.saturating_add(1))))
}

/// The extension of the files of the format `wanted`, of those the window of `agent` has.
async fn extension(agent: &mut Agent, wanted: &Wanted, told: &Told<'_>) -> Result<String, ExitError> {
    const PATH: &str = "session.exports.formats";
    let formats = agent.query(PATH, json!({}), told).await?;
    let formats = formats.as_array().ok_or_else(|| strange(PATH))?;
    let id = |format: &Value| format["id"].as_str().unwrap_or_default().to_owned();
    let known = formats.iter().find(|format| id(format) == wanted.format);
    let extension = known.ok_or_else(|| wanted.no_format(formats.iter().map(id)))?["extension"].as_str();
    let is_plain = |text: &&str| text.chars().all(|c| c.is_alphanumeric() || c == '-');
    Ok(extension.filter(is_plain).unwrap_or("data").to_owned())
}

/// `time` of the session's clock as the command API reads it: in seconds, since it takes the `s` of `ns` for the unit.
///
/// It reads a double, which past some 97 days keeps not every nanosecond: then the time just before, which has the same
/// samples after it.
fn session_time(time: Nanos<i64>) -> String {
    /// More than the nanoseconds between two doubles at the end of the clock.
    const STEPS_MAX: i64 = 4_096;
    let text = |time: Nanos<i64>| {
        let (sign, size) = (if time.get() < 0 { "-" } else { "" }, time.get().unsigned_abs());
        format!("{sign}{}.{:09} s", size / 1_000_000_000, size % 1_000_000_000)
    };
    let is_kept = |time: &Nanos<i64>| {
        let written = text(*time);
        let read = written.trim_end_matches(" s").parse::<f64>().map(|seconds| format!("{seconds} s"));
        read.is_ok_and(|read| nanos_of_text(&read).is_ok_and(|read| read == *time))
    };
    text((0..STEPS_MAX).map(|step| time.saturating_sub(Nanos::new(step))).find(is_kept).unwrap_or(time))
}

/// What is `wanted` of the project of `agent`, as the window's export commands take it.
async fn what(agent: &mut Agent, wanted: &Wanted, told: &Told<'_>) -> Result<Value, ExitError> {
    let lanes = lanes(agent, told).await?;
    let lane = wanted.lane(&lanes, |lane| &lane.name)?;
    let kind = wanted.kind(&offers(agent, lane, told).await?)?;
    let span = if wanted.is_span() {
        let (start, end) = reach(agent, lane, told).await?;
        let (from, to) = wanted.span(start, end)?;
        json!({ "start": session_time(Nanos::new(from)), "end": session_time(Nanos::new(to)) })
    } else {
        Value::Null
    };
    let what = match kind {
        Kind::Series => json!({ "track": lane.place, "span": span, "channels": [] }),
        Kind::Items | Kind::Spectrogram => json!({ "track": lane.place, "span": span }),
        Kind::Frames | Kind::Levels => json!({ "tracks": [lane.place], "span": span }),
    };
    Ok(json!({ (kind.name()): what }))
}

/// An export that the window writes.
struct Export {
    job: Value,
    files: Written,
}

/// The files the window writes for this command, in its projects folder. They are removed at the end, unless they were
/// moved to where they are asked for.
struct Written {
    /// What the name of each begins with: no other file is touched.
    stem: String,
    paths: Vec<PathBuf>,
}

impl Drop for Written {
    fn drop(&mut self) {
        for path in &self.paths {
            // one that was moved, or never written, is not there
            let _gone = fs::remove_file(path);
        }
    }
}

impl Export {
    /// Has the window of `agent` start the export of what is `wanted`.
    async fn ask(agent: &mut Agent, wanted: &Wanted, output: &Output, told: &Told<'_>) -> Result<Self, ExitError> {
        let extension = extension(agent, wanted, told).await?;
        let what = what(agent, wanted, told).await?;
        let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let stem = format!("scopewright-export-{}-{}", std::process::id(), since.as_nanos());
        let path = format!("{stem}.{extension}");
        let mut args = json!({ "what": what, "format": wanted.format, "settings": "", "path": path });
        let targets = agent.query("session.exports.targets", args.clone(), told).await?;
        let files = Written::of(stem, &targets)?;
        files.fit(output)?;
        args["files"] = targets;
        let job = agent.execute("session.exports.start", args, told).await?;
        Ok(Self { job, files })
    }

    /// Where the job stands.
    async fn look(&self, agent: &mut Agent, told: &Told<'_>) -> Result<Value, ExitError> {
        agent.query("session.jobs.one", json!({ "job": self.job }), told).await
    }

    /// Waits until the file is written.
    async fn follow(&self, agent: &mut Agent, told: &Told<'_>) -> Result<(), ExitError> {
        loop {
            let job = self.look(agent, told).await?;
            match &job["state"] {
                Value::String(state) if state == "Done" => return Ok(()),
                Value::String(state) if state == "Running" => told.progress(done(&job)),
                Value::String(state) if state == "Cancelled" => {
                    return Err(Exit::FAILURE.error("the export was cancelled in the app"));
                }
                state => {
                    let why = state["Failed"]["error"].as_str().ok_or_else(|| strange("session.jobs.one"))?;
                    return Err(Exit::FAILURE.error(format!("the export failed: {why}")));
                }
            }
            tokio::time::sleep(LOOK_EVERY).await;
        }
    }

    /// Cancels the job and waits until it writes no more.
    async fn cancel(&self, agent: &mut Agent, told: &Told<'_>) -> Result<(), ExitError> {
        agent.execute("session.jobs.cancel", json!({ "job": self.job }), told).await?;
        for _look in 0..CANCEL_LOOKS_MAX {
            if self.look(agent, told).await?["state"] != "Running" {
                break;
            }
            tokio::time::sleep(LOOK_EVERY).await;
        }
        Ok(())
    }

    /// Brings the files to `output`.
    fn hand_over(&self, output: &Output, out: &mut dyn Write, told: &Told<'_>) -> Result<(), ExitError> {
        match output {
            Output::File(path) => {
                for (written, place) in self.files.places(path) {
                    bring(written, &place)
                        .map_err(|error| Exit::FAILURE.error(format!("{} cannot be written", place.display())).with_source(error))?;
                    told.wrote(&place);
                }
            }
            Output::Standard => {
                let copy = |path: &PathBuf| io::copy(&mut File::open(path)?, out);
                let copied = self.files.paths.first().map_or(Ok(0), copy).and_then(|_| out.flush());
                copied.map_err(|error| Exit::FAILURE.error("the output cannot be written").with_source(error))?;
            }
        }
        Ok(())
    }
}

impl Written {
    /// The files of `targets`, as the window lists them: each a new one with a name that begins with `stem`.
    fn of(stem: String, targets: &Value) -> Result<Self, ExitError> {
        let odd = || strange("session.exports.targets");
        let mut paths = Vec::new();
        for target in targets.as_array().filter(|targets| !targets.is_empty()).ok_or_else(odd)? {
            let path = PathBuf::from(target["path"].as_str().ok_or_else(odd)?);
            let is_own = path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.starts_with(&stem));
            if !is_own || !path.is_absolute() || target["exists"] != false {
                return Err(odd());
            }
            paths.push(path);
        }
        Ok(Self { stem, paths })
    }

    /// Refuses an `output` that does not hold them.
    fn fit(&self, output: &Output) -> Result<(), ExitError> {
        match output {
            Output::Standard if self.paths.len() > 1 => Err(Exit::BAD_ARGS.error("the format writes several files: give -o FILE")),
            Output::Standard => Ok(()),
            Output::File(path) => self.places(path).try_for_each(|(_, place)| writable(&place)),
        }
    }

    /// Each file with its place, the first at `out` and the others beside it.
    fn places(&self, out: &Path) -> impl Iterator<Item = (&PathBuf, PathBuf)> {
        let tail = |path: &Path| {
            let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
            name.strip_prefix(&self.stem).unwrap_or(name).to_owned()
        };
        let first = self.paths.first().map(|path| tail(path)).unwrap_or_default();
        self.paths.iter().enumerate().map(move |(at, path)| {
            let place = if at == 0 {
                out.to_owned()
            } else {
                beside(out, &first, &tail(path))
            };
            (path, place)
        })
    }
}

/// What `lane` can be exported as.
async fn offers(agent: &mut Agent, lane: &Lane, told: &Told<'_>) -> Result<Vec<Offer>, ExitError> {
    const PATH: &str = "session.exports.offers";
    let offers = agent.query(PATH, json!({ "track": lane.place["track"] }), told).await?;
    let offer = |offer: &Value| Offer {
        kind: Kind::ALL.into_iter().find(|kind| offer["kind"] == kind.name()),
        format: offer["format"].as_str().unwrap_or_default().to_owned(),
        off: offer["off"].as_str().map(str::to_owned),
    };
    Ok(offers.as_array().ok_or_else(|| strange(PATH))?.iter().map(offer).collect())
}

/// How far `job` is, in words.
fn done(job: &Value) -> String {
    let done = job["done"].as_str().map_or_else(|| job["done"].to_string(), str::to_owned);
    let phase = job["phase"].as_str().unwrap_or_default();
    vc_ui::escape(&format!("{phase} {done}")).into_owned()
}

/// Moves the file `written` to `place`, over one that is there. Onto another disk it is copied beside the place first, so
/// that a file there stays whole until the new one is.
fn bring(written: &Path, place: &Path) -> io::Result<()> {
    if fs::rename(written, place).is_ok() {
        return Ok(());
    }
    let mut name = place.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{}.part", std::process::id()));
    let part = place.with_file_name(name);
    let copied = File::create_new(&part)
        .and_then(|mut to| io::copy(&mut File::open(written)?, &mut to).and_then(|_| to.sync_all()))
        .and_then(|()| fs::rename(&part, place));
    if copied.is_err() {
        // the first error is told
        let _left = fs::remove_file(&part);
    }
    copied
}

#[cfg(test)]
mod tests {
    use super::{Written, bring, session_time};
    use exact_units::Nanos;
    use serde_json::json;
    use std::path::{Path, PathBuf};
    use sw_project_reader::nanos_of_text;

    #[test]
    fn a_time_goes_to_the_app_in_seconds() {
        assert_eq!(session_time(Nanos::new(2_000_000)), "0.002000000 s");
        assert_eq!(session_time(Nanos::new(-500_000_000)), "-0.500000000 s");
        assert_eq!(session_time(Nanos::new(-2_199_057_189_615_594)), "-2199057.189615594 s");
        // two years: a double keeps 7 ns there
        let far = -63_072_000_123_456_789;
        let sent = nanos_of_text(&session_time(Nanos::new(far))).expect("a time").get();
        assert!((0..8).contains(&(far - sent)), "{sent}");
    }

    #[test]
    fn only_new_files_of_this_command_are_taken() {
        let target = |path: &str, exists: bool| json!([{ "path": path, "exists": exists }]);
        let of = |targets| Written::of("own-1".to_owned(), &targets).map(|files| files.paths.clone()).ok();
        // on Windows a path without a drive is not whole
        #[cfg(unix)]
        assert_eq!(of(target("/p/own-1.csv", false)), Some(vec![PathBuf::from("/p/own-1.csv")]));
        for (path, exists) in [
            ("/p/own-1.csv", true),
            ("/p/other.csv", false),
            ("own-1.csv", false),
            ("/p/own-1/..", false),
        ] {
            assert_eq!(of(target(path, exists)), None, "{path}");
        }
        assert_eq!(of(json!([])), None);
        assert_eq!(of(json!("gone")), None);
    }

    #[test]
    fn a_file_is_moved_over_the_one_there() {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let (new, place) = (folder.path().join("new"), folder.path().join("place"));
        std::fs::write(&new, "new").expect("written");
        std::fs::write(&place, "old").expect("written");
        bring(&new, &place).expect("moved");
        assert_eq!(std::fs::read_to_string(&place).expect("read"), "new");
        assert!(!Path::exists(&new));
    }
}
