//! A sound card recorded by the app on its PC (DEV-19): the UMC202HD through WASAPI exclusive, mounted under a role,
//! its format set and recorded through the gate as the window and agents do, the take read back from the project.
//!
//! It needs the card plugged in and silent on its output, so it is ignored; on the card's PC:
//! `cargo nextest run -p scopewright --run-ignored only sound_card --no-capture`, with `SW_RECORD_SECONDS` (10 by
//! default) for the length.

use eventfull_audio_in::{Container, Format};
use eventfull_audio_record::Recording;
use eventfull_audio_wasapi::WasapiInput;
use futures_lite::future::block_on;
use scopewright::session::Session;
use std::sync::Arc;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{RoleOwned, SourceRefOwned};
use sw_api::sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_api::sw_devices_api::Hub as _;
use sw_api::sw_session_api::{RunKind, Session as _, Tapes as _};
use sw_devices::{FakeHub, SoundPort};
use wire_weaver::CallContext;
use wire_weaver::ww_api::mount::MountNameOwned;
use ww_api::prelude::{MaxLen, SerializeShrinkWrapOwned as _};

/// The item id of `AudioInputApi`'s format.
const FORMAT: u32 = 4;

/// The role the card is bound to.
const ROLE: &str = "umc";

/// What the UMC202HD delivers at 192 kHz: 24 valid bits in 32, two channels.
const AT_192K: Format = Format::int(192_000, 2, Container::bounded(32), 24).with_mask(0x3);

/// How long it records without `SW_RECORD_SECONDS`.
const SECONDS_DEFAULT: u64 = 10;

/// What the card's name holds.
const CARD: &str = "UMC202HD";

#[test]
#[ignore = "records the UMC202HD: run on its PC"]
fn the_umc202hd_records_at_192_khz() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = Session::on_files("roman", [3; 16], root.path().to_owned(), sw_commands::Limits::default()).expect("a project");
    let port = SoundPort::new(Arc::new(FakeHub::new()), Arc::new(WasapiInput::new()));
    session.commands().use_hub(Arc::new(port));
    let (served, cx) = (session.served(), CallContext::local());

    let devices = block_on(served.hub().devices(&cx)).expect("the devices").into_inner();
    let card = devices.iter().find(|device| device.product.contains(CARD)).expect("the UMC202HD is plugged in");
    let role = RoleOwned(MaxLen::new(ROLE.to_owned()).expect("short"));
    block_on(served.hub().bind(&cx, role.clone(), card.key.clone())).expect("a found device");
    block_on(served.hub().connect(&cx, role.clone())).expect("bound");
    let name = MountNameOwned(MaxLen::new(ROLE.to_owned()).expect("short"));
    let index = block_on(served.devices_index_of(&cx, name)).expect("readable").expect("mounted");
    let slot = block_on(served.devices(&cx, index)).expect("mounted");
    let format = Some(AT_192K).to_ww_bytes_owned().expect("encodes");
    block_on(slot.write(&cx, &[FORMAT], format)).expect("the card takes 192 kHz");

    let seconds = std::env::var("SW_RECORD_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(SECONDS_DEFAULT);
    let source = SourceRefOwned { role, path: MaxLen::new("samples".to_owned()).expect("short") };
    let spec = RecordSpecOwned {
        sources: Some(MaxLen::new(vec![source]).expect("one")),
        onto: RecordOntoOwned::Own { name: None },
    };
    let tape = block_on(served.capture().record(&cx, spec)).expect("records");
    std::thread::sleep(Duration::from_secs(seconds));
    block_on(served.capture().stop(&cx)).expect("stops");

    let tapes = block_on(served.session().tapes().list(&cx)).expect("the tapes");
    let listed = tapes.iter().find(|listed| listed.tape == tape.tape).expect("the recording's tape");
    let take = listed.runs.iter().find(|run| run.kind == RunKind::File).expect("the take joined the tape");
    let captures = session.commands().captures();
    let recording = Recording::open(captures.store(), take.run).expect("the take's run");
    let frames = recording.frames().get();
    let events = recording.events(None).expect("its events");
    let bytes = folder_bytes(root.path());
    println!(
        "{CARD} at {} Hz, {} of {} bits: {seconds} s asked, {frames} frames ({:.3} s), {} segments, {} events, \
         project {bytes} bytes",
        recording.source().stream.format.rate.get(),
        recording.source().stream.format.valid.get(),
        recording.source().stream.format.container.get(),
        frames as f64 / 192_000.0,
        recording.segments().len(),
        events.len(),
    );
    for event in &events {
        println!("  at frame {}: {:?}", event.from, event.item);
    }
    assert_eq!(recording.source().stream.format, AT_192K, "as asked, nothing converted");
    assert_eq!(recording.segments().len(), 1, "no frame missing");
    assert!(frames >= seconds * 192_000 * 9 / 10, "{frames} frames in {seconds} s");
}

/// The bytes of the files under `folder`.
fn folder_bytes(folder: &std::path::Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(folder) else { return 0 };
    let sizes = entries.flatten().map(|entry| match entry.metadata() {
        Ok(meta) if meta.is_dir() => folder_bytes(&entry.path()),
        Ok(meta) => meta.len(),
        Err(_) => 0,
    });
    sizes.sum()
}
