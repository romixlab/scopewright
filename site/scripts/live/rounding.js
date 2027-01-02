// The same clock, once written in femtoseconds and once in whole picoseconds.
W.round = (host, p) => {
  let n = 1;
  const TRUE = 1e15 / 24.576e6,
    c = canvas(host, "The edge of the same clock from two files, one in femtoseconds and one in picoseconds", {
      cls: "edges",
    }),
    big = el("p", { cls: "big", role: "status" }),
    lag = () => n * (TRUE - 40690e3) * 1e-15,
    num = (x) => (x < 1e4 ? String(Math.round(x)) : thin(Math.round(x)));
  const tell = () => {
      big.replaceChildren(
        "After ",
        el("b", {}, num(n) + (n === 1 ? " tick" : " ticks")),
        ` (${span(n * TRUE * 1e-15)}) the coarse file is `,
        el("b", {}, span(lag())),
        " early.",
      );
      p.dirty = true;
    },
    sl = slide(
      "Ticks of the clock",
      0,
      11.85,
      0.01,
      0,
      (v) => {
        n = Math.round(10 ** v);
        tell();
      },
      () => span(n * TRUE * 1e-15),
    );
  host.append(
    row(
      sl,
      ...[
        ["One tick", 0],
        ["1 s", Math.log10(24.576e6)],
        ["One night", Math.log10(24.576e6 * 28800)],
      ].map(([t, v]) =>
        btn(
          t,
          () => {
            sl.input.value = v;
            sl.input.dispatchEvent(new Event("input", { bubbles: true }));
          },
          "chip",
        ),
      ),
    ),
    big,
  );
  tell();
  return {
    go: () => {
      n = 15;
      tell();
    },
    draw() {
      const { g, w, h } = pen(c),
        C = p.C,
        L = lag(),
        m = 10 ** Math.ceil(Math.log10(L)),
        W = m * (L / m > 0.5 ? 2.2 : L / m > 0.2 ? 1 : 0.5),
        x0 = w * 0.62,
        X = (t) => x0 + (t / W) * w * 0.8,
        H = h - 30,
        ln = (y, t, col, s, f) => {
          const x = X(t),
            a = H * 0.34;
          g.strokeStyle = col;
          g.lineWidth = 3;
          g.beginPath();
          g.moveTo(0, y + a);
          g.lineTo(x, y + a);
          g.lineTo(x, y);
          g.lineTo(w, y);
          g.stroke();
          g.fillStyle = col;
          g.globalAlpha = 0.14;
          g.fillRect(x, y, w - x, a);
          g.globalAlpha = 1;
          g.font = fontOf(C, 15, 750);
          g.textBaseline = "middle";
          g.fillStyle = C.ink;
          g.fillText(s, 4, y + 10);
          g.font = fontOf(C, 13, 500);
          g.fillStyle = C.mut;
          g.fillText(f, 4, y + 30);
        };
      ln(H * 0.06, 0, C.l1, "File in fs", "40,690,104 fs a tick, on average exact");
      ln(H * 0.56, -L, C.l2, "File in ps", "40,690 ps a tick");
      g.fillStyle = C.red;
      g.fillRect(X(-L), H * 0.47, Math.max(1.5, X(0) - X(-L)), 3);
      g.font = fontOf(C, 15, 800);
      const s = span(L),
        tw = g.measureText(s).width;
      g.fillText(s, clamp((X(-L) + X(0)) / 2 - tw / 2, 4, w - tw - 4), H * 0.47 - 13);
      const st = W / 5;
      for (let i = -12; i < 8; i++) {
        const x = X(i * st);
        if (x < 0 || x > w) continue;
        g.fillStyle = C.line;
        g.fillRect(x, 0, 1, H + 8);
        g.fillStyle = C.mut;
        g.font = fontOf(C, 12, 600, 1);
        if (x < w - 60 && (w > 600 || i % 2 === 0))
          g.fillText(i ? (i > 0 ? "+" : "−") + span(Math.abs(i * st)) : "0", x + 4, h - 10);
      }
    },
  };
};
