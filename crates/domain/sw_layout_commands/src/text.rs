//! `layouts.text` as the app serves it: the layout of now as KDL ([sw_layouts::text]), and a text arranged as one change
//! that undo takes back (PLAT-9).
//!
//! A text may come from somebody else. What only the person opens is taken out of it ([make_safe]); undo and back show what was
//! open here before, whole.

use crate::layouts::wire::{named_role, wanted};
use crate::layouts::{Arranger, NOT_ARRANGED, waited};
use crate::tiling::{approved, who};
use crate::{LayoutHost, LayoutsArea, tour};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_api_types::RunId;
use sw_capture::{Captures, DEVICE_DIMENSION};
use sw_devices::Wanted;
use sw_layouts::text::{LineError, TrackAt, Tracks, fill_version, make_safe, read, write};
use sw_layouts::{Arrangement, Current, Layout};
use sw_layouts_api::{
    LAYOUT_PATH_MAX, LAYOUT_TEXT_LEFT_OUT_MAX, LAYOUT_TEXT_MAX, LAYOUT_TEXT_WHY_MAX, LayoutText, LayoutTextErrorOwned, LayoutTextSetOwned,
};
use sw_recording::{RecordedSession as _, hub};
use sw_session_host::calls::cut;
use sw_session_host::lock::locked;
use sw_tiling::{WHOLE, whole_asks};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// A text as the commands take it.
type Text = MaxLen<String, LAYOUT_TEXT_MAX>;
/// What a command of the level answers.
type Reply<T> = Result<T, CallError<LayoutTextErrorOwned>>;

/// Most names of tracks remembered that a text named and the project has not.
const MISSING_MAX: usize = 1024;
/// What a text without a tile says.
const NO_PAGE: &str = "no `page` is in it, which holds the tiles";

const _: () = assert!(
    sw_layouts::text::TEXT_MAX.get() as usize == LAYOUT_TEXT_MAX,
    "what the command takes is what the reader takes"
);

/// What the layouts set as a text took the place of.
#[derive(Default)]
pub struct LayoutTexts {
    /// What undo goes back to.
    before: Option<Before>,
    /// The layout before the first change since one was loaded.
    came: Option<Shown>,
    /// The names of the tracks that a text named and the project has not, by the track that stands for each.
    missing: BTreeMap<u64, String>,
}

/// What the last change took the place of.
#[derive(Clone)]
struct Before {
    shown: Shown,
    /// What [LayoutTexts::came] was.
    came: Option<Shown>,
}

/// Where the layout can go from the text that shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextWays {
    /// The last change can be taken back.
    pub undo: bool,
    /// The layout as it came can show again.
    pub back: bool,
}

impl LayoutTexts {
    /// Where the layout can go now.
    pub fn ways(&self) -> TextWays {
        TextWays { undo: self.before.is_some(), back: self.came.is_some() }
    }
}

/// A layout as it was shown.
#[derive(Clone)]
struct Shown {
    layout: Current,
    roles: Vec<Wanted>,
    shell: Arrangement,
}

/// The names of the tracks of a project.
struct Names {
    /// The name and the newest run of each lane.
    lanes: Vec<(String, TrackAt)>,
    captures: Captures,
    missing: RefCell<BTreeMap<u64, String>>,
}

impl Names {
    /// Those of `captures`. A track of a device goes by its role and its label; where several have that name, and for a
    /// track of no device, it is the name on its lane's head.
    fn of(captures: &Captures, missing: BTreeMap<u64, String>) -> Self {
        let lanes = captures.lanes().ok();
        let own = lanes.iter().flat_map(|lanes| lanes.facts()).filter(|lane| lane.project.is_none());
        let named: Vec<(String, &str, TrackAt)> = own
            .map(|lane| {
                let role = lane.dimensions.iter().find(|(name, _)| name == DEVICE_DIMENSION);
                let name = role.map_or_else(|| lane.display.clone(), |(_, role)| format!("{role}/{}", lane.label));
                let track = TrackAt { record: lane.run.record, nonce: lane.run.nonce, track: lane.id.0 };
                (name, lane.display.as_str(), track)
            })
            .collect();
        let is_shared = |name: &str| named.iter().filter(|(other, ..)| other == name).count() > 1;
        let lanes = named.iter().map(|(name, display, track)| {
            let name = if is_shared(name) { (*display).to_owned() } else { name.clone() };
            (name, *track)
        });
        Self {
            lanes: lanes.collect(),
            captures: captures.clone(),
            missing: RefCell::new(missing),
        }
    }
}

impl Tracks for Names {
    fn name_of(&self, track: TrackAt) -> Option<String> {
        let missing = self.missing.borrow().get(&track.nonce).cloned();
        if let Some(name) = missing.filter(|name| TrackAt::missing(name) == track) {
            return Some(name);
        }
        // the lane holds every run of the track: an older one has its name too
        let lane = self.lanes.iter().find(|(_, newest)| newest.track == track.track)?;
        self.holds(track).then(|| lane.0.clone())
    }

    fn find(&self, name: &str) -> Option<TrackAt> {
        let mut named = self.lanes.iter().filter(|(lane, _)| lane == name);
        let found = named.next().map(|(_, track)| *track).filter(|_| named.next().is_none());
        let mut missing = self.missing.borrow_mut();
        if found.is_none() && missing.len() < MISSING_MAX {
            missing.insert(TrackAt::missing(name).nonce, name.to_owned());
        }
        found
    }

    fn holds(&self, track: TrackAt) -> bool {
        let run = RunId { record: track.record, nonce: track.nonce };
        self.captures.store().described(run).is_ok()
    }
}

/// The `text` level of the `layouts` area.
pub struct TextLevel<'a, H> {
    process: &'a Arc<H>,
}

impl<'a, H: LayoutHost> TextLevel<'a, H> {
    pub(crate) fn new(process: &'a Arc<H>) -> Self {
        Self { process }
    }

    fn arranger(&self) -> Reply<Arc<dyn Arranger>> {
        locked(self.process.arranger()).clone().ok_or(CallError::Api(LayoutTextErrorOwned::NoWindow))
    }

    /// Lets the caller of `cx` reach all tiles by the command at `path`.
    fn let_in(&self, cx: &CallContext, path: &str) -> Result<(), Error> {
        let is_approved = approved(&**self.process, cx, path);
        let who = who(&**self.process, cx)?;
        if !is_approved && whole_asks(&locked(self.process.tiling()), &who) {
            return Err(Error::denied("a tile opened that the caller does not see: call again, and the person is asked"));
        }
        Ok(())
    }

    /// The names of the tracks of the caller's project.
    fn names(&self, cx: &CallContext) -> Result<Names, Error> {
        let session = self.process.session_of(cx)?;
        let captures = session.tapes().captures().clone();
        let missing = locked(self.process.layout_texts()).missing.clone();
        Ok(Names::of(&captures, missing))
    }

    /// The layout as it shows now.
    async fn shown(&self, arranger: &dyn Arranger) -> Reply<Shown> {
        let shell = waited(&**self.process, arranger.arrangement()).await;
        let shell = shell.ok_or_else(|| Error::unavailable(NOT_ARRANGED))?;
        Ok(Shown {
            shell: shell.ok_or(CallError::Api(LayoutTextErrorOwned::NoWindow))?,
            layout: locked(self.process.layout()).clone(),
            roles: hub::named(&**self.process),
        })
    }

    /// The layout that `text` says for the caller of `cx`, while `now` shows.
    fn read(&self, cx: &CallContext, text: &str, now: &Arrangement) -> Reply<Layout> {
        let names = self.names(cx)?;
        let mut layout = read(text, &names).map_err(|error| wrong(&error))?;
        fill_version(&mut layout, now);
        if layout.shell.get("shell").is_none_or(|shell| shell.is_null()) {
            return Err(CallError::Api(LayoutTextErrorOwned::Wrong { line: 1, column: 1, why: limited(NO_PAGE) }));
        }
        locked(self.process.layout_texts()).missing = names.missing.into_inner();
        Ok(layout)
    }

    /// Binds the devices to `roles`, unless they are those of now.
    fn take_roles(&self, roles: &[Wanted]) -> Reply<()> {
        let is_same = hub::named(&**self.process)
            .iter()
            .map(|role| (&role.role, &role.product, &role.pin))
            .eq(roles.iter().map(|role| (&role.role, &role.product, &role.pin)));
        if is_same {
            return Ok(());
        }
        hub::want(&**self.process, roles).map_err(|error| {
            let why = error.to_string();
            logweaver_marks::warn!(name: "layouts.text_roles", "the roles of a layout's text are not taken: {why}", why: str = &why);
            CallError::Api(LayoutTextErrorOwned::Roles)
        })?;
        hub::rearrange(self.process).map_err(|error| Error::internal(error.to_string()))?;
        Ok(())
    }

    /// Shows `to`, a layout that was here before.
    fn show(&self, arranger: &dyn Arranger, to: &Shown) -> Reply<()> {
        self.take_roles(&to.roles)?;
        locked(self.process.layout()).put_back(&to.layout);
        arranger.arrange_kept(to.shell.clone());
        LayoutsArea::new(self.process).changed();
        Ok(())
    }
}

impl<H: LayoutHost> LayoutText for TextLevel<'_, H> {
    async fn get(&self, cx: &CallContext) -> Reply<Text> {
        self.let_in(cx, WHOLE[0])?;
        let arranger = self.arranger()?;
        let Shown { layout, roles, shell } = self.shown(arranger.as_ref()).await?;
        let layout = Layout {
            widgets: layout.layout().widgets.clone(),
            roles: roles.into_iter().map(named_role).collect(),
            shell,
        };
        let text = write(&layout, &self.names(cx)?);
        MaxLen::new(text).map_err(|_too_long| CallError::Api(LayoutTextErrorOwned::TooLong))
    }

    async fn check(&self, cx: &CallContext, text: Text) -> Reply<()> {
        self.read(cx, &text, &Arrangement::Null).map(|_layout| ())
    }

    async fn set(&self, cx: &CallContext, text: Text) -> Reply<LayoutTextSetOwned> {
        self.let_in(cx, WHOLE[1])?;
        let arranger = self.arranger()?;
        let now = self.shown(arranger.as_ref()).await?;
        let mut layout = self.read(cx, &text, &now.shell)?;
        let files = self.process.project_files();
        let open: Vec<String> = files.iter().map(|file| file.to_string_lossy().into_owned()).collect();
        let left_out = make_safe(&mut layout, &now.shell, &open);
        let actor = who(&**self.process, cx)?.actor;
        tour::before_load(self.process, cx, actor).await?;
        let roles: Vec<Wanted> = layout.roles.iter().map(wanted).collect();
        self.take_roles(&roles)?;
        {
            let mut texts = locked(self.process.layout_texts());
            let came = texts.came.clone();
            texts.came.get_or_insert_with(|| now.clone());
            texts.before = Some(Before { shown: now, came });
        }
        let shell = layout.shell.clone();
        locked(self.process.layout()).changed_to(layout);
        arranger.arrange_kept(shell);
        LayoutsArea::new(self.process).changed();
        let left_out = left_out.iter().take(LAYOUT_TEXT_LEFT_OUT_MAX).map(|project| limited::<LAYOUT_PATH_MAX>(project));
        Ok(LayoutTextSetOwned {
            left_out: MaxLen::new(left_out.collect()).expect("cut to LAYOUT_TEXT_LEFT_OUT_MAX"),
        })
    }

    async fn undo(&self, cx: &CallContext) -> Reply<()> {
        self.let_in(cx, WHOLE[2])?;
        let arranger = self.arranger()?;
        tour::may_arrange(&**self.process, cx, who(&**self.process, cx)?.actor).await?;
        let before = locked(self.process.layout_texts()).before.clone();
        let Before { shown, came } = before.ok_or(CallError::Api(LayoutTextErrorOwned::Nothing))?;
        self.show(arranger.as_ref(), &shown)?;
        let mut texts = locked(self.process.layout_texts());
        texts.before = None;
        texts.came = came;
        Ok(())
    }

    async fn back(&self, cx: &CallContext) -> Reply<()> {
        self.let_in(cx, WHOLE[3])?;
        let arranger = self.arranger()?;
        tour::may_arrange(&**self.process, cx, who(&**self.process, cx)?.actor).await?;
        let now = self.shown(arranger.as_ref()).await?;
        let came = locked(self.process.layout_texts()).came.clone();
        let came = came.ok_or(CallError::Api(LayoutTextErrorOwned::Nothing))?;
        self.show(arranger.as_ref(), &came)?;
        let mut texts = locked(self.process.layout_texts());
        texts.came = None;
        texts.before = Some(Before { shown: now, came: Some(came) });
        Ok(())
    }
}

/// `text` cut to what a field of `N` bytes takes.
fn limited<const N: usize>(text: &str) -> MaxLen<String, N> {
    MaxLen::new(cut(text, N).to_owned()).expect("cut to what it takes")
}

/// Where and why a text is no layout.
fn wrong(error: &LineError) -> CallError<LayoutTextErrorOwned> {
    CallError::Api(LayoutTextErrorOwned::Wrong {
        line: error.line.get(),
        column: error.column.get(),
        why: limited::<LAYOUT_TEXT_WHY_MAX>(&error.reason.to_string()),
    })
}
