//! The report the person writes, alone or over an agent's draft: what stands in it, and its areas.

use sw_api::sw_report_api::{DraftId, REPORT_AREAS_MAX};
use sw_commands::{AreaHold, AreaKept, ReportFilled};
use sw_report::{CONTEXT, LOG, NameError, Names, VALUES};
use ve_report::{Body, Kind, Part, Report};
use ve_report_ui::{Draft, Filled, FilledBox, PICTURE, PictureSwitch, PictureWanted};

use super::facts::ReportFacts;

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
    areas: Vec<AreaHold>,
    names: Result<Names, NameError>,
}

impl Own {
    /// A report of the app as `facts` tell, on `areas`.
    pub(super) fn new(facts: ReportFacts, areas: Vec<AreaHold>, serial: u64) -> Self {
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
            areas: Vec::new(),
            names,
        };
        // first: it is what the person looked at
        own.set_areas(areas);
        let draft = own.draft.with_versions(sw_report::versions(versions));
        own.draft = match log {
            Some(log) => draft.with_part(log),
            None => draft,
        };
        own
    }

    /// Writes what an agent filled in: its words, but not over the person's, and its areas.
    pub(super) fn fill(&mut self, filled: ReportFilled) {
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
        self.set_areas(areas);
    }

    /// Whether closing it would lose words of the person that nobody has.
    pub(super) fn is_unsaved(&self) -> bool {
        self.draft.has_own_words() && self.out.as_ref() != Some(&self.draft.report())
    }

    /// Puts `area` beside those that are in.
    ///
    /// # Errors
    ///
    /// When there are as many as a report shows.
    pub(super) fn add_area(&mut self, area: AreaHold) -> Result<(), String> {
        if self.areas.len() >= REPORT_AREAS_MAX {
            return Err(format!("A report shows at most {REPORT_AREAS_MAX} areas"));
        }
        let mut areas = self.areas.clone();
        areas.push(area);
        self.set_areas(areas);
        Ok(())
    }

    /// Shows `areas` in place of those before; one that stays where it was keeps its picture and its switches.
    fn set_areas(&mut self, areas: Vec<AreaHold>) {
        for index in 0..areas.len().max(self.areas.len()) {
            let (was, is) = (self.areas.get(index).map(AreaHold::id), areas.get(index));
            if was.is_some() && was == is.map(AreaHold::id) {
                continue;
            }
            let at = Place::new(index);
            let Some(area) = is else {
                for id in [PICTURE, CONTEXT, VALUES] {
                    self.draft.remove_part(&at.id(id));
                }
                continue;
            };
            self.draft.set_picture(&at.id(PICTURE), at.title("Picture"), switches());
            self.set_texts(&at, area.kept());
        }
        self.areas = areas;
    }

    /// The parts that say what lies in the area `kept`.
    fn set_texts(&mut self, at: &Place, kept: &AreaKept) {
        let Ok(names) = &self.names else {
            // nobody could say that its text names no one
            return;
        };
        let widgets = &kept.area.widgets;
        for (id, part) in [
            (CONTEXT, sw_report::context(widgets, names)),
            (VALUES, sw_report::values(widgets, names)),
        ] {
            match part {
                Some(part) => {
                    let title = at.title(&part.title);
                    self.draft.set_part(Part { id: at.id(id), title, ..part });
                }
                None => {
                    self.draft.remove_part(&at.id(id));
                }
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
        let of = (0..self.areas.len()).find(|&index| Place::new(index).id(PICTURE) == wanted.part);
        let area = of.and_then(|index| self.areas.get(index));
        let png = area.and_then(|area| area.kept().for_report.as_ref()).map(|pngs| {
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

/// What tells the parts of one area from those of the others: nothing for the first area.
struct Place {
    id: String,
    title: String,
}

impl Place {
    fn new(index: usize) -> Self {
        match index {
            0 => Self { id: String::new(), title: String::new() },
            index => Self { id: format!("-{}", index + 1), title: format!(" {}", index + 1) },
        }
    }

    /// The id of its part `id`: `picture`, then `picture-2`.
    fn id(&self, id: &str) -> String {
        format!("{id}{}", self.id)
    }

    /// The title of a part: `Picture`, then `Picture 2`.
    fn title(&self, title: &str) -> String {
        format!("{title}{}", self.title)
    }
}

/// What the person can leave out of a picture or let in.
fn switches() -> Vec<PictureSwitch> {
    vec![
        PictureSwitch::new(
            RECORDED,
            "Recorded data in the picture",
            "On: lanes, tables and values as you saw them. Off: they are blank",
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
