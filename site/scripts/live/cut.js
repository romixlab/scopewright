// A millisecond taken out of a tone.
W.cut = (host, p) => {
  let f = 1000,
    open = 1,
    goal = 0,
    play = null;
  const c = canvas(
      host,
      "A tone with one millisecond taken out, and below it the size of the step at the joint for each frequency",
      { cls: "cutc" },
    ),
    jump = (f) => 2 * Math.abs(Math.sin(Math.PI * f * 1e-3)),
    said = el("p", { cls: "said", role: "status" });
  const tell = () => {
    const j = jump(f) / 2;
    said.textContent =
      j < 0.02
        ? `At ${f} Hz the two ends meet. Nobody hears that a packet is missing.`
        : `At ${f} Hz the two ends miss each other by ${(j * 100).toFixed(0)} % of the full height. That is a click.`;
  };
  const sl = slide(
    "Tone",
    300,
    2200,
    1,
    f,
    (v) => {
      f = Math.abs(v - 1000) < 5 ? 1000 : Math.abs(v - 2000) < 5 ? 2000 : v;
      if (f !== v) sl.put(f);
      tell();
      if (play) start();
      p.dirty = true;
    },
    (v) => v + " Hz",
  );
  const start = () => {
    const n = (SR * 0.8) | 0,
      d = new Float32Array(n),
      cut = SR / 1000;
    for (let i = 0; i < n; i++) {
      const e = Math.min(1, i / 600, (n - i) / 600),
        s = i < n / 2 ? i : i + cut;
      d[i] = 0.4 * e * Math.sin((TAU * f * s) / SR);
    }
    const me = sound(d, SR, {
      loop: true,
      gain: 0.5,
      end: () => {
        if (play === me) {
          play = null;
          b.textContent = "Listen";
        }
      },
    });
    play = me;
    b.textContent = "Stop";
  };
  const b = btn("Listen", () => (play ? hush() : start()), "b pri");
  host.append(
    row(
      b,
      sl,
      btn("Pull apart", () => {
        goal = goal ? 0 : 1;
      }),
    ),
    said,
  );
  tell();
  return {
    away: hush,
    go: () => {
      open = goal = 0;
      f = 440;
      sl.put(f);
      tell();
    },
    tick: (dt) => {
      if (open === goal) return false;
      const d = goal - open;
      open = Math.abs(d) < 0.01 || calm.matches ? goal : open + d * Math.min(1, dt * 5);
      return true;
    },
    draw() {
      const { g, w, h } = pen(c),
        C = p.C,
        H = h * 0.64,
        m = H * 0.5,
        A = H * 0.32,
        ms = w < 600 ? 5 : 8,
        k = w / (ms + 2 * open) / 1,
        x1 = w / 2 - open * k * 0.5,
        x2 = w / 2 + open * k * 0.5;
      g.lineWidth = 3;
      g.lineJoin = "round";
      const s = (t) => Math.sin(TAU * f * t * 1e-3 + 0.6),
        tr = (from, to, off, col, al = 1) => {
          g.globalAlpha = al;
          g.strokeStyle = col;
          g.beginPath();
          for (let x = from; x <= to; x += 1) g.lineTo(x, m - A * s((x - off) / k));
          g.stroke();
          g.globalAlpha = 1;
        };
      tr(0, x1, x1, C.l1);
      tr(x2, w, x2 - k, C.l1);
      if (open > 0.03) {
        tr(x1, x1 + k * open, x1, C.red, open);
        g.fillStyle = C.red;
        g.globalAlpha = open;
        g.font = fontOf(C, 13, 700);
        g.textBaseline = "middle";
        const t = "one packet, 1 ms";
        if (k * open > 60) g.fillText(t, (x1 + x2) / 2 - g.measureText(t).width / 2, H - 10);
        g.globalAlpha = 1;
      } else {
        const ya = m - A * s(0),
          yb = m - A * s(1);
        g.fillStyle = C.red;
        if (Math.abs(ya - yb) > 2) g.fillRect(x1 - 1.5, Math.min(ya, yb), 3, Math.abs(ya - yb));
        g.beginPath();
        g.arc(x1, ya, 6, 0, 7);
        g.arc(x1, yb, 6, 0, 7);
        g.fill();
      }
      const y0 = h - 20,
        hh = h - H - 52,
        X = (q) => ((q - 300) / 1900) * w;
      g.beginPath();
      g.moveTo(0, y0);
      for (let x = 0; x <= w; x += 2) g.lineTo(x, y0 - (jump(300 + (x / w) * 1900) / 2) * hh);
      g.lineTo(w, y0);
      g.fillStyle = C.l2;
      g.globalAlpha = 0.3;
      g.fill();
      g.globalAlpha = 1;
      g.strokeStyle = C.l2;
      g.lineWidth = 2;
      g.stroke();
      g.font = fontOf(C, 12, 600, 1);
      g.textBaseline = "middle";
      g.fillStyle = C.mut;
      for (const q of [500, 1000, 1500, 2000]) {
        if (w < 420 && q % 1000) continue;
        g.fillText(q + " Hz", clamp(X(q) - 20, 0, w - 50), h - 8);
      }
      g.fillText("size of the step at the joint", 4, H + 12);
      g.fillStyle = C.red;
      g.beginPath();
      g.arc(X(f), y0 - (jump(f) / 2) * hh, 6, 0, 7);
      g.fill();
    },
  };
};
