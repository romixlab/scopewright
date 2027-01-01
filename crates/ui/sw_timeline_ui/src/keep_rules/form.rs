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
    Kind,
    Markers,
}

impl What {
    pub(super) const ALL: [Self; 3] = [Self::Errors, Self::Kind, Self::Markers];

    /// It in the list of choices.
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Errors => "Errors",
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
        let rule = form.asked().expect("a rule");
        assert_eq!(Form::of(&rule), form);
        assert_eq!(brief(&rule), "the newest 60 s, at most 5 B, and around errors, 0x50, markers");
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
