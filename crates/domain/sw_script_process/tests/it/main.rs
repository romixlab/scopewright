//! Both sides of a script's process: one that runs no language, and those that do not obey.

mod fuzzed;
#[cfg(unix)]
mod hostile;
mod serving;

/// The seeds of the fuzz target `script_value`, each also cut short and with each byte changed.
#[test]
fn the_corpus_of_script_value_panics_nothing() {
    let seeds = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/script_value");
    let mut count = 0;
    for seed in std::fs::read_dir(seeds).expect("the seeds are in git") {
        let bytes = std::fs::read(seed.expect("a file").path()).expect("it reads");
        fuzzed::read(&bytes);
        for at in 0..bytes.len() {
            fuzzed::read(&bytes[..at]);
            for with in [0x00, 0x7f, 0x80, 0xff, bytes[at] ^ 0x10, bytes[at] ^ 0x01] {
                let mut changed = bytes.clone();
                changed[at] = with;
                fuzzed::read(&changed);
            }
        }
        count += 1;
    }
    assert!(count >= 5, "{count} seeds");
}
