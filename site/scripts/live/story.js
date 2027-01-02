// The recording of the story: a made-up network speaker, one night from 23:00 on. Times in seconds.
function rng(s) {
  return () => {
    s = (s + 0x6d2b79f5) | 0;
    let t = Math.imul(s ^ (s >>> 15), 1 | s);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const PPM = 2.304,
  GAP = 1e-3 / (PPM * 1e-6),
  NIGHT = 28800,
  CLICKS = Math.floor(NIGHT / GAP),
  TICK = 1 / 24.576e6,
  TAU = Math.PI * 2;
const hash = (n) => {
  const x = Math.sin(n * 127.1 + 11.7) * 43758.5453;
  return x - Math.floor(x);
};
const KINDS = [
  ["the speaker", 66, 3100, 0.004, 0.6],
  ["steps", 148, 210, 0.06, 0.34],
  ["doors", 96, 120, 0.22, 0.8],
  ["the heating pipe", 74, 1500, 0.32, 0.42],
  ["other noises", 28, 700, 0.05, 0.4],
];
const NOISES = (() => {
  const r = rng(21),
    g = () => (r() + r() + r() - 1.5) * 0.8,
    out = [];
  KINDS.forEach(([, n, f, d, a], k) => {
    for (let i = 0; i < n; i++) {
      const o = k === 4;
      out.push({
        k,
        t: k ? 300 + r() * (NIGHT - 500) : (i + 1) * GAP,
        f: o ? 90 * 10 ** (r() * 1.35) : f * Math.exp(g() * (k ? 0.42 : 0.2)),
        d: o ? 0.002 * 10 ** (r() * 2.4) : d * Math.exp(g() * (k ? 0.6 : 0.3)),
        a: a * (0.8 + 0.4 * r()),
      });
    }
  });
  return out.sort((a, b) => a.t - b.t);
})();
const NOTE = [0, 7, 12, 15, 19, 15, 12, 7],
  note = (i) => 220 * 2 ** ((NOTE[((i % 8) + 8) % 8] + [0, -4, 3, -2][((Math.floor(i / 8) % 4) + 4) % 4]) / 12);
function music(t) {
  let s = 0;
  for (let j = 0; j < 3; j++) {
    const i = Math.floor(t / 0.32) - j,
      d = t - i * 0.32,
      f = note(i);
    s +=
      Math.exp(-d * 3.2) *
      (1 - Math.exp(-d * 90)) *
      (Math.sin(TAU * f * d) + 0.4 * Math.sin(TAU * 2 * f * d + 0.5) + 0.2 * Math.sin(TAU * 3.01 * f * d));
  }
  return s * 0.42;
}
const skips = (t) => clamp(Math.floor(t / GAP), 0, CLICKS),
  sinceClick = (t) => t - skips(t) * GAP;
const played = (t) => {
  const d = sinceClick(t);
  return (
    music((t % 7200) + skips(t) * 1e-3) +
    (skips(t) && d < 0.05 ? 0.7 * Math.exp(-d / 0.004) * Math.sin(TAU * 3100 * d) : 0)
  );
};
const level = (t) => (t < 0 ? 4 : 4 + (t % GAP) / GAP);
