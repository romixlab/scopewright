// The night before the repair and the one after it.
W.prove = (host, p) => {
  let cut = 0.5,
    drag = false;
  const c = canvas(host, "The night before and the night after the fix. Drag the line to compare them.", {
    cls: "wipe",
    tabindex: "0",
  });
  const mv = (e) => {
    const r = c.getBoundingClientRect();
    cut = clamp((e.clientX - r.left) / r.width, 0, 1);
    p.dirty = true;
  };
  c.addEventListener("pointerdown", (e) => {
    drag = true;
    c.setPointerCapture(e.pointerId);
    mv(e);
  });
  c.addEventListener("pointermove", (e) => drag && mv(e));
  for (const n of ["pointerup", "pointercancel"]) c.addEventListener(n, () => (drag = false));
  c.addEventListener("keydown", (e) => {
    const d = { ArrowLeft: -0.04, ArrowRight: 0.04 }[e.key];
    if (d) {
      e.preventDefault();
      cut = clamp(cut + d);
      p.dirty = true;
    }
  });
  return {
    draw() {
      const { g, w, h } = pen(c),
        C = p.C,
        H = h - 24,
        x = cut * w,
        X = (t) => (t / NIGHT) * w;
      const night = (a, b, fixed) => {
        g.save();
        g.beginPath();
        g.rect(a, 0, b - a, H);
        g.clip();
        g.fillStyle = fixed ? C.off : C.bg;
        g.fillRect(a, 0, b - a, H);
        g.fillStyle = C.l5;
        for (let i = 0; i < w; i += 3) {
          const v = 0.22 + 0.1 * hash(i + (fixed ? 999 : 0));
          g.fillRect(i, H * 0.48 - v * H, 2, v * H);
        }
        if (!fixed) {
          g.fillStyle = C.red;
          for (let k = 1; k <= CLICKS; k++) g.fillRect(X(k * GAP) - 1, H * 0.08, 2, H * 0.44);
        }
        const Y = (v) => H * 0.94 - ((v - 3.9) / 1.2) * H * 0.34;
        g.beginPath();
        if (!fixed)
          for (let k = 0; k <= CLICKS; k++) {
            g.lineTo(X(k * GAP), Y(4));
            g.lineTo(X((k + 1) * GAP), Y(5));
          }
        else for (let i = 0; i <= w; i += 3) g.lineTo(i, Y(4.5 + 0.05 * Math.sin(i / 47) + 0.03 * Math.sin(i / 11)));
        g.strokeStyle = C.l3;
        g.lineWidth = 2;
        g.stroke();
        g.restore();
      };
      night(0, x, false);
      night(x, w, true);
      g.fillStyle = C.ink;
      g.fillRect(x - 1.5, 0, 3, H);
      g.beginPath();
      g.arc(x, H / 2, 17, 0, 7);
      g.fill();
      g.fillStyle = C.bg;
      for (const s of [-1, 1]) {
        g.beginPath();
        g.moveTo(x + s * 4, H / 2 - 6);
        g.lineTo(x + s * 11, H / 2);
        g.lineTo(x + s * 4, H / 2 + 6);
        g.fill();
      }
      g.textBaseline = "middle";
      const big = clamp(w * 0.026, 15, 26);
      g.font = fontOf(C, big, 800);
      const s = "First night: 66 packets lost",
        t = "Second night: none",
        tw = g.measureText(t).width;
      g.fillStyle = C.ink;
      g.save();
      g.beginPath();
      g.rect(0, 0, x, H);
      g.clip();
      lab(s, 12);
      g.restore();
      g.save();
      g.beginPath();
      g.rect(x, 0, w - x, H);
      g.clip();
      lab(t, w - tw - 12);
      g.restore();
      function lab(s, q) {
        g.globalAlpha = 0.9;
        g.fillStyle = C.bg;
        g.fillRect(q - 5, H * 0.53 - big * 0.75, g.measureText(s).width + 10, big * 1.5);
        g.globalAlpha = 1;
        g.fillStyle = C.ink;
        g.fillText(s, q, H * 0.53);
      }
      g.font = fontOf(C, 12, 600, 1);
      g.fillStyle = C.mut;
      for (let i = 0; i < 8; i += w < 500 ? 2 : 1) g.fillText(clock(i * 3600), (i / 8) * w + 3, h - 9);
    },
  };
};
