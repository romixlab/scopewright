// Every noise of the night by how it rings.
const GCOL = ["red", "l1", "l2", "l3", "l4", "l5"];
W.groups = (host, p) => {
  const c = canvas(host, "Every noise of the night as a dot, by its frequency and how fast it fades", { cls: "dots" }),
    P = NOISES.map((n) => ({ n, x: (Math.log10(n.f) - 1.8) / 2.1, y: (Math.log10(n.d) + 3) / 3.1 }));
  let far = 0.036,
    G = [],
    pick = -1,
    hov = null,
    grp = null;
  function sort() {
    const par = P.map((_, i) => i),
      find = (i) => {
        while (par[i] !== i) i = par[i] = par[par[i]];
        return i;
      };
    for (let i = 0; i < P.length; i++) {
      let near = 0;
      for (let j = 0; j < P.length; j++) {
        const d = (P[i].x - P[j].x) ** 2 + (P[i].y - P[j].y) ** 2;
        if (j !== i && d < far * far) near++;
      }
      P[i].core = near > 4;
    }
    for (let i = 0; i < P.length; i++)
      if (P[i].core)
        for (let j = 0; j < i; j++)
          if (P[j].core && (P[i].x - P[j].x) ** 2 + (P[i].y - P[j].y) ** 2 < far * far) par[find(i)] = find(j);
    for (let i = 0; i < P.length; i++) P[i].r = P[i].core ? find(i) : -1;
    for (const a of P)
      if (!a.core) {
        let b = null,
          m = far * far;
        for (const q of P)
          if (q.core) {
            const d = (a.x - q.x) ** 2 + (a.y - q.y) ** 2;
            if (d < m) {
              m = d;
              b = q;
            }
          }
        if (b) a.r = b.r;
      }
    const m = new Map();
    P.forEach((a) => a.r >= 0 && m.set(a.r, (m.get(a.r) ?? 0) + 1));
    G = [...m]
      .sort((a, b) => b[1] - a[1])
      .map(([r, n]) => {
        const all = P.filter((a) => a.r === r),
          sp = all.filter((a) => a.n.k === 0).length;
        return {
          r,
          n,
          sp,
          cl: sp > n / 2,
          cx: all.reduce((s, a) => s + a.x, 0) / n,
          cy: all.reduce((s, a) => s + a.y, 0) / n,
        };
      });
    let j = 1;
    G.forEach((x) => (x.c = x.cl ? "red" : GCOL[1 + ((j++ - 1) % 5)]));
    P.forEach((a) => (a.g = G.find((x) => x.r === a.r)));
    const k = G.find((x) => x.cl);
    said.textContent =
      `${G.length} group${G.length === 1 ? "" : "s"}, ${P.filter((a) => !a.g).length} noises like no other. ` +
      (k
        ? k.n === 66
          ? "One group has 66 members, evenly spread over the night."
          : `The red group has ${k.n} members.`
        : "The speaker has no group of its own. Ask for more likeness.");
    p.dirty = true;
  }
  const said = el("p", { cls: "said", role: "status" }),
    sl = slide(
      "How unlike a group may be",
      0.02,
      0.16,
      0.002,
      far,
      (v) => {
        far = v;
        sort();
      },
      (v) => (v < 0.04 ? "very little" : v < 0.075 ? "a little" : v < 0.11 ? "a lot" : "nearly all"),
    );
  host.append(
    row(
      sl,
      btn("Hear the noise picked", () => {
        const n = (P[pick] ?? P.find((a) => a.n.k === 0)).n,
          d = new Float32Array(SR),
          r = rng(3);
        for (let i = 0; i < SR; i++) {
          const t = i / SR;
          d[i] =
            n.a *
            Math.exp(-t / n.d) *
            (Math.sin(TAU * n.f * t) + (n.k === 1 || n.k === 2 ? 0.5 * (r() - 0.5) * Math.exp(-t / 0.01) : 0));
        }
        sound(d, SR, { gain: 0.6 });
      }),
    ),
    said,
  );
  sort();
  const at = (e) => {
    const r = c.getBoundingClientRect(),
      X = e.clientX - r.left,
      Y = e.clientY - r.top;
    let b = -1,
      m = 900;
    P.forEach((a, i) => {
      const d = (a.px - X) ** 2 + (a.py - Y) ** 2;
      if (d < m) {
        m = d;
        b = i;
      }
    });
    return b;
  };
  c.addEventListener("pointermove", (e) => {
    hov = at(e);
    p.dirty = true;
  });
  c.addEventListener("pointerleave", () => {
    hov = null;
    p.dirty = true;
  });
  c.addEventListener("pointerdown", (e) => {
    pick = at(e);
    p.dirty = true;
  });
  return {
    away: hush,
    draw() {
      const { g, w, h } = pen(c),
        C = p.C,
        bh = 64,
        H = h - bh - 26,
        px = (x) => 44 + x * (w - 64),
        py = (y) => H - 14 - y * (H - 30);
      g.font = fontOf(C, 12, 600, 1);
      g.textBaseline = "middle";
      for (const f of [100, 300, 1000, 3000]) {
        const x = px((Math.log10(f) - 1.8) / 2.1);
        g.fillStyle = C.line;
        g.fillRect(x, 0, 1, H);
        g.fillStyle = C.mut;
        g.fillText(f >= 1000 ? f / 1000 + " kHz" : f + " Hz", x + 4, H - 6);
      }
      for (const d of [0.003, 0.03, 0.3]) {
        const y = py((Math.log10(d) + 3) / 3.1);
        g.fillStyle = C.line;
        g.fillRect(0, y, w, 1);
        g.fillStyle = C.mut;
        g.fillText(d * 1000 + " ms", 2, y - 8);
      }
      const f = hov != null && hov >= 0 ? hov : pick,
        fg = f >= 0 ? P[f].g : null;
      for (const a of P) {
        a.px = px(a.x);
        a.py = py(a.y);
        g.globalAlpha = fg && a.g !== fg ? 0.25 : a.g ? 0.85 : 0.5;
        g.fillStyle = a.g ? C[a.g.c] : C.mut;
        g.beginPath();
        g.arc(a.px, a.py, a.g?.cl ? 4.5 : 3.6, 0, 7);
        g.fill();
      }
      g.globalAlpha = 1;
      g.font = fontOf(C, 15, 750);
      for (const x of G) {
        if (x.n < 12) continue;
        const s = x.n + " alike",
          tw = g.measureText(s).width,
          X = clamp(px(x.cx) - tw / 2, 4, w - tw - 8),
          Y = clamp(py(x.cy) - 34, 14, H - 14);
        g.fillStyle = C.bg;
        g.globalAlpha = 0.85;
        g.fillRect(X - 5, Y - 11, tw + 10, 22);
        g.globalAlpha = 1;
        g.fillStyle = C[x.c];
        g.fillText(s, X, Y);
      }
      if (f >= 0) {
        const a = P[f];
        g.strokeStyle = C.ink;
        g.lineWidth = 2;
        g.beginPath();
        g.arc(a.px, a.py, 9, 0, 7);
        g.stroke();
        const s = `${clock(a.n.t, 1)}, rings at ${thin(a.n.f)} Hz, fades in ${(a.n.d * 1000).toPrecision(2)} ms`;
        g.font = fontOf(C, 13, 600, 1);
        const tw = g.measureText(s).width + 16,
          X = clamp(a.px + 14, 0, w - tw),
          Y = clamp(a.py - 26, 0, H - 24);
        g.fillStyle = C.ink;
        g.fillRect(X, Y, tw, 24);
        g.fillStyle = C.bg;
        g.fillText(s, X + 8, Y + 12);
      }
      const y0 = H + 8;
      g.fillStyle = C.line;
      g.fillRect(0, y0, w, 1);
      P.forEach((a, i) => {
        const x = (a.n.t / NIGHT) * w,
          on = !fg || a.g === fg;
        g.fillStyle = a.g ? C[a.g.c] : C.mut;
        g.globalAlpha = on ? (a.g?.cl ? 1 : 0.55) : 0.12;
        const hh = a.g?.cl ? bh - 8 : (bh - 8) * 0.55;
        g.fillRect(x, y0 + bh - hh, i === f ? 3 : 1.5, hh);
      });
      g.globalAlpha = 1;
      g.font = fontOf(C, 12, 600, 1);
      g.fillStyle = C.mut;
      for (let i = 0; i < 8; i += w < 500 ? 2 : 1) g.fillText(clock(i * 3600), (i / 8) * w, h - 7);
    },
  };
};
