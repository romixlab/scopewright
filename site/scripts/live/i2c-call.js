// One I2C transfer, part by part: a click on a part says what it is.
W.call = (host, p) => {
  const BIT = 2.5e-6,
    B1 = [0x84, 0x14],
    B2 = [0x85, 0x13, 0x88],
    T2 = 24 * BIT;
  let at = 1;
  const P = [
    ["Start", -2, 0, "The data line falls while the clock line is high. Every chip on the bus now listens."],
    [
      "Write to 0x42",
      0,
      8.6,
      "Seven bits of address and one bit for the direction. The chip at 0x42 pulls the ninth bit low: it is there.",
    ],
    [
      "Register 0x14",
      9,
      17.6,
      "The first byte after the address. This chip takes it as the number of a register. " +
        "The bus itself knows nothing about registers.",
    ],
    [
      "Start again",
      21,
      23.9,
      "A start without a stop before it. So no other master can take the bus between the question and the answer.",
    ],
    ["Read from 0x42", 24, 32.6, "The same address with the last bit set. From here on the chip moves the data line."],
    ["0x13", 33, 41.6, "The upper byte of the answer. The master acknowledges it and so asks for one more."],
    [
      "0x88",
      42,
      50.6,
      "The lower byte. Together they are 0x1388, or 5000, and the register map says 5.000 ms. " +
        "The master does not acknowledge it, which ends the reading.",
    ],
    ["Stop", 51, 53.5, "The data line rises while the clock line is high. The bus is free."],
  ];
  const c = canvas(host, "Clock and data of one I2C transfer with its parts", { cls: "wire" }),
    said = el("p", { cls: "said", role: "status" }),
    set = (i) => {
      at = i;
      ch.set(i);
      said.textContent = P[i][3];
      p.dirty = true;
    },
    ch = chips(
      "Parts of the transfer",
      P.map((x) => x[0]),
      set,
      at,
    );
  host.append(row(ch), said);
  said.textContent = P[at][3];
  const geo = (w) => {
    const few = w < 700,
      lo = few && P[at][1] > 20 ? 20 : -5,
      hi = few && lo < 0 ? 24 : 56;
    return { lo, k: w / (hi - lo) };
  };
  c.style.cursor = "pointer";
  c.addEventListener("click", (e) => {
    const r = c.getBoundingClientRect(),
      q = geo(r.width),
      b = (e.clientX - r.left) / q.k + q.lo;
    set(P.reduce((m, x, i) => (Math.abs((x[1] + x[2]) / 2 - b) < Math.abs((P[m][1] + P[m][2]) / 2 - b) ? i : m), 0));
  });
  return {
    draw() {
      const { g, w, h } = pen(c),
        C = p.C,
        q = geo(w),
        X = (t) => (t / BIT - q.lo) * q.k,
        a = { X, y: 44, h: h - 48, C, c: C.l4 };
      g.textBaseline = "middle";
      g.fillStyle = C.l4;
      g.globalAlpha = 0.16;
      g.fillRect((P[at][1] - q.lo) * q.k, 0, (P[at][2] - P[at][1]) * q.k, h);
      g.globalAlpha = 1;
      i2cBits(g, a, 0, B1, BIT);
      i2cBits(g, a, T2, B2, BIT, 1);
      P.forEach((x, i) => {
        const x0 = (x[1] - q.lo) * q.k,
          ww = (x[2] - x[1]) * q.k,
          byte = i % 7 && i !== 3;
        if (!byte) return;
        g.fillStyle = i === at ? C.ink : C.l4;
        g.fillRect(x0, 4, ww, 26);
        g.fillStyle = C.bg;
        g.font = fontOf(C, 13, 600, 1);
        g.fillText(x[0], x0 + 6, 18, ww - 10);
      });
    },
  };
};
