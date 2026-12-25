//! What a script writes with the app's own commands: files of the command's format alone.

use crate::gate::{Bench, person};
use std::path::Path;
use sw_script_api::ScriptRunStateOwned;

/// Opens the sound file of [sound], then writes a file of each kind under a name of its own and under others.
const WRITES: &str = r#"
fn tried(name, write) {
    try { write.call(name); print(`${name}: written`); } catch { print(`${name}: refused`); }
}
session.tapes.open_sound("tone.wav", (), false);
// a job reads the file
let found = [];
while found.is_empty() {
    sleep(q("5 ms"));
    found = capture.tracks(#{ tape: (), source: (), name: "Sound" }, (), 1).tracks;
}
let track = found[0].track;
let what = #{ Spectrum: #{ track: track, span: (), fft: 256, window: "Hann", channels: [] } };
let table = |name| session.exports.start(what, "tech.vhrd.scopewright/csv", "", name, []);
for name in ["notes.md", ".tone.csv", ".kept/tone.csv", "tone.csv"] { tried(name, table); }
layouts.save("bench");
let layout = |name| layouts.export("bench", name);
for name in ["notes.txt", ".bench.json", "for-anna.json"] { tried(name, layout); }
let project = |name| session.project.save_as(name);
for name in ["readme.md", ".run.wwt", "run.wwt"] { tried(name, project); }
"#;

/// Writes 0.1 s of a square wave to `file`: 16 bit, one channel, 8 kHz.
fn sound(file: &Path) {
    let samples: Vec<u8> = (0..800_i16).flat_map(|at| (if at % 16 < 8 { 8_000_i16 } else { -8_000 }).to_le_bytes()).collect();
    let length = u32::try_from(samples.len()).expect("short");
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + length).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend(8_000_u32.to_le_bytes());
    wav.extend(16_000_u32.to_le_bytes());
    wav.extend(b"\x02\0\x10\0data");
    wav.extend(length.to_le_bytes());
    wav.extend(samples);
    std::fs::write(file, wav).expect("written");
}

#[test]
fn a_persons_script_writes_files_of_the_format_alone() {
    let root = std::env::temp_dir().join(format!("sw_script_rhai-files-{}", std::process::id()));
    let bench = Bench::on_files(root.clone());
    for folder in ["projects", "sounds"] {
        std::fs::create_dir_all(root.join(folder)).expect("a folder");
        sound(&root.join(folder).join("tone.wav"));
    }
    let run = bench.start(&person(), WRITES, true).expect("it starts");
    let ended = bench.ended(run);
    let lines = bench.lines(run);
    assert_eq!(ended.state, ScriptRunStateOwned::Done, "{lines:?}");
    let said = [
        "notes.md: refused",
        ".tone.csv: refused",
        ".kept/tone.csv: refused",
        "tone.csv: written",
        "notes.txt: refused",
        ".bench.json: refused",
        "for-anna.json: written",
        "readme.md: refused",
        ".run.wwt: refused",
        "run.wwt: written",
    ];
    assert_eq!(lines, said);
    assert!(root.join("projects/run.wwt").is_file());
    drop(bench);
    std::fs::remove_dir_all(root).expect("the test's own folder goes");
}
