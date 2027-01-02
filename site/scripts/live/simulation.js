// Inside the FPGA: a request of 8 ns against a clock of 40.69 ns.
const FS = 1e-15,
  PER = 1e15 / 24.576e6,
  BASE = Math.round(28 * PER); // femtoseconds from the start of the simulation
W.sim = (host, p) => {
  let ph = 0.42,
    len = 1,
    rate = 0;
  const S = 8e6; // fs per period of 125 MHz
  const at = () => BASE + Math.round((ph * PER) / 1e6) * 1e6,
    n = () => Math.ceil((at() - 1) / PER),
    edge = (k) => Math.round(k * PER),
    hit = () => edge(n()) < at() + len * S,
    lv = (g, a, lo, hi) => 0;
  const sq = (g, a, per, duty, t0 = 0) => {
    const Y = (v) => a.y + (v ? 0 : a.h);
    if (per * FS * a.k < 3) {
      g.fillStyle = a.c;
      g.globalAlpha = 0.4;
      g.fillRect(a.x0, a.y, a.x1 - a.x0, a.h);
      g.globalAlpha = 1;
      return;
    }
    g.beginPath();
    let k = Math.floor((a.T(a.x0) / FS + BASE - t0) / per);
    for (; ; k++) {
      const u = t0 + Math.round(k * per) - BASE,
        x = a.X(u * FS);
      if (x > a.x1 + 5) break;
      g.lineTo(x, Y(0));
      g.lineTo(x, Y(1));
      const xd = a.X((u + per * duty) * FS);
      g.lineTo(xd, Y(1));
      g.lineTo(xd, Y(0));
    }
    g.strokeStyle = a.c;
    g.lineWidth = 2;
    g.stroke();
  };
  const pulse = (g, a, t0, t1, col) => {
    const Y = (v) => a.y + (v ? 0 : a.h),
      x0 = a.X(t0),
      x1 = a.X(t1);
    g.fillStyle = col;
    g.globalAlpha = 0.25;
    g.fillRect(Math.max(-5, x0), a.y, Math.min(a.cw + 5, x1) - Math.max(-5, x0), a.h);
    g.globalAlpha = 1;
    g.strokeStyle = col;
    g.lineWidth = 2.5;
    g.beginPath();
    g.moveTo(-5, Y(0));
    if (x1 > -5 && x0 < a.cw + 5) {
      g.lineTo(Math.max(-5, x0), Y(0));
      g.lineTo(Math.max(-5, x0), Y(1));
      g.lineTo(Math.min(a.cw + 5, x1), Y(1));
      g.lineTo(Math.min(a.cw + 5, x1), Y(0));
    }
    g.lineTo(a.cw + 5, Y(0));
    g.stroke();
  };
  const bus = (g, a, t, s0, s1, col) => {
    const x = clamp(t == null ? 1e9 : a.X(t), -20, a.cw + 20),
      m = a.y + a.h / 2,
      q = Math.min(6, a.h / 3);
    g.strokeStyle = a.C.mut;
    g.lineWidth = 2;
    const box = (x0, x1, s, c) => {
      if (x1 - x0 < 2) return;
      g.strokeStyle = c;
      g.beginPath();
      g.moveTo(x0, m);
      g.lineTo(x0 + q, a.y);
      g.lineTo(x1 - q, a.y);
      g.lineTo(x1, m);
      g.lineTo(x1 - q, a.y + a.h);
      g.lineTo(x0 + q, a.y + a.h);
      g.closePath();
      g.stroke();
      g.fillStyle = a.C.ink;
      g.font = fontOf(a.C, 13, 600, 1);
      const sx = Math.max(x0, a.x0) + 12;
      if (x1 - sx > 50) g.fillText(s, sx, m);
    };
    box(-20, x, s0, a.C.mut);
    box(x, a.cw + 20, s1, col);
  };
  const rel = (f) => (f - BASE) * FS,
    lanes = [
      { name: "clk_bus", c: "mut", sub: "125 MHz", draw: (g, a) => sq(g, a, S, 0.5, 0) },
      { name: "trim_wanted", c: "l5", sub: "16 bits", draw: (g, a) => bus(g, a, rel(at()), "0000", "0900", a.c) },
      {
        name: "take_over",
        c: "l2",
        sub: "the request",
        size: 1.3,
        draw: (g, a) => pulse(g, a, rel(at()), rel(at() + len * S), a.c),
      },
      {
        name: "clk_audio",
        c: "l3",
        sub: "24.576 MHz",
        size: 1.3,
        draw(g, a) {
          sq(g, a, PER, 0.5);
          g.fillStyle = a.c;
          for (let k = Math.floor((a.T(a.x0) / FS + BASE) / PER); k * PER - BASE < a.T(a.x1) / FS + 1; k++) {
            const x = a.X(rel(edge(k)));
            g.beginPath();
            g.moveTo(x - 6, a.y + a.h * 0.62);
            g.lineTo(x + 6, a.y + a.h * 0.62);
            g.lineTo(x, a.y + a.h * 0.38);
            g.fill();
          }
        },
      },
      {
        name: "trim_in_use",
        c: "l4",
        sub: "16 bits",
        draw: (g, a) => bus(g, a, hit() ? rel(edge(n())) : null, "0000", "0900", a.c),
      },
    ];
  const tl = timeline(host, p, {
    label: "Waveforms of the simulation: bus clock, wanted value, request, audio clock, and value in use",
    t: 30e-9,
    w: 150e-9,
    min: 8e-15,
    max: 400e-9,
    lo: -260e-9,
    hi: 320e-9,
    plain: true,
    ref: () => 0,
    lanes,
    moved: (v) => {
      wide.textContent = span(v.w);
    },
    read: (t) => thin(BASE + t / FS) + " fs",
    over(g, a) {
      const k = n();
      for (let i = k - 1; i <= k + 1; i++) {
        const x = a.X(rel(edge(i)));
        if (x < a.hw || x > a.cw) continue;
        g.fillStyle = i === k && hit() ? a.C.l4 : a.C.l3;
        g.globalAlpha = 0.55;
        for (let y = a.rh; y < a.ch; y += 8) g.fillRect(x, y, 1.5, 4);
        g.globalAlpha = 1;
      }
    },
  });
  const wide = el("output", { cls: "wide" }, "150 ns"),
    said = el("p", { cls: "said", role: "status" }),
    tell = () => {
      const k = n(),
        e = edge(k) - at();
      said.textContent = hit()
        ? `Caught. The audio clock looks at ${thin(edge(k))} fs, while the request is up.`
        : `Missed. The request ends ${((e - len * S) / 1e6).toFixed(1)} ns before the audio clock looks. ` +
          `The value stays at 0000.`;
      p.dirty = true;
    },
    sl = slide(
      "When the request comes",
      0,
      1,
      0.002,
      ph,
      (v) => {
        ph = v;
        tell();
      },
      (v) => ((v * PER) / 1e6).toFixed(1) + " ns",
    ),
    ln = chips("Length of the request", ["8 ns", "40 ns", "48 ns"], (i) => {
      len = [1, 5, 6][i];
      tell();
    });
  host.append(
    row(sl, ln),
    row(
      btn("To the edge, in femtoseconds", () => tl.go(rel(edge(n())), 9e-15, 3200)),
      btn("Back", () => tl.go(30e-9, 150e-9, 1800)),
      el("span", { cls: "grow" }),
      wide,
      zoomer(tl),
    ),
    said,
  );
  tell();
  return { draw: tl.draw, tick: tl.tick };
};
