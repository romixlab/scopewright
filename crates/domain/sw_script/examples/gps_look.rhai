// scopewright 47
// Shows what the decoder `gps` makes: fixes on a row of their own, and sentences with a wrong checksum as errors.
fn show(item) {
    let is_fix = item.title.ends_with("GGA");
    #{
        label: `${item.title}, ${item.fields} fields`,
        short: item.title,
        row: if is_fix { "fix" } else { "other" },
        colour: if is_fix { "teal" } else { "grey" },
        severity: if item.ok == false { "error" } else { "normal" },
        value: item.fields,
        details: [
            ["Sentence", item.title],
            ["Fields", item.fields],
        ],
    }
}

fn summary(items, count) {
    [["Sentences", count], ["First", items[0].title]]
}
