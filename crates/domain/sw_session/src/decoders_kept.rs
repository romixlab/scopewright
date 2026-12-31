//! The decoders a project keeps attached (DEC-12): user items of the project. Each change is an entry of the actor who made it,
//! and undoes like one.
//!
//! A project may come from anyone: what does not read, names a file outside the project or is over a limit is left out with a
//! reason, and stays in the project as it is.

use crate::item::{item, put_payload};
use crate::items::{Editor, ItemError, edit_call};
use crate::tape_error::TapeError;
use crate::tapes::Tapes;
use std::collections::BTreeMap;
use sw_api_types::eventfull_core::{DeleteItem, EntryRef, ItemEditOwned, ProjectState, TypedItemOwned};
use sw_api_types::{DataRoot, LookupError};
use sw_items::ITEMS_CRATE;
use sw_items::attached_decoder::{self, ATTACHED_DECODER_PATH, AttachedDecoderOwned, KeptDecoderOwned};
use ww_api::prelude::SerializeShrinkWrapOwned as _;
use ww_si::Count;
use ww_si::units::Item;

/// Most decoders of a project that are attached when it opens.
pub const KEPT_DECODERS_MAX: usize = 32;

/// Most items of decoders looked at in a project: a person never sees more left out by name.
const ITEMS_READ_MAX: Count<Item, u32> = Count::new(1024);

/// Why a decoder of a project is left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecoderLeftOut {
    /// It does not read: it is damaged, or a later version wrote it.
    Unreadable,
    /// It is made from a file whose place is not one of the project's files.
    OutsideProject,
    /// One before it has its number.
    SameNumber,
    /// The project has [KEPT_DECODERS_MAX] before it.
    TooMany,
}

impl core::fmt::Display for DecoderLeftOut {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Unreadable => "it cannot be read",
            Self::OutsideProject => "its file is not in the project",
            Self::SameNumber => "another decoder has its number",
            Self::TooMany => "the project has too many decoders",
        })
    }
}

/// The decoders a project keeps attached.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DecodersKept {
    /// The decoders with the item of each, by number; each number once.
    pub decoders: BTreeMap<u32, (EntryRef, AttachedDecoderOwned)>,
    /// The items left out, which stay in the project.
    pub left_out: Vec<(EntryRef, DecoderLeftOut)>,
}

impl Tapes {
    /// The decoders the project keeps attached.
    pub fn decoders_kept(&self) -> DecodersKept {
        let store = self.captures().store();
        let project = store.project();
        kept_in(&project.state())
    }

    /// Whether the project keeps a decoder, readable or not.
    pub(crate) fn keeps_decoders(&self) -> bool {
        let store = self.captures().store();
        store.project().user_items().iter().any(|(item, _)| is_kept(&item.payload))
    }

    /// Keeps `decoders`, each in place of the one of its number, as one entry. None when the project has them all so already.
    ///
    /// # Errors
    ///
    /// Whatever the store refuses the entry for.
    pub fn keep_decoders(&mut self, by: Editor<'_>, decoders: &[AttachedDecoderOwned]) -> Result<Option<EntryRef>, ItemError> {
        let had = self.decoders_kept().decoders;
        let is_new = |one: &&AttachedDecoderOwned| had.get(&one.number).is_none_or(|(_, kept)| kept != *one);
        let payloads = decoders.iter().filter(is_new).map(|one| Ok((one.number, payload(one)?)));
        let payloads = payloads.collect::<Result<Vec<_>, ItemError>>()?;
        if payloads.is_empty() {
            return Ok(None);
        }
        self.edit(by, |_, at| {
            let edits = payloads.into_iter().enumerate().map(|(k, (number, payload))| {
                let id = match had.get(&number) {
                    Some((id, _)) => *id,
                    None => at.item_id(k).ok_or(ItemError::ItemIds)?,
                };
                Ok(ItemEditOwned::Put(item(id, payload)))
            });
            edit_call(edits.collect::<Result<_, ItemError>>()?)
        })
        .map(Some)
    }

    /// Keeps `decoders` as the app's own entries, for those it attached by itself: nobody's undo takes them back.
    ///
    /// # Errors
    ///
    /// Whatever the store refuses an entry for.
    pub fn keep_decoders_as_app(&self, decoders: &[AttachedDecoderOwned]) -> Result<(), TapeError> {
        let had = self.decoders_kept().decoders;
        for one in decoders {
            let (id, kept) = had.get(&one.number).map(|(id, kept)| (*id, kept)).unzip();
            if kept != Some(one) {
                let value = one.to_ww_bytes_owned().map_err(TapeError::Encode)?;
                put_payload(self.captures(), id, typed(value))?;
            }
        }
        Ok(())
    }

    /// Keeps the decoder of `number` no longer.
    ///
    /// # Errors
    ///
    /// [LookupError::UnknownEntry] when the project does not keep it, and whatever the store refuses the entry for.
    pub fn forget_decoder(&mut self, by: Editor<'_>, number: u32) -> Result<EntryRef, ItemError> {
        self.edit(by, |model, _at| {
            let kept = kept_in(&model.state).decoders;
            let (id, _) = kept.get(&number).ok_or(ItemError::Lookup(LookupError::UnknownEntry))?;
            edit_call(vec![ItemEditOwned::Delete(DeleteItem { id: *id })])
        })
    }
}

fn payload(decoder: &AttachedDecoderOwned) -> Result<TypedItemOwned, ItemError> {
    let value = decoder.to_ww_bytes_owned().map_err(ItemError::Encode)?;
    Ok(typed(value))
}

fn typed(value: Vec<u8>) -> TypedItemOwned {
    TypedItemOwned { ty: sw_items::type_ref_owned(ATTACHED_DECODER_PATH), value }
}

fn is_kept(payload: &TypedItemOwned) -> bool {
    payload.ty.krate.crate_id == ITEMS_CRATE && payload.ty.path == ATTACHED_DECODER_PATH
}

/// The decoders the project of `state` keeps; of two with a number the older item has it.
fn kept_in(state: &ProjectState) -> DecodersKept {
    let mut kept = DecodersKept::default();
    let items = state.items.iter().filter(|(_, item)| is_kept(&item.payload));
    for (id, item) in items.take(ITEMS_READ_MAX.get() as usize) {
        let TypedItemOwned { ty, value } = &item.payload;
        let read = attached_decoder::read(&ty.krate.crate_id, &ty.path, value).ok_or(DecoderLeftOut::Unreadable);
        match read.and_then(|decoder| taken(&kept.decoders, decoder)) {
            Ok(decoder) => {
                kept.decoders.insert(decoder.number, (*id, decoder));
            }
            Err(why) => kept.left_out.push((*id, why)),
        }
    }
    kept
}

/// `decoder`, when it may stand beside those of `had`.
fn taken(
    had: &BTreeMap<u32, (EntryRef, AttachedDecoderOwned)>,
    decoder: AttachedDecoderOwned,
) -> Result<AttachedDecoderOwned, DecoderLeftOut> {
    if !is_inside(&decoder) {
        return Err(DecoderLeftOut::OutsideProject);
    }
    if had.contains_key(&decoder.number) {
        return Err(DecoderLeftOut::SameNumber);
    }
    if had.len() >= KEPT_DECODERS_MAX {
        return Err(DecoderLeftOut::TooMany);
    }
    Ok(decoder)
}

/// Whether the file `decoder` is made from, if any, lies among the files of the project.
fn is_inside(decoder: &AttachedDecoderOwned) -> bool {
    let KeptDecoderOwned::File { file, .. } = &decoder.decoder else {
        return true;
    };
    let is_name = |part: &str| part != "." && part != ".." && !part.contains(['\\', '\0']);
    matches!(DataRoot::split(file), Some((DataRoot::Files, rest)) if rest.split('/').all(is_name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{at, clock, doer};
    use std::path::Path;
    use sw_api_types::ActorId;
    use sw_capture::Captures;
    use sw_items::attached_decoder::{KeptSourceOwned, KeptTypeOwned};
    use ww_api::prelude::MaxLen;

    const ANNA: ActorId = ActorId(1);

    fn tapes() -> Tapes {
        Tapes::new(Captures::in_memory(clock([7; 16])).expect("a store in memory"), [7; 16])
    }

    fn on(path: &Path, session: u8) -> Tapes {
        let captures = Captures::open(path, u64::from(session), clock([session; 16])).expect("a project file");
        Tapes::stored(captures, [session; 16]).expect("the stored tapes")
    }

    fn by() -> Editor<'static> {
        Editor { actor: ANNA, doer: doer("someone"), now: at(100) }
    }

    fn text<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
        MaxLen::new(text.to_owned()).expect("short")
    }

    fn list<T, const MAX: usize>(list: Vec<T>) -> MaxLen<Vec<T>, MAX> {
        MaxLen::new(list).expect("a few")
    }

    fn of_file(number: u32, file: &str) -> AttachedDecoderOwned {
        let item = KeptTypeOwned { krate: text("sw_items"), path: text("CanFrame") };
        AttachedDecoderOwned {
            number,
            decoder: KeptDecoderOwned::File { file: text(file), lanes: list(Vec::new()) },
            name: text("engine"),
            sources: list(vec![KeptSourceOwned { role: text("can0"), path: text("frames"), item }]),
            lines: list(Vec::new()),
            outputs: list(Vec::new()),
        }
    }

    fn numbers(tapes: &Tapes) -> Vec<u32> {
        tapes.decoders_kept().decoders.into_keys().collect()
    }

    fn left_out(tapes: &Tapes) -> Vec<DecoderLeftOut> {
        tapes.decoders_kept().left_out.into_iter().map(|(_, why)| why).collect()
    }

    /// Puts an item of the type with the bytes `value`, as a damaged project may hold.
    fn put_raw(tapes: &mut Tapes, value: Vec<u8>) {
        let payload = TypedItemOwned { ty: sw_items::type_ref_owned(ATTACHED_DECODER_PATH), value };
        let put = |at: EntryRef| edit_call(vec![ItemEditOwned::Put(item(at.item_id(0).expect("room"), payload))]);
        tapes.edit(by(), |_, at| put(at)).expect("put");
    }

    #[test]
    fn a_decoder_opens_again_with_the_project() {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let path = folder.path().join("bench.wwt");
        let mut tapes = on(&path, 1);
        assert!(!tapes.holds_something());
        let both = [of_file(1, "files/a.dbc"), of_file(2, "files/b.dbc")];
        tapes.keep_decoders(by(), &both).expect("kept").expect("an entry");
        assert!(tapes.unstored(), "an attachment is an unsaved change");
        assert!(tapes.holds_something(), "a session with a decoder alone is not empty");
        assert_eq!(tapes.keep_decoders(by(), &both).expect("nothing to do"), None);
        drop(tapes);
        let kept = on(&path, 2).decoders_kept();
        assert_eq!(kept.decoders.into_values().map(|(_, one)| one).collect::<Vec<_>>(), both);
        assert_eq!(kept.left_out, []);
    }

    #[test]
    fn one_changed_keeps_its_item_and_one_forgotten_goes() {
        let mut tapes = tapes();
        tapes.keep_decoders(by(), &[of_file(1, "files/a.dbc")]).expect("kept");
        let id = tapes.decoders_kept().decoders[&1].0;
        tapes.keep_decoders(by(), &[of_file(1, "files/b.dbc")]).expect("changed");
        assert_eq!(tapes.decoders_kept().decoders[&1], (id, of_file(1, "files/b.dbc")));
        tapes.forget_decoder(by(), 1).expect("forgotten");
        assert_eq!(numbers(&tapes), [0_u32; 0]);
        assert!(tapes.forget_decoder(by(), 1).is_err(), "it is gone");
    }

    #[test]
    fn a_file_outside_the_project_is_left_out() {
        let outside = [
            "/etc/engine.dbc",
            "files/../../engine.dbc",
            "files/..\\engine.dbc",
            "scripts/engine.dbc",
            "C:\\engine.dbc",
            "files/",
        ];
        for path in outside {
            let mut tapes = tapes();
            tapes.keep_decoders(by(), &[of_file(1, path), of_file(2, "files/a.dbc")]).expect("kept");
            assert_eq!((numbers(&tapes), left_out(&tapes)), (vec![2], vec![DecoderLeftOut::OutsideProject]), "{path}");
        }
    }

    #[test]
    fn damaged_double_and_too_many_ones_are_left_out() {
        let mut tapes = tapes();
        put_raw(&mut tapes, vec![0xff; 7]);
        put_raw(&mut tapes, Vec::new());
        for _ in 0..2 {
            put_raw(&mut tapes, of_file(1, "files/a.dbc").to_ww_bytes_owned().expect("encodes"));
        }
        let most = u32::try_from(KEPT_DECODERS_MAX).expect("a few");
        for number in 2..=most + 1 {
            put_raw(&mut tapes, of_file(number, "files/a.dbc").to_ww_bytes_owned().expect("encodes"));
        }
        assert_eq!(numbers(&tapes), (1..=most).collect::<Vec<_>>());
        let whys = [
            DecoderLeftOut::Unreadable,
            DecoderLeftOut::Unreadable,
            DecoderLeftOut::SameNumber,
            DecoderLeftOut::TooMany,
        ];
        assert_eq!(left_out(&tapes), whys);
    }
}
