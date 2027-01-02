// The time between two noises, as a histogram.
W.gaps = (host, p) => {
  const c = canvas(host, "Histogram of the time between one noise and the next", { cls: "bars" });
  let only = 0,
    hov = null,
    grow = 0;
  const gaps = (k) => {
      const l = NOISES.filter((n) => k === null || n.k === k).map((n) => n.t);
      return l.slice(1).map((t, i) => t - l[i]);
    },
    B = 46,
    lo = Math.log10(0.5),
    hi = Math.log10(2500),
    bins = (gs) => {
      const b = Array(B).fill(0);
      gs.forEach((x) => b[clamp(Math.floor(((Math.log10(Math.max(x, 0.5)) - lo) / (hi - lo)) * B), 0, B - 1)]++);
      return b;
    },
    sets = [bins(gaps(null)), bins(gaps(0))],
    now = [...sets[0]];
  host.append(
    row(
      chips("Noises", ["All 412", "The 66 alike"], (i) => {
        only = i;
        grow = 1;
      }),
    ),
  );
  const ticks = [
    [1, "1 s"],
    [10, "10 s"],
    [60, "1 min"],
    [434, "7 min 14 s"],
    [1800, "30 min"],
  ];
  c.addEventListener("pointermove", (e) => {
    const r = c.getBoundingClientRect();
    hov = Math.floor(((e.clientX - r.left) / r.width) * B);
    p.dirty = true;
  });
  c.addEventListener("pointerleave", () => {
    hov = null;
    p.dirty = true;
  });
  return {
    set: (i) => {
      only = i;
      now.splice(0, B, ...sets[i]);
      p.dirty = true;
    },
    tick: (dt) => {
      let m = false;
      for (let i = 0; i < B; i++) {
        const d = sets[only][i] - now[i];
        if (Math.abs(d) > 0.05) {
          now[i] += calm.matches ? d : d * Math.min(1, dt * 7);
          m = true;
        } else now[i] = sets[only][i];
      }
      return m;
    },
    draw() {
      const { g, w, h } = pen(c),
        C = p.C,
        H = h - 30,
        top = 70,
        bw = w / B,
        bx = (s) => ((Math.log10(s) - lo) / (hi - lo)) * w;
      g.textBaseline = "middle";
      for (const [s, n] of ticks) {
        const x = bx(s),
          m = s === 434;
        g.fillStyle = m && only ? C.red : C.line;
        g.fillRect(x, 0, m && only ? 2 : 1, H);
        g.fillStyle = m && only ? C.red : C.mut;
        g.font = fontOf(C, m && only ? 15 : 12, m && only ? 750 : 600, 1);
        if (!(w < 500 && s === 1800)) g.fillText(n, Math.min(x + 5, w - g.measureText(n).width - 2), h - 13);
      }
      now.forEach((v, i) => {
        const y = Math.min(1, v / top) * (H - 26);
        g.fillStyle = only ? C.red : C.l1;
        g.globalAlpha = hov === i || hov == null ? 1 : 0.6;
        if (v > 0.1) g.fillRect(i * bw + 1, H - y, bw - 2, y);
        g.globalAlpha = 1;
        if (hov === i && sets[only][i]) {
          g.fillStyle = C.ink;
          g.font = fontOf(C, 14, 700, 1);
          const s = sets[only][i] + " times",
            tw = g.measureText(s).width;
          g.fillText(s, clamp(i * bw + bw / 2 - tw / 2, 0, w - tw), H - y - 12);
        }
      });
      g.fillStyle = C.ink;
      g.fillRect(0, H, w, 1.5);
      if (only && now[clamp(Math.floor(((Math.log10(434) - lo) / (hi - lo)) * B), 0, B - 1)] > 60) {
        g.font = fontOf(C, clamp(w * 0.03, 15, 24), 800);
        const s = "All 65 gaps are the same",
          tw = g.measureText(s).width;
        g.fillStyle = C.ink;
        g.fillText(s, Math.max(0, bx(434) - tw - 26), H * 0.3);
      }
    },
  };
};
