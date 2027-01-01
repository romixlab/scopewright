//! A capture from the call that asks for it to the recording it is part of.

use crate::helper::Helper;
use crate::list::refused;
use crate::take::Take;
use crate::{Reply, Traffic, TrafficSettings, cut, held, words};
use eventfull_pipeline_host::{Opener, ToOpen};
use serde_json::{Map, Value};
use std::sync::Arc;
use sw_api_types::{RoleOwned, SourceRefOwned};
use sw_capture_api::{CaptureError, RecordOntoOwned};
use sw_modules::InUse;
use sw_os_traffic::{Ask, OPENER, Reach};
use sw_pipelines::{LiveSource, live_sources};
use sw_recording::RecordHost;
use sw_recording::outside::{OutsideTake, begin};
use sw_recording::record::running;
use sw_traffic_api::{TrafficErrorOwned, TrafficProgramOwned, TrafficRunOwned, TrafficSpecOwned, TrafficStartedOwned};
use wire_weaver::call::{CallError, Error};
use ww_si::Count;

/// The role of this PC among those that a recording names. No device is under it.
const ROLE: &str = "this-pc";
/// The path of its live traffic.
const PATH: &str = "traffic";

/// Who captures and where: the caller's project and its session, and whether a person asked by hand.
pub struct Of<'a, H: RecordHost> {
    /// The process.
    pub process: &'a Arc<H>,
    /// The project and its session.
    pub project: (sw_actors::ProjectKey, Arc<H::Session>),
    /// Whether a person asked by hand.
    pub by_person: bool,
}

/// The programs among `modules` that make packets of a capture.
pub fn programs(modules: InUse) -> Vec<TrafficProgramOwned> {
    usable(modules).iter().map(program).collect()
}

/// The settings of the program `id` among `modules`.
pub fn settings(modules: InUse, id: &str) -> Option<TrafficSettings> {
    let source = usable(modules).into_iter().find(|source| source.program() == id)?;
    let (group, field) = source.opens(OPENER)?;
    Some(TrafficSettings {
        sources: (group.id.clone(), field.to_owned()),
        groups: source.settings(),
    })
}

/// The sources of the programs among `modules` that read what [Helper] opens and nothing else, one of each program.
fn usable(modules: InUse) -> Vec<LiveSource> {
    let mut sources = live_sources(modules);
    sources.retain(|source| source.opens(OPENER).is_some());
    sources.dedup_by(|next, first| next.program() == first.program());
    sources
}

fn program(source: &LiveSource) -> TrafficProgramOwned {
    TrafficProgramOwned {
        id: cut(source.program()),
        label: cut(source.program_label()),
        version: cut(source.version()),
        reason: cut(source.reason(OPENER).unwrap_or_default()),
        has_network: source.has_network(),
    }
}

/// A capture that was checked and did not start.
struct Checked {
    source: LiveSource,
    opener: Arc<dyn Opener>,
    settings: String,
    agreed: Vec<ToOpen>,
    /// What is captured and where it goes.
    what: String,
    goes_to: String,
    /// What its run is called on the tape.
    name: String,
}

impl Traffic {
    /// Records what `spec` asks for, by a program among `modules`, until a stop.
    ///
    /// # Errors
    ///
    /// What can't be captured and why, or that a capture runs in the session.
    pub fn record<H: RecordHost>(&self, of: &Of<'_, H>, modules: InUse, spec: TrafficSpecOwned) -> Reply<TrafficStartedOwned> {
        let checked = self.checked(modules, spec).map_err(CallError::Api)?;
        let session = sw_recording::RecordedSession::id(&*of.project.1);
        let source = SourceRefOwned { role: RoleOwned(cut(ROLE)), path: cut(PATH) };
        let started = |at| TrafficStartedOwned {
            source: source.clone(),
            at,
            what: cut(&checked.what),
            goes_to: cut(&checked.goes_to),
        };
        let run = |at| {
            let TrafficStartedOwned { source, at, what, goes_to } = started(at);
            let none = Count::new(0);
            TrafficRunOwned {
                source,
                at,
                what,
                goes_to,
                is_open: false,
                items: none,
                lost: none,
                is_loss_unknown: false,
            }
        };
        let name = checked.name.clone();
        let onto = (RecordOntoOwned::Gathering, running(&*of.project.1));
        let begun = begin(of.process, &of.project, (source.clone(), &name, onto), |place| {
            held(&self.now).begin(session, run(place.at()));
            let Checked { source, opener, settings, agreed, .. } = &checked;
            let what = crate::take::What {
                source: source.clone(),
                opener: Arc::clone(opener),
                settings: settings.clone(),
                agreed: agreed.clone(),
                by_person: of.by_person,
            };
            let take = Take::begin(what, place, (Arc::clone(&self.now), session));
            let take = take.map_err(|error| Error::unavailable(format!("no thread is left for the capture: {error}")))?;
            Ok(Box::new(take) as Box<dyn OutsideTake>)
        });
        begun.map(started).map_err(|error| match error {
            CallError::Api(CaptureError::Recording) => CallError::Api(TrafficErrorOwned::Running),
            CallError::Api(error) => CallError::Api(TrafficErrorOwned::NotStarted { why: cut(&error.to_string()) }),
            CallError::Common(error) => CallError::Common(error),
            other => Error::unavailable(other.to_string()).into(),
        })
    }

    /// `spec` with all that can be checked before anything opens.
    fn checked(&self, modules: InUse, spec: TrafficSpecOwned) -> Result<Checked, TrafficErrorOwned> {
        let bad = |why: &str| TrafficErrorOwned::BadSpec { why: cut(why) };
        let mut sources = usable(modules).into_iter();
        let source = match &spec.program {
            Some(id) => sources.find(|source| source.program() == id.as_str()),
            None => sources.next(),
        };
        let source = source.ok_or(TrafficErrorOwned::NoProgram)?;
        let ask = self.asked(&spec)?;
        let given = spec.settings.as_ref().map_or("", |settings| settings.as_str());
        let settings = with_values(&source, given, ask.values()).map_err(|why| bad(&why))?;
        let opener: Arc<dyn Opener> = Arc::new(Helper(self.pc()));
        let agreed = source.to_open(&opener, &settings).map_err(|why| bad(&why))?;
        let names: Vec<String> = ask.sources.iter().map(sw_os_traffic::Source::id).collect();
        Ok(Checked {
            what: words::what(&ask),
            goes_to: words::goes_to(source.program_label(), source.has_network()),
            name: format!("Live traffic of {}", names.join(", ")),
            source,
            opener,
            settings,
            agreed,
        })
    }

    /// The sources of `spec`, each one that can be captured now.
    fn asked(&self, spec: &TrafficSpecOwned) -> Result<Ask, TrafficErrorOwned> {
        let bad = |why: &str| TrafficErrorOwned::BadSpec { why: cut(why) };
        let values: Vec<String> = spec.sources.iter().map(|id| id.as_str().to_owned()).collect();
        let mut ask = Ask::of_values(&values).map_err(|error| bad(&error.to_string()))?;
        if ask.reach == Reach::All {
            return Err(bad("What reaches a card from other PCs is asked for by \"others\"."));
        }
        if ask.sources.is_empty() {
            return Err(bad("Choose a network card or a USB bus."));
        }
        let pc = self.pc();
        let (found, way) = (pc.sources(), pc.way());
        for source in &ask.sources {
            let why = match found.iter().find(|found| found.source == *source) {
                Some(found) => refused(found, way),
                None => Some("This PC has no such source now."),
            };
            if let Some(why) = why {
                return Err(TrafficErrorOwned::Refused { source: cut(&source.id()), why: cut(why) });
            }
        }
        if spec.others {
            ask.reach = Reach::All;
        }
        Ok(ask)
    }
}

/// The settings `given` for `source`, with `values` as what is opened for it.
fn with_values(source: &LiveSource, given: &str, values: Vec<String>) -> Result<String, String> {
    let (group, field) = source.opens(OPENER).ok_or("The program does not say what is to be captured.")?;
    let mut settings: Map<String, Value> = if given.trim().is_empty() {
        Map::new()
    } else {
        serde_json::from_str(given).map_err(|error| format!("The settings are no JSON object: {error}."))?
    };
    let fields = settings.entry(group.id.clone()).or_insert_with(|| Value::Object(Map::new()));
    let fields = fields.as_object_mut().ok_or("The settings are no JSON object by group and field.")?;
    if fields.insert(field.to_owned(), Value::from(values)).is_some() {
        return Err("What is captured is no setting of the program: name it as the sources.".to_owned());
    }
    Ok(Value::Object(settings).to_string())
}
