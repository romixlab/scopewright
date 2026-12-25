// scopewright 47
// Steps the limit of the plug's supply up, and leaves the supply off however the script ends.
safe(#{ "pw0.plug.vbus_mode": "ForceOff" });

// Scopewright sets it after the last line, an error or a stop, and also when the script hangs or its process dies.
// Nothing does when Scopewright or the PC dies: the supply then keeps what was set last.
let limits = [q("5.2 V"), q("5.5 V")];
for step in 0..limits.len() {
    pw0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: limits[step] } };
    sleep(q("100 ms"));
    let state = pw0.plug.vbus;
    if state != "On" {
        throw `the supply is ${state} with a limit of ${limits[step]}`;
    }
    print(`on with a limit of ${limits[step]}`);
    progress(step + 1, limits.len());
}
