// scopewright 47
// Holds the plug's supply on for as long as play is in its stretch. Put it over a stretch.
safe(#{ "pw0.plug.vbus_mode": "ForceOff" });

// Runs when play leaves the stretch, at an error and at a stop. The line above also covers a script that hangs.
on_end(|| {
    pw0.plug.vbus_mode = "ForceOff";
    print("the supply is off");
});

pw0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: q("5.5 V") } };
sleep(q("100 ms"));
if pw0.plug.vbus != "On" { throw `the supply did not come on: ${pw0.plug.vbus}`; }
print("the supply is on");

// It stays on until play leaves. A supply that trips meanwhile ends the script with an error.
loop {
    sleep(q("200 ms"));
    let state = pw0.plug.vbus;
    if state != "On" { throw `the supply went off by itself: ${state}`; }
}
