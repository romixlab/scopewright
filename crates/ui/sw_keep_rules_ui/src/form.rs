//! What the dialog of a keep rule holds while the person changes it, and a rule in words.

use sw_api::sw_session_api::{
    KEEP_AROUND_MAX, KEEP_KEPT_DEFAULT, KEEP_KIND_MAX, KEEP_WAIT_DEFAULT, KeepAroundOwned, KeepDisk, KeepFull, KeepHung, KeepItemsOwned,
    KeepRuleOwned,
};
use sw_api_types::TrackId;
use sw_api_types::ww_si::units::Byte;
use sw_api_types::ww_si::{Count, Nanos};
use ww_api::prelude::MaxLen;

/// The newest part a first rule holds: a minute.
pub(super) const AGE_FIRST: Nanos<i64> = Nanos::new(60_000_000_000);
/// The newest part once a size is asked for: 300 MiB.
pub(super) const BYTES_FIRST: Count<Byte, u64> = Count::new(300 << 20);
/// How much stays before and after an item at first: 10 ms.
const MARGIN_FIRST: Nanos<i64> = Nanos::new(10_000_000);

/// Which items a line of the form names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum What {
    Errors,
    /// Errors too.
    Warnings,
    Kind,
    Markers,
}

impl What {
    pub(super) const ALL: [Self; 4] = [Self::Errors, Self::Warnings, Self::Kind, Self::Markers];

    /// It in the list of choices.
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Errors => "Errors",
            Self::Warnings => "Errors and warnings",
            Self::Kind => "Items of a kind",
            Self::Markers => "Markers",
        }
    }
}

/// A line of the form: what the track is kept around.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Around {
    pub(super) what: What,
    /// The kind, for [What::Kind].
    pub(super) kind: String,
    pub(super) on: Option<TrackId>,
    pub(super) before: Nanos<i64>,
    pub(super) after: Nanos<i64>,
}

impl Around {
    /// A line for errors.
    pub(super) fn first() -> Self {
        Self {
            what: What::Errors,
            kind: String::new(),
            on: None,
            before: MARGIN_FIRST,
            after: MARGIN_FIRST,
        }
    }

    fn of(around: &KeepAroundOwned) -> Self {
        let (what, kind) = match &around.items {
            KeepItemsOwned::Errors => (What::Errors, String::new()),
            KeepItemsOwned::Warnings => (What::Warnings, String::new()),
            KeepItemsOwned::Kind(kind) => (What::Kind, kind.as_str().to_owned()),
            KeepItemsOwned::Markers => (What::Markers, String::new()),
            // of a newer version: the person names a kind before the rule is set again
            KeepItemsOwned::Unknown(_) => (What::Kind, String::new()),
        };
        Self {
            what,
            kind,
            on: around.on,
            before: around.before,
            after: around.after,
        }
    }

    fn asked(&self) -> Result<KeepAroundOwned, String> {
        let items = match self.what {
            What::Errors => KeepItemsOwned::Errors,
            What::Warnings => KeepItemsOwned::Warnings,
            What::Markers => KeepItemsOwned::Markers,
            What::Kind => {
                let kind = self.kind.trim();
                if kind.is_empty() {
                    return Err("Type the kind of the items, as their card names it".to_owned());
                }
                let kind = MaxLen::new(kind.to_owned()).map_err(|_long| format!("A kind has at most {KEEP_KIND_MAX} bytes"))?;
                KeepItemsOwned::Kind(kind)
            }
        };
        // a marker is on no track of a decoder
        let on = self.on.filter(|_| self.what != What::Markers);
        Ok(KeepAroundOwned { items, on, before: self.before, after: self.after })
    }
}

/// A rule as the dialog changes it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Form {
    pub(super) age: Option<Nanos<i64>>,
    pub(super) bytes: Option<Count<Byte, u64>>,
    pub(super) wait_max: Count<Byte, u64>,
    pub(super) kept_max: Count<Byte, u64>,
    pub(super) around: Vec<Around>,
    pub(super) hung: KeepHung,
    pub(super) full: KeepFull,
    pub(super) overview: bool,
    pub(super) disk: KeepDisk,
}

impl Form {
    pub(super) fn of(rule: &KeepRuleOwned) -> Self {
        Self {
            age: rule.age,
            bytes: rule.bytes,
            wait_max: rule.wait_max,
            kept_max: rule.kept_max,
            around: rule.around.iter().map(Around::of).collect(),
            hung: rule.hung,
            full: rule.full,
            overview: rule.overview,
            disk: rule.disk,
        }
    }

    /// The rule it stands for, or why it is none.
    pub(super) fn asked(&self) -> Result<KeepRuleOwned, String> {
        if self.age.is_none() && self.bytes.is_none() {
            return Err("Choose a time or a size that always stays".to_owned());
        }
        let around = self.around.iter().map(Around::asked).collect::<Result<Vec<_>, _>>()?;
        let around = MaxLen::new(around).map_err(|_more| format!("A rule names at most {KEEP_AROUND_MAX} kinds of items"))?;
        Ok(KeepRuleOwned {
            age: self.age,
            bytes: self.bytes,
            wait_max: self.wait_max,
            kept_max: self.kept_max,
            around,
            hung: self.hung,
            full: self.full,
            overview: self.overview,
            disk: self.disk,
        })
    }
}

/// What counts as an error, where `form` names errors or warnings: what the decoders attached, `readers`, mark as one.
pub(super) fn what_counts(form: &Form, readers: &[String]) -> Option<String> {
    let names = |what| form.around.iter().any(|around| around.what == what);
    let what = match (names(What::Errors), names(What::Warnings)) {
        (false, false) => return None,
        (true, false) => "An error",
        (_, true) => "An error or a warning",
    };
    Some(if readers.is_empty() {
        "No decoder is attached to this track, so nothing yields errors yet. Attach one, and the data around its errors stays.".to_owned()
    } else {
        format!("{what} is what a decoder attached to this track marks as one: {}.", readers.join(", "))
    })
}

/// What the disk holds of a track under the rule of `form`, in a project that `lies_in_file` or in memory.
pub(super) fn on_disk(form: &Form, lies_in_file: bool) -> &'static str {
    match (lies_in_file, form.disk) {
        (true, KeepDisk::Nothing) => {
            "This project lies in a file, so a rule that wants nothing on the disk has no effect: all of the track stays."
        }
        (true, KeepDisk::KeptWhileRecording) => {
            "This project lies in a file: only the kept parts go there while it records. The newest data is in RAM until the recording is saved or closed; a crash before that loses it. Only a Scopewright that knows of keep rules opens the file again, not an older one."
        }
        (true, _) => {
            "This project lies in a file: it holds the newest data and the kept parts, and what goes is deleted from the disk. Only a Scopewright that knows of keep rules opens the file again, not an older one."
        }
        (false, _) => {
            "This project lies in memory, so nothing is on the disk until you save it. Only a Scopewright that knows of keep rules opens that file, not an older one."
        }
    }
}

/// How much room a track under the rule of `form` takes at most, in memory or on the disk.
pub(super) fn room(form: &Form) -> String {
    let past = form.wait_max.saturating_add(form.kept_max);
    let Some(window) = form.bytes else {
        let past = bytes(past);
        return format!(
            "It takes what the track records in that time, plus what waits or is kept, {past} at most. Give a size too to limit it."
        );
    };
    let most = window.saturating_add(past).saturating_add(on_its_way(window));
    format!("It takes about {} at most, in memory or on the disk.", bytes(most))
}

/// What of a track may be past a newest part of `window` and on its way out: whole pieces go, a batch of them at once, and two are
/// not full or not gone yet.
fn on_its_way(window: Count<Byte, u64>) -> Count<Byte, u64> {
    /// The least and the most bytes of a piece in a file, as the store cuts them.
    const PIECE: (Count<Byte, u64>, Count<Byte, u64>) = (Count::new(1 << 20), Count::new(64 << 20));
    let piece = (window / 32).clamp(PIECE.0, PIECE.1);
    (window / 4).max(piece).saturating_add(piece * 2)
}

/// The rule the dialog offers for a track that has none: the newest minute, and 10 ms around each error.
pub(super) fn first() -> KeepRuleOwned {
    let form = Form {
        age: Some(AGE_FIRST),
        bytes: None,
        wait_max: KEEP_WAIT_DEFAULT,
        kept_max: KEEP_KEPT_DEFAULT,
        around: vec![Around::first()],
        hung: KeepHung::DropAndTell,
        full: KeepFull::KeepFirst,
        overview: true,
        disk: KeepDisk::KeptWhileRecording,
    };
    form.asked().expect("a time and one kind of items")
}

/// `rule` in a few words: the newest 60 s, and around errors.
pub(super) fn brief(rule: &KeepRuleOwned) -> String {
    let newest = match (rule.age, rule.bytes) {
        (Some(age), Some(size)) => format!("the newest {}, at most {}", secs(age), bytes(size)),
        (Some(age), None) => format!("the newest {}", secs(age)),
        (None, Some(size)) => format!("the newest {}", bytes(size)),
        (None, None) => "nothing".to_owned(),
    };
    let name = |around: &KeepAroundOwned| match &around.items {
        KeepItemsOwned::Errors => "errors".to_owned(),
        KeepItemsOwned::Warnings => "errors and warnings".to_owned(),
        KeepItemsOwned::Kind(kind) => kind.as_str().to_owned(),
        KeepItemsOwned::Markers => "markers".to_owned(),
        KeepItemsOwned::Unknown(_) => "items only a newer version knows".to_owned(),
    };
    let around: Vec<String> = rule.around.iter().map(name).collect();
    if around.is_empty() {
        newest
    } else {
        format!("{newest}, and around {}", around.join(", "))
    }
}

/// `time` in seconds.
pub(super) fn secs(time: Nanos<i64>) -> String {
    format!("{} s", time.get() as f64 / 1e9)
}

/// `size` in the unit that suits it.
pub(super) fn bytes(size: Count<Byte, u64>) -> String {
    const KIB: u64 = 1 << 10;
    match size.get() {
        n @ 0..KIB => format!("{n} B"),
        n if n < 10 * (KIB * KIB) => format!("{:.0} KiB", n as f64 / KIB as f64),
        n => format!("{:.0} MiB", n as f64 / (KIB * KIB) as f64),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_goes_through_the_form_unchanged() {
        let mut form = Form::of(&first());
        form.bytes = Some(Count::new(5));
        form.around.push(Around {
            what: What::Kind,
            kind: "0x50".to_owned(),
            on: Some(TrackId(4)),
            ..Around::first()
        });
        form.around.push(Around { what: What::Markers, ..Around::first() });
        form.around.push(Around { what: What::Warnings, ..Around::first() });
        let rule = form.asked().expect("a rule");
        assert_eq!(Form::of(&rule), form);
        assert_eq!(brief(&rule), "the newest 60 s, at most 5 B, and around errors, 0x50, markers, errors and warnings");
    }

    #[test]
    fn what_counts_as_an_error_names_the_decoders_or_that_there_is_none() {
        let mut form = Form::of(&first());
        let uart = ["decoder-1 UART".to_owned()];
        let told = what_counts(&form, &uart).expect("it names errors");
        assert_eq!(told, "An error is what a decoder attached to this track marks as one: decoder-1 UART.");
        assert!(what_counts(&form, &[]).expect("still").contains("nothing yields errors yet"));
        form.around[0].what = What::Warnings;
        assert!(what_counts(&form, &uart).expect("warnings").starts_with("An error or a warning"));
        form.around[0].what = What::Markers;
        assert_eq!(what_counts(&form, &[]), None, "a person sets markers");
    }

    #[test]
    fn the_room_it_takes_is_told_once_a_size_bounds_it() {
        let mut form = Form::of(&first());
        // 64 MiB wait at most, and 256 MiB are kept
        assert!(room(&form).contains("plus what waits or is kept, 320 MiB at most"), "{}", room(&form));
        form.bytes = Some(Count::new(320 << 20));
        // a batch of 80 MiB and two pieces of 10 MiB
        assert_eq!(room(&form), "It takes about 740 MiB at most, in memory or on the disk.");
        form.bytes = Some(Count::new(1 << 20));
        assert!(room(&form).contains("324 MiB"), "a piece has 1 MiB at least: {}", room(&form));
    }

    #[test]
    fn what_the_disk_holds_is_told_for_a_file_and_for_memory() {
        let mut form = Form::of(&first());
        assert!(on_disk(&form, false).contains("nothing is on the disk until you save it"));
        form.disk = KeepDisk::KeptWhileRecording;
        let told = on_disk(&form, true);
        assert!(told.contains("only the kept parts go there while it records"), "{told}");
        assert!(told.contains("a crash before that loses it") && told.contains("not an older one"), "{told}");
        form.disk = KeepDisk::Everything;
        let told = on_disk(&form, true);
        assert!(told.contains("the newest data and the kept parts") && told.contains("not an older one"), "{told}");
        form.disk = KeepDisk::Nothing;
        assert!(on_disk(&form, true).contains("has no effect"));
    }

    #[test]
    fn what_is_no_rule_says_why() {
        let no_bound = Form { age: None, ..Form::of(&first()) };
        assert!(no_bound.asked().expect_err("no bound").contains("time or a size"));
        let mut no_kind = Form::of(&first());
        no_kind.around[0].what = What::Kind;
        assert!(no_kind.asked().expect_err("no kind").contains("kind of the items"));
        let too_many = Form {
            around: vec![Around::first(); KEEP_AROUND_MAX + 1],
            ..Form::of(&first())
        };
        assert!(too_many.asked().expect_err("too many").contains("at most 8"));
    }

    #[test]
    fn sizes_read_in_a_unit_that_suits() {
        let told = [100, 64 << 10, 300 << 20].map(|size| bytes(Count::new(size)));
        assert_eq!(told, ["100 B", "64 KiB", "300 MiB"]);
    }
}
