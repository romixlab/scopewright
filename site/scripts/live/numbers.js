// Numbers as people write them.
const hex = (n, d = 2) => "0x" + n.toString(16).toUpperCase().padStart(d, "0");
const UNITS = [
  ["s", 1],
  ["ms", 1e-3],
  ["µs", 1e-6],
  ["ns", 1e-9],
  ["ps", 1e-12],
  ["fs", 1e-15],
];
const unitOf = (s) => UNITS.find(([, u]) => Math.abs(s) >= u * 0.9995) ?? UNITS[5];
const span = (s) =>
  s >= 7200
    ? +(s / 3600).toFixed(1) + " h"
    : s >= 120
      ? +(s / 60).toFixed(1) + " min"
      : (([n, u]) => +(s / u).toPrecision(3) + " " + n)(unitOf(s));
const clock = (t, sec) => {
  const x = Math.round((t + 82800) % 86400),
    p = (n) => String(n).padStart(2, "0");
  return p(Math.floor(x / 3600)) + ":" + p(Math.floor(x / 60) % 60) + (sec ? ":" + p(x % 60) : "");
};
const thin = (n) => String(Math.round(n)).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
