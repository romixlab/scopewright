//! The commentary lane's writer (TL-11): each post, reply, resolve, edit, target change, delete and undo of the lane
//! becomes a command of the session, which the panel calls as the person at the window, so the lane does nothing an
//! agent over MCP cannot. The threads show a change once the project holds it, as they show an agent's.
//!
//! The lane's change waits in an [Outbox] until the panel's frame sends it ([Sending::pump]); what the session refuses
//! shows over the timeline until the next change goes through.

use eventfull_view::comments::{CommentError, CommentWrite, CommentWriter, ReadPost, Written};
use eventfull_view::edit::EditError;
use std::collections::VecDeque;
use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use sw_api::sw_api_types::eventfull_core::{AnchorOwned, ClockRef, CommentOwned, DrawingOwned, OnOwned, Place, ShapeOwned, ThreadState};
use sw_api::sw_api_types::ww_si::units::Item;
use sw_api::sw_api_types::ww_si::{Index, Nanos};
use sw_api::sw_api_types::{
    ActorId, EntryRef, SHAPE_PIECES_MAX, SHAPE_POINTS_MAX, SessionTime, ShapePieceOwned, TargetOwned, TimeRange, TrackId,
};
use sw_api::sw_session_api::{COMMENT_MAX, TAG_MAX, TAGS_MAX, TARGETS_MAX};
use sw_capture::Tick;
use sw_capture::eventfull_store::{Refused, Store, StoreError};
use sw_commands::Commands;
use sw_panels::{Api, Failed, Started};
use ww_api::prelude::MaxLen;

/// Most changes of the lane that wait to be sent; one past it is refused on the lane's card.
pub(crate) const WAITING_MAX: usize = 16;

/// Why an anchor is not sent: the command API names times on the session's clock and what the session holds.
const NOT_NAMED: &str = "only what the session's commands name is sent: its tracks, items, times and comments";
/// Why a comment on a drawn shape is not sent.
const NO_LANE: &str = "the shape crosses a lane whose data is on no tape, or covers no time there: draw it on recorded lanes";
/// Why a comment on a shape of many pieces or items is not sent.
const TOO_WIDE: &str = "the shape crosses too many lanes or covers too many items: draw a smaller one";
/// Why a change waits no longer.
const TOO_MANY: &str = "too many comment changes wait to be sent: try again in a moment";
/// Why a text is not sent.
const TOO_LONG: &str = "a comment holds at most 4096 bytes";
/// Why tags are not sent.
const TAGS_TOO_MANY: &str = "a comment has at most 8 tags of at most 32 bytes each";
/// Why a thread's new state is not sent.
const NO_STATE: &str = "a thread is resolved or reopened; this version knows no other state";

/// A comment's text as a command takes it.
type Text = MaxLen<String, COMMENT_MAX>;
/// A comment's tags as a command takes them.
type Tags = MaxLen<Vec<MaxLen<String, TAG_MAX>>, TAGS_MAX>;
/// A thread's targets as a command takes them.
type Targets = MaxLen<Vec<TargetOwned>, TARGETS_MAX>;

/// The pieces of a drawn shape, each with its lane and its time.
type Drawings = Vec<(AnchorOwned, DrawingOwned)>;

/// One change of the lane, as a command of the session takes it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Call {
    /// `session.threads.comment`: a new thread.
    Post { targets: Targets, text: Text, tags: Tags },
    /// `session.threads.reply`.
    Reply {
        root: EntryRef,
        text: Text,
        state: Option<ThreadState>,
    },
    /// `session.threads.edit`.
    Edit {
        post: EntryRef,
        read_at: EntryRef,
        text: Text,
        tags: Tags,
    },
    /// `session.threads.resolve`.
    Resolve { root: EntryRef, resolved: bool },
    /// `session.threads.add_targets`.
    AddTargets {
        root: EntryRef,
        read_at: EntryRef,
        targets: Targets,
    },
    /// `session.threads.remove_target`.
    RemoveTarget {
        root: EntryRef,
        read_at: EntryRef,
        index: Index<Item, u8>,
    },
    /// `session.threads.delete_items` of one post.
    Delete(EntryRef),
    /// `session.history.undo`.
    Undo,
    /// `session.history.redo`.
    Redo,
}

/// The lane's changes not sent yet, oldest first; the writer and the panel share it.
type Waiting = Arc<Mutex<VecDeque<Call>>>;

/// The commentary lane's writer: it names each change as a [Call] and leaves it for the panel to send.
pub(crate) struct Outbox {
    /// The person at the window, whose comments the lane lets them change.
    actor: ActorId,
    /// What names the lane's anchors as targets.
    commands: Commands,
    waiting: Waiting,
}

impl CommentWriter for Outbox {
    fn actor(&self) -> ActorId {
        self.actor
    }

    fn write(&mut self, _store: &Store, write: CommentWrite) -> Result<Written, CommentError> {
        let call = self.call_of(write)?;
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        if waiting.len() >= WAITING_MAX {
            return Err(vetoed(TOO_MANY));
        }
        waiting.push_back(call);
        Ok(Written::Sent)
    }
}

impl Outbox {
    /// The command of `write`.
    fn call_of(&self, write: CommentWrite) -> Result<Call, CommentError> {
        match write {
            CommentWrite::Post { anchors, comment, drawings } => self.post((&anchors, drawings), comment),
            CommentWrite::Reply { root, comment } => Ok(Call::Reply { root, text: text(comment.text)?, state: comment.state }),
            CommentWrite::Edit { post, comment } => edit(&post, comment),
            CommentWrite::Attach { root, more } => self.attach(&root, &more),
            thread => thread_call(thread),
        }
    }

    /// A new thread on `anchors` that says `comment`, with the pieces of the shape selected, if one was drawn.
    fn post(&self, (anchors, drawings): (&[AnchorOwned], Drawings), comment: CommentOwned) -> Result<Call, CommentError> {
        let targets = if drawings.is_empty() {
            self.targets(anchors)?
        } else {
            self.shape_targets(anchors, drawings)?
        };
        Ok(Call::Post { targets, text: text(comment.text)?, tags: tags(comment.tags)? })
    }

    /// The anchors `more` added to the thread of `root` as read.
    fn attach(&self, root: &ReadPost, more: &[AnchorOwned]) -> Result<Call, CommentError> {
        Ok(Call::AddTargets {
            root: root.item.id,
            read_at: root.version.0,
            targets: self.targets(more)?,
        })
    }

    /// The shape of `drawings` as a target and after it those of `anchors` it does not say: the items it covers, while
    /// there is room for them ([beside_pieces]). Its pieces name the lanes and their time.
    fn shape_targets(&self, anchors: &[AnchorOwned], drawings: Drawings) -> Result<Targets, CommentError> {
        if drawings.len() > SHAPE_PIECES_MAX {
            return Err(vetoed(TOO_WIDE));
        }
        let pieces: Option<Vec<_>> = thinned(drawings).into_iter().map(|piece| self.piece(piece)).collect();
        let pieces = pieces.ok_or_else(|| vetoed(NO_LANE))?;
        let lanes: Vec<TrackId> = pieces.iter().map(|piece| piece.track.track).collect();
        let items = beside_pieces(anchors, &lanes).ok_or_else(|| vetoed(TOO_WIDE))?;
        let mut targets = vec![TargetOwned::Shape(MaxLen::new(pieces).map_err(|_| vetoed(TOO_WIDE))?)];
        targets.extend(self.targets(&items)?.into_inner());
        MaxLen::new(targets).map_err(|_| vetoed(TOO_WIDE))
    }

    /// A piece of a drawn shape on its lane; `None` off the session's clock, on a lane no tape holds, or at an instant.
    fn piece(&self, (anchor, drawing): (AnchorOwned, DrawingOwned)) -> Option<ShapePieceOwned> {
        let Place::Span(span) = anchor.place else { return None };
        let at = |tick: Tick| SessionTime::new(Nanos::new(tick.0));
        let range = TimeRange::new(at(span.start()), at(span.end())).ok().filter(|range| range.start < range.end)?;
        if !self.on_session(&anchor) {
            return None;
        }
        let track = match self.commands.targets_of(core::slice::from_ref(&anchor)).into_iter().next()?? {
            TargetOwned::Track(track) | TargetOwned::Stretch { track, .. } => track,
            _ => return None,
        };
        Some(ShapePieceOwned { track, range, shape: drawing.shape, values: drawing.values })
    }

    /// Whether `anchor`, fresh from the timeline or as the project keeps it, is on the session's clock.
    fn on_session(&self, anchor: &AnchorOwned) -> bool {
        let captures = self.commands.captures();
        let clock = ClockRef { key: anchor.clock, run: anchor.run };
        captures.store().clock_names().resolve(clock) == Some(captures.clock().key())
    }

    /// `anchors` as the targets of the command API; refused when one is off the session's clock or names what the
    /// API does not.
    fn targets(&self, anchors: &[AnchorOwned]) -> Result<Targets, CommentError> {
        if !anchors.iter().all(|anchor| self.on_session(anchor)) {
            return Err(vetoed(NOT_NAMED));
        }
        let targets: Option<Vec<_>> = self.commands.targets_of(anchors).into_iter().collect();
        let targets = targets.filter(|targets| targets.len() == anchors.len()).ok_or_else(|| vetoed(NOT_NAMED))?;
        MaxLen::new(targets).map_err(|_| vetoed(NOT_NAMED))
    }
}

/// `drawings`, at most [SHAPE_PIECES_MAX], with at most [SHAPE_POINTS_MAX] points together: a long line crossing lanes has
/// more, since each edge it crosses adds some. The longest outlines let go of points evenly along them, never an end.
fn thinned(mut drawings: Drawings) -> Drawings {
    loop {
        let points: usize = drawings.iter().map(|(_, drawing)| points_of(&drawing.shape)).sum();
        let excess = points.saturating_sub(SHAPE_POINTS_MAX);
        let longest = drawings.iter_mut().max_by_key(|(_, drawing)| points_of(&drawing.shape));
        let Some((_, DrawingOwned { shape: ShapeOwned::Stroke(line) | ShapeOwned::Lasso(line), .. })) = longest else {
            return drawings;
        };
        // over the limit, the longest of so few pieces has more than 16 points, so half of them still make a shape
        let kept = line.len().saturating_sub(excess).max(line.len().div_ceil(2));
        if excess == 0 || kept < 2 || kept == line.len() {
            return drawings;
        }
        let last = line.len() - 1;
        *line = (0..kept).filter_map(|k| line.get(k * last / (kept - 1)).copied()).collect();
    }
}

/// Those of `anchors` a comment names beside a shape with a piece on each of `lanes`: the items, since the pieces are the
/// stretches of the tracks. Each piece is a target of the session's too, so with too many of both the items on the lanes
/// of the pieces go, whose stretches cover them; `None` when that is not enough.
fn beside_pieces(anchors: &[AnchorOwned], lanes: &[TrackId]) -> Option<Vec<AnchorOwned>> {
    let room = TARGETS_MAX.checked_sub(lanes.len())?;
    let mut items: Vec<_> = anchors.iter().filter(|anchor| !matches!(anchor.on, OnOwned::Track(_))).cloned().collect();
    if items.len() > room {
        items.retain(|anchor| anchor.on.track().is_none_or(|track| !lanes.contains(&track)));
    }
    (items.len() <= room).then_some(items)
}

/// How many points `shape` is told by.
fn points_of(shape: &ShapeOwned) -> usize {
    match shape {
        ShapeOwned::Stroke(points) | ShapeOwned::Lasso(points) => points.len(),
        _ => 2,
    }
}

/// The command of a write that names no anchor and no text: a thread's state, a target off it, a delete, an undo.
fn thread_call(write: CommentWrite) -> Result<Call, CommentError> {
    Ok(match write {
        CommentWrite::SetState { root, state } => Call::Resolve { root, resolved: resolves(state)? },
        CommentWrite::Detach { root, index } => Call::RemoveTarget {
            root: root.item.id,
            read_at: root.version.0,
            index: Index::new(u8::try_from(index).map_err(|_| vetoed(NOT_NAMED))?),
        },
        CommentWrite::Delete { post } => Call::Delete(post.item.id),
        CommentWrite::Undo => Call::Undo,
        CommentWrite::Redo => Call::Redo,
        CommentWrite::Post { .. } | CommentWrite::Reply { .. } | CommentWrite::Edit { .. } | CommentWrite::Attach { .. } => {
            return Err(vetoed(NOT_NAMED));
        }
    })
}

/// The edit of the post `post` read to say `comment`; its state stays as it is.
fn edit(post: &ReadPost, comment: CommentOwned) -> Result<Call, CommentError> {
    Ok(Call::Edit {
        post: post.item.id,
        read_at: post.version.0,
        text: text(comment.text)?,
        tags: tags(comment.tags)?,
    })
}

/// Whether `state` resolves the thread, or opens it again.
fn resolves(state: ThreadState) -> Result<bool, CommentError> {
    match state {
        ThreadState::Resolved => Ok(true),
        ThreadState::Reopened => Ok(false),
        ThreadState::Unknown(_) => Err(vetoed(NO_STATE)),
    }
}

fn text(text: String) -> Result<Text, CommentError> {
    MaxLen::new(text).map_err(|_| vetoed(TOO_LONG))
}

fn tags(tags: Vec<String>) -> Result<Tags, CommentError> {
    let tags: Result<Vec<_>, _> = tags.into_iter().map(MaxLen::new).collect();
    tags.ok().and_then(|tags| MaxLen::new(tags).ok()).ok_or_else(|| vetoed(TAGS_TOO_MANY))
}

/// A refusal the lane shows on its card.
fn vetoed(why: &'static str) -> CommentError {
    CommentError::Edit(EditError::Store(StoreError::Refused(Refused::Vetoed { why })))
}

/// The panel's side of the lane's writer: it sends the changes waiting, as the person at the window.
#[derive(Default)]
pub(crate) struct Sending {
    waiting: Waiting,
    calls: Started<()>,
    /// What the last change that failed came to, shown until the next one goes through.
    failed: Option<String>,
}

impl Sending {
    /// A writer of the lane over `commands`, as the person at the window; none when the session knows no person.
    pub(crate) fn outbox(&self, commands: &Commands) -> Option<Outbox> {
        let me = commands.actors().me(sw_actors::Connection::LOCAL).ok()?;
        Some(Outbox {
            actor: me.id,
            commands: commands.clone(),
            waiting: Arc::clone(&self.waiting),
        })
    }

    /// Sends what waits over `api`, when the panel has one, and shows the last failure above the timeline.
    pub(crate) fn frame(&mut self, ui: &mut egui::Ui, api: Option<&Api>) {
        if let Some(api) = api {
            self.pump(ui.ctx(), api);
        }
        if let Some(failed) = self.failed() {
            ve_theme::props::notice(ui, ve_theme::Tone::Crit, failed);
        }
    }

    /// Sends the changes waiting over `api` and takes the answers of those sent before; never blocks.
    fn pump(&mut self, ctx: &egui::Context, api: &Api) {
        let waiting: Vec<Call> = self.waiting.lock().unwrap_or_else(PoisonError::into_inner).drain(..).collect();
        for call in waiting {
            if self.calls.start(|| sw_panels::spawn(api, "timeline.comment", |caller| send(caller, call))).is_err() {
                self.failed = Some(format!("A comment change was not sent: {TOO_MANY}"));
            }
        }
        for done in self.calls.poll() {
            self.failed = done.err().map(|failure| format!("The comment change failed: {failure}"));
        }
        if !self.calls.is_empty() {
            ctx.request_repaint();
        }
    }

    /// What the last change that failed came to.
    pub(crate) fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }
}

/// Calls `call` on `api` as the person at the window.
fn send(api: sw_api::Caller, call: Call) -> impl Future<Output = Result<(), Failed>> + Send + 'static {
    async move {
        let cx = api.cx();
        let session = api.session();
        let done = match call {
            Call::Post { targets, text, tags } => session.threads().comment(&cx, targets, text, tags).await.map(drop),
            Call::Reply { root, text, state } => session.threads().reply(&cx, root, text, state).await.map(drop),
            Call::Edit { post, read_at, text, tags } => session.threads().edit(&cx, post, Some(read_at), text, tags).await,
            Call::Resolve { root, resolved } => session.threads().resolve(&cx, root, resolved).await.map(drop),
            Call::AddTargets { root, read_at, targets } => session.threads().add_targets(&cx, root, Some(read_at), targets).await,
            Call::RemoveTarget { root, read_at, index } => session.threads().remove_target(&cx, root, Some(read_at), index).await,
            Call::Delete(post) => session.threads().delete_items(&cx, MaxLen::new(vec![post]).expect("one post")).await,
            Call::Undo => session.history().undo(&cx).await,
            Call::Redo => session.history().redo(&cx).await,
        };
        done.map_err(Failed::from)
    }
}

#[cfg(test)]
mod tests {
    use super::{Drawings, beside_pieces, points_of, thinned};
    use sw_api::sw_api_types::eventfull_core::{AnchorOwned, DrawOn, DrawingOwned, ItemRef, OnOwned, Place, Point, ShapeOwned};
    use sw_api::sw_api_types::{RunId, SHAPE_PIECES_MAX, SHAPE_POINTS_MAX, TrackId};
    use sw_api::sw_session_api::TARGETS_MAX;
    use sw_capture::{ClockKey, Tick, TickSpan};

    const RUN: RunId = RunId { record: [1; 16], nonce: 0 };

    fn anchor(on: OnOwned) -> AnchorOwned {
        let span = TickSpan::new(Tick(0), Tick(10)).expect("in order");
        AnchorOwned { clock: ClockKey(0), run: None, place: Place::Span(span), on }
    }

    /// The item `ordinal` of the lane of `track`.
    fn item(track: TrackId, ordinal: u64) -> AnchorOwned {
        let first = ItemRef { run: RUN, track, ordinal };
        anchor(OnOwned::Items { first, count: 1, field: String::new() })
    }

    /// One lasso of as many points as each of `lens` says, numbered along it.
    fn lassos(lens: &[u16]) -> Drawings {
        let lasso = |len: &u16| {
            let shape = ShapeOwned::Lasso((0..*len).map(|k| Point { x: k, y: 0 }).collect());
            let drawing = DrawingOwned { on: DrawOn::Row, shape, colour: None, width: 1, values: None };
            (anchor(OnOwned::Track(TrackId(1))), drawing)
        };
        lens.iter().map(lasso).collect()
    }

    fn points(drawings: &Drawings) -> usize {
        drawings.iter().map(|(_, drawing)| points_of(&drawing.shape)).sum()
    }

    #[test]
    fn an_outline_at_the_limit_stays_as_drawn() {
        let drawn = lassos(&[1000, 24]);
        assert_eq!(thinned(drawn.clone()), drawn);
    }

    #[test]
    fn outlines_past_the_limit_lose_points_but_not_their_ends() {
        for lens in [&[1024, 5][..], &[700, 700], &[5000], &[60; SHAPE_PIECES_MAX]] {
            let sent = thinned(lassos(lens));
            assert!(points(&sent) <= SHAPE_POINTS_MAX, "{} of {lens:?}", points(&sent));
            for ((_, drawing), len) in sent.iter().zip(lens) {
                let ShapeOwned::Lasso(line) = &drawing.shape else {
                    panic!("still a lasso: {drawing:?}")
                };
                assert!(line.len() >= 3, "still closed: {line:?}");
                let ends = [line.first(), line.last()].map(|end| end.map(|end| end.x));
                assert_eq!(ends, [Some(0), Some(len - 1)]);
                assert!(line.is_sorted_by(|a, b| a.x < b.x), "in order, each once");
            }
        }
        assert_eq!(points(&thinned(lassos(&[1024, 5]))), SHAPE_POINTS_MAX, "no more than it must");
    }

    #[test]
    fn items_stay_beside_the_pieces_while_there_is_room() {
        let (lane, other) = (TrackId(1), TrackId(2));
        let anchors = [anchor(OnOwned::Track(lane)), item(lane, 3), item(other, 4)];
        let both = Some(vec![item(lane, 3), item(other, 4)]);
        assert_eq!(beside_pieces(&anchors, &[lane]), both, "the piece names the track");
        assert_eq!(beside_pieces(&anchors, &[lane; TARGETS_MAX - 2]), both, "at the limit");
        let one = Some(vec![item(other, 4)]);
        assert_eq!(beside_pieces(&anchors, &[lane; TARGETS_MAX - 1]), one, "the piece covers the items on its lane");
        assert_eq!(beside_pieces(&anchors, &[lane; TARGETS_MAX]), None, "no room for the other");
    }
}
