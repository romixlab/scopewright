//! Filters built by hand over items made of names and values.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use sw_filter::{Asks, Builder, COMPARISONS_MAX, Compare, Evaluate, Filter, Held, Kind, Literal, Named, Span, Test, Value};
use ww_si::Bytes;

/// The filter of one check.
fn one(name: &str, kind: Kind, asks: Asks) -> Filter {
    let mut built = Builder::default();
    let test = built.check(name, Named::Field(kind), asks);
    built.build(test)
}

fn passes(filter: &Filter, item: &[(&str, Value<'_>)]) -> bool {
    let mut found = filter.found();
    for (name, value) in item {
        found.named(name, value);
    }
    filter.holds(&found)
}

#[test]
fn whole_and_broken_numbers_compare_with_each_other() {
    let over = one("speed", Kind::Real, Asks::Is(Compare::Greater, Literal::Whole(3000)));
    assert!(passes(&over, &[("speed", Value::Real(3000.5))]));
    assert!(!passes(&over, &[("speed", Value::Whole(3000))]));
    let half = Asks::Is(Compare::Less, Literal::real(0.5).expect("finite"));
    assert!(passes(&one("load", Kind::Any, half), &[("load", Value::Whole(-1))]));
    assert_eq!(Literal::real(f64::NAN), None);
}

#[test]
fn a_field_an_item_lacks_passes_no_comparison() {
    let unequal = one("id", Kind::Natural, Asks::Is(Compare::Unequal, Literal::Whole(1)));
    assert!(!passes(&unequal, &[]));
    assert!(passes(&unequal, &[("id", Value::Whole(2))]));
    // a name of two fields is unequal where both are
    assert!(!passes(&unequal, &[("id", Value::Whole(2)), ("id", Value::Whole(1))]));
}

#[test]
fn what_was_found_is_forgotten_for_the_next_item() {
    let filter = one("id", Kind::Natural, Asks::Is(Compare::Equal, Literal::Whole(1)));
    let mut found = filter.found();
    found.named("id", &Value::Whole(1));
    assert!(filter.holds(&found));
    found.clear();
    found.named("id", &Value::Whole(2));
    assert!(!filter.holds(&found));
}

#[test]
fn a_plain_range_of_one_number_is_told_as_one() {
    let range = |kind, asks| one("id", kind, asks).range().map(|range| (range.above, range.below));
    assert_eq!(range(Kind::Natural, Asks::Is(Compare::Equal, Literal::Whole(5))), Some((Some(4.0), Some(6.0))));
    assert_eq!(
        range(Kind::Real, Asks::Is(Compare::AtMost, Literal::Whole(1))),
        Some((None, Some(1.0_f64.next_up())))
    );
    let span = Span::Range(Literal::Whole(5), Literal::Whole(8));
    assert_eq!(range(Kind::Natural, Asks::In(vec![span])), Some((Some(4.0), Some(9.0))));
    assert_eq!(range(Kind::Natural, Asks::There), None);
    assert_eq!(range(Kind::Natural, Asks::Is(Compare::Unequal, Literal::Whole(5))), None);
    assert_eq!(range(Kind::Natural, Asks::Is(Compare::Less, Literal::Whole(1 << 60))), None, "no f64 holds it");
}

#[test]
fn a_range_is_of_one_field_and_lets_something_through() {
    let both = |second: &str, below| {
        let mut built = Builder::default();
        let number = |compare, number| Asks::Is(compare, Literal::Whole(number));
        let above = built.check("id", Named::Field(Kind::Whole), number(Compare::Greater, 2));
        let below = built.check(second, Named::Field(Kind::Whole), number(Compare::Less, below));
        built.build(Test::All(vec![above, below])).range().map(|range| (range.above, range.below))
    };
    assert_eq!(both("id", 9), Some((Some(2.0), Some(9.0))));
    assert_eq!(both("length", 9), None);
    assert_eq!(both("id", 1), None);
}

#[test]
fn comparisons_are_bounded() {
    let mut built = Builder::default();
    for _ in 0..COMPARISONS_MAX {
        built.count(Bytes::new(0)).expect("under the limit");
    }
    let error = built.count(Bytes::new(7)).expect_err("one too many");
    assert_eq!(error.at(), Bytes::new(7));
}

/// Whether the two values of a leaf are equal, or differ; it counts how often it is asked.
#[derive(Default)]
struct Pair {
    differs: bool,
    asked: AtomicUsize,
}

impl Evaluate for Pair {
    fn passes(&self, values: &[&Held]) -> Option<bool> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        match values {
            [Held::Whole(one), Held::Whole(other)] => Some((one != other) == self.differs),
            _ => None,
        }
    }
}

/// The filter `flag || a == b`, or with `!=`, and what counts its questions.
fn flag_or_pair(differs: bool) -> (Filter, Arc<Pair>) {
    let pair = Arc::new(Pair { differs, ..Pair::default() });
    let mut built = Builder::default();
    let leaf = built.leaf(vec!["a".to_owned(), "b".to_owned()], differs, pair.clone());
    let flag = built.check("flag", Named::Field(Kind::Flag), Asks::There);
    (built.build(Test::Any(vec![leaf, flag])), pair)
}

fn judged(filter: &Filter, item: &[(&str, Value<'_>)]) -> Option<bool> {
    let mut found = filter.found();
    for (name, value) in item {
        found.named(name, value);
    }
    filter.judge(&found)
}

#[test]
fn a_leaf_is_asked_only_where_the_checks_settle_nothing() {
    let (filter, pair) = flag_or_pair(false);
    assert!(filter.is_slow());
    assert_eq!(filter.names().collect::<Vec<_>>(), ["flag", "a", "b"]);
    let equal = [("a", Value::Whole(1)), ("b", Value::Whole(1))];
    assert_eq!(judged(&filter, &[("flag", Value::Flag(true)), equal[0], equal[1]]), Some(true));
    assert_eq!(judged(&filter, &equal[..1]), Some(false), "an item without b passes nothing");
    assert_eq!(pair.asked.load(Ordering::Relaxed), 0);
    assert_eq!(judged(&filter, &equal), Some(true));
    assert_eq!(pair.asked.load(Ordering::Relaxed), 1);
    assert_eq!(judged(&filter, &[("a", Value::Text("x")), equal[1]]), None, "a text is no number to compare");
}

#[test]
fn a_leaf_with_a_name_of_two_fields_follows_the_checks() {
    let two = [("a", Value::Whole(1)), ("a", Value::Whole(2)), ("b", Value::Whole(1))];
    assert_eq!(judged(&flag_or_pair(false).0, &two), Some(true), "one of them is equal");
    assert_eq!(judged(&flag_or_pair(true).0, &two), Some(false), "so they are not unequal");
    assert_eq!(judged(&flag_or_pair(true).0, &two[1..]), Some(true));
    let many: Vec<_> = std::iter::repeat_n(("a", Value::Whole(3)), 20).chain([("b", Value::Whole(1))]).collect();
    assert_eq!(judged(&flag_or_pair(false).0, &many), None, "too many to try, which is no answer");
}
