//! Changes of a bank as items: their order, their places across chunks, what they say, and the levels held at a time.

use crate::{ALL_TIME, ItemDecoder, PlacedItem, TrackReader, TrackSource};
use core::ops::Range;
use eventfull_core::{RunId, TrackId};
use eventfull_store::describe::track_def_id;
use eventfull_store::{BankOptions, BankWriter};
use sw_capture::{Capture, Captures, ClockPlace, Tick};
use sw_describe::Describers;
use sw_session_clock::SessionClock;
use ww_api::prelude::UNib32;
use ww_si::Count;
use ww_tape::bank::{LevelsDefOwned, ScopeDefOwned, SignalDefOwned, SignalLevels, SignalNameOwned, ValueNameOwned, ValueNamesOwned};
use ww_tape::levels::{GapCause, Planes};
use ww_tape::{ItemsOwned, Segment, TrackDefOwned, TrackKindOwned, TrackNum, TrackRepeat, track_key};

/// A clock of one wire in the scope `top`, and a bus of eight wires whose value 2 is called `RUN`.
fn levels() -> LevelsDefOwned {
    let signal = |width, value_names| SignalDefOwned {
        width: UNib32(width),
        levels: SignalLevels::Four,
        type_name: String::new(),
        value_names: UNib32(value_names),
    };
    let named = |signal, name: &str| SignalNameOwned {
        signal: UNib32(signal),
        scope: UNib32(1),
        name: name.to_owned(),
        range: None,
    };
    LevelsDefOwned {
        signals: vec![signal(1, 0), signal(8, 1)],
        scopes: vec![ScopeDefOwned {
            parent: UNib32(0),
            name: "top".to_owned(),
            kind: "module".to_owned(),
        }],
        names: vec![named(0, "clk"), named(1, "state")],
        value_names: vec![ValueNamesOwned {
            names: vec![ValueNameOwned { levels: "00000010".to_owned(), name: "RUN".to_owned() }],
        }],
        early: 0,
    }
}

struct Bank {
    captures: Captures,
    capture: Capture,
    def: TrackDefOwned,
    writer: BankWriter,
}

impl Bank {
    fn new() -> Self {
        let captures = Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
        let mut capture = captures.begin(1).expect("a run");
        let (writer, clock) = capture.writer();
        let def = TrackDefOwned {
            number: TrackNum::new(1),
            key: track_key(1, &[Segment::Name("bank")]),
            clock,
            dimensions: Vec::new(),
            items: ItemsOwned::RawBytes,
            label: "bank".into(),
            repeat: TrackRepeat::Stream,
            kind: TrackKindOwned::Levels(levels()),
            owner: [0; 32],
            relations: Vec::new(),
            defined_twice: false,
        };
        let writer = writer.add_bank_track(&def, Tick(0), BankOptions::default()).expect("a bank");
        Self { captures, capture, def, writer }
    }

    fn set(&mut self, at: i64, signal: u32, value: u64) {
        self.writer.push_word(signal, Tick(at), value).expect("in order");
    }

    fn hold(&mut self, to: i64) {
        self.writer.advance(Tick(to)).expect("in order");
    }

    fn track(&self) -> TrackId {
        track_def_id(&self.def)
    }

    fn source(&self) -> TrackSource {
        let run: RunId = self.capture.id();
        let held = self.captures.store().read_relations(run).expect("the run reads");
        TrackSource::Stored { run, held: Box::new(held) }
    }

    fn decoder(&self) -> ItemDecoder {
        ItemDecoder::of_def(&self.def, None, None, &Describers::default())
    }

    /// The items of `range` as start, place among those of its start, and line.
    fn told(&self, range: &Range<Tick>) -> Vec<(i64, u64, String)> {
        let (source, decoder) = (self.source(), self.decoder());
        let reader = self.reader(&source);
        let items = reader.items(range).expect("the bank reads");
        let items = items.map(|item| item.expect("the change reads"));
        items.map(|item: PlacedItem| (item.start.0, item.nth, decoder.decode(&item).line())).collect()
    }

    fn reader<'s>(&self, source: &'s TrackSource) -> TrackReader<'s> {
        let reader = TrackReader::open(source, self.track(), ClockPlace::SESSION, 10).expect("the bank opens");
        reader.expect("the run has the bank")
    }

    /// Two chunks, then changes no chunk has: the clock every 10 ticks, the bus at 10 and 30.
    fn filled() -> Self {
        let mut bank = Self::new();
        bank.set(0, 0, 0);
        bank.set(0, 1, 1);
        bank.set(10, 0, 1);
        bank.set(10, 1, 2);
        bank.hold(15);
        bank.writer.seal().expect("a chunk");
        bank.set(20, 0, 0);
        bank.hold(25);
        bank.writer.seal().expect("a chunk");
        bank.set(30, 1, 0xA5);
        bank.set(30, 0, 1);
        bank.hold(40);
        bank
    }
}

const ALL: [(i64, u64, &str); 7] = [
    (0, 0, "top.clk=0"),
    (0, 1, "top.state=0x01"),
    (10, 0, "top.clk=1"),
    (10, 1, "top.state=RUN"),
    (20, 0, "top.clk=0"),
    (30, 0, "top.clk=1"),
    (30, 1, "top.state=0xA5"),
];

fn owned(items: &[(i64, u64, &str)]) -> Vec<(i64, u64, String)> {
    items.iter().map(|(at, nth, line)| (*at, *nth, (*line).to_owned())).collect()
}

#[test]
fn the_changes_of_all_signals_come_in_order_of_time_across_chunks_and_open_ones() {
    let bank = Bank::filled();
    assert_eq!(bank.told(&ALL_TIME), owned(&ALL));
    assert_eq!(bank.told(&(Tick(10)..Tick(30))), owned(&ALL[2..5]));
    assert_eq!(bank.told(&(Tick(11)..Tick(20))), owned(&[]));
}

#[test]
fn a_change_is_found_by_its_place_and_by_its_lasting_name() {
    let bank = Bank::filled();
    let source = bank.source();
    let reader = bank.reader(&source);
    assert_eq!(reader.count(&ALL_TIME).expect("it reads"), Count::new(7));
    for (at, nth, line) in ALL {
        let item = reader.item(Tick(at), nth).expect("it reads").expect("the change is there");
        assert_eq!(bank.decoder().decode(&item).line(), line);
        let name = item.lasting.expect("a change told of is final");
        assert_eq!(reader.named(name).expect("it reads"), Some(item));
    }
    let last = reader.last_at(Tick(29)).expect("it reads").expect("a change before");
    assert_eq!((last.start, last.nth), (Tick(20), 0));
}

#[test]
fn a_level_said_anew_behind_lost_data_is_told_and_one_that_holds_on_is_not() {
    let mut bank = Bank::filled();
    bank.writer.seal().expect("a chunk");
    bank.hold(45);
    bank.writer.seal().expect("a chunk in which nothing changes");
    bank.writer.restart(Tick(60), GapCause::LOST).expect("later");
    bank.set(60, 0, 1);
    let behind = [(60, 0, "top.clk=1"), (70, 0, "top.clk=0"), (70, 1, "top.state=RUN")];
    bank.set(70, 0, 0);
    bank.set(70, 1, 2);
    bank.hold(80);
    let told = owned(&[&ALL[..], &behind[..]].concat());
    assert_eq!(bank.told(&ALL_TIME), told, "changes no chunk has");
    assert_eq!(bank.told(&(Tick(40)..Tick(60))), owned(&[]), "no chunk repeats what holds on");
    bank.writer.seal().expect("a chunk");
    assert_eq!(bank.told(&ALL_TIME), told);
    let source = bank.source();
    let reader = bank.reader(&source);
    for item in reader.items(&ALL_TIME).expect("it reads").map(|item| item.expect("it reads")) {
        let name = item.lasting.expect("a change told of is final");
        assert_eq!(reader.named(name).expect("it reads"), Some(item), "its name leads back to it");
    }
}

#[test]
fn a_change_no_writer_vouched_for_is_not_told() {
    let mut bank = Bank::new();
    bank.set(0, 0, 1);
    bank.hold(5);
    bank.set(7, 0, 0);
    assert_eq!(bank.told(&ALL_TIME), owned(&[(0, 0, "top.clk=1")]));
}

#[test]
fn a_change_is_of_the_type_of_its_signal_and_has_its_value_bits_and_number() {
    let bank = Bank::filled();
    let source = bank.source();
    let item = bank.reader(&source).item(Tick(10), 1).expect("it reads").expect("the change is there");
    let decoder = bank.decoder();
    let value = decoder.decode(&item);
    assert_eq!(value.type_name(), "top.state");
    let fields: Vec<_> = value.fields().iter().map(|field| (field.name.clone(), field.text())).collect();
    let fields: Vec<_> = fields.iter().map(|(name, text)| (name.as_str(), text.as_str())).collect();
    assert_eq!(
        fields,
        [
            ("signal", "top.state"),
            ("value", "0x02"),
            ("bits", "00000010"),
            ("number", "2"),
            ("name", "RUN")
        ]
    );
}

#[test]
fn each_signal_has_its_level_at_a_time_and_none_in_a_gap() {
    let mut bank = Bank::filled();
    bank.writer.gap(1, Tick(50), GapCause::NOT_RECORDED).expect("in order");
    bank.hold(60);
    let (source, decoder) = (bank.source(), bank.decoder());
    let reader = bank.reader(&source);
    let held = |at| -> Vec<String> {
        let held = reader.held_signals(Tick(at), Count::new(64)).expect("it reads");
        held.iter().map(|item| decoder.decode(item).line()).collect()
    };
    assert_eq!(held(5), ["top.clk=0", "top.state=0x01"]);
    assert_eq!(held(22), ["top.clk=0", "top.state=RUN"], "the bus holds from the chunk before");
    assert_eq!(held(35), ["top.clk=1", "top.state=0xA5"], "changes no chunk has");
    assert_eq!(held(55), ["top.clk=1"], "nothing was recorded of the bus");
    assert_eq!(held(-1), Vec::<String>::new());
}

#[test]
fn a_level_that_is_not_known_is_its_letters() {
    let mut bank = Bank::new();
    let levels = Planes {
        value: &[0b0000_0110],
        other: Some(&[0b0000_0100]),
        strength: None,
    };
    bank.writer.push(1, &[3], levels).expect("in order");
    bank.hold(5);
    assert_eq!(bank.told(&ALL_TIME), owned(&[(3, 0, "top.state=00000X10")]));
}

#[test]
fn the_wires_of_each_signal_come_part_by_part_with_what_held_and_what_was_lost() {
    let mut bank = Bank::filled();
    bank.writer.gap(1, Tick(50), GapCause::LOST).expect("in order");
    bank.hold(60);
    let source = bank.source();
    let reader = bank.reader(&source);
    assert_eq!(reader.signals_known_to(), Some(Tick(60)));
    let part = |part| -> Vec<(i64, u32, String)> {
        let steps = reader.signal_steps(Count::new(part)).expect("it reads").expect("the bank has the part");
        let letter = |wire: &Option<bool>| wire.map_or('?', |is_high| if is_high { '1' } else { '0' });
        steps
            .iter()
            .map(|step| (step.at.0, step.signal.get(), step.wires().iter().rev().map(letter).collect()))
            .collect()
    };
    let of = |steps: &[(i64, u32, &str)]| -> Vec<(i64, u32, String)> {
        steps.iter().map(|(at, signal, wires)| (*at, *signal, (*wires).to_owned())).collect()
    };
    let second = [(15, 0, "1"), (15, 1, "00000010"), (20, 0, "0")];
    assert_eq!(part(1), of(&second), "a part begins with what held before it");
    let third = [
        (25, 0, "0"),
        (25, 1, "00000010"),
        (30, 0, "1"),
        (30, 1, "10100101"),
        (50, 1, "????????"),
    ];
    assert_eq!(part(2), of(&third), "the changes no chunk has, and where a signal was lost");
    assert_eq!(reader.signal_steps(Count::new(3)).expect("it reads"), None);
}
