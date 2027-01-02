// Four registers, and the write on the wire.
W.regs = (host, p) => {
  const R = [
      ["0x10", "TRIM_WANTED", 2304, 1, (v) => "+" + v + " ppb"],
      ["0x12", "TRIM_IN_USE", 0, 0, (v) => (v ? "+" + v + " ppb" : "0 ppb")],
      ["0x14", "BUFFER", 4310, 0, (v) => (v / 1000).toFixed(2) + " ms"],
      ["0x16", "STATUS", 1, 0, (v) => (v & 1 ? "locked, no error" : "")],
    ],
    tb = el("div", { cls: "regs" }),
    said = el("p", { cls: "said", role: "status" });
  let tries = 0,
    took = 0,
    anim = 1,
    bytes = [0x84, 0x10, 0x09, 0x00];
  const rnd = rng(8);
  const cells = R.map(([a, name, , rw, say], i) => {
    const b = el("div", { cls: "bits", role: "group", "aria-label": name }),
      v = el("output", {}),
      r = el("div", { cls: "reg" + (rw ? " rw" : "") }, el("span", { cls: "ad" }, a), el("b", {}, name), v, b);
    for (let k = 15; k >= 0; k--)
      b.append(
        rw
          ? btn(
              "0",
              () => {
                R[i][2] ^= 1 << k;
                write();
              },
              "bit",
              { "aria-label": "bit " + k },
            )
          : el("i", { cls: "bit" }, "0"),
      );
    tb.append(r);
    return () => {
      const x = R[i][2];
      v.textContent = hex(x, 4) + "  " + say(x);
      [...b.children].forEach((e, j) => {
        const on = (x >> (15 - j)) & 1;
        e.textContent = on;
        e.classList.toggle("on", !!on);
        if (rw) e.setAttribute("aria-pressed", String(!!on));
      });
      r.classList.toggle("odd", i === 1 && x !== R[0][2]);
    };
  });
  const show = () => cells.forEach((f) => f());
  function write() {
    const v = R[0][2];
    bytes = [0x84, 0x10, (v >> 8) & 255, v & 255];
    tries++;
    const ok = rnd() < 8e-9 / TICK;
    if (ok) {
      R[1][2] = v;
      took++;
    }
    anim = calm.matches ? 1 : 0;
    said.textContent =
      (ok ? "This time the speaker took the value over. " : "Acknowledged on the bus, and not in use. ") +
      `${took} of ${tries} writes so far did anything.`;
    show();
    p.dirty = true;
  }
  host.append(
    tb,
    row(
      btn(
        "Write 0x0900 again",
        () => {
          R[0][2] = 2304;
          write();
        },
        "b pri",
      ),
    ),
    said,
  );
  const c = canvas(host, "The write as clock and data on the I2C bus", { cls: "wire" });
  show();
  said.textContent = "Every write is acknowledged. The value in use stays at zero.";
  return {
    tick: (dt) => {
      if (anim >= 1) return false;
      anim = Math.min(1, anim + dt / 0.9);
      return true;
    },
    draw() {
      const { g, w, h } = pen(c),
        C = p.C,
        few = w < 620,
        bs = few ? bytes.slice(0, 2) : bytes,
        n = bs.length * 9,
        k = (w - 16) / (n + 6) / 2.5e-6,
        a = { X: (t) => 8 + (t / 2.5e-6 + 2) * 2.5e-6 * k, y: 30, h: h - 40, C, c: C.l4 };
      g.textBaseline = "middle";
      g.save();
      g.beginPath();
      g.rect(0, 0, Math.max(1, smooth(0, 1, anim) * w), h);
      g.clip();
      i2cBits(g, a, 0, bs, 2.5e-6);
      const nm = ["write to 0x42", "register 0x10", hex(bytes[2]), hex(bytes[3])];
      bs.forEach((b, i) => {
        const x0 = a.X(i * 9 * 2.5e-6) + 2,
          x1 = a.X((i * 9 + 8) * 2.5e-6) - 2,
          xa = a.X((i * 9 + 9) * 2.5e-6) - 2;
        g.fillStyle = C.l4;
        g.fillRect(x0, 2, x1 - x0, 22);
        g.fillStyle = C.bg;
        g.font = fontOf(C, 13, 650, 1);
        g.fillText(nm[i], x0 + 7, 13);
        g.fillStyle = C.l1;
        g.fillRect(x1 + 2, 2, xa - x1 - 2, 22);
        g.fillStyle = C.bg;
        if (xa - x1 > 30) g.fillText("ok", x1 + 7, 13);
      });
      g.restore();
    },
  };
};
