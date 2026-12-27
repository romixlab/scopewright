// scopewright 47
// Makes two tables of example data: a converter over its load, and a spectrum with three bands.

// The noise is the same on every PC and in every run: `seed` starts it.
fn after(seed) { (seed * 48271) % 2147483647 }
fn rounded(value) { (value * 100.0).round() / 100.0 }
let seed = 2482;

let converter = data.table("example/converter", [
    #{ name: "load", unit: "A" },
    #{ name: "loss", unit: "W" },
    #{ name: "efficiency", unit: "%" },
    #{ name: "verdict", kind: #{ Choice: ["pass", "fail"] } },
], #{
    conditions: #{ input: q("12 V"), output: q("5 V") },
    note: "Example data, computed by the script example-data. Nothing here was measured.",
    replace: true,
});
let rows = [];
for step in 1..=16 {
    seed = after(seed);
    let load = step * 0.25;
    let loss = rounded(0.2 + 0.09 * load * load + 0.04 * seed / 2147483647.0);
    let efficiency = rounded(500.0 * load / (5.0 * load + loss));
    let verdict = if efficiency >= 90.0 { "pass" } else { "fail" };
    rows.push([q(`${load} A`), q(`${loss} W`), q(`${efficiency} %`), verdict]);
}
converter.rows(rows);
converter.finish();

let spectrum = data.table("example/spectrum", [
    #{ name: "wavelength", unit: "nm" },
    #{ name: "counts" },
], #{
    note: "Example data: three bands on a sloped baseline, to try a recipe on. Nothing here was measured.",
    replace: true,
});
// where each band is in nm, how high, and half its width in nm
let bands = [[455.0, 900.0, 6.0], [532.0, 1500.0, 4.0], [610.0, 600.0, 9.0]];
rows = [];
for step in 0..=400 {
    seed = after(seed);
    let wavelength = 400.0 + step * 0.75;
    let counts = 120.0 + step * 0.2 + 20.0 * seed / 2147483647.0;
    for band in bands {
        let away = (wavelength - band[0]) / band[2];
        counts += band[1] / (1.0 + away * away);
    }
    rows.push([q(`${wavelength} nm`), rounded(counts)]);
}
spectrum.rows(rows);
spectrum.finish();
