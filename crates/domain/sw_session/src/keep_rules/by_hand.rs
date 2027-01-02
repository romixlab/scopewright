//! What a person or an agent keeps past the newest part of the tracks under a rule, and lets go again (REC-27).

use crate::items::{Editor, ItemError};
use crate::tapes::Tapes;
use eventfull_view::keep::window_edge;
use std::collections::BTreeMap;
use sw_api_types::eventfull_core::{EntryRef, KeptSpan};
use sw_api_types::{LookupError, RunId, TrackId};
use sw_capture::eventfull_store::Store;
use sw_capture::{Tick, TickSpan};

impl Tapes {
    /// Keeps all that the newest part of each track recorded under a rule holds now, for `by`: an entry for each recording, which
    /// one undo takes back. `None` when no rule is at work, and no entry where nothing is recorded yet.
    ///
    /// # Errors
    ///
    /// The first refusal of the store; the recordings before it keep theirs.
    pub fn keep_recent(&mut self, by: Editor<'_>) -> Result<Option<Vec<EntryRef>>, ItemError> {
        let mut is_at_work = false;
        let mut of_runs: BTreeMap<RunId, Vec<KeptSpan>> = BTreeMap::new();
        for track in self.keep_rules().into_keys() {
            let Some(run) = self.keep_runs(track).pop() else { continue };
            is_at_work = true;
            if let Some(span) = self.newest_part(run, track)? {
                of_runs.entry(run).or_default().push(KeptSpan { track, span });
            }
        }
        if !is_at_work {
            return Ok(None);
        }
        let actor = self.writes_as(by);
        let mut made = Vec::new();
        for (run, spans) in of_runs {
            let entry = self.captures().store().keep_by_hand(Some(actor), run, &spans).map_err(ItemError::Store)?;
            made.extend(entry);
        }
        for entry in &made {
            self.note_kept(*entry);
        }
        Ok(Some(made))
    }

    /// What the newest part of `track` of `run` holds now, on the clock of the track; `None` while nothing is recorded.
    fn newest_part(&self, run: RunId, track: TrackId) -> Result<Option<TickSpan>, ItemError> {
        let store = self.captures().store();
        let Some((edge, newest)) = edge_and_newest(store, (run, track)) else {
            return Ok(None);
        };
        let from = match edge {
            Some(edge) => edge,
            // a part with a size alone that nothing left yet holds all there is
            None => self.start_of(run)?,
        };
        Ok(TickSpan::new(from, Tick(newest.0.saturating_add(1))))
    }

    /// When `run` began, on its own clock.
    fn start_of(&self, run: RunId) -> Result<Tick, ItemError> {
        let place = self.captures().place_of(run).map_err(|error| ItemError::Tape(crate::TapeError::Capture(error)))?;
        let start = self.run(run).map(|(_, held)| held.start().raw());
        let on_run = start.zip(place).map(|(start, place)| start.saturating_sub(place.shift.0));
        Ok(Tick(on_run.unwrap_or(i64::MIN)))
    }

    /// Lets the kept stretch `entry` go for `by`: its data goes as any other past the newest part. An undo of the entry made holds
    /// again what did not go by then.
    ///
    /// # Errors
    ///
    /// [ItemError::Lookup] for no stretch that is kept now, and whatever the store refuses the entry for.
    pub fn let_go(&mut self, by: Editor<'_>, entry: EntryRef) -> Result<EntryRef, ItemError> {
        let unknown = || ItemError::Lookup(LookupError::UnknownEntry);
        let EntryRef::Fact(of) = entry else { return Err(unknown()) };
        let kept = self.captures().store().kept_stretch(of);
        if !kept.is_some_and(|kept| kept.held) {
            return Err(unknown());
        }
        let actor = self.writes_as(by);
        let made = self.captures().store().hold_kept(Some(actor), of, false).map_err(ItemError::Store)?;
        self.note_kept(made);
        Ok(made)
    }

    /// Counts `entry` among the unsaved changes, where it is one of the project.
    fn note_kept(&mut self, entry: EntryRef) {
        if let EntryRef::Project(entry) = entry {
            self.note_unsaved(entry);
        }
    }
}

/// Where the window of the rule of the track `at` ends, if it ends anywhere yet, and how far the track is recorded.
fn edge_and_newest(store: &Store, at: (RunId, TrackId)) -> Option<(Option<Tick>, Tick)> {
    let (run, track) = at;
    let rule = store.keep_rule(at)?;
    let described = store.described(run).ok()?;
    let def = described.track_by_id(track)?;
    let clock = described.clocks.get(&def.clock.get())?;
    let covered = store.covered_of(run, track, store.clock_names().name(run, clock.key()));
    let newest = covered.max(store.newest_start(run, track).ok().flatten())?;
    Some((window_edge(&rule.window, clock, Some(newest), store.rule_gone_to(at)), newest))
}
