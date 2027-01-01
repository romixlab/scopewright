//! Every reader of the app keeps the contract, as one module.

use eventfull_table_host::FeedLink;
use eventfull_table_testkit::{Sample, check_recordings};
use sw_sound_testkit::Clip;

/// Comments, a head with units, a column of errors, dates and text, with cells missing and refused.
const TEXT: &str = "# bench 3\n\
    Iout (A),Vout (V),Vout_err,at,note\n\
    0.5,5.01,0.01,2026-12-25 14:03,\n\
    1.0,n/a,0.01,2026-12-25 14:04,warm\n\
    1.5,4.98,,2026-12-25 14:05,\"a, b\"\n";

/// A dated WAV file of a thousand samples, and a FLAC file of them.
fn sounds() -> [Vec<u8>; 2] {
    let root = tempfile::tempdir().expect("a folder");
    let [wav, flac] = ["a.wav", "a.flac"].map(|name| root.path().join(name));
    let values: Vec<i64> = sw_sound_testkit::saw(16).take(1_000).collect();
    let clip = Clip { rate: 48_000, bytes: 2 };
    clip.wav_created(&wav, &values, "2026-12-25T14:03:00").expect("written");
    clip.flac(&flac, &values).expect("written");
    [wav, flac].map(|file| std::fs::read(file).expect("just written"))
}

#[test]
fn the_readers_of_the_app_keep_the_contract() {
    let wide: Vec<u8> = TEXT.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let spectrum = include_bytes!("../../../../../fuzz/corpus/labspec/whole");
    let [wav, flac] = sounds();
    let raw: Vec<u8> = (0..1_000_i16).flat_map(|k| (k * 30).to_le_bytes()).collect();
    let sample = |reader, name, bytes| Sample { reader, name, bytes };
    let files = [
        sample(sw_readers::CSV, "bench.csv", TEXT.as_bytes()),
        sample(sw_readers::CSV, "wide.txt", &wide),
        sample(sw_readers::CSV, "one", b"5\n"),
        sample("labspec-ngs", "a.ngs", spectrum),
        sample(sw_readers::PACKETS, "a.pcap", include_bytes!("../../../../../fuzz/corpus/pcap/micros_little")),
        sample(sw_readers::PACKETS, "a.pcapng", include_bytes!("../../../../../fuzz/corpus/pcap/sections")),
        sample(sw_readers::CAN_LOG, "a.log", include_bytes!("../../../../../fuzz/corpus/can_log/candump")),
        sample(
            sw_readers::CAN_LOG,
            "errors.log",
            include_bytes!("../../../../../fuzz/corpus/can_log/candump_errors"),
        ),
        sample(sw_readers::CAN_LOG, "a.asc", include_bytes!("../../../../../fuzz/corpus/can_log/asc")),
        sample(
            sw_readers::CAN_LOG,
            "can.pcapng",
            include_bytes!("../../../../../fuzz/corpus/can_log/export_pcapng"),
        ),
        sample(sw_readers::MCAP, "a.mcap", include_bytes!("../../../../../fuzz/corpus/mcap/ros2")),
        sample(sw_readers::VCD, "a.vcd", include_bytes!("../../../../../fuzz/corpus/vcd/all")),
        sample(sw_readers::SIGROK, "a.sr", include_bytes!("../../../../../fuzz/corpus/captures/session")),
        sample(sw_readers::SALEAE, "analog_0.bin", include_bytes!("../../../../../fuzz/corpus/captures/analog_1")),
        sample(sw_readers::FST, "a.fst", include_bytes!("../../../../../fuzz/corpus/fst/all")),
        sample(sw_readers::GHW, "a.ghw", include_bytes!("../../../../../fuzz/corpus/ghw/all")),
        sample(sw_readers::SOUND, "a.wav", &wav),
        sample(sw_readers::SOUND, "a.flac", &flac),
        sample(sw_readers::SOUND_RAW, "a.raw", &raw),
    ];
    let module = sw_readers::built_in();
    let link = FeedLink::in_app(|request, carrier| module.attach(request, carrier));
    check_recordings(&module, link, &files, &[]);
}
