//! What one connector's talk said so far, and a frame read with it.

use crate::bits::objects;
use crate::frame::{Frame, Part};
use crate::parts::{Parts, Step};
use crate::request::{asked, place, vendor, wishes};
use crate::supply::{Side, abilities, supply};
use alloc::vec::Vec;
use sw_decode_api::Span;
use sw_items::pd::{
    PD_SUPPLIES_MAX, PdAbility, PdBody, PdClass, PdDirection, PdKind, PdPacket, PdPort, PdSupply, PdTaken, PdTrouble, PdWish,
};
use ww_api::prelude::{MaxLen, RefVec};
use ww_si::Bytes;

/// A frame as the device logged it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Heard<'a> {
    /// When.
    pub(crate) span: Span,
    /// The connector.
    pub(crate) port: PdPort,
    /// Which way it went.
    pub(crate) direction: PdDirection,
    /// Whom it was for.
    pub(crate) packet: Option<PdPacket>,
    /// It went out whole; one that did not changes nothing at the other side.
    pub(crate) delivered: bool,
    /// Its bytes.
    pub(crate) bytes: &'a [u8],
}

/// The lists of a message's body, which borrows them.
#[derive(Debug, Default)]
pub(crate) struct Lists {
    supplies: Vec<PdSupply>,
    abilities: Vec<PdAbility>,
    wishes: Vec<PdWish>,
    objects: Vec<u32>,
    data: Vec<u8>,
}

/// What a connector's talk said so far.
#[derive(Debug, Default)]
pub(crate) struct PortState {
    /// The source's last list, and which way it went.
    offers: Option<(PdDirection, Vec<PdSupply>)>,
    parts: Parts,
}

impl PortState {
    /// What `frame`, heard as `heard`, says. Its lists go into `lists`.
    pub(crate) fn read<'a>(&mut self, heard: &Heard<'_>, frame: &Frame<'_>, lists: &'a mut Lists) -> PdBody<'a> {
        if let Some(trouble) = frame.trouble() {
            return PdBody::Unreadable { trouble };
        }
        match frame.class {
            PdClass::Control => {
                if frame.kind == PdKind::SoftReset && heard.delivered {
                    self.parts.clear();
                }
                PdBody::Nothing
            }
            PdClass::Data => {
                lists.objects = objects(frame.rest);
                self.objects(heard, frame.kind, lists)
            }
            PdClass::Extended => self.extended(heard, frame, lists),
        }
    }

    /// The body of a message of the objects in `lists`.
    fn objects<'a>(&mut self, heard: &Heard<'_>, kind: PdKind, lists: &'a mut Lists) -> PdBody<'a> {
        match kind {
            PdKind::SourceCapabilities | PdKind::EprSourceCapabilities => self.supplies(heard, Side::Source, lists),
            PdKind::SinkCapabilities | PdKind::EprSinkCapabilities => self.supplies(heard, Side::Sink, lists),
            PdKind::Request | PdKind::EprRequest => self.request(heard, lists),
            PdKind::VendorDefined => {
                let lists: &'a Lists = lists;
                match lists.objects.split_first() {
                    Some((first, objects)) => PdBody::Vendor { vendor: vendor(*first), objects: list(objects) },
                    None => PdBody::Unreadable { trouble: PdTrouble::WrongLength },
                }
            }
            _ => PdBody::Objects { objects: list(&lists.objects) },
        }
    }

    /// A list of supplies; that of a source is kept for the requests after it.
    fn supplies<'a>(&mut self, heard: &Heard<'_>, side: Side, lists: &'a mut Lists) -> PdBody<'a> {
        if lists.objects.len() > PD_SUPPLIES_MAX {
            return PdBody::Unreadable { trouble: PdTrouble::TooLong };
        }
        lists.supplies = lists.objects.iter().map(|object| supply(*object)).collect();
        lists.abilities = lists.objects.first().map(|first| abilities(side, *first)).unwrap_or_default();
        if side == Side::Source && heard.delivered {
            self.offers = Some((heard.direction, lists.supplies.clone()));
        }
        let (supplies, abilities) = (list(&lists.supplies), list(&lists.abilities));
        match side {
            Side::Source => PdBody::Offer { supplies, abilities },
            Side::Sink => PdBody::Need { supplies, abilities },
        }
    }

    /// A request: one object, and in the extended range a copy of the offer it takes.
    fn request<'a>(&self, heard: &Heard<'_>, lists: &'a mut Lists) -> PdBody<'a> {
        let Some(object) = lists.objects.first().copied() else {
            return PdBody::Unreadable { trouble: PdTrouble::WrongLength };
        };
        let place = place(object);
        let copy = lists.objects.get(1).map(|copy| supply(*copy));
        let offer = match (self.offer(heard.direction, place), copy) {
            (PdTaken::NotHeard, Some(supply)) => PdTaken::Offer { supply },
            (offer, _) => offer,
        };
        lists.wishes = wishes(object);
        PdBody::Take {
            place,
            offer,
            asked: asked(object, offer),
            wishes: list(&lists.wishes),
        }
    }

    /// The offer at `place` of the list that a request going `direction` answers.
    fn offer(&self, direction: PdDirection, place: u8) -> PdTaken {
        let Some(index) = usize::from(place).checked_sub(1) else {
            return PdTaken::NoSuchOffer;
        };
        match &self.offers {
            Some((offered, supplies)) if *offered != direction => match supplies.get(index) {
                None | Some(PdSupply::Empty) => PdTaken::NoSuchOffer,
                Some(supply) => PdTaken::Offer { supply: *supply },
            },
            _ => PdTaken::NotHeard,
        }
    }

    /// A frame of an extended message: a part of it, or with the last part the whole.
    fn extended<'a>(&mut self, heard: &Heard<'_>, frame: &Frame<'_>, lists: &'a mut Lists) -> PdBody<'a> {
        let (part, size, data) = match frame.part() {
            Ok(Part::Data { part, size, data }) => (part, size, data),
            Ok(Part::Asked { part }) => return PdBody::PartAsked { part },
            Err(trouble) => return PdBody::Unreadable { trouble },
        };
        let more = PdBody::Part { part, size: Bytes::new(size) };
        if !heard.delivered {
            return more;
        }
        let way = (heard.direction, heard.packet, frame.header.sender);
        match self.parts.take(way, frame.kind, size, (part, data)) {
            Step::Missing => return PdBody::Unreadable { trouble: PdTrouble::PartMissing },
            Step::More => return more,
            Step::Whole(data) => lists.data = data.to_vec(),
        }
        if matches!(frame.kind, PdKind::EprSourceCapabilities | PdKind::EprSinkCapabilities) {
            lists.objects = objects(&lists.data);
            return self.objects(heard, frame.kind, lists);
        }
        PdBody::Data { data: list(&lists.data) }
    }
}

/// `items` as a list of an item; its callers keep to the list's limit.
pub(crate) fn list<T, const N: usize>(items: &[T]) -> MaxLen<RefVec<'_, T>, N> {
    MaxLen::new_unchecked(RefVec::Slice { slice: items })
}
