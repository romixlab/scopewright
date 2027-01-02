// A timeline: lanes over one axis, to drag, zoom, and read. The plain wheel stays with the page.
const STEPS = [10, 30, 60, 120, 300, 600, 1800, 3600, 7200, 14400, 86400];
function timeline(host, p, o) {
  const c = canvas(host, o.label, { tabindex: "0", cls: "tl" }),
    v = { t: o.t, w: o.w },
    me = { c, v, hover: null, fly: null };
  const lim = () => {
    v.w = clamp(v.w, o.min, o.max);
    const s = v.w * 0.5;
    v.t = clamp(v.t, o.lo + Math.min(s, (o.hi - o.lo) / 2), o.hi - Math.min(s, (o.hi - o.lo) / 2));
    p.dirty = true;
    o.moved?.(v);
  };
  let hw = 0;
  const pw = () => c.clientWidth - hw,
    at = (x) => v.t + ((x - hw) / pw() - 0.5) * v.w;
  me.zoom = (f, x) => {
    me.fly = null;
    const px = x ?? hw + pw() / 2,
      t = at(px),
      w0 = v.w;
    v.w = clamp(v.w * f, o.min, o.max);
    v.t = t - ((t - v.t) * v.w) / w0;
    lim();
  };
  me.go = (t, w, ms = 1500) => {
    if (calm.matches || !ms) {
      v.t = t;
      v.w = w;
      lim();
      return;
    }
    me.fly = { t, w, t0: v.t, w0: v.w, s: 0, ms };
  };
  me.tick = (dt) => {
    const f = me.fly;
    if (!f) return false;
    f.s = Math.min(1, f.s + (dt * 1000) / f.ms);
    const e = smooth(0, 1, f.s),
      w = Math.exp(mix(Math.log(f.w0), Math.log(f.w), e)),
      g = Math.abs(f.w0 - f.w) < f.w * 1e-6 ? e : (f.w0 - w) / (f.w0 - f.w);
    v.w = w;
    v.t = mix(f.t0, f.t, g);
    if (f.s >= 1) me.fly = null;
    o.moved?.(v);
    return true;
  };
  const pts = new Map();
  let pinch = 0;
  c.addEventListener("pointerdown", (e) => {
    if (o.down?.(e, at, me)) return;
    pts.set(e.pointerId, e.clientX);
    c.setPointerCapture(e.pointerId);
    me.fly = null;
    me.held = true;
    o.used?.();
  });
  c.addEventListener("pointermove", (e) => {
    const r = c.getBoundingClientRect();
    if (!pts.size || e.pointerType === "mouse") me.hover = e.clientX - r.left;
    p.dirty = true;
    if (!pts.has(e.pointerId)) return;
    const old = pts.get(e.pointerId);
    pts.set(e.pointerId, e.clientX);
    if (pts.size === 1) {
      v.t -= ((e.clientX - old) / pw()) * v.w;
      lim();
    } else {
      const [a, b] = [...pts.values()],
        d = Math.abs(a - b);
      if (pinch) me.zoom(pinch / Math.max(d, 8), (a + b) / 2 - r.left);
      pinch = d;
    }
  });
  for (const n of ["pointerup", "pointercancel"])
    c.addEventListener(n, (e) => {
      pts.delete(e.pointerId);
      pinch = 0;
      me.held = pts.size > 0;
      if (e.pointerType !== "mouse") me.hover = null;
    });
  c.addEventListener("pointerleave", () => {
    me.hover = null;
    p.dirty = true;
  });
  c.addEventListener(
    "wheel",
    (e) => {
      if (e.ctrlKey || e.metaKey) {
        e.preventDefault();
        o.used?.();
        me.zoom(Math.exp(clamp(e.deltaY, -60, 60) * 0.012), e.clientX - c.getBoundingClientRect().left);
      } else if (Math.abs(e.deltaX) > Math.abs(e.deltaY)) {
        e.preventDefault();
        o.used?.();
        me.fly = null;
        v.t += (e.deltaX / pw()) * v.w;
        lim();
      }
    },
    { passive: false },
  );
  c.addEventListener("keydown", (e) => {
    const k = {
      ArrowLeft: () => {
        v.t -= v.w * 0.12;
        lim();
      },
      ArrowRight: () => {
        v.t += v.w * 0.12;
        lim();
      },
      "+": () => me.zoom(0.6),
      "=": () => me.zoom(0.6),
      "-": () => me.zoom(1 / 0.6),
      Home: () => me.go(o.t, o.w, 600),
    }[e.key];
    if (k) {
      e.preventDefault();
      me.fly = null;
      o.used?.();
      k();
    }
  });
  me.draw = () => {
    const { g, w: cw, h: ch } = pen(c),
      C = p.C,
      small = cw < 680;
    hw = small || o.nohead ? 0 : (o.head ?? 148);
    const PW = cw - hw,
      k = PW / v.w,
      t0 = v.t - v.w / 2,
      X = (t) => hw + (t - t0) * k,
      T = (x) => t0 + (x - hw) / k,
      rh = 26,
      lanes = o.lanes,
      unit = (ch - rh) / lanes.reduce((a, l) => a + (l.size ?? 1), 0);
    g.textBaseline = "middle";
    g.font = fontOf(C, 12, 500, 1);
    const raw = v.w / (PW / (small ? 84 : 112)),
      day = v.w >= 120 && !o.plain,
      m = 10 ** Math.floor(Math.log10(raw) + 1e-9),
      step = day
        ? (STEPS.find((s) => s >= raw) ?? 86400)
        : [1, 2, 5, 10].map((x) => x * m).find((s) => s >= raw * 0.999),
      ref = day ? 0 : (o.ref?.(v.t) ?? 0),
      [un, us] = unitOf(step * (o.plain ? 1 : 1)),
      dg = Math.max(0, Math.ceil(-Math.log10(step / us) - 1e-6));
    for (let i = Math.ceil((t0 - ref) / step); i * step + ref < t0 + v.w; i++) {
      const x = X(i * step + ref);
      g.fillStyle = C.line;
      g.fillRect(x, 0, 1, ch);
      if (x > cw - 50 || x < hw) continue;
      g.fillStyle = C.mut;
      const q = i * step;
      g.fillText(
        day
          ? o.days
            ? "day " + (1 + Math.floor((q + 1) / 86400)) + (step < 86400 ? " " + clock(q + 3600) : "")
            : clock(q)
          : (q > step / 2 && ref ? "+" : "") + (q / us).toFixed(dg).replace("-", "−") + " " + un,
        x + 5,
        rh / 2,
      );
    }
    let y = rh;
    lanes.forEach((l, i) => {
      const h = unit * (l.size ?? 1);
      g.fillStyle = C.line;
      g.fillRect(0, y, cw, 1);
      g.save();
      g.beginPath();
      g.rect(hw, y + 1, PW, h - 1);
      g.clip();
      const pad = Math.min(9, h * 0.14) + (small && !l.bare ? 13 : 0);
      l.draw(g, {
        X,
        T,
        x0: Math.max(hw, X(o.lo)),
        x1: Math.min(cw, X(o.hi)),
        y: y + pad,
        h: h - pad - Math.min(9, h * 0.14),
        k,
        w: v.w,
        C,
        cw,
        c: C[l.c] ?? C.ink,
      });
      g.restore();
      l.y = y;
      l.h = h;
      const tv = me.hover != null && me.hover > hw ? T(me.hover) : null,
        val = tv != null && tv >= o.lo && tv <= o.hi ? l.val?.(tv) : null;
      g.fillStyle = C[l.c] ?? C.ink;
      if (small) {
        g.font = fontOf(C, 12, 650);
        const s = l.name + (val ? "  " + val : "");
        const tw = g.measureText(s).width;
        g.globalAlpha = 0.88;
        g.fillStyle = C.bg;
        g.fillRect(0, y + 2, tw + 12, 15);
        g.globalAlpha = 1;
        g.fillStyle = C[l.c] ?? C.ink;
        g.fillText(s, 6, y + 10);
      } else if (hw) {
        g.fillRect(0, y + 1, 5, h - 1);
        g.fillStyle = C.ink;
        g.font = fontOf(C, 14, 700);
        const two = h > 38,
          sub = val ?? l.sub;
        g.fillText(l.name, 14, y + h / 2 - (two && sub ? 9 : 0));
        if (two && sub) {
          g.font = fontOf(C, 12, 500, 1);
          g.fillStyle = val ? C[l.c] : C.mut;
          g.fillText(sub, 14, y + h / 2 + 9);
        }
      }
      y += h;
    });
    o.over?.(g, { X, T, hw, cw, ch, rh, C, k });
    if (me.hover != null && me.hover > hw && !me.fly) {
      const x = me.hover;
      g.fillStyle = C.red;
      g.fillRect(x - 0.75, 0, 1.5, ch);
      const t = T(x),
        dt = t - ref,
        s = o.read
          ? o.read(t)
          : day
            ? clock(t, 1)
            : (ref ? (dt < 0 ? "−" : "+") : dt < 0 ? "−" : "") + (Math.abs(dt) / us).toFixed(dg + 1) + " " + un;
      g.font = fontOf(C, 12, 650, 1);
      const tw = g.measureText(s).width + 14,
        hx = Math.min(cw - tw, x);
      g.fillRect(hx, 2, tw, rh - 5);
      g.fillStyle = C.bg;
      g.fillText(s, hx + 7, rh / 2);
    }
  };
  return me;
}
const zoomer = (tl, o = {}) => {
  const one = (sign, name, f) => {
    const go = () => {
      o.used?.();
      tl.zoom(f);
    };
    return btn(sign, go, "b sq", { "aria-label": name });
  };
  return el("span", { cls: "zoomer" }, one("−", "Zoom out", 2), one("+", "Zoom in", 0.5));
};
