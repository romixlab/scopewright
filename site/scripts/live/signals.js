// Four wires, the words read from them, and the value made from the words.
W.signals = (host, p) => {
  const BIT = 1e-6,
    EVERY = 1e-3,
    END = 2,
    N = 16;
  let last = false; // last: the lowest bit comes first
  const heat = (t) => 41.2 + (t > 0.7 ? 2.1 * (1 - Math.exp(-(t - 0.7) / 0.35)) : 0),
    raw = (k) => Math.round(heat(k * EVERY) * 128 + 1.6 * (hash(k) - 0.5)),
    flip = (v) => {
      let r = 0;
      for (let i = 0; i < N; i++) r |= ((v >> i) & 1) << (N - 1 - i);
      return r;
    };
  const word = (k) => (last ? flip(raw(k)) : raw(k)),
    value = (k) => {
      const v = word(k);
      return (v > 32767 ? v - 65536 : v) / 128;
    },
    hex = (v) => "0x" + v.toString(16).toUpperCase().padStart(4, "0"),
    CMD = 0x9000,
    cmd = () => (last ? flip(CMD) : CMD),
    at = (t) => clamp(Math.floor(t / EVERY), 0, END / EVERY - 1),
    deg = (k) => value(k).toFixed(2).replace("-", "−") + " °C";
  // a wire as a list of changes in each transfer; far away, a block where the wire is busy
  const wire = (steps) => (g, a) => {
    const Y = (v) => a.y + (v ? 0 : a.h),
      idle = steps(0)[0][1];
    g.strokeStyle = g.fillStyle = a.c;
    g.lineWidth = 1.8;
    if (BIT * a.k < 1.2) {
      const s = Math.max(1, Math.ceil(3 / (EVERY * a.k)));
      g.globalAlpha = 0.55;
      for (let k = at(a.T(a.x0)); k <= at(a.T(a.x1)); k += s)
        g.fillRect(a.X(k * EVERY), a.y, Math.max(1.5, N * BIT * a.k), a.h);
      g.globalAlpha = 1;
      g.fillRect(a.x0, Y(idle) - 1, a.x1 - a.x0, 1.8);
      return;
    }
    g.beginPath();
    let v = idle;
    g.moveTo(a.x0, Y(v));
    for (let k = at(a.T(a.x0)); k <= at(a.T(a.x1)); k++)
      for (const [t, n] of steps(k)) {
        const x = a.X(k * EVERY + t * BIT);
        if (x > a.x1) break;
        if (x < a.x0) {
          v = n;
          g.moveTo(a.x0, Y(v));
          continue;
        }
        g.lineTo(x, Y(v));
        g.lineTo(x, Y(n));
        v = n;
      }
    g.lineTo(a.x1, Y(v));
    g.stroke();
  };
  const bits = (f) => (k) => [
      [-1.5, 0],
      ...Array.from({ length: N }, (_, i) => [i, (f(k) >> (N - 1 - i)) & 1]),
      [N, 0],
    ],
    clk = [
      [-1.5, 0],
      ...Array.from({ length: N }, (_, i) => [
        [i + 0.5, 1],
        [i + 1, 0],
      ]).flat(),
    ],
    cs = [
      [-1.5, 1],
      [-1, 0],
      [N + 0.5, 1],
    ];
  const words = (f, label) => (g, a) => {
    const s = Math.max(1, Math.ceil(3 / (EVERY * a.k)));
    for (let k = at(a.T(a.x0)); k <= at(a.T(a.x1)); k += s)
      chip(g, a, k * EVERY, k * EVERY + N * BIT, label(f(k)), a.c, a.C.bg);
  };
  const lanes = [
    { name: "CS", c: "mut", sub: "chip select", draw: wire(() => cs) },
    { name: "SCLK", c: "mut", sub: "clock, 1 MHz", draw: wire(() => clk) },
    { name: "MOSI", c: "l5", sub: "to the sensor", draw: wire(bits(() => CMD)) },
    { name: "MISO", c: "l4", sub: "from the sensor", draw: wire(bits(raw)) },
    {
      name: "SPI",
      c: "l4",
      sub: "decoded",
      val: (t) => hex(word(at(t))),
      draw: words(word, (v) => `sent ${hex(cmd())}, got ${hex(v)}`),
    },
    {
      name: "Temperature",
      c: "l2",
      sub: "by a script",
      size: 1.9,
      val: (t) => deg(at(t)),
      draw(g, a) {
        const lo = last ? -260 : 40.6,
          hi = last ? 260 : 43.9,
          Y = (v) => a.y + a.h - ((v - lo) / (hi - lo)) * a.h,
          s = Math.max(1, Math.floor(1.2 / (EVERY * a.k)));
        g.strokeStyle = a.c;
        g.lineWidth = 2;
        g.beginPath();
        for (let k = at(a.T(a.x0)); k <= at(a.T(a.x1)); k += s) {
          const t = k * EVERY + N * BIT;
          if (k > 0) g.lineTo(a.X(t), Y(value(Math.max(0, k - s))));
          g.lineTo(a.X(t), Y(value(k)));
          g.lineTo(Math.min(a.x1, a.X(t + s * EVERY)), Y(value(k)));
        }
        g.stroke();
        const m = at(a.T((a.x0 + a.x1) / 2));
        if (EVERY * a.k > 300) {
          g.fillStyle = a.C.ink;
          g.font = fontOf(a.C, 13, 600, 1);
          const y = Y(value(m));
          g.fillText(deg(m), Math.max(a.x0 + 8, a.X(m * EVERY + (N + 2) * BIT)), y > a.y + 18 ? y - 11 : y + 13);
        }
      },
    },
  ];
  const AT = [
      ["One transfer", 0.9 + 8 * BIT, 30 * BIT],
      ["Ten transfers", 0.9 + 4.6 * EVERY, 11 * EVERY],
      ["Two seconds", 1, 2],
    ],
    wide = el("output", { cls: "wide" }, span(AT[0][2])),
    said = el("p", { cls: "said", role: "status" });
  const o = {
      label:
        "Four wires of an SPI bus, the decoded words, and the temperature made from them. " +
        "Use the arrow keys to move, plus and minus to zoom.",
      t: AT[0][1],
      w: AT[0][2],
      min: 6e-6,
      max: END,
      lo: 0,
      hi: END,
      ref: (t) => at(t) * EVERY,
      lanes,
      moved: (v) => {
        wide.textContent = span(v.w);
      },
    },
    tl = timeline(host, p, o);
  const tell = () => {
    const k = 900;
    said.textContent = last
      ? `Read from the wrong end, ${hex(raw(k))} becomes ${hex(word(k))}, or ${deg(k)}. The wires are the same.`
      : `${hex(raw(k))} is ${thin(raw(k))}. Divided by 128, it is ${deg(k)}.`;
    p.dirty = true;
  };
  host.append(
    row(
      chips(
        "How long a look",
        AT.map((x) => x[0]),
        (i) => tl.go(AT[i][1], AT[i][2], 1700),
      ),
      el("span", { cls: "grow" }),
      wide,
      zoomer(tl, o),
    ),
    row(
      chips("Order of the bits", ["Highest bit first", "Lowest bit first"], (i) => {
        last = i === 1;
        tell();
      }),
    ),
    said,
  );
  tell();
  return { draw: tl.draw, tick: tl.tick };
};
