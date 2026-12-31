//! The report the person writes, alone or over an agent's draft: what stands in it, and its areas.

use core::time::Duration;
use sw_api::sw_report_api::{DraftId, REPORT_AREAS_MAX};
use sw_commands::{AreaHold, ReportFilled};
use sw_report::{CONTEXT, LOG, NameError, Names, VALUES};
use ve_report_ui::{Draft, Filled, FilledBox, PICTURE, PictureSwitch, PictureWanted};
use vhrd_report::{Body, Kind, Part, Report};

use super::facts::ReportFacts;

/// Least time between two calls of an agent that change a report: each holds the ways out for the two seconds the person
/// has to read it.
const FILL_EVERY: Duration = Duration::from_secs(10);

/// The id of the part with the note of a crash.
const CRASH: &str = "crash";

/// The switch of recorded data in a picture.
const RECORDED: &str = "recorded";
/// The switch of terminals in a picture.
const TERMINALS: &str = "terminals";

/// The report before the person.
pub(super) struct Own {
    pub(super) draft: Draft,
    /// The number of an agent's draft; `None` for a report the person began.
    pub(super) id: Option<DraftId>,
    /// Tells it from the report that was open before.
    pub(super) serial: u64,
    /// The report as it was saved or sent last: closing it as it was then loses nothing.
    pub(super) out: Option<Report>,
    /// The private inbox gave a receipt for it, so it is not sent again.
    pub(super) is_sent: bool,
    /// Its private send, until its end was taken.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) sending: Option<super::private::Sending>,
    /// When the agent wrote in it last, on the clock of the app's frames.
    filled_at: Option<Duration>,
    areas: Vec<Shown>,
    /// The number of the area put in last.
    numbered: u32,
    names: Result<Names, NameError>,
}

impl Own {
    /// A report of the app as `facts` tell, on the `areas` of an agent or of the person.
    pub(super) fn new(facts: ReportFacts, (areas, is_agents): (Vec<AreaHold>, bool), serial: u64) -> Self {
        let ReportFacts { app, time, versions, names, lines } = facts;
        let log = match &names {
            Ok(_) if lines.is_empty() => None,
            Ok(names) => Some(sw_report::log(&lines, names)),
            Err(why) => Some(Part::new(LOG, "Last log lines", Kind::Plain, Body::Text(format!("Left out: {why}")))),
        };
        let mut own = Self {
            draft: Draft::new(app, time),
            id: None,
            serial,
            out: None,
            is_sent: false,
            #[cfg(not(target_arch = "wasm32"))]
            sending: None,
            filled_at: None,
            areas: Vec::new(),
            numbered: 0,
            names,
        };
        // first: it is what the person looked at
        for area in areas {
            own.show_area(area, is_agents);
        }
        let draft = own.draft.with_versions(sw_report::versions(versions));
        own.draft = match log {
            Some(log) => draft.with_part(log),
            None => draft,
        };
        own
    }

    /// Whether an agent may write in it at `now`: not so often that the person never gets to read it.
    pub(super) fn takes_words(&self, now: Duration) -> bool {
        self.filled_at.is_none_or(|at| now.saturating_sub(at) >= FILL_EVERY)
    }

    /// Writes what an agent filled in at `now`: its words, but not over the person's, and its areas beside theirs.
    pub(super) fn fill(&mut self, filled: ReportFilled, now: Duration) {
        self.filled_at = Some(now);
        let ReportFilled { id, by, draft, areas } = filled;
        self.id = Some(id);
        let clean = |text: &str| match &self.names {
            Ok(names) => names.replace(text),
            Err(_) => text.to_owned(),
        };
        let boxes = [
            ("done", "What was done", &draft.done),
            ("expected", "What was expected", &draft.expected),
            ("seen", "What came instead", &draft.seen),
            ("guess", "Likely cause, a guess", &draft.guess),
        ];
        let boxes = boxes.map(|(id, name, text)| FilledBox {
            id: id.to_owned(),
            name: name.to_owned(),
            text: clean(text.as_str()),
        });
        let title = clean(draft.title.as_str());
        self.draft.fill(Filled { by, title, boxes: boxes.into() });
        self.set_agents_areas(areas);
    }

    /// Whether closing it would lose words of the person that nobody has.
    pub(super) fn is_unsaved(&self) -> bool {
        self.draft.has_own_words() && self.out.as_ref() != Some(&self.draft.report())
    }

    /// Whether it is on its way to the private inbox. Closing it then would lose its receipt.
    pub(super) fn is_on_its_way(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        let is_sending = self.sending.is_some();
        #[cfg(target_arch = "wasm32")]
        let is_sending = false;
        is_sending
    }

    /// Puts `area` of the person beside those that are in.
    ///
    /// # Errors
    ///
    /// When there are as many of theirs as a report shows.
    pub(super) fn add_area(&mut self, area: AreaHold) -> Result<(), String> {
        if self.areas.iter().filter(|shown| !shown.is_agents).count() >= REPORT_AREAS_MAX {
            return Err(format!("A report shows at most {REPORT_AREAS_MAX} areas"));
        }
        self.show_area(area, false);
        Ok(())
    }

    /// Shows `areas` in place of those the agent had in. One that stays keeps its picture and its switches, and those of
    /// the person stay as they are.
    fn set_agents_areas(&mut self, areas: Vec<AreaHold>) {
        let is_gone = |shown: &mut Shown| shown.is_agents && !areas.iter().any(|area| area.id() == shown.area.id());
        for gone in self.areas.extract_if(.., is_gone) {
            for id in [PICTURE, CONTEXT, VALUES] {
                self.draft.remove_part(&gone.id(id));
            }
        }
        for area in areas {
            if !self.areas.iter().any(|shown| shown.area.id() == area.id()) {
                self.show_area(area, true);
            }
        }
    }

    /// Puts the parts of `area` in, under a number no area of this report had: a switch the person set for one area never
    /// holds for another.
    fn show_area(&mut self, area: AreaHold, is_agents: bool) {
        self.numbered = self.numbered.saturating_add(1);
        let shown = Shown { number: self.numbered, area, is_agents };
        self.draft.set_picture(&shown.id(PICTURE), shown.title("Picture"), switches());
        self.set_texts(&shown);
        self.areas.push(shown);
    }

    /// Puts in the parts that say what lies in the area `shown`.
    fn set_texts(&mut self, shown: &Shown) {
        let Ok(names) = &self.names else {
            // nobody could say that its text names no one
            return;
        };
        let widgets = &shown.area.kept().area.widgets;
        for (id, part) in [
            (CONTEXT, sw_report::context(widgets, shown.area.kept().area.widgets_left_out, names)),
            (VALUES, sw_report::values(widgets, names)),
        ] {
            if let Some(part) = part {
                let title = shown.title(&part.title);
                self.draft.set_part(Part { id: shown.id(id), title, ..part });
            }
        }
    }

    /// Puts the `note` of a crash in.
    pub(super) fn set_crash(&mut self, note: &str) {
        let text = match &self.names {
            Ok(names) => names.replace(note),
            Err(why) => format!("Left out: {why}"),
        };
        self.draft.set_part(Part::new(CRASH, "How the last run ended", Kind::Plain, Body::Text(text)));
    }

    /// Gives the window the picture it asks for.
    pub(super) fn draw(&mut self, wanted: &PictureWanted) {
        let shown = self.areas.iter().find(|shown| shown.id(PICTURE) == wanted.part);
        let png = shown.and_then(|shown| shown.area.kept().for_report.as_ref()).map(|pngs| {
            let png = match (wanted.is_on(RECORDED), wanted.is_on(TERMINALS)) {
                (true, false) => &pngs.recorded,
                (false, false) => &pngs.neither,
                (false, true) => &pngs.terminals,
                (true, true) => &pngs.both,
            };
            png.clone()
        });
        self.draft.picture_drawn(wanted, png.ok_or_else(|| "none was kept of this area".to_owned()));
    }
}

/// An area the report shows.
struct Shown {
    /// Tells its parts from those of the others, from 1.
    number: u32,
    area: AreaHold,
    /// An agent put it in, and may take it out.
    is_agents: bool,
}

impl Shown {
    /// The id of its part `id`: `picture`, then `picture-2`.
    fn id(&self, id: &str) -> String {
        match self.number {
            1 => id.to_owned(),
            number => format!("{id}-{number}"),
        }
    }

    /// The title of a part: `Picture`, then `Picture 2`.
    fn title(&self, title: &str) -> String {
        match self.number {
            1 => title.to_owned(),
            number => format!("{title} {number}"),
        }
    }
}

/// What the person can leave out of a picture or let in.
fn switches() -> Vec<PictureSwitch> {
    vec![
        PictureSwitch::new(
            RECORDED,
            "Recorded data in the picture",
            "On: lanes, tables and values as you saw them. Off: they are blank. The preview of a camera is always blank",
            Kind::Recorded,
        ),
        PictureSwitch::new(
            TERMINALS,
            "Terminals in the picture",
            "On: terminals and tiles that did not say what they show, as you saw them. Off: they are blank",
            Kind::Terminal,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use sw_actors::{Actors, Settings};
    use sw_api::sw_api_types::ww_si::{Bytes, Count, Percent};
    use sw_api::sw_api_types::{AreaId, AreaOwned, AreaTool, PictureAboutOwned, cut_list, cut_text};
    use sw_api::sw_picture_api::{PictureOwned, PictureSize};
    use sw_api::sw_report_api::ReportDraftOwned;
    use sw_commands::{Commands, SettledTasks};
    use sw_report::Versions;
    use sw_session_host::{Clock as _, SystemClock};
    use vhrd_report::{App, UtcSeconds};

    fn commands() -> Commands {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
        Commands::new(Arc::new(actors), clock, Arc::new(SettledTasks::new()), [7; 16])
    }

    /// An area with nothing under it.
    fn area(commands: &Commands) -> AreaHold {
        let about = PictureAboutOwned {
            title: cut_text("I2C1"),
            widgets: cut_list([]),
            widgets_left_out: Count::new(0),
            timelines: cut_list([]),
            blanked: cut_list([]),
        };
        let area = AreaOwned {
            id: AreaId(0),
            project: None,
            tool: AreaTool::Rectangle,
            outline: cut_list([]),
            about: about.clone(),
            widgets: cut_list([]),
            widgets_left_out: Count::new(0),
            time: None,
        };
        let size = PictureSize {
            width: 1,
            height: 1,
            scale: Percent::new(100),
            length: Bytes::new(0),
        };
        commands
            .keep_area(area, Arc::new(PictureOwned { size, about, png: cut_list([]) }))
            .expect("room for it")
    }

    fn filled(areas: Vec<AreaHold>) -> ReportFilled {
        let draft = ReportDraftOwned {
            title: cut_text("Empty view"),
            done: cut_text(""),
            expected: cut_text(""),
            seen: cut_text(""),
            guess: cut_text(""),
            areas: cut_list([]),
        };
        ReportFilled { id: DraftId(1), by: "claude-code".to_owned(), draft, areas }
    }

    fn facts() -> ReportFacts {
        let text = || "test".to_owned();
        ReportFacts {
            app: App { id: text(), version: text(), commit: text() },
            time: UtcSeconds(0),
            versions: Versions {
                app: text(),
                commit: text(),
                system: text(),
                gpu: None,
                renderer: None,
            },
            names: Names::new("/home/ada", "ada", "bench-7"),
            lines: Vec::new(),
        }
    }

    fn pictures(own: &Own) -> Vec<(AreaId, String)> {
        own.areas.iter().map(|shown| (shown.area.id(), shown.id(PICTURE))).collect()
    }

    /// What the person let into the picture of one area says nothing about another: it is another part.
    #[test]
    fn another_area_of_an_agent_gets_a_picture_of_its_own() {
        let commands = commands();
        let (one, other) = (area(&commands), area(&commands));
        let mut own = Own::new(facts(), (vec![one.clone()], true), 1);
        own.fill(filled(vec![one.clone(), other.clone()]), Duration::ZERO);
        assert_eq!(pictures(&own), [(one.id(), "picture".to_owned()), (other.id(), "picture-2".to_owned())]);
        own.fill(filled(vec![other.clone()]), Duration::ZERO);
        assert_eq!(pictures(&own), [(other.id(), "picture-2".to_owned())], "it keeps its own switches");
        assert!(!own.draft.switch("picture", true), "that of the area taken out is gone");
        own.fill(filled(vec![one.clone()]), Duration::ZERO);
        assert_eq!(pictures(&own), [(one.id(), "picture-3".to_owned())], "nothing is left of what was set before");
    }

    #[test]
    fn an_agent_never_takes_out_an_area_of_the_person() {
        let commands = commands();
        let (agents, persons) = (area(&commands), area(&commands));
        let mut own = Own::new(facts(), (vec![agents.clone()], true), 1);
        own.add_area(persons.clone()).expect("there is room");
        own.fill(filled(Vec::new()), Duration::ZERO);
        assert_eq!(pictures(&own), [(persons.id(), "picture-2".to_owned())]);
    }
}
