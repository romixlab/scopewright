//! The sound cards of this PC beside the hub's devices (DEV-19), each used and set up as it was before (REC-22).

use eventfull_audio_in::AudioInput;
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_commands::Commands;
use sw_devices::{DefaultRate, HubPort, KeptInput, SOUND_KEY_PREFIX, SoundPort};

/// `hub` with the sound cards' capture endpoints of this PC beside its devices (DEV-19). A recording has the
/// card alone, in WASAPI exclusive mode on Windows and through the card's `hw:` device on Linux, and gives it back;
/// Preview, and a recording a person set to Shared, go through the system's audio engine or sound server (REC-23).
/// Where no backend serves the sound cards (macOS, the web) the port lists none and says why, so the Devices page and
/// the Record panel show it.
///
/// What `commands` remember of each card goes into the port and every change back; a card nobody has set records at
/// `rate`.
pub(crate) fn with_sound(hub: Arc<dyn HubPort>, commands: &Commands, rate: &DefaultRate) -> Arc<dyn HubPort> {
    #[cfg(windows)]
    let input = eventfull_audio_wasapi::WasapiInput::new();
    #[cfg(target_os = "linux")]
    let input = eventfull_audio_alsa::AlsaInput::new().with_application("Scopewright");
    #[cfg(not(any(windows, target_os = "linux")))]
    let Some(input) = eventfull_audio_in::NoBackend::here() else {
        return hub;
    };
    let port = SoundPort::new(hub, Arc::new(input)).with_default_rate(rate.clone());
    // ALSA tells the formats of a card only once it is open
    #[cfg(target_os = "linux")]
    let port = port.probing_when_asked();
    let port = Arc::new(remembering(port, commands));
    commands.use_voices(port.clone());
    port
}

/// `port` with the format, the set-up and the use of each card as `commands` remember them, which hear of every change.
pub(crate) fn remembering<I>(port: SoundPort<I>, commands: &Commands) -> SoundPort<I>
where
    I: AudioInput<Stream: Send> + Send + Sync + 'static,
    I::Stream: Send + 'static,
{
    let (formats, set_ups, modes) = (commands.keeper(), commands.keeper(), commands.keeper());
    port.with_formats(of_cards(commands, |kept| kept.format), move |id, format| {
        let format = *format;
        formats.change(&key(id), move |kept| kept.format = Some(format));
    })
    .with_set_ups(of_cards(commands, |kept| Some(kept.setup)), move |id, setup| {
        let setup = setup.clone();
        set_ups.change(&key(id), move |kept| kept.setup = setup.clone());
    })
    .with_shared(
        of_cards(commands, |kept| kept.is_shared.then_some(())).into_keys().collect(),
        move |id, is_shared| {
            modes.change(&key(id), move |kept| kept.is_shared = is_shared);
        },
    )
}

/// What `commands` remember of each sound card, as `part` takes it, by the endpoint's id.
fn of_cards<T>(commands: &Commands, part: impl Fn(KeptInput) -> Option<T>) -> BTreeMap<String, T> {
    let kept = commands.remembered().into_iter();
    kept.filter_map(|(key, kept)| Some((key.strip_prefix(SOUND_KEY_PREFIX)?.to_owned(), part(kept)?)))
        .collect()
}

/// The key of the sound card whose endpoint is `id`.
pub(crate) fn key(id: &str) -> String {
    format!("{SOUND_KEY_PREFIX}{id}")
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::{key, remembering};
    use eventfull_audio_in::{FakeEndpoint, FakeInput, UMC202HD_ID};
    use futures_lite::future::block_on;
    use std::sync::Arc;
    use sw_api::sw_api_types::{DeviceKeyOwned, RoleOwned, SourceRefOwned};
    use sw_api::sw_devices_api::Hub as _;
    use sw_api::sw_session_api::{InputBlock, InputFormat, InputMode, InputRate, Inputs as _, Session as _};
    use sw_audio_in::read::SAMPLES;
    use sw_devices::{FakeHub, SoundPort};
    use wire_weaver::CallContext;
    use ww_api::prelude::MaxLen;
    use ww_si::Count;

    use crate::session::Session;

    /// The role of the card.
    const ROLE: &str = "audio0";

    /// Lists the fake card anew in `session`, as a start of the app does, and connects it.
    fn start(session: &Session) {
        let port = SoundPort::new(Arc::new(FakeHub::new()), Arc::new(FakeInput::new(FakeEndpoint::umc202hd())));
        session.commands().use_hub(Arc::new(remembering(port, session.commands())));
        let (api, cx) = (session.commands().caller(), CallContext::local());
        let role = RoleOwned(MaxLen::new(ROLE.to_owned()).expect("short"));
        let card = DeviceKeyOwned(MaxLen::new(key(UMC202HD_ID)).expect("short"));
        block_on(api.hub().bind(&cx, role.clone(), card)).expect("the card is found");
        block_on(api.hub().connect(&cx, role)).expect("bound");
    }

    #[test]
    fn a_card_starts_with_the_format_and_the_use_set_before() {
        let root = tempfile::tempdir().expect("a scratch folder");
        let folders = || sw_paths::Folders::under(root.path().to_owned());
        let before = Session::new("roman", [1; 16]);
        before.commands().use_folders(folders());
        start(&before);
        let source = SourceRefOwned {
            role: RoleOwned(MaxLen::new(ROLE.to_owned()).expect("short")),
            path: MaxLen::new(SAMPLES.to_owned()).expect("short"),
        };
        let api = before.commands().caller();
        let chosen = InputFormat {
            rate: InputRate::new(96_000_000),
            bits: Some(Count::new(24)),
            block: InputBlock::Default,
        };
        block_on(api.session().inputs().set_format(&CallContext::local(), source.clone(), chosen)).expect("the card takes it");
        assert!(before.commands().keeper().of(&key(UMC202HD_ID)).format.is_some(), "the app heard of it");

        start(&before);
        let api = before.commands().caller();
        let inputs = block_on(api.session().inputs().list(&CallContext::local())).expect("listed");
        let card = inputs.iter().find(|input| input.source == source).expect("the card is an input");
        assert_eq!(card.format, Some(chosen), "a card listed anew starts with it");
        assert_eq!(card.mode, InputMode::Exclusive, "nobody chose to share it");

        // the choice to share it is kept the same way (REC-23)
        block_on(api.session().inputs().set_mode(&CallContext::local(), source.clone(), InputMode::Shared)).expect("the system shares it");
        start(&before);
        let api = before.commands().caller();
        let inputs = block_on(api.session().inputs().list(&CallContext::local())).expect("listed");
        let card = inputs.iter().find(|input| input.source == source).expect("the card is an input");
        assert_eq!(card.mode, InputMode::Shared, "a card listed anew is shared as before");
    }
}
