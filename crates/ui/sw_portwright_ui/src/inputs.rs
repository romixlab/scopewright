//! The Inputs panel: the button and what a press does, the switch, the USB hub and the SWD session (TL-2).

use egui::Ui;
use portwright_api::{ButtonAction, HubLoss, HubPhase, HubState, SwdMode, SwdSession};
use sw_panels::{DevicePanel, DeviceView, Failed};
use sw_portwright::inputs::{Inputs, clock_words, loss_words, recovery_words, swd_lines, switch_word};
use ve_device::{Choice, Number, PanelButton, Section, State, Steps, Value, row, sign};
use ve_theme::Tone;

sw_panels::role_panel! {
    kind: "portwright-inputs",
    title: "Inputs",
    about: "The button and what a press does, the switch, the USB hub and the SWD session.",
    traits: [("portwright_api", "Inputs"), ("portwright_api", "Hub"), ("portwright_api", "Swd")],
    view: InputsView,
}

/// The property that says what a press does, and the request that sets it.
const ACTION: &str = "inputs.button_action";
/// The request that resets the hub.
const RECOVER: &str = "hub.recover";
/// The room of a short word or number, points: four stand side by side.
const DIGITS: f32 = 48.0;
/// The hub's phases on its way to work.
const PHASES: [&str; 3] = ["reset", "configuring", "attached"];

/// What a press can do: the action, its name and what it means.
const ACTIONS: [(ButtonAction, &str, &str); 4] = [
    (ButtonAction::Off, "nothing", "A press is only recorded."),
    (
        ButtonAction::ToggleVbus,
        "VBUS",
        "A press cuts the plug's VBUS, the next one switches it on again. It never switches on what something else cut.",
    ),
    (ButtonAction::CycleVbus, "cycle", "A press cuts the plug's VBUS for 500 ms."),
    (
        ButtonAction::ToggleData,
        "data",
        "A press cuts the plug's USB data lines, the next one connects them again.",
    ),
];

/// What the person asked for.
enum Ask {
    /// A press does this from now on.
    Action(ButtonAction),
    /// Reset the hub.
    Recover,
}

/// The Inputs panel; nothing is typed in it, so it keeps nothing.
#[derive(Default)]
struct InputsView;

impl DeviceView for InputsView {
    type Model = Inputs;
    type Ask = Ask;

    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Inputs>) -> Vec<Ask> {
        let mut asks = Vec::new();
        device.card("Inputs").show(ui, |ui| {
            button_and_switch(ui, device);
            action(ui, device, &mut asks);
            hub(ui, device, &mut asks);
            swd(ui, device);
        });
        asks
    }

    fn send(device: &mut DevicePanel<Inputs>, ask: Ask) {
        match ask {
            Ask::Action(action) => device.send(ACTION, move |device| async move {
                device.set(ACTION, &action).await?;
                // the dongle's own word, not what was sent
                let now: ButtonAction = device.read(ACTION).await?;
                if now == action {
                    Ok(format!("At a press now: {}.", action_name(now)))
                } else {
                    Err(Failed::from(format!("The dongle stayed at: {}", action_name(now))))
                }
            }),
            Ask::Recover => device.send(RECOVER, |device| async move {
                device.call::<_, ()>(RECOVER, &()).await?;
                Ok("The hub resets now: the dongle leaves USB for about 2 s.".to_owned())
            }),
        }
    }

    fn stats(inputs: &Inputs) -> Vec<(String, String)> {
        let button = Number::text(inputs.button.as_ref().map(|button| button_word(button.pressed)), "");
        vec![("button".to_owned(), button.to_string())]
    }
}

/// Whether the button is down, in a word.
fn button_word(is_pressed: bool) -> &'static str {
    if is_pressed { "pressed" } else { "up" }
}

/// The name of `action` on its choice.
fn action_name(action: ButtonAction) -> &'static str {
    ACTIONS
        .iter()
        .find(|(known, ..)| *known == action)
        .map_or("an action this app does not know", |(_, name, _)| *name)
}

/// The button, its presses and the switch.
fn button_and_switch(ui: &mut Ui, device: &DevicePanel<Inputs>) {
    let inputs = device.model();
    let button = inputs.button.as_ref();
    let [pressed, switched] = ["inputs.button", "inputs.switch"].map(|name| known(device, name));
    let held = button.map(|button| button.last_held.to_f64()).filter(|held| *held > 0.0);
    let position = Number::text(button.map(|button| button_word(button.pressed)), "");
    let presses = Number::count(button.map(|button| button.presses.into()), "");
    let values = [
        ("button", Value::new("button", "The button SW202 on the dongle.", position).state(pressed.clone())),
        ("presses", Value::new("presses", "Presses since power-on.", presses).state(pressed.clone())),
        (
            "last held",
            Value::new("last held", "How long the last press was held.", Number::secs(held)).state(pressed),
        ),
        (
            "switch",
            Value::new(
                "switch",
                "The slide switch SW201. It changes nothing by itself: a script reads it.",
                Number::text(inputs.switch.map(switch_word), ""),
            )
            .state(switched),
        ),
    ];
    Section::new(sign::PLUG, "Button and switch")
        .fact("each change is a mark on the timeline")
        .show(ui, |ui| {
            ui.columns(values.len(), |columns| {
                for (ui, (name, value)) in columns.iter_mut().zip(values) {
                    ui.weak(name);
                    ui.add(value.digits_width(DIGITS));
                }
            });
        });
}

/// What a press does, and what the last one did.
fn action(ui: &mut Ui, device: &DevicePanel<Inputs>, asks: &mut Vec<Ask>) {
    let inputs = device.model();
    let picked = inputs.action.and_then(|action| ACTIONS.iter().position(|(known, ..)| *known == action));
    let about = "What a press does on the dongle itself, also without this app.";
    let mut choice = Choice::new("At a press", about, picked).state(known(device, ACTION));
    for (_, name, about) in &ACTIONS {
        choice = choice.item(name, about);
    }
    Section::new(sign::POWER, "What a press does").show(ui, |ui| {
        let asked = row(ui, "at a press", |ui| choice.show(ui));
        let wanted = asked.wanted.and_then(|index| ACTIONS.get(index).copied());
        asks.extend(wanted.map(|(action, ..)| Ask::Action(action)));
        if let Some(ButtonAction::Unknown(_)) = inputs.action {
            ui.weak("The dongle has an action this app does not know.");
        }
        last_press(ui, device);
    });
}

/// What the last press did, or why the dongle refused it.
fn last_press(ui: &mut Ui, device: &DevicePanel<Inputs>) {
    let Some(acted) = &device.model().acted else { return };
    match (acted.refusal(), device.state()) {
        (None, _) => {
            ui.weak("The last press was carried out.");
        }
        (Some(why), State::Ready) => {
            ve_theme::props::notice(ui, Tone::Crit, format!("The last press was refused: {why}"));
        }
        (Some(why), _) => {
            ui.weak(format!("The last press was refused: {why}"));
        }
    }
}

/// The hub's way to work, how often it was lost, and its reset.
fn hub(ui: &mut Ui, device: &DevicePanel<Inputs>, asks: &mut Vec<Ask>) {
    let hub = device.model().hub;
    let state = known(device, "hub.state");
    let about = "The dongle leaves USB for about 2 s, with everything behind it. It helps when the device or the header port hangs.";
    let reset = PanelButton::new("Reset the hub", about).state(match &state {
        State::NotNow(_) => state.clone(),
        _ => device.state_of(RECOVER),
    });
    let (done, steps_state) = match hub.filter(|_| matches!(state, State::Ready)) {
        Some(hub) => progress(&hub),
        None => (hub.map_or(0, |hub| progress(&hub).0), state.clone()),
    };
    let lost_state = match hub.and_then(loss_worth_a_look) {
        Some(cause) if matches!(state, State::Ready) => State::warning("came back", format!("The last time, {}.", loss_words(cause))),
        _ => state,
    };
    let section = Section::new(sign::HUB, "USB hub").state(lost_state.clone());
    let (reset, ()) = section.show_with(
        ui,
        |ui| ui.add(reset),
        |ui| {
            ui.horizontal(|ui| {
                let about = "The dongle, the plug and the header hang on it.";
                ui.add(Steps::new("hub", about, &PHASES, done).with_names().state(steps_state));
                let recoveries = Number::text(hub.map(|hub| recovery_words(hub.recoveries)), "");
                let about = "How often the hub was lost and came back since power-on.";
                ui.add(Value::new("hub losses", about, recoveries).state(lost_state));
            });
            if let Some(cause) = hub.and_then(|hub| hub.last_cause) {
                ui.weak(format!("The last time, {}.", loss_words(cause)));
            }
        },
    );
    asks.extend(reset.clicked().then_some(Ask::Recover));
}

/// How many of [PHASES] the hub has behind it, and how it stands.
fn progress(hub: &HubState) -> (usize, State) {
    match hub.phase {
        HubPhase::Reset => (0, State::busy("resetting")),
        HubPhase::Configuring => (1, State::busy("configuring")),
        HubPhase::Attached => (PHASES.len(), State::Ready),
        HubPhase::Lost => (0, State::trouble("lost", "The hub does not work. The dongle tries to bring it back.")),
        HubPhase::Unknown(_) => (0, State::warning("unknown", "The dongle reports a phase this app does not know.")),
    }
}

/// Why the hub was last lost, where nobody asked for it.
fn loss_worth_a_look(hub: HubState) -> Option<HubLoss> {
    hub.last_cause.filter(|cause| *cause != HubLoss::Requested)
}

/// The debugger's session: whether there is one, its clock, its lines and how they are driven.
fn swd(ui: &mut Ui, device: &DevicePanel<Inputs>) {
    let inputs = device.model();
    let state = known(device, "swd.session");
    let session = inputs.session.as_ref();
    let (clock, lines) = match session {
        Some(SwdSession::Connected { clock, orientation }) => (Some(clock_words(clock)), Some(swd_lines(*orientation))),
        _ => (None, None),
    };
    let debugger = Number::text(session.map(session_word), "");
    let driven = Number::text(inputs.mode.map(mode_words), "");
    let rows = [
        ("debugger", "Whether a debugger on the computer uses the dongle's SWD now.", debugger, state.clone()),
        ("clock", "The clock of SWCLK the dongle really makes.", Number::text(clock, ""), state.clone()),
        ("lines", "Which SBU contact of the plug carries which SWD line.", Number::text(lines, ""), state),
        ("driven by", "What makes the SWD signals in the dongle.", driven, known(device, "swd.mode")),
    ];
    Section::new(sign::CHIP, "SWD").fact("debug lines on the plug").show(ui, |ui| {
        for (name, about, number, state) in rows {
            row(ui, name, |ui| ui.add(Value::new(name, about, number).digits_width(DIGITS).state(state)));
        }
    });
}

/// Whether a debugger is connected, in words.
fn session_word(session: &SwdSession) -> &'static str {
    match session {
        SwdSession::Idle => "none",
        SwdSession::Connected { .. } => "connected",
        SwdSession::Unknown(_) => "unknown to this app",
    }
}

/// How the SWD lines are driven, in words.
fn mode_words(mode: SwdMode) -> &'static str {
    match mode {
        SwdMode::BitBang => "firmware, up to 3 MHz",
        SwdMode::Spi => "SPI hardware",
        SwdMode::Unknown(_) => "unknown to this app",
    }
}

/// The state of the part that shows or sets the item `name`: disabled with the reason on a firmware without it.
fn known(device: &DevicePanel<Inputs>, name: &str) -> State {
    match device.missing(name) {
        Some(why) => State::not_now(why),
        None => device.state_of(name),
    }
}
