// Five recorders with five clocks, and the same on one clock.
W.clocks = (host, p) => {
  const OFF = [2.3, 1.62, -1.18, -2.31, 0],
    NAME = [
      ["Packets", "network card", "l5"],
      ["UART", "USB adapter", "l1"],
      ["Supply", "dongle", "l2"],
      ["Buffer", "the speaker itself", "l3"],
      ["Microphone", "sound card", "mut"],
    ];
  let q = 0,
    goal = null;
  const K = 30;
  const fs = [
    (g, a, o) => {
      g.fillStyle = a.c;
      for (let x = a.x0; x < a.x1; x += 3) {
        const t = a.T(x) - o,
          hh = a.h * (t > K - 1.75 && t < K - 1.62 ? 0.12 : 0.75 + 0.2 * hash(Math.round(t * 40)));
        g.fillRect(x, a.y + a.h - hh, 2, hh);
      }
    },
    (g, a, o) => {
      for (let i = Math.floor(a.T(a.x0) - o) - 1; i < a.T(a.x1) - o; i++) {
        const v = i < K ? 4.99 : 4;
        chip(g, a, i + 0.02 + o, i + 0.9 + o, `buffer ${v.toFixed(2)}`, a.c, a.C.bg);
      }
    },
    (g, a, o) =>
      curve(g, a, (t) => 0.31 + 0.015 * Math.sin((t - o) * 5) + (t - o > K && t - o < K + 0.25 ? 0.12 : 0), 0.2, 0.5),
    (g, a, o) => curve(g, a, (t) => (t - o < K ? 4.98 : 4), 3.7, 5.3),
    (g, a, o) => {
      const m = a.y + a.h / 2;
      g.fillStyle = a.c;
      for (let x = a.x0; x < a.x1; x += 2) {
        const t = a.T(x) - o,
          v = 0.12 + 0.2 * hash(Math.round(t * 60)) * (0.6 + 0.4 * Math.sin(t * 2));
        g.fillRect(x, m - (v * a.h) / 2, 1.5, v * a.h);
      }
      const x = a.X(K + o);
      g.fillStyle = a.C.red;
      g.fillRect(x - 1.5, a.y, 3, a.h);
    },
  ];
  const tl = timeline(host, p, {
    label: "Five lanes around one click, each with the clock of its own recorder",
    t: K,
    w: 9,
    min: 2,
    max: 14,
    lo: 10,
    hi: 50,
    plain: true,
    ref: () => K,
    lanes: NAME.map(([name, sub, c], i) => ({ name, c, sub, draw: (g, a) => fs[i](g, a, OFF[i] * (1 - q)) })),
    over: (g, a) => {
      const x = a.X(K);
      g.fillStyle = a.C.red;
      g.globalAlpha = 0.9;
      g.fillRect(x - 0.75, a.rh, 1.5, a.ch);
      g.globalAlpha = 1;
    },
  });
  const sl = slide(
    "Clocks",
    0,
    1,
    0.01,
    0,
    (v) => {
      q = v;
      goal = null;
      p.dirty = true;
    },
    (v) => (v < 0.02 ? "each its own" : v > 0.98 ? "one for all" : "moving together"),
  );
  const b = btn(
    "Put them on one clock",
    () => {
      goal = q > 0.5 ? 0 : 1;
    },
    "b pri",
  );
  host.append(row(b, sl));
  return {
    first: () => {
      setTimeout(() => {
        if (goal == null && q === 0) goal = 1;
      }, 1500);
    },
    go: () => {
      q = 1;
      sl.put(1);
    },
    tick: (dt) => {
      const r = tl.tick(dt);
      if (goal == null) return r;
      const d = goal - q;
      q = calm.matches || Math.abs(d) < 0.005 ? goal : q + Math.sign(d) * Math.min(Math.abs(d), dt * 0.75);
      sl.put(q);
      if (q === goal) {
        goal = null;
        b.textContent = q ? "Take them apart again" : "Put them on one clock";
      }
      return true;
    },
    draw: tl.draw,
  };
};
